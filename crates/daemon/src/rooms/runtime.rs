//! One worker owns the child handles and a shared maintenance lock until all shards exit.
use super::*;
mod monitor;
use dst_protocol::stopping;
use std::{
    collections::{BTreeMap, VecDeque},
    net::UdpSocket,
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct State {
    phase: &'static str,
    run_id: u64,
    command: &'static str,
    lines: VecDeque<String>,
    engine_events: VecDeque<String>,
    monitor: monitor::Monitor,
    fallback_reason: Option<String>,
    retries: usize,
    retry_at: Option<Instant>,
}
impl State {
    fn reported(&self) -> &'static str {
        if self.phase == "running" {
            self.monitor.ready_phase()
        } else {
            self.phase
        }
    }
}
pub(super) fn overview(id: u16) -> String {
    let s = session(id);
    let state = s.lock().unwrap();
    let wait = state
        .retry_at
        .map(|t| t.saturating_duration_since(Instant::now()).as_secs() + 1)
        .unwrap_or(0);
    format!(
        r#""phase":{},"retries":{},"wait":{wait},"reverted":{},"fallbackReason":{},"vm":{},"masterReady":{},"cavesReady":{},"masterLogOnly":{},"cavesLogOnly":{},{}"#,
        quote(state.reported()),
        state.retries,
        state.fallback_reason.is_some(),
        quote(state.fallback_reason.as_deref().unwrap_or_default()),
        quote(state.monitor.engine()),
        state.monitor.ready("Master"),
        state.monitor.ready("Caves"),
        state.monitor.log_only("Master"),
        state.monitor.log_only("Caves"),
        state.monitor.overview()
    )
}
type Session = Arc<Mutex<State>>;
static SESSIONS: Mutex<BTreeMap<u16, Session>> = Mutex::new(BTreeMap::new());
fn session(id: u16) -> Session {
    SESSIONS.lock().unwrap().entry(id).or_default().clone()
}
pub(super) fn status(id: u16) -> &'static str {
    session(id).lock().unwrap().reported()
}
// The process enters "running" before its shards are ready. An automatic
// restart or engine fallback can also replace both children during packing.
pub(super) fn backup_epoch(id: u16) -> Result<Option<u64>> {
    let session = session(id);
    let state = session.lock().unwrap();
    match state.reported() {
        "" | "failed" => Ok(None),
        "running" if state.command.is_empty() => Ok(Some(state.run_id)),
        _ => Err("请等待地面和已启用的洞穴就绪，或正常停服后再备份"),
    }
}
pub(super) fn forget(id: u16) {
    SESSIONS.lock().unwrap().remove(&id);
}
pub(super) fn rewind(id: u16, count: u8) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let session = session(id);
        let mut state = session.lock().unwrap();
        if !(1..=10).contains(&count)
            || state.reported() != "running"
            || !state.command.is_empty()
            || state.monitor.log_only("Master")
            || stopping()
        {
            return Err("请等待地面控制台就绪，未发送回档指令");
        }
        state.monitor.rewind = Some((count, Instant::now(), tx));
    }
    if rx.recv_timeout(Duration::from_secs(6)) == Ok(true) {
        Ok(())
    } else {
        Err("未确认回档指令提交，请检查游戏日志")
    }
}
pub(super) fn active(id: u16) -> bool {
    !matches!(status(id), "" | "failed")
}
fn log(s: &Session, line: String) {
    let mut state = s.lock().unwrap();
    // Keep loader failures visible when map generation scrolls them out of the console.
    if [
        "error while loading shared libraries",
        "cannot be preloaded",
        "symbol lookup error",
        "undefined symbol",
        "[ds-bootstrap]",
        "[StarveJIT] Injected",
        "libstarvejit",
        "plugin_core_vm",
        "[luajit][plugin] resolve",
        "current vm type:",
        "GLIBC_",
        "GLIBCXX_",
        "libInjector.so",
        "liblua51DS",
    ]
    .iter()
    .any(|tag| line.contains(tag))
    {
        if state.engine_events.len() >= 12 {
            state.engine_events.pop_front();
        }
        state.engine_events.push_back(line.clone());
    }
    if state.lines.len() >= 100 {
        state.lines.pop_front();
    }
    state.lines.push_back(line);
}
fn capture(mut input: io::PipeReader, s: Session, name: &str, secrets: Vec<String>) {
    let mut buf = [0u8; 4096];
    let mut pending = Vec::new();
    let mut overflow = false;
    while let Ok(n) = input.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' {
                let line = String::from_utf8_lossy(&pending);
                if !overflow && s.lock().unwrap().monitor.consume(name, &line) {
                    pending.clear();
                    continue;
                }
                let text = if overflow {
                    "[超长日志已省略]".into()
                } else if secrets.iter().any(|x| !x.is_empty() && line.contains(x)) {
                    "[含敏感配置的日志已隐藏]".into()
                } else {
                    let text = line.trim();
                    if let Some((_, detail)) = text.split_once(": ").filter(|_| {
                        text.contains("not found") || text.contains("symbol lookup error")
                    }) {
                        detail.chars().take(350).collect::<String>()
                    } else {
                        text.chars().take(350).collect::<String>()
                    }
                };
                if !text.is_empty() {
                    log(&s, format!("{name} · {text}"))
                }
                overflow = false;
                pending.clear();
            } else if pending.len() < 8192 {
                pending.push(b)
            } else {
                overflow = true
            }
        }
    }
}
struct Plan {
    root: PathBuf,
    bin: PathBuf,
    id: u16,
    caves: bool,
    auto: bool,
    module: Option<PathBuf>,
    star: bool,
    compat: Option<PathBuf>,
    allow_fallback: bool,
    secrets: Vec<String>,
}
// The game writes saves and logs in worlds/. Only managed configuration files are linked.
fn link(src: &Path, dst: &Path) -> Result<()> {
    if !src.is_file() {
        return Err("缺少房间配置，请重新保存");
    }
    if dst.is_symlink() {
        if disk(fs::read_link(dst))? == src {
            return Ok(());
        }
        return Err("存档目录存在未知链接，请先检查");
    }
    disk(symlink(src, dst))
}
// The release's AfterModMain Lua plugin enables compilation after simulation init.
// Keep its local mod, executable and writable loader state out of the Steam depot.
// Leave tuning to the installed release, including any future default changes.
const JIT2_MOD: &str = " ['luajit'] = { enabled = true, configuration_options = {} } ";
fn runtime_dir(base: &Path, id: u16) -> PathBuf {
    room(&base.join("rooms"), id).join(".jit-runtime")
}
fn mod_link(cfg: &Path, dir: &Path, run: &Path, shard: &str, jit: bool) -> Result<()> {
    let src = cfg.join(shard).join("modoverrides.lua");
    let dst = dir.join(shard).join("modoverrides.lua");
    let alt = run.join(shard).join("modoverrides.lua");
    let target = if jit { &alt } else { &src };
    if dst.is_symlink() {
        let old = disk(fs::read_link(&dst))?;
        if old == *target {
            return Ok(());
        }
        if old != src && old != alt && old != run.join("modoverrides.lua") {
            return Err("存档目录存在未知 Mod 配置链接");
        }
        disk(fs::remove_file(&dst))?;
    }
    link(target, &dst)
}
fn stage_runtime(plan: &Plan, module: &Path) -> Result<PathBuf> {
    let run = runtime_dir(&plan.root, plan.id);
    if run.is_symlink() {
        return Err(IO);
    }
    if run.exists() {
        disk(fs::remove_dir_all(&run))?
    }
    private_dir(&run)?;
    let game = plan.bin.parent().ok_or(IO)?;
    for part in ["", "bin64", "data"] {
        let to = run.join(part);
        if !part.is_empty() {
            private_dir(&to)?
        }
        for entry in disk(fs::read_dir(game.join(part)))? {
            let entry = disk(entry)?;
            let name = entry.file_name();
            let dst = to.join(&name);
            match (part, name.to_str().unwrap_or("")) {
                ("", "bin64" | "data" | "mods" | "modoverrides.lua" | "steamapps")
                | ("data", "unsafedata") => continue,
                ("bin64", "lib64") => continue,
                ("bin64", "dontstarve_dedicated_server_nullrenderer_x64") => {
                    disk(fs::copy(entry.path(), &dst))?;
                    if let Some(libs) = &plan.compat {
                        // Only change the disposable copy. Invoking ld.so as the
                        // game would break /proc/self/exe based game detection.
                        let loader = libs.join("ld-linux-x86-64.so.2");
                        let tool = libs.join("patchelf");
                        let patched = Command::new(&loader)
                            .env_clear()
                            .arg("--library-path")
                            .arg(libs)
                            .arg(tool)
                            .arg("--set-interpreter")
                            .arg(&loader)
                            .arg(&dst)
                            .output()
                            .map_err(|_| "无法启动私有运行库工具")?;
                        if !patched.status.success() {
                            return Err("无法为临时专服副本设置私有运行库");
                        }
                    }
                }
                _ => disk(symlink(entry.path(), dst))?,
            }
        }
    }
    // Do not mix a Steam-side bootstrap with the module loaded for this room.
    let lib = run.join("bin64/lib64");
    private_dir(&lib)?;
    let original = game.join("bin64/lib64");
    if original.is_dir() {
        for entry in disk(fs::read_dir(original))? {
            let entry = disk(entry)?;
            if entry.file_name() != "libInjector.so" {
                disk(symlink(entry.path(), lib.join(entry.file_name())))?;
            }
        }
    }
    private_dir(&run.join("data/unsafedata"))?;
    if plan.star {
        // Keep the ordinary modoverrides links. JIT2's mod and plugins must not be loaded.
        private_dir(&run.join("mods"))?;
        return Ok(run.join("bin64"));
    }
    write(
        run.join("data/unsafedata/ds_luajit_injector.path"),
        &format!("{}\n", module.join("libInjector.so").display()),
    )?;
    disk(symlink(module.parent().ok_or(IO)?, run.join("mods")))?;
    let cfg = room(&plan.root.join("rooms"), plan.id).join("config");
    let dir = room(&plan.root.join("worlds"), plan.id);
    for shard in ["Master", "Caves"] {
        if shard == "Caves" && !plan.caves {
            continue;
        }
        let ids = mods::list(&cfg, shard)?;
        mods::check(&cfg, shard, &ids)?;
        private_dir(&run.join(shard))?;
        write(
            run.join(shard).join("modoverrides.lua"),
            &mods::configured(&cfg, shard, &ids, Some(JIT2_MOD))?,
        )?;
        mod_link(&cfg, &dir, &run, shard, true)?;
    }
    Ok(run.join("bin64"))
}
fn restore_mods(plan: &Plan) -> Result<()> {
    let cfg = room(&plan.root.join("rooms"), plan.id).join("config");
    let dir = room(&plan.root.join("worlds"), plan.id);
    let run = runtime_dir(&plan.root, plan.id);
    for shard in ["Master", "Caves"] {
        if shard == "Caves" && !plan.caves {
            continue;
        }
        mod_link(&cfg, &dir, &run, shard, false)?;
    }
    if run.is_dir() && !run.is_symlink() {
        disk(fs::remove_dir_all(run))?
    }
    Ok(())
}
#[cfg(test)]
fn legacy_shard_mods(cfg: &Path, name: &str, ids: &str) {
    fs::write(cfg.join(format!(".mods-{name}")), ids).unwrap();
    let list = mods::list(cfg, name).unwrap();
    let lua = mods::configured(cfg, name, &list, None).unwrap();
    fs::write(cfg.join(name).join("modoverrides.lua"), lua).unwrap();
}
#[test]
fn isolated_mod_tree_and_early_failure() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let game = base.join("installs/vanilla");
    let bin = game.join("bin64");
    let module = base.join("engine/mods/luajit");
    for p in [&bin, &module, &game.join("data")] {
        private_dir(p).unwrap()
    }
    write(module.join("modmain.lua"), "test").unwrap();
    write(module.join("libInjector.so"), "module").unwrap();
    private_dir(&bin.join("lib64")).unwrap();
    write(bin.join("lib64/libsteam_api.so"), "steam").unwrap();
    let exe = "dontstarve_dedicated_server_nullrenderer_x64";
    write(bin.join(exe), "not executable").unwrap();
    let item = base.join("workshop/123/steamapps/workshop");
    let content = item.join("content/322330/123");
    private_dir(&content).unwrap();
    write(content.join("modinfo.lua"), "name='Demo'").unwrap();
    write(
        item.join("appworkshop_322330.acf"),
        r#""WorkshopItemsInstalled" { "123" { "manifest" "77" } }"#,
    )
    .unwrap();
    handle(
        &root,
        Some(
            "modset\n123\n123\njitopts\n10100\njit\n0\n\nTest\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nset\ntoken",
        ),
    )
    .unwrap();
    assert!(handle(&root, Some("workshop\nremove\n123")).is_err());
    legacy_shard_mods(&room(&root, 1).join("config"), "Caves", "");
    let legacy = room(&root, 1).join("config/.jit-options");
    assert!(!legacy.exists());
    write(legacy, "00000").unwrap();
    assert!(!handle(&root, None).unwrap().contains("jitOptions"));
    let mut plan = prepare(&root, 1).unwrap();
    let ugc = room(&root, 1).join(".ugc");
    assert!(ugc
        .join("Master/steamapps/workshop/content/322330/123/modinfo.lua")
        .is_file());
    assert!(!ugc.join("Caves").exists());
    let ids = |name: &str| {
        if name == "Master" {
            vec!["123".to_owned()]
        } else {
            vec![]
        }
    };
    plan.bin = stage_runtime(&plan, &module).unwrap();
    plan.module = Some(module);
    assert!(!plan.bin.join(exe).is_symlink());
    assert!(plan.bin.join("../mods/luajit/modmain.lua").is_file());
    assert!(!game.join("mods").exists());
    assert!(!bin.join("lib64/libInjector.so").exists());
    assert!(!plan.bin.join("lib64/libInjector.so").exists());
    assert!(plan.bin.join("lib64/libsteam_api.so").is_symlink());
    assert_eq!(
        fs::read_to_string(plan.bin.join("../data/unsafedata/ds_luajit_injector.path"))
            .unwrap()
            .trim(),
        plan.module
            .as_ref()
            .unwrap()
            .join("libInjector.so")
            .to_str()
            .unwrap()
    );
    let dir = base.join("worlds/room-001");
    for name in ["Master", "Caves"] {
        assert_eq!(
            fs::read_to_string(dir.join(name).join("modoverrides.lua")).unwrap(),
            mods::configured(
                &room(&root, 1).join("config"),
                name,
                &ids(name),
                Some(" ['luajit'] = { enabled = true, configuration_options = {} } ")
            )
            .unwrap()
        );
    }
    let state = Session::default();
    // Launch fails before exec. Do not execute any third-party binary in this test.
    assert!(run(&plan, &state, || false));
    assert!(state
        .lock()
        .unwrap()
        .fallback_reason
        .as_deref()
        .unwrap()
        .contains("地面启动失败"));
    assert!(!plan.bin.exists());
    for name in ["Master", "Caves"] {
        assert_eq!(
            fs::read_to_string(dir.join(name).join("modoverrides.lua")).unwrap(),
            mods::configured(&room(&root, 1).join("config"), name, &ids(name), None).unwrap()
        );
    }
    assert_eq!(fs::read_to_string(bin.join(exe)).unwrap(), "not executable");
    handle(
        &root,
        Some("starvejit-strict\n0\n\nStar\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nset\ntoken"),
    )
    .unwrap();
    let mut star = prepare(&root, 2).unwrap();
    assert!(star.star && !star.allow_fallback && !plan.star);
    star.bin = stage_runtime(&star, &base.join("starvejit/engine")).unwrap();
    assert!(!star
        .bin
        .join("../data/unsafedata/ds_luajit_injector.path")
        .exists());
    assert!(!star.bin.join("../mods/luajit").exists());
    for name in ["Master", "Caves"] {
        assert!(!fs::read_to_string(
            base.join("worlds/room-002")
                .join(name)
                .join("modoverrides.lua")
        )
        .unwrap()
        .contains("luajit"));
    }
    star.module = Some(base.join("starvejit/engine"));
    for name in ["Master", "Caves"] {
        let mut command = Command::new("test");
        engine_env(&star, name, &mut command);
        let vars = command
            .get_envs()
            .map(|(k, v)| (k.to_str().unwrap(), v.unwrap().to_str().unwrap()))
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(vars["STARVEJIT_REPORTS"], "0");
        assert!(!vars.keys().any(|k| k.starts_with("STARVEJIT_DST_")));
        assert!(vars["LD_PRELOAD"].ends_with("/starvejit/engine/libstarvejit_dst.so"));
        assert!(!vars.keys().any(|k| k.starts_with("DS_LUAJIT")));
    }
    restore_mods(&star).unwrap();
    fs::remove_dir_all(base).unwrap()
}
#[test]
fn scheduled_backup_waits_for_caves() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let id = 27;
    let cfg = room(&root, id).join("config");
    let backups = room(&root, id).join("backups");
    let old = backups.join(generation().unwrap());
    let save = world_path(&root, id).unwrap().join("Master/save");
    for dir in [&old, &cfg, &save] {
        private_dir(dir).unwrap();
    }
    write(save.join("shardindex"), "day").unwrap();
    write(cfg.join(".revision"), "rev").unwrap();
    write(
        backups.join("schedule.json"),
        r#"{"hours":1,"keep":1,"next":0}"#,
    )
    .unwrap();
    write(old.join("world.tar.gz"), "old").unwrap();
    write(
        old.join("info"),
        &json::object! {id:old.file_name().unwrap().to_str().unwrap(),kind:"scheduled"}.dump(),
    )
    .unwrap();
    let worker = session(id);
    {
        let mut state = worker.lock().unwrap();
        state.phase = "running";
        state.monitor = monitor::Monitor::new(true);
        state.monitor.consume(
            "Master",
            "[00:00:28]: Server registered via geo DNS in ap-east-1",
        );
    }
    assert_eq!(status(id), "starting");
    assert!(super::archive::action(&root, "27\nrev\ncreate\n").is_err());
    super::archive::tick(&root, &Blocked::new());
    assert!(!super::archive::busy(id));
    assert!(old.is_dir());
    assert!(read(backups.join("schedule.json"))
        .unwrap()
        .contains(r#""next":0"#));
    worker.lock().unwrap().monitor.consume(
        "Caves",
        "[00:00:30]: [Shard] secondary shard LUA is now ready!",
    );
    assert_eq!(status(id), "running");
    super::archive::tick(&root, &Blocked::new());
    for _ in 0..1000 {
        if !super::archive::busy(id) {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!super::archive::busy(id));
    assert!(!old.exists());
    assert!(read(backups.join("schedule.json"))
        .unwrap()
        .contains("定时备份完成"));
    super::archive::forget(id);
    forget(id);
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn unreadable_room_still_accepts_revision_checked_stop() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let cfg = room(&root, LIMIT).join("config");
    private_dir(&cfg).unwrap();
    let rev = generation().unwrap();
    write(cfg.join(".revision"), &rev).unwrap();
    let worker = session(LIMIT);
    worker.lock().unwrap().phase = "running";
    let list = || json::parse(&handle(&root, None).unwrap()).unwrap();
    let issue = list()["roomIssues"][0].clone();
    assert_eq!(issue["id"], LIMIT);
    assert_eq!(issue["rev"], rev.as_str());
    assert_eq!(issue["active"], true);
    assert!(handle(&root, Some(&format!("runtime\n{LIMIT}\nstale\nstop"))).is_err());
    handle(&root, Some(&format!("runtime\n{LIMIT}\n{rev}\nstop"))).unwrap();
    assert_eq!(worker.lock().unwrap().command, "stop");
    fs::write(cfg.join(".revision"), "broken-private-data").unwrap();
    let issue = list()["roomIssues"][0].clone();
    assert_eq!(issue["phase"], "stopping");
    assert!(issue["rev"].is_null());
    forget(LIMIT);
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn launch_rechecks_dependencies_on_each_enabled_shard() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let bin = base.join("installs/vanilla/bin64");
    private_dir(&bin).unwrap();
    write(
        bin.join("dontstarve_dedicated_server_nullrenderer_x64"),
        "fixture",
    )
    .unwrap();
    for id in ["701", "702", "703"] {
        let item = base.join("workshop").join(id).join("steamapps/workshop");
        let path = item.join("content/322330").join(id);
        private_dir(&path).unwrap();
        write(path.join("modinfo.lua"), "name='Demo'").unwrap();
        write(
            item.join("appworkshop_322330.acf"),
            &format!("WorkshopItemsInstalled {{ {id} {{ manifest 1 }} }}"),
        )
        .unwrap();
    }
    let new = "0\n\nTest\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nset\ntoken";
    handle(
        &root,
        Some(&format!("modset\n701,702,703\n701,702,703\n{new}")),
    )
    .unwrap();
    let dir = room(&root, 1);
    let cfg = dir.join("config");
    legacy_shard_mods(&cfg, "Caves", "701");
    let rev = read(dir.join("config/.revision")).unwrap();
    let edit = new.replacen("0\n\n", &format!("1\n{rev}\n"), 1);
    write(base.join("workshop/701/requires"), "702").unwrap();
    write(base.join("workshop/702/requires"), "703").unwrap();
    let error = prepare(&root, 1).err().unwrap();
    assert!(error.contains("洞穴") && error.contains("702"));
    assert!(handle(&root, Some(&edit)).unwrap_err().contains("合并"));
    assert!(!dir.join(".ugc").exists());
    // Simulate toggling a legacy room without rewriting its stored choices.
    let ini = read(cfg.join("cluster.ini")).unwrap();
    fs::write(
        cfg.join("cluster.ini"),
        ini.replace("shard_enabled = true", "shard_enabled = false"),
    )
    .unwrap();
    prepare(&root, 1).unwrap();
    assert!(!dir.join(".ugc/Caves").exists());
    fs::write(cfg.join("cluster.ini"), ini).unwrap();
    assert_eq!(prepare(&root, 1).err().unwrap(), error);
    fs::remove_file(base.join("workshop/702/requires")).unwrap();
    handle(&root, Some(&format!("modset\n701,702\n701,702\n{edit}"))).unwrap();
    legacy_shard_mods(&cfg, "Caves", "701,702,703");
    write(base.join("workshop/702/requires"), "703").unwrap();
    let error = prepare(&root, 1).err().unwrap();
    assert!(error.contains("地面") && error.contains("703"));
    fs::remove_dir_all(base).unwrap();
}
fn prepare(root: &Path, id: u16) -> ActionResult<Plan> {
    let base = root.parent().ok_or(IO)?;
    let bin = base.join("installs/vanilla/bin64");
    let exe = bin.join("dontstarve_dedicated_server_nullrenderer_x64");
    if !exe.is_file() || exe.is_symlink() || bin.is_symlink() || bin.parent().unwrap().is_symlink()
    {
        return Err("请先安装或校验饥荒专服".into());
    }
    let cfg = room(root, id).join("config");
    let ini = read(cfg.join("cluster.ini"))?;
    let caves = boolean(field(&ini, "shard_enabled")?)?;
    let token = if uses_global(&cfg)? {
        root.join("default.token")
    } else {
        cfg.join("cluster_token.txt")
    };
    if !token.is_file() {
        return Err("请先配置服务器令牌".into());
    }
    let token = read(token)?;
    if token.trim().is_empty() {
        return Err("服务器令牌为空".into());
    }
    // Validate both enabled worlds before changing either world or its UGC.
    let mut shards = Vec::new();
    let jit = cfg.join(".jit").is_file();
    for name in ["Master", "Caves"] {
        if name == "Caves" && !caves {
            continue;
        }
        let ids = mods::list(&cfg, name)?;
        if !ids.is_empty() {
            mods::check(&cfg, name, &ids)?;
            mods::validate(base, name, &ids, jit)?;
        }
        shards.push((name, ids));
    }
    let worlds = base.join("worlds");
    let dir = room(&worlds, id);
    private_dir(&worlds)?;
    private_dir(&dir)?;
    for file in ["cluster.ini", "cluster_token.txt"] {
        link(&cfg.join(file), &dir.join(file))?
    }
    let ugc = room(root, id).join(".ugc");
    private_dir(&ugc)?;
    let mut ports = vec![10887 + id];
    for (name, ids) in shards {
        let shard = dir.join(name);
        private_dir(&shard)?;
        crate::steam::workshop::stage(base, &ugc.join(name), &ids)?;
        mod_link(&cfg, &dir, &runtime_dir(base, id), name, false)?;
        for file in ["server.ini", "worldgenoverride.lua"] {
            if name == "Master"
                && file == "worldgenoverride.lua"
                && !disk(cfg.join(name).join(file).try_exists())?
            {
                continue;
            }
            link(&cfg.join(name).join(file), &shard.join(file))?;
        }
        let port = game_port(id) + u16::from(name == "Caves");
        let steam = 27016 + 2 * (port - 10999);
        ports.extend([port, steam, steam + 1]);
    }
    for port in ports {
        UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, port))
            .map_err(|_| "房间 UDP 端口被占用或无法绑定，请检查其他服务")?;
    }
    Ok(Plan {
        root: base.into(),
        bin,
        id,
        caves,
        auto: cfg.join(".auto").is_file(),
        module: None,
        star: super::starvejit(&cfg),
        compat: None,
        allow_fallback: !cfg.join(".strict").is_file(),
        secrets: vec![
            token,
            field(&ini, "cluster_password")?.into(),
            field(&ini, "cluster_key")?.into(),
        ],
    })
}
fn engine_env(plan: &Plan, name: &str, cmd: &mut Command) {
    let bin = &plan.bin;
    if let Some(module) = &plan.module {
        if plan.star {
            cmd.env("LD_PRELOAD", module.join("libstarvejit_dst.so"))
                // Privacy policy is independent of engine tuning.
                .env("STARVEJIT_REPORTS", "0");
        } else {
            let run = bin.parent().unwrap();
            // v3.4.3 Linux exports its own constructor. Load the pinned real module
            // directly so the linker resolves dependencies before world startup.
            cmd.env("LD_PRELOAD", module.join("libInjector.so"))
                .env("DS_LUAJIT_PLUGIN_DIR", module.join("plugins"))
                .env("DS_LUAJIT_INJECTOR", module.join("libInjector.so"))
                .env("DS_LUAJIT_MODS_ROOT", run.join("mods"))
                .env(
                    "DS_LUAJIT_MODOVERRIDES_PATH",
                    run.join(name).join("modoverrides.lua"),
                );
        }
    }
}
fn launch(plan: &Plan, s: &Session, name: &'static str) -> io::Result<Child> {
    let (r, w) = io::pipe()?;
    let bin = &plan.bin;
    let libs = std::env::join_paths(
        plan.compat
            .iter()
            .chain(plan.module.iter().filter(|_| plan.star))
            .cloned()
            .chain([
                bin.clone(),
                bin.join("lib64"),
                bin.parent().unwrap().join("lib64"),
            ]),
    )
    .map_err(io::Error::other)?;
    let mut cmd = Command::new(bin.join("dontstarve_dedicated_server_nullrenderer_x64"));
    cmd.current_dir(bin)
        .env_clear()
        .env("HOME", &plan.root)
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env("LD_LIBRARY_PATH", libs)
        .args(["-console", "-persistent_storage_root"])
        .arg(&plan.root)
        .args([
            "-conf_dir",
            "worlds",
            "-cluster",
            &format!("room-{:03}", plan.id),
            "-shard",
            name,
        ])
        .stdin(Stdio::piped())
        .stdout(w.try_clone()?)
        .stderr(w);
    let ugc = room(&plan.root.join("rooms"), plan.id)
        .join(".ugc")
        .join(name);
    if ugc.is_dir() {
        cmd.arg("-ugc_directory")
            .arg(ugc)
            .arg("-skip_update_server_mods");
    }
    engine_env(plan, name, &mut cmd);
    // Linux PR_SET_PDEATHSIG. The owning worker stays alive until it has reaped the process.
    let parent = std::process::id();
    unsafe {
        unsafe extern "C" {
            fn prctl(op: i32, ...) -> i32;
            fn getppid() -> i32;
        }
        cmd.pre_exec(move || {
            if prctl(1, 9usize, 0usize, 0usize, 0usize) != 0 || getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(3));
            }
            Ok(())
        });
    }
    let secrets = plan.secrets.clone();
    let sink = s.clone();
    thread::Builder::new().spawn(move || capture(r, sink, name, secrets))?;
    let mut child = cmd.spawn()?;
    if let Err(e) = monitor::nonblocking(child.stdin.as_ref().unwrap()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(child)
}
fn delay(retries: usize) -> Option<Duration> {
    [5, 15, 45].get(retries).copied().map(Duration::from_secs)
}
#[test]
fn bounded_retries() {
    assert_eq!(delay(0), Some(Duration::from_secs(5)));
    assert_eq!(delay(2), Some(Duration::from_secs(45)));
    assert_eq!(delay(3), None);
}
// Each nonblocking console has its own delivery state. Never replay a command
// already accepted by one shard just because another shard's pipe is full.
#[derive(Default)]
enum ShutdownRequest {
    #[default]
    New,
    Pending(usize),
    Sent,
    Failed,
}
impl ShutdownRequest {
    fn send(&mut self, s: &Session, name: &str, input: Option<&mut impl Write>) {
        const COMMAND: &[u8] = b"c_shutdown(true)\n";
        let offset = match *self {
            Self::New => 0,
            Self::Pending(n) => n,
            Self::Sent | Self::Failed => return,
        };
        let result = match input {
            Some(w) => w.write(&COMMAND[offset..]),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        };
        let next = match result {
            Ok(n) if offset + n == COMMAND.len() => {
                log(s, format!("{name} 保存退出指令已写入控制台，等待分片退出"));
                *self = Self::Sent;
                return;
            }
            Ok(n) if n > 0 => offset + n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                offset
            }
            _ => {
                let error = result
                    .err()
                    .unwrap_or_else(|| io::ErrorKind::WriteZero.into());
                log(
                    s,
                    format!("{name} 保存退出指令未送达，请检查控制台（{error}）"),
                );
                *self = Self::Failed;
                return;
            }
        };
        if matches!(self, Self::New) {
            log(
                s,
                format!("{name} 控制台忙，保存退出指令尚未送达，正在重试"),
            );
        }
        *self = Self::Pending(next);
    }
}

#[derive(Default)]
struct Shutdown {
    since: Option<Instant>,
    requests: BTreeMap<&'static str, ShutdownRequest>,
}
impl Shutdown {
    fn tick(
        &mut self,
        s: &Session,
        children: &mut [(&'static str, Child)],
        restart: bool,
        now: Instant,
    ) {
        let mut state = s.lock().unwrap();
        if state.command == "force" {
            drop(state);
            for (_, child) in children {
                let _ = child.kill();
            }
            return;
        }
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        if first {
            state.phase = if restart && state.command == "restart" {
                "restarting"
            } else {
                "stopping"
            };
        }
        let timeout =
            now.duration_since(since) >= Duration::from_secs(30) && state.phase != "timeout";
        if timeout {
            state.phase = "timeout";
        }
        drop(state);
        // Timeout offers force-stop but must not disable graceful delivery.
        for (name, child) in children {
            self.requests
                .entry(*name)
                .or_default()
                .send(s, name, child.stdin.as_mut());
        }
        if timeout {
            log(s, "等待退出超过 30 秒，可继续等待或手动强制停止".into());
        }
    }
}

#[test]
fn shutdown_retry_is_per_shard() {
    struct Busy;
    impl Write for Busy {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::WouldBlock.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let s = Session::default();
    let mut master = ShutdownRequest::default();
    let mut caves = ShutdownRequest::default();
    let mut sent = Vec::new();
    for _ in 0..3 {
        master.send(&s, "Master", Some(&mut sent));
        caves.send(&s, "Caves", Some(&mut Busy));
    }
    assert_eq!(sent, b"c_shutdown(true)\n");
    assert_eq!(s.lock().unwrap().lines.len(), 2);
    let mut prefix = [0; 3];
    caves.send(&s, "Caves", Some(&mut &mut prefix[..]));
    let mut resumed = prefix.to_vec();
    caves.send(&s, "Caves", Some(&mut resumed));
    caves.send(&s, "Caves", Some(&mut resumed));
    assert_eq!(sent, resumed);
    assert_eq!(s.lock().unwrap().lines.len(), 3);
    let mut broken = ShutdownRequest::default();
    broken.send(&s, "Master", None::<&mut Vec<u8>>);
    broken.send(&s, "Master", Some(&mut sent));
    assert!(matches!(broken, ShutdownRequest::Failed));
    assert_eq!(sent, resumed);
    assert!(s.lock().unwrap().lines.back().unwrap().contains("未送达"));
}

#[test]
fn shutdown_timeout_allows_force() {
    let s = Session::default();
    let mut shutdown = Shutdown::default();
    let now = Instant::now();
    let child = Command::new("/bin/sh")
        .args(["-c", "exec sleep 20"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut children = [("Master", child)];
    s.lock().unwrap().command = "restart";
    shutdown.tick(&s, &mut children, true, now);
    assert_eq!(s.lock().unwrap().phase, "restarting");
    for t in [30, 31] {
        shutdown.tick(&s, &mut children, true, now + Duration::from_secs(t));
    }
    assert_eq!(s.lock().unwrap().phase, "timeout");
    assert_eq!(s.lock().unwrap().lines.len(), 2);
    assert!(children[0].1.try_wait().unwrap().is_none());
    s.lock().unwrap().command = "force";
    shutdown.tick(&s, &mut children, false, now + Duration::from_secs(32));
    assert!(!children[0].1.wait().unwrap().success());
}

fn run(plan: &Plan, s: &Session, stopping: fn() -> bool) -> bool {
    let started = Instant::now();
    {
        let mut state = s.lock().unwrap();
        state.run_id = state.run_id.wrapping_add(1);
        state.monitor = monitor::Monitor::new(plan.caves);
    }
    let world_dir = room(&plan.root.join("worlds"), plan.id);
    let mut children = Vec::new();
    let mut failure = None;
    let mut closing = Shutdown::default();
    for name in ["Master", "Caves"] {
        if name == "Caves" && !plan.caves {
            break;
        }
        match launch(plan, s, name) {
            Ok(child) => {
                log(s, format!("{name} 进程已启动，PID {}", child.id()));
                children.push((name, child))
            }
            Err(e) => {
                log(s, format!("{name} 启动失败，{e}"));
                let shard = if name == "Master" { "地面" } else { "洞穴" };
                failure = Some(format!("{shard}启动失败，{e}"));
                break;
            }
        }
    }
    {
        let mut state = s.lock().unwrap();
        if state.command.is_empty() && failure.is_none() {
            state.phase = "running"
        }
    }
    loop {
        let mut command = s.lock().unwrap().command;
        if stopping() && command != "force" {
            command = "stop"
        }
        children.retain_mut(|(name, child)| match child.try_wait() {
            Ok(Some(code)) => {
                log(s, format!("{name} 已退出，{code}"));
                if closing.since.is_none() || !code.success() {
                    failure.get_or_insert_with(|| {
                        let shard = if *name == "Master" {
                            "地面"
                        } else {
                            "洞穴"
                        };
                        let status = code
                            .code()
                            .map_or_else(|| code.to_string(), |c| format!("退出码 {c}"));
                        format!(
                            "{shard}启动后 {} 秒意外退出，{status}",
                            started.elapsed().as_secs()
                        )
                    });
                }
                false
            }
            _ => true,
        });
        let failed = failure.is_some();
        if children.is_empty() {
            if plan.module.is_some() && restore_mods(plan).is_err() {
                log(s, "恢复原版 Mod 链接失败，请检查房间目录".into());
                s.lock().unwrap().phase = "failed";
                return false;
            }
            let mut state = s.lock().unwrap();
            state.monitor = monitor::Monitor::default();
            if failed
                && plan.module.is_some()
                && plan.allow_fallback
                && started.elapsed() < Duration::from_secs(90)
                && state.command.is_empty()
                && !stopping()
            {
                state.fallback_reason = failure;
                state.phase = "starting";
                drop(state);
                log(s,"LuaJIT 启动后 90 秒内异常退出，尝试原版一次。请检查上方日志，退出原因可能与引擎无关。".into());
                return true;
            }
            if failed && plan.auto && state.command.is_empty() && !stopping() {
                if started.elapsed() >= Duration::from_secs(600) {
                    state.retries = 0;
                }
                if let Some(delay) = delay(state.retries) {
                    state.retries += 1;
                    let count = state.retries;
                    state.phase = "backoff";
                    let until = Instant::now() + delay;
                    state.retry_at = Some(until);
                    drop(state);
                    log(
                        s,
                        format!(
                            "意外退出，{} 秒后自动重启整个房间（第 {count}/3 次）",
                            delay.as_secs()
                        ),
                    );
                    while Instant::now() < until
                        && !stopping()
                        && s.lock().unwrap().command.is_empty()
                    {
                        thread::sleep(Duration::from_millis(150))
                    }
                    let mut state = s.lock().unwrap();
                    state.retry_at = None;
                    state.phase = "starting";
                    return true;
                }
                drop(state);
                log(s, "已达到连续重试上限，请检查日志后手动启动".into());
                state = s.lock().unwrap();
            }
            let restart = !failed && state.command == "restart" && !stopping();
            state.phase = if restart {
                "starting"
            } else if failed {
                "failed"
            } else {
                ""
            };
            state.command = "";
            return restart;
        }
        if !failed && command.is_empty() && closing.since.is_none() {
            let notice = s.lock().unwrap().monitor.tick(&mut children, &world_dir);
            if let Some(msg) = notice {
                log(s, msg)
            }
        } else {
            closing.tick(
                s,
                &mut children,
                !failed && command == "restart",
                Instant::now(),
            );
        }
        thread::sleep(Duration::from_millis(150))
    }
}
pub(super) fn action(root: &Path, input: &str) -> ActionResult<Option<String>> {
    let fields: Vec<_> = input.split('\n').collect();
    let ["runtime", id, rev, op] = fields.as_slice() else {
        return Err("房间操作无效".into());
    };
    let id = id
        .parse::<u16>()
        .ok()
        .filter(|id| (1..=LIMIT).contains(id))
        .ok_or("房间编号无效")?;
    if super::archive::busy(id) && matches!(*op, "start" | "restart") {
        return Err("存档任务尚未完成".into());
    }
    let config = room(root, id).join("config");
    if config.is_symlink() || read(config.join(".revision"))? != *rev {
        return Err("配置已变化，请刷新".into());
    }
    let s = session(id);
    if *op == "logs" {
        let state = s.lock().unwrap();
        let mut lines = Vec::new();
        let mut bytes = 0;
        for line in state.lines.iter().rev() {
            let text = quote(line);
            bytes += text.len() + 1;
            if bytes > 48000 {
                break;
            }
            lines.push(text)
        }
        lines.reverse();
        for event in &state.engine_events {
            if !state.lines.contains(event) {
                lines.push(quote(&format!("[引擎启动记录] {event}")));
            }
        }
        return Ok(Some(format!(
            r#"{{"protocol":1,"phase":{},"logs":[{}]}}"#,
            quote(state.reported()),
            lines.join(",")
        )));
    }
    let mut state = s.lock().unwrap();
    if *op == "history" {
        return Ok(Some(state.monitor.history()));
    }
    if *op == "lua-test" {
        if state.reported() != "running" || stopping() {
            return Err("请在房间就绪后再测试".into());
        }
        state.monitor.test_lua()?;
        return Ok(None);
    }
    if *op == "players" {
        return Ok(Some(state.monitor.details()));
    }
    if let Some(id) = op.strip_prefix("kick:") {
        if state.phase != "running" || stopping() {
            return Err("房间未运行".into());
        }
        state.monitor.queue(id)?;
        return Ok(None);
    }
    match *op {
        "start" if matches!(state.phase, "" | "failed") => {
            let base = root.parent().ok_or(IO)?;
            let lock = disk(
                fs::File::options()
                    .create(true)
                    .append(true)
                    .open(base.join("steam.lock")),
            )?;
            lock.try_lock_shared()
                .map_err(|_| "安装或更新正在进行，请稍后再试")?;
            if stopping() {
                return Err("应用正在停用".into());
            }
            let mut plan = prepare(root, id)?;
            let root = root.to_owned();
            state.phase = "starting";
            state.command = "";
            state.lines.clear();
            state.engine_events.clear();
            state.fallback_reason = None;
            state.retries = 0;
            state.retry_at = None;
            let worker = s.clone();
            if thread::Builder::new()
                .spawn(move || {
                    let _guard = lock;
                    loop {
                        {
                            let mut state = worker.lock().unwrap();
                            if state.command == "stop" || stopping() {
                                state.phase = "";
                                state.command = "";
                                break;
                            }
                        }
                        if room(&root, id).join("config/.jit").is_file()
                            && worker.lock().unwrap().fallback_reason.is_none()
                        {
                            let engine = if plan.star {
                                &crate::steam::jit::STAR
                            } else {
                                &crate::steam::jit::JIT
                            };
                            match engine.check(&plan.root).and_then(|(module, compat)| {
                                plan.compat = compat;
                                stage_runtime(&plan, &module).map(|bin| (module, bin))
                            }) {
                                Ok((module, bin)) => {
                                    plan.bin = bin;
                                    plan.module = Some(module);
                                    log(
                                        &worker,
                                        format!(
                                            "{} 依赖检查通过，等待各分片回报实际引擎",
                                            if plan.star {
                                                "StarveJIT"
                                            } else {
                                                "DontStarveLuaJIT2"
                                            }
                                        ),
                                    );
                                }
                                Err(msg) => {
                                    plan.compat = None;
                                    log(&worker, msg.into());
                                    if restore_mods(&plan).is_err() || !plan.allow_fallback {
                                        worker.lock().unwrap().phase = "failed";
                                        break;
                                    }
                                    worker.lock().unwrap().fallback_reason = Some(msg.to_owned());
                                    log(&worker, "已回退原版，本次运行期间不再尝试 LuaJIT".into());
                                }
                            }
                        }
                        if stopping() || worker.lock().unwrap().command == "stop" {
                            if plan.module.is_some() {
                                let _ = restore_mods(&plan);
                            }
                            continue;
                        }
                        if !run(&plan, &worker, stopping) {
                            break;
                        }
                        match prepare(&root, id) {
                            Ok(p) => plan = p,
                            Err(e) => {
                                log(&worker, e);
                                worker.lock().unwrap().phase = "failed";
                                break;
                            }
                        }
                    }
                })
                .is_err()
            {
                state.phase = "failed";
                return Err("无法创建房间管理线程".into());
            }
        }
        "restart" | "stop"
            if state.phase == "running"
                || (*op == "stop"
                    && matches!(state.phase, "starting" | "restarting" | "backoff")) =>
        {
            state.command = if *op == "restart" { "restart" } else { "stop" };
            state.phase = if *op == "restart" {
                "restarting"
            } else {
                "stopping"
            };
        }
        "force" if state.phase == "timeout" => {
            state.command = "force";
            state.phase = "stopping";
        }
        _ => return Err("房间状态已变化，请刷新后重试".into()),
    }
    Ok(None)
}

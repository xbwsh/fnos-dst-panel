//! Workshop items are immutable after publication. No mod Lua runs in the panel.
use super::*;
pub mod queue;
use std::sync::Mutex;
type R<T> = Result<T, &'static str>;
const IO: &str = "模组目录读写失败，请检查存储空间及权限";
const ACF: &str = "steamapps/workshop/appworkshop_322330.acf";
const INVALID: &str = "未取得有效的 UGC 模组，请核对 ID、可见性及下载权限";
static JOB: Mutex<Option<Job>> = Mutex::new(None);
struct Job {
    task_key: String,
    id: String,
    root_id: String,
    position: usize,
    count: usize,
    stage: &'static str,
    started: Instant,
    bytes: u64,
    update: bool,
    message: &'static str,
}
pub fn valid(id: &str) -> bool {
    !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u64>().is_ok()
}
fn library(root: &Path) -> PathBuf {
    root.join("workshop")
}
fn content(item: &Path, id: &str) -> PathBuf {
    item.join("steamapps/workshop/content/322330").join(id)
}
fn directory(p: &Path) -> R<()> {
    if p.is_symlink() {
        return Err(IO);
    }
    fs::create_dir_all(p).map_err(|_| IO)
}
fn regular(p: &Path) -> bool {
    !p.is_symlink() && p.is_file()
}
pub(super) fn checked_content(item: &Path, id: &str) -> R<PathBuf> {
    let path = content(item, id);
    if !valid(id)
        || path.ancestors().take(6).any(|p| p.is_symlink())
        || !regular(&path.join("modinfo.lua"))
        || !regular(&item.join(ACF))
    {
        return Err(INVALID);
    }
    if is_client(&path.join("modinfo.lua"))? {
        return Err(CLIENT_ONLY);
    }
    Ok(path)
}
pub fn ensure_server(root: &Path, id: &str) -> R<()> {
    checked_content(&library(root).join(id), id).map(|_| ())
}
const CLIENT_ONLY: &str = "该模组仅供客户端使用，请在游戏客户端订阅，专服无需安装";
const MODINFO_LIMIT: u64 = 1024 * 1024;

// Recognize ordinary literal declarations without executing untrusted mod code.
// Skip Lua comments, quoted strings and long brackets, including translated descriptions.
fn client_only(text: &str) -> bool {
    let mut long: Option<String> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = line;
        while !rest.is_empty() {
            if let Some(ref end) = long {
                let Some((_, tail)) = rest.split_once(end.as_str()) else {
                    break;
                };
                long = None;
                rest = tail;
                continue;
            }
            rest = rest.trim_start();
            let comment = rest.starts_with("--");
            let token = rest.strip_prefix("--").unwrap_or(rest);
            if let Some(after) = token.strip_prefix('[') {
                let eq = after.len() - after.trim_start_matches('=').len();
                if let Some(after) = after[eq..].strip_prefix('[') {
                    long = Some(format!("]{}]", "=".repeat(eq)));
                    rest = after;
                    continue;
                }
            }
            if comment || rest.is_empty() {
                break;
            }
            if let Some(after) = rest
                .strip_prefix("client_only_mod")
                .and_then(|r| r.trim_start().strip_prefix('='))
            {
                if let Some(tail) = after.trim_start().strip_prefix("true") {
                    let tail = tail.trim_start();
                    if tail.is_empty() || tail.starts_with("--") || tail.starts_with(';') {
                        return true;
                    }
                }
            }
            let Some(pos) = rest.find([';', '\'', '"', '[', '-']) else {
                break;
            };
            let delimiter = rest.as_bytes()[pos];
            if pos > 0 && matches!(delimiter, b'[' | b'-') {
                rest = &rest[pos..];
                continue;
            }
            rest = &rest[pos + 1..];
            if matches!(delimiter, b'\'' | b'"') {
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        chars.next();
                    } else if c == delimiter as char {
                        break;
                    }
                }
                rest = chars.as_str();
            }
        }
    }
    false
}

// Room snapshots are polled frequently. Recheck only when a file changes.
fn is_client(path: &Path) -> R<bool> {
    use std::collections::BTreeMap;
    use std::os::unix::fs::MetadataExt;
    type Stamp = (u64, u64, i64, i64);
    static CACHE: Mutex<BTreeMap<PathBuf, (Stamp, bool)>> = Mutex::new(BTreeMap::new());
    let meta = fs::metadata(path).map_err(|_| IO)?;
    let stamp = (meta.ino(), meta.len(), meta.ctime(), meta.ctime_nsec());
    if let Some((old, client)) = CACHE.lock().unwrap().get(path) {
        if *old == stamp {
            return Ok(*client);
        }
    }
    let mut buf = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MODINFO_LIMIT).read_to_end(&mut buf))
        .map_err(|_| IO)?;
    let client = client_only(&String::from_utf8_lossy(&buf));
    let mut cache = CACHE.lock().unwrap();
    if cache.len() >= 512 {
        cache.clear()
    }
    cache.insert(path.to_owned(), (stamp, client));
    Ok(client)
}
#[test]
fn client_declarations() {
    for text in [
        "client_only_mod=true",
        "\u{feff}client_only_mod = true; -- yes",
        "name='hello'; client_only_mod = true -- comment",
    ] {
        assert!(client_only(text))
    }
    for text in [
        "-- client_only_mod=true",
        "--[[\nclient_only_mod=true\n]]",
        "description=[=[\nclient_only_mod = true\n]=]",
        "client_only_mod=false",
        "all_clients_require_mod = false",
        "client_only_mod=true and false",
        "name='a; client_only_mod=true;'",
    ] {
        assert!(!client_only(text))
    }
}
fn items(root: &Path) -> Vec<String> {
    let mut ids = Vec::new();
    if let Ok(entries) = fs::read_dir(library(root)) {
        for e in entries.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if valid(&id) && !e.path().is_symlink() && e.path().is_dir() {
                ids.push(id)
            }
        }
    }
    ids.sort();
    ids
}
fn summary_text(item: &Path) -> String {
    let p = item.join("summary.tsv");
    if !regular(&p) || fs::metadata(&p).map_or(true, |m| m.len() > 4096) {
        return String::new();
    }
    fs::read_to_string(p).unwrap_or_default()
}
fn meta(item: &Path) -> String {
    let raw = summary_text(item);
    let fields: Vec<_> = raw.split('\t').collect();
    let [name, author, version, bytes, added] = fields.as_slice() else {
        return String::new();
    };
    let (Ok(bytes), Ok(added)) = (bytes.parse::<u64>(), added.parse::<u64>()) else {
        return String::new();
    };
    format!(
        r#","name":{},"author":{},"version":{},"bytes":{bytes},"added":{added}"#,
        quote(name),
        quote(author),
        quote(version)
    )
}
const BAD_DEPS: &str = "前置记录损坏或不可读，请在模组库检查前置或更新该模组";
// A stable FNV-1a checksum detects accidental damage (including a cut
// through the middle of a numeric ID). Legacy readers skip the non-ID field.
fn dependency_stamp(csv: &str) -> String {
    let h = csv.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("v1:{h:016x}")
}
// Old installations may never have recorded dependencies. Only a missing
// record is treated as unknown. Never silently accept part of a broken list.
pub fn requirements(root: &Path, id: &str) -> R<Option<Vec<String>>> {
    let dir = library(root).join(id);
    if !valid(id) || dir.is_symlink() {
        return Err(BAD_DEPS);
    }
    // Keep the format marker separate so a zero-length or missing v1 file
    // can never be mistaken for an empty or absent legacy dependency list.
    let stamped = match fs::symlink_metadata(dir.join(".requires-v1")) {
        Ok(m) if m.is_file() => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        _ => return Err(BAD_DEPS),
    };
    let file = dir.join("requires");
    match fs::symlink_metadata(&file) {
        Err(e) if !stamped && e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= 1024 => {}
        _ => return Err(BAD_DEPS),
    }
    let raw = fs::read_to_string(file).map_err(|_| BAD_DEPS)?;
    let csv = if stamped || raw.starts_with("v1:") {
        let (stamp, data) = raw.split_once(',').ok_or(BAD_DEPS)?;
        if stamp != dependency_stamp(data) {
            return Err(BAD_DEPS);
        }
        data
    } else {
        &raw
    };
    let mut ids = Vec::new();
    if !csv.is_empty() {
        for dep in csv.split(',') {
            if !valid(dep) || dep == id || ids.len() == 40 || ids.iter().any(|v| v == dep) {
                return Err(BAD_DEPS);
            }
            ids.push(dep.to_owned());
        }
    }
    Ok(Some(ids))
}
fn save_requirements(dir: &Path, ids: &[String]) -> R<()> {
    let temp = dir.join(".requires-new");
    if temp.exists() && !temp.is_symlink() {
        fs::remove_file(&temp).map_err(|_| IO)?
    }
    let csv = ids.join(",");
    File::options()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut f| {
            write!(f, "{},{csv}", dependency_stamp(&csv))?;
            f.sync_all()
        })
        .map_err(|_| IO)?;
    fs::rename(temp, dir.join("requires")).map_err(|_| IO)?;
    let marker = dir.join(".requires-v1");
    match File::options().write(true).create_new(true).open(&marker) {
        Ok(f) => f.sync_all().map_err(|_| IO),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => match fs::symlink_metadata(marker) {
            Ok(m) if m.is_file() => Ok(()),
            _ => Err(IO),
        },
        Err(_) => Err(IO),
    }
}
fn installed_manifest(item: &Path, id: &str) -> String {
    let acf = manifest(item)
        .ok()
        .and_then(|t| section(&t, "WorkshopItemsInstalled", id))
        .unwrap_or_default();
    let mut parts = acf.split_whitespace();
    parts
        .find(|k| *k == "\"manifest\"")
        .and_then(|_| parts.next())
        .map(|v| v.trim_matches('"'))
        .filter(|v| digits_only(v))
        .unwrap_or("")
        .to_owned()
}
// Repair only the requested item, after its dependencies have been processed.
// Remote details for a different or unknown version cannot describe the
// installed files. Never update skipped dependencies as a side effect.
fn repair_requirements(dir: &Path, item: &Item) -> R<bool> {
    let local = dir.join(&item.id);
    if item.manifest.is_empty() || installed_manifest(&local, &item.id) != item.manifest {
        if requirements(dir.parent().ok_or(IO)?, &item.id).is_err() {
            return Err("本地前置记录损坏，当前版本与工坊不一致或未知，请先更新该模组");
        }
        return Ok(false);
    }
    save_requirements(&local, &item.requires)?;
    Ok(true)
}
pub fn info(root: &Path) -> String {
    let entries = items(root)
        .into_iter()
        .map(|id| {
            let item = library(root).join(&id);
            let m = meta(&item);
            let result = ensure_server(root, &id);
            let version = installed_manifest(&item, &id);
            let deps = requirements(root, &id);
            let ready = result.is_ok() && !m.is_empty();
            let usable = ready && deps.is_ok();
            let warning = match &deps {
                Err(_) if ready => format!(r#","requiresError":{}"#, quote(BAD_DEPS)),
                Ok(None) if ready => r#","requiresUnknown":true"#.into(),
                _ => String::new(),
            };
            format!(
                r#"{{"id":"{id}","manifest":"{version}","requires":{},"client":{},"ready":{}{warning}{m}}}"#,
                json::JsonValue::from(deps.ok().flatten().unwrap_or_default()).dump(),
                result == Err(CLIENT_ONLY),
                usable
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let slot = JOB.lock().unwrap();
    let job = slot.as_ref().map_or_else(
        || "null".to_owned(),
        |j| {
            let control = if j.stage == "running" {
                task::info()
            } else {
                "null".into()
            };
            format!(
                r#"{{"id":"{}","rootId":"{}","taskKey":{},"position":{},"count":{},"stage":"{}","elapsed":{},"bytes":{},"update":{},"message":{},"control":{control}}}"#,
                j.id,j.root_id,quote(&j.task_key),j.position,j.count,
                j.stage,
                j.started.elapsed().as_secs(),
                j.bytes,j.update,quote(j.message)
            )
        },
    );
    drop(slot);
    let tasks = queue::snapshot();
    format!(
        r#"{{"items":[{entries}],"job":{job},"tasks":{tasks},"queueError":{},"steam":{}}}"#,
        quote(queue::error()),
        installed(&root.join(LIVE))
    )
}
pub fn remove(root: &Path, id: &str) -> R<()> {
    queue::before_direct(root)?;
    if queue::reserved(id) {
        return Err("请先在任务中心取消该模组的任务");
    }
    remove_from_library(root, id)
}
// Queue callers already own LIST and have checked all other reservations.
// Never re-enter queue::before_direct or queue::reserved from here.
fn remove_from_library(root: &Path, id: &str) -> R<()> {
    if !valid(id) {
        return Err("模组编号无效");
    }
    let dir = library(root);
    directory(&dir)?;
    let item = dir.join(id);
    if item.is_symlink() || !item.is_dir() {
        return Err("模组不存在");
    }
    let mut slot = JOB.lock().unwrap();
    if slot.as_ref().is_some_and(|j| j.stage == "running") {
        return Err("请等待模组下载完成");
    }
    let trash = dir.join(format!(
        ".removed-{id}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::rename(item, &trash).map_err(|_| IO)?;
    if slot.as_ref().is_some_and(|j| j.id == id) {
        *slot = None
    }
    let _ = thread::Builder::new().spawn(move || {
        let _ = fs::remove_dir_all(trash);
    });
    Ok(())
}
fn publish(stage: &Path, target: &Path, update: bool) -> io::Result<()> {
    if !update {
        return fs::rename(stage, target);
    }
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let a = CString::new(stage.as_os_str().as_bytes())?;
    let b = CString::new(target.as_os_str().as_bytes())?;
    // Both entries stay on the same volume. A failed exchange leaves the old mod intact.
    if unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
use super::catalog::dependencies::{self, Item};
pub fn start(root: &Path, id: &str, update: bool) -> R<()> {
    queue::before_direct(root)?;
    if !valid(id) {
        return Err("无效模组编号");
    }
    let requires = if update {
        requirements(root, id)?.unwrap_or_default()
    } else {
        vec![]
    };
    start_plan(
        root,
        vec![Item {
            id: id.to_owned(),
            name: String::new(),
            manifest: String::new(),
            installed: update,
            requires,
        }],
        update,
    )
}
pub fn bundle(root: &Path, ticket: &str, update: bool) -> R<()> {
    queue::before_direct(root)?;
    start_plan(root, dependencies::take(ticket)?, update)
}
fn steam_guard(root: &Path, update: bool) -> R<Option<File>> {
    let guard = File::options()
        .create(true)
        .append(true)
        .open(root.join("steam.lock"))
        .map_err(|_| IO)?;
    match if update {
        guard.try_lock()
    } else {
        guard.try_lock_shared()
    } {
        Ok(()) => Ok(Some(guard)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(_)) => Err(IO),
    }
}
fn start_plan(root: &Path, plan: Vec<Item>, update: bool) -> R<()> {
    let guard = steam_guard(root, update)?.ok_or(if update {
        "更新模组前请停止所有房间并等待维护结束"
    } else {
        "SteamCMD 正在维护，请稍后再试"
    })?;
    start_locked(root, plan, update, "", guard)
}
fn start_locked(root: &Path, plan: Vec<Item>, update: bool, key: &str, guard: File) -> R<()> {
    let main = plan.last().ok_or(INVALID)?;
    let id = main.id.as_str();
    if !valid(id) {
        return Err("请输入正确的创意工坊模组 ID");
    }
    if update && ensure_server(root, id) == Err(CLIENT_ONLY) {
        return Err(CLIENT_ONLY);
    }
    if stopping() || task::info() != "null" {
        return Err("请等待当前下载或维护任务结束");
    }
    if !installed(&root.join(LIVE)) {
        return Err("请先安装 SteamCMD");
    }
    let dir = library(root);
    directory(&dir)?;
    let mut queue = Vec::new();
    for item in &plan {
        let local = dir.join(&item.id);
        if local.is_symlink() || local.is_dir() != item.installed {
            return Err("模组库已变化，请重新检查前置或刷新页面");
        }
        if !item.installed || update && item.id == id {
            queue.push(item.clone())
        } else {
            ensure_server(root, &item.id)?;
        }
    }
    if update && !plan.last().unwrap().installed {
        return Err("模组不存在");
    }
    if items(root).len() + plan.iter().filter(|v| !v.installed).count() > 256 {
        return Err("模组库空间不足，最多可安装 256 项");
    }
    let repair = (!update && main.installed).then(|| main.clone());
    if queue.is_empty() {
        if let Some(item) = repair {
            repair_requirements(&dir, &item)?;
        }
        return Ok(());
    }
    let id = id.to_owned();
    let client = root.join(LIVE);
    let data_root = root.to_path_buf();
    task::begin("workshop");
    *JOB.lock().unwrap() = Some(Job {
        task_key: key.to_owned(),
        id: queue[0].id.clone(),
        root_id: id.clone(),
        position: 1,
        count: queue.len(),
        stage: "running",
        started: Instant::now(),
        bytes: 0,
        update,
        message: "正在连接 Steam 创意工坊",
    });
    let spawn = thread::Builder::new()
        .name("workshop".into())
        .spawn(move || {
            let _guard = guard;
            let stage = dir.join(".download");
            let result = download_plan(&client, &dir, &stage, &queue, update);
            let (status, msg) = if !task::seal() || dst_protocol::stopping() {
                ("cancelled", "下载已取消，已完成的前置模组已保留")
            } else if let Err(e) = result {
                ("failed", e)
            } else if let Some(item) = repair {
                match repair_requirements(&dir, &item) {
                    Ok(true) => ("done", "已补齐前置模组"),
                    Ok(false) => (
                        "done",
                        "已下载工坊前置，主模组版本不一致或未知，已保留本地依赖记录",
                    ),
                    Err(e) => ("failed", e),
                }
            } else if update {
                ("done", "模组已更新，下次开服生效")
            } else {
                ("done", "已加入模组库，请在房间配置中启用")
            };
            if stage.is_dir() && !stage.is_symlink() {
                let _ = fs::remove_dir_all(stage);
            }
            let mut slot = JOB.lock().unwrap();
            if let Some(j) = slot.as_mut() {
                if status == "done" {
                    j.id = id;
                }
                j.stage = status;
                j.message = msg;
            }
            task::clear();
            drop(slot);
            drop(_guard);
            if status == "done" {
                let ids: Vec<_> = queue.iter().map(|item| item.id.as_str()).collect();
                catalog::after_install(&data_root, &ids);
            }
        });
    if spawn.is_err() {
        task::clear();
        *JOB.lock().unwrap() = None;
        return Err("无法创建下载任务");
    }
    Ok(())
}
fn download_plan(client: &Path, dir: &Path, stage: &Path, queue: &[Item], update: bool) -> R<()> {
    for (index, item) in queue.iter().enumerate() {
        if stopping() {
            return Err("下载已取消");
        }
        if let Some(j) = JOB.lock().unwrap().as_mut() {
            j.id = item.id.clone();
            j.position = index + 1;
            j.bytes = 0;
            j.message = "正在连接 Steam 创意工坊";
        }
        download(client, dir, stage, &item.id)?;
        if !item.manifest.is_empty() && installed_manifest(stage, &item.id) != item.manifest {
            return Err("下载版本与已检查的工坊版本不同，请重新检查前置");
        }
        // A direct ID download can have no upstream record at all. Do not
        // turn that into a verified empty list.
        if !item.requires.is_empty() || !item.manifest.is_empty() {
            save_requirements(stage, &item.requires)?;
        }
        let last = index + 1 == queue.len();
        if stopping() || last && !task::seal() {
            return Err("下载已取消");
        }
        publish(stage, &dir.join(&item.id), last && update).map_err(|_| IO)?;
    }
    Ok(())
}
fn progress(msg: &'static str) {
    if let Some(j) = JOB.lock().unwrap().as_mut() {
        j.message = msg
    }
}
fn download(client: &Path, dir: &Path, stage: &Path, id: &str) -> R<()> {
    if stage.is_symlink() {
        return Err(IO);
    }
    if stage.exists() {
        fs::remove_dir_all(stage).map_err(|_| IO)?
    }
    directory(stage)?;
    let home = dir.join(".home");
    directory(&home)?;
    let mut cmd = command("./steamcmd.sh", client);
    cmd.process_group(0)
        .env("HOME", home)
        .env("USER", "dstpanel")
        .arg("+force_install_dir")
        .arg(stage)
        .args([
            "+login",
            "anonymous",
            "+workshop_download_item",
            "322330",
            id,
            "validate",
            "+quit",
        ]);
    let (mut child, mut out) = console::Console::spawn(&mut cmd, dir, dir.join("output.log"))
        .map_err(|_| "SteamCMD 无法启动，请先验证启动")?;
    let start = Instant::now();
    let mut success = false;
    let mut tick = Instant::now();
    loop {
        let status = child.try_wait().map_err(|_| IO)?;
        let text = out.sample();
        if tick.elapsed().as_secs() >= 2 {
            tick = Instant::now();
            let mut count = 0;
            if let Ok(bytes) = check_tree(&stage.join("steamapps/workshop"), 0, &mut count) {
                if let Some(job) = JOB.lock().unwrap().as_mut() {
                    job.bytes = bytes
                }
            }
        }
        if text.contains("Downloading item") {
            progress("正在下载模组文件")
        }
        success |= text.contains(&format!("Success. Downloaded item {id} "));
        if let Some(s) = status {
            if !s.success() || !success {
                return Err("Steam 下载失败，请核对网络和 ID。仅支持允许匿名下载的公开 UGC 模组");
            }
            break;
        }
        if stopping() || start.elapsed() >= Duration::from_secs(1800) {
            let _ = terminate_group(&mut child);
            return Err("下载超时，请检查网络后重试");
        }
        thread::sleep(Duration::from_millis(180));
    }
    progress("正在校验模组和 Steam 清单");
    let path = checked_content(stage, id)?;
    let mut files = 0;
    let bytes = check_tree(&path, 0, &mut files)?;
    let acf = manifest(stage)?;
    section(&acf, "WorkshopItemsInstalled", id).ok_or(INVALID)?;
    let mut buf = Vec::new();
    File::open(path.join("modinfo.lua"))
        .and_then(|f| f.take(131072).read_to_end(&mut buf))
        .map_err(|_| IO)?;
    let text = String::from_utf8_lossy(&buf);
    let prop = |key: &str| {
        text.lines()
            .find_map(|line| {
                let (k, v) = line.split_once('=')?;
                if k.trim() != key {
                    return None;
                }
                let v = v.trim();
                let ch = v.chars().next()?;
                if !matches!(ch, '\'' | '"') {
                    return None;
                }
                let (val, tail) = v[1..].split_once(ch)?;
                if !tail.trim().is_empty() && !tail.trim().starts_with("--") {
                    return None;
                }
                Some(val.trim())
            })
            .unwrap_or("")
    };
    let field = |key| {
        prop(key)
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect::<String>()
    };
    let data = format!(
        "{}\t{}\t{}\t{bytes}\t{}",
        field("name"),
        field("author"),
        field("version"),
        now()
    );
    File::options()
        .create_new(true)
        .write(true)
        .open(stage.join("summary.tsv"))
        .and_then(|mut f| std::io::Write::write_all(&mut f, data.as_bytes()))
        .map_err(|_| IO)
}
fn check_tree(dir: &Path, depth: usize, files: &mut u32) -> R<u64> {
    if depth > 32 {
        return Err(INVALID);
    }
    let mut bytes = 0;
    for entry in fs::read_dir(dir).map_err(|_| IO)? {
        if stopping() {
            return Err("下载已取消");
        }
        *files += 1;
        if *files > 100000 {
            return Err(INVALID);
        }
        let e = entry.map_err(|_| IO)?;
        let t = e.file_type().map_err(|_| IO)?;
        bytes += if t.is_dir() {
            check_tree(&e.path(), depth + 1, files)?
        } else if t.is_file() {
            e.metadata().map_err(|_| IO)?.len()
        } else {
            return Err(INVALID);
        };
    }
    Ok(bytes)
}
fn manifest(item: &Path) -> R<String> {
    let p = item.join(ACF);
    if !regular(&p) || fs::metadata(&p).map_err(|_| IO)?.len() > 1048576 {
        return Err(INVALID);
    }
    fs::read_to_string(p).map_err(|_| INVALID)
}
// Copy only numeric fields from the requested Steam KeyValues entry.
fn section(text: &str, key: &str, id: &str) -> Option<String> {
    let mut it = text.split_whitespace().map(|x| x.trim_matches('"'));
    it.find(|s| *s == key)?;
    if it.next()? != "{" {
        return None;
    }
    loop {
        let item = it.next()?;
        if item == "}" || it.next()? != "{" {
            return None;
        }
        let mut fields = String::new();
        loop {
            let k = it.next()?;
            if k == "}" {
                break;
            }
            let v = it.next()?;
            if k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && digits_only(v) {
                fields.push_str(&format!("\"{k}\" \"{v}\"\n"))
            }
        }
        if item == id {
            return (!fields.is_empty()).then(|| format!("\"{id}\"\n{{\n{fields}}}\n"));
        }
    }
}
fn digits_only(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}
pub fn stage(root: &Path, dir: &Path, ids: &[String]) -> R<()> {
    if dir.is_symlink() {
        return Err(IO);
    }
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|_| IO)?
    }
    if ids.is_empty() {
        return Ok(());
    }
    let content = dir.join("steamapps/workshop/content/322330");
    directory(&content)?;
    let (mut installed, mut details) = (String::new(), String::new());
    for id in ids {
        let item = library(root).join(id);
        let path = checked_content(&item, id)?;
        let text = manifest(&item)?;
        installed.push_str(&section(&text, "WorkshopItemsInstalled", id).ok_or(INVALID)?);
        if let Some(d) = section(&text, "WorkshopItemDetails", id) {
            details.push_str(&d)
        }
        std::os::unix::fs::symlink(path, content.join(id)).map_err(|_| IO)?;
    }
    let acf=format!("\"AppWorkshop\"\n{{\n\"appid\" \"322330\"\n\"WorkshopItemsInstalled\"\n{{\n{installed}}}\n\"WorkshopItemDetails\"\n{{\n{details}}}\n}}\n");
    fs::write(dir.join(ACF), acf).map_err(|_| IO)
}

#[test]
fn broken_dependency_records_are_never_partial_or_silently_empty() {
    let root = std::env::temp_dir().join(format!("deps-{}", std::process::id()));
    let item = library(&root).join("701");
    fs::create_dir_all(&item).unwrap();
    let path = item.join("requires");
    let read = || requirements(&root, "701");
    assert_eq!(read(), Ok(None));
    fs::write(&path, "").unwrap();
    assert_eq!(read(), Ok(Some(vec![])));
    fs::write(&path, "702").unwrap();
    assert_eq!(read(), Ok(Some(vec!["702".into()])));
    for bad in ["702,oops", "702,", "701", "702,702", &"1".repeat(1025)] {
        fs::write(&path, bad).unwrap();
        assert_eq!(read(), Err(BAD_DEPS));
    }
    fs::write(&path, [255]).unwrap();
    assert_eq!(read(), Err(BAD_DEPS));
    save_requirements(&item, &["702".into()]).unwrap();
    let full = fs::read_to_string(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(read(), Err(BAD_DEPS));
    for bad in [
        "",
        "702",
        &full[..full.len() - 1],
        &full.replace("702", "703"),
    ] {
        fs::write(&path, bad).unwrap();
        assert_eq!(read(), Err(BAD_DEPS));
    }
    save_requirements(&item, &[]).unwrap();
    assert_eq!(read(), Ok(Some(vec![])));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn download_dependencies_in_order_and_stop_on_failure() {
    // Run with private fnOS paths and task state, even under parallel cargo test.
    if std::env::var_os("DST_TEST_QUEUE_CHILD").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "steam::workshop::download_dependencies_in_order_and_stop_on_failure",
                "--nocapture",
            ])
            .env(
                "TRIM_APPDEST",
                std::env::temp_dir().join(format!("queue-runtime-{}", std::process::id())),
            )
            .env("DST_TEST_QUEUE_CHILD", "1")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!(
        "queue-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dir = library(&root);
    fs::create_dir(&root).unwrap();
    directory(&dir).unwrap();
    let script = root.join("steamcmd.sh");
    fs::write(&script,r#"#!/bin/sh
set -e
echo "$7" >> ids
test "$7" != 666 || exit 1
w="$2/steamapps/workshop"
mkdir -p "$w/content/322330/$7"
echo "name='test'" > "$w/content/322330/$7/modinfo.lua"
echo "\"AppWorkshop\" { \"appid\" \"322330\" \"WorkshopItemsInstalled\" { \"$7\" { \"manifest\" \"123\" \"size\" \"321\" } } }" > "$w/appworkshop_322330.acf"
echo "Success. Downloaded item $7 to mock"
"#).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let item = |id: &str, dep: &str| Item {
        id: id.into(),
        name: String::new(),
        manifest: String::new(),
        requires: if dep.is_empty() {
            vec![]
        } else {
            vec![dep.into()]
        },
        installed: false,
    };
    let run = |queue: &[Item]| {
        task::begin("workshop");
        let result = download_plan(&root, &dir, &dir.join(".download"), queue, false);
        task::clear();
        result
    };
    run(&[item("123", ""), item("456", "123")]).unwrap();
    assert_eq!(requirements(&root, "456").unwrap().unwrap(), vec!["123"]);
    assert!(run(&[item("666", ""), item("999", "666")]).is_err());
    assert_eq!(
        fs::read_to_string(root.join("ids")).unwrap(),
        "123\n456\n666\n"
    );
    assert!(!dir.join("999").exists());
    // A new version of 456 requires 888 instead of 123. A failed or
    // cancelled download of another item must not change local 456.
    let client = root.join(LIVE);
    fs::create_dir_all(client.join("linux32")).unwrap();
    fs::copy(&script, client.join("steamcmd.sh")).unwrap();
    fs::copy(&script, client.join("linux32/steamcmd")).unwrap();
    let mut remote = item("456", "888");
    remote.installed = true;
    remote.manifest = "124".into();
    for cancel in [false, true] {
        if cancel {
            fs::write(client.join("steamcmd.sh"), "#!/bin/sh\nsleep 10\n").unwrap();
        }
        start_plan(&root, vec![remote.clone(), item("666", "456")], false).unwrap();
        if cancel {
            let control = json::parse(&task::info()).unwrap();
            assert!(task::cancel(control["id"].as_str().unwrap()).contains("\"accepted\":true"));
        }
        for _ in 0..200 {
            if task::info() == "null" {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(task::info(), "null");
        assert_eq!(
            JOB.lock().unwrap().as_ref().unwrap().stage,
            if cancel { "cancelled" } else { "failed" }
        );
        assert_eq!(requirements(&root, "456").unwrap().unwrap(), vec!["123"]);
    }
    assert!(!repair_requirements(&dir, &remote).unwrap());
    assert_eq!(requirements(&root, "456").unwrap().unwrap(), vec!["123"]);
    remote.manifest = "123".into();
    assert!(repair_requirements(&dir, &remote).unwrap());
    assert_eq!(requirements(&root, "456").unwrap().unwrap(), vec!["888"]);
    fs::remove_dir_all(root).unwrap();
}

//! Steam app 343050. Keep the published server and SteamCMD untouched until checks pass.
mod libs;
use super::*;

const SERVER: &str = "bin64/dontstarve_dedicated_server_nullrenderer_x64";
const MANIFEST: &str = "steamapps/appmanifest_343050.acf";
const CHINA: &str = r#""InstallConfigStore"
{
 "Software"
 {
  "Valve"
  {
   "Steam"
   {
    "CellIDServerOverride" "47"
   }
  }
 }
}
"#;

#[derive(Clone, Copy)]
pub struct Job {
    action: Action,
    china: bool,
}
impl Job {
    pub fn parse(req: &[u8; 11]) -> Option<Self> {
        if req[10] != b'\n' || !matches!(req[9], b'a' | b'c') {
            return None;
        }
        let action = match &req[..9] {
            b"game-inst" => Action::Install,
            b"game-updt" => Action::Update,
            b"game-test" => Action::Verify,
            _ => return None,
        };
        Some(Self {
            action,
            china: req[9] == b'c',
        })
    }
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.len() <= 22 && s.bytes().all(|v| v.is_ascii_digit())
}
// Steam can legitimately save a partial install with BuildID 0. Only
// quarantine a structurally damaged or foreign manifest before resuming.
fn valid_structure(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
    if !lines
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("\"AppState\""))
        || lines.next() != Some("{")
    {
        return false;
    }
    let mut depth = 1usize;
    let mut app = false;
    for line in lines {
        if depth == 0 {
            return false;
        }
        match line {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ if depth == 1 => {
                let mut fields = line.split_whitespace();
                if fields
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case("\"appid\""))
                {
                    if app || fields.next() != Some("\"343050\"") {
                        return false;
                    }
                    app = true;
                }
            }
            _ => {}
        }
    }
    app && depth == 0
}
fn quarantine(dir: &Path, candidate: &Path, completed: bool) -> Result<bool, String> {
    let path = candidate.join(MANIFEST);
    if candidate.is_symlink() || candidate.join("steamapps").is_symlink() || path.is_symlink() {
        return Err("清单路径包含异常链接，已停止".into());
    }
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(false);
    }
    let bytes = disk(fs::read(&path))?;
    if std::str::from_utf8(&bytes)
        .is_ok_and(|s| valid_structure(s) && (!completed || build_id(s).is_some()))
    {
        return Ok(false);
    }
    // One rotating backup, outside both the live tree and Steam's working directory.
    disk(fs::rename(path, dir.join("appmanifest_343050.acf.bak")))?;
    log(dir, "已备份候选目录的异常 ACF 清单，将由 Steam 校验重建");
    Ok(true)
}
fn build_id(text: &str) -> Option<&str> {
    let field = |key: &str| {
        text.lines().find_map(|l| {
            let mut kv = l.split_whitespace();
            let name = kv.next()?.trim_matches('"');
            if name.eq_ignore_ascii_case(key) {
                Some(kv.next()?.trim_matches('"'))
            } else {
                None
            }
        })
    };
    let id = field("buildid")?;
    (field("appid") == Some("343050") && digits(id) && id != "0").then_some(id)
}
pub(super) fn build(p: &Path) -> String {
    let acf = fs::read_to_string(p.join(MANIFEST)).unwrap_or_default();
    build_id(&acf).unwrap_or_default().to_owned()
}
pub(super) fn version(p: &Path) -> String {
    let v = fs::read_to_string(p.join("version.txt")).unwrap_or_default();
    if digits(v.trim()) {
        v.trim().into()
    } else {
        String::new()
    }
}
// Only expose known CDN hostnames, never URL parameters or IPs.
fn content_host(text: &str) -> Option<&str> {
    let suffixes = [
        ".steamcontent.com",
        ".dl.eccdnx.com",
        ".dl.bscstorage.net",
        ".dl.pinyuncloud.com",
        ".pphimalayanrt.com",
        ".dl.steam.clngaa.com",
        ".steamserver.net",
    ];
    text.rsplit(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-'))
        .find(|s| s.len() < 100 && suffixes.iter().any(|suffix| s.ends_with(suffix)))
}
pub(super) fn info(dir: &Path) -> String {
    let live = dir.join("vanilla");
    let ready = binary(&live.join(SERVER));
    let deps = if ready {
        fs::read_to_string(live.join(".dst-deps")).unwrap_or_default()
    } else {
        String::new()
    };
    let content = tail(&dir.join(".home/Steam/logs/content_log.txt"));
    format!(
        r#"{{"task":{},"ready":{},"build":{},"version":{},"deps":{},"logs":[{}],"present":{},"host":{}}}"#,
        quote(&read_status(dir)),
        ready,
        quote(&build(&live)),
        quote(&version(&live)),
        quote(&deps),
        logs(dir),
        live.is_dir(),
        quote(content_host(&content).unwrap_or(""))
    )
}
pub(super) fn recover(dir: &Path) -> io::Result<()> {
    let live = dir.join("vanilla");
    let old = dir.join(".previous");
    if !live.exists() && old.is_dir() {
        fs::rename(old, live)?
    }
    if read_status(dir).starts_with("running") {
        log(dir, "上次专服任务中断，可重试。");
        state(dir, "interrupted")?;
    }
    Ok(())
}
pub fn start(root: PathBuf, job: Job) -> String {
    let Ok(guard) = lock(&root) else {
        return reject("请先停止所有房间，并等待下载或维护任务结束");
    };
    if stopping() {
        return reject("应用正在停用");
    }
    if !installed(&root.join(LIVE)) {
        return reject("请先安装 SteamCMD");
    }
    let dir = root.join("installs");
    if fs::create_dir_all(&dir)
        .and_then(|_| recover(&dir))
        .is_err()
    {
        return reject("无法准备专服目录");
    }
    if dir.join("vanilla").exists() != (job.action != Action::Install) {
        return reject("安装状态已变化，请重新检测");
    }
    if File::create(dir.join(LOG)).is_err() || state(&dir, "running:prepare").is_err() {
        return reject("无法写入专服任务状态");
    }
    let work = dir.clone();
    task::begin("game");
    if thread::Builder::new()
        .name("game".into())
        .spawn(move || {
            let _guard = guard;
            let result = run(&root, &work, job);
            let status = if !task::seal() {
                log(
                    &work,
                    "已取消专服任务。现用版本未变，重试时会检查可复用文件。",
                );
                "cancelled"
            } else {
                match result {
                    Ok(()) => {
                        log(&work, "完成，已切换到检查通过的专服版本。");
                        "ok"
                    }
                    Err(_) if stopping() => {
                        log(&work, "任务已中断，可重试。");
                        "interrupted"
                    }
                    Err(e) => {
                        log(&work, &format!("失败：{e}"));
                        "failed"
                    }
                }
            };
            let _ = state(&work, status);
            task::clear();
        })
        .is_err()
    {
        task::clear();
        let _ = state(&dir, "failed");
        return reject("无法启动专服任务");
    }
    r#"{"protocol":1,"accepted":true}"#.into()
}
fn run(root: &Path, dir: &Path, job: Job) -> Result<(), String> {
    let live = dir.join("vanilla");
    let candidate = dir.join(".candidate");
    let previous = dir.join(".previous");
    let client = dir.join(".client");
    phase(
        dir,
        "prepare",
        &format!("{}原版专服 · Steam App 343050", job.action.name()),
    )?;
    if let Some(kib) = dst_dst::free_kib(dir) {
        log(
            dir,
            &format!(
                "可用空间 {:.1} GiB，首次安装建议至少预留 6 GiB，更新需额外副本空间",
                kib as f64 / 1048576.
            ),
        );
    }
    // Only reuse a candidate prepared from the current published revision.
    let marker = dir.join(".base");
    let base = if live.exists() {
        format!("build-{}-{}", build(&live), version(&live))
    } else {
        "new".into()
    };
    if candidate.is_dir() && fs::read_to_string(&marker).ok().as_ref() == Some(&base) {
        log(dir, "复用未完成的暂存目录，由 Steam 检查可续传内容");
    } else {
        clean(&candidate)?;
        disk(fs::create_dir(&candidate))?;
        if live.exists() {
            phase(dir, "copy", "复制现用版本，在独立副本中增量更新")?;
            checked(
                command("cp", dir)
                    .arg("-a")
                    .arg(live.join("."))
                    .arg(&candidate),
                "复制专服失败，请检查空间",
            )?;
        }
        disk(fs::write(&marker, &base))?;
    }
    clean(&client)?;
    disk(fs::create_dir(&client))?;
    checked(
        command("cp", dir)
            .arg("-a")
            .arg(root.join(LIVE).join("."))
            .arg(&client),
        "无法创建 SteamCMD 副本",
    )?;
    let damaged = quarantine(dir, &candidate, false)?;
    let validate = job.action == Action::Verify || damaged;
    let attempt = download_game(dir, &client, &candidate, job.china, validate);
    if let Err(e) = attempt {
        if !job.china || stopping() || e.contains("磁盘空间不足") || e.contains("匿名订阅不可用")
        {
            return Err(e);
        }
        log(dir, &format!("{e}，改用 Steam 自动分区重试一次"));
        download_game(dir, &client, &candidate, false, validate)?;
    }
    if quarantine(dir, &candidate, true)? || !candidate.join(MANIFEST).is_file() {
        log(dir, "Steam 返回成功但清单无效，执行一次完整校验");
        download_game(dir, &client, &candidate, false, true)?;
    }
    phase(dir, "check", "检查 Build ID、64 位可执行文件与共享库")?;
    let id = build(&candidate);
    if id.is_empty() || !valid_structure(&disk(fs::read_to_string(candidate.join(MANIFEST)))?) {
        return Err("未找到有效的 343050 安装清单或 Build ID，保留原版本".into());
    }
    check_server(dir, &candidate)?;
    log(dir, &format!("检查通过 · Build ID {id}"));
    clean(&client)?;
    clean(&previous)?;
    phase(dir, "publish", "切换专服版本")?;
    disk(fs::remove_file(marker))?;
    if live.exists() {
        disk(fs::rename(&live, &previous))?
    }
    if let Err(e) = fs::rename(candidate, &live) {
        if previous.is_dir() {
            disk(fs::rename(previous, &live))?
        }
        return Err(format!("切换失败 ({e})"));
    }
    Ok(())
}
fn check_server(dir: &Path, p: &Path) -> Result<(), String> {
    let exe = p.join(SERVER);
    if !binary(&exe) || exe.is_symlink() {
        return Err("缺少可执行的饥荒 64 位专服程序".into());
    }
    let mut hdr = [0u8; 20];
    disk(File::open(&exe).and_then(|mut f| f.read_exact(&mut hdr)))?;
    if &hdr[..6] != b"\x7fELF\x02\x01" || hdr[18..20] != [62, 0] {
        return Err("专服程序并非 x86_64 Linux ELF".into());
    }
    let ld = [
        "/lib64/ld-linux-x86-64.so.2",
        "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
    ]
    .into_iter()
    .find(|s| binary(Path::new(s)))
    .ok_or("缺少 glibc 64 位加载器")?;
    libs::check(dir, p, ld, &exe)
}
fn progress(line: &str) -> Option<(&'static str, u64, u64)> {
    let (_, s) = line.split_once("Update state ")?;
    let (label, count) = s.split_once("progress:")?;
    let phase = if label.contains("downloading") {
        "下载"
    } else if label.contains("validating") || label.contains("verifying") {
        "校验"
    } else if label.contains("preallocating") {
        "预分配"
    } else {
        "处理"
    };
    let (a, b) = count.split_once('(')?.1.split_once('/')?;
    let done = a.trim().parse().ok()?;
    let total = b.split_once(')')?.0.trim().parse().ok()?;
    (total > 0 && done <= total).then_some((phase, done, total))
}
fn download_game(
    dir: &Path,
    client: &Path,
    target: &Path,
    china: bool,
    validate: bool,
) -> Result<(), String> {
    phase(
        dir,
        "connect",
        if china {
            "国内优先 · 请求 Steam 下载地区 47，匿名登录"
        } else {
            "Steam 自动分区 · 匿名登录"
        },
    )?;
    let home = dir.join(".home");
    clean(&home)?;
    disk(fs::create_dir_all(home.join("Steam/config")))?;
    if china {
        disk(fs::write(home.join("Steam/config/config.vdf"), CHINA))?
    }
    let path = dir.join("game-output.log");
    let mut cmd = command("./steamcmd.sh", client);
    cmd.process_group(0)
        .env("HOME", &home)
        .env("USER", "dstpanel")
        .arg("+force_install_dir")
        .arg(target)
        .args(["+login", "anonymous", "+app_update", "343050"]);
    if validate {
        cmd.arg("validate");
    }
    let (mut child, mut console) = disk(console::Console::spawn(cmd.arg("+quit"), dir, path))?;
    let mut last = None;
    let mut changed = Instant::now();
    let mut success = false;
    loop {
        let exit = disk(child.try_wait())?;
        let text = console.sample();
        success |= text.contains("Success! App '343050' fully installed.")
            || text.contains("Success! App '343050' already up to date.");
        if let Some((label, n, total)) = text.lines().rev().find_map(progress) {
            if last != Some((label, n, total)) {
                let speed = match last {
                    Some((prior, prev, _)) if label == "下载" && prior == label => format!(
                        " · {:.2} MiB/s",
                        n.saturating_sub(prev) as f64
                            / 1048576.
                            / changed.elapsed().as_secs_f64().max(0.1)
                    ),
                    _ => String::new(),
                };
                log(
                    dir,
                    &format!(
                        "{label} {:.1}% · {:.1} / {:.1} MiB{speed}",
                        100. * n as f64 / total as f64,
                        n as f64 / 1048576.,
                        total as f64 / 1048576.
                    ),
                );
                last = Some((label, n, total));
                changed = Instant::now();
            }
        }
        if let Some(code) = exit {
            if code.success() && success {
                return Ok(());
            }
            let reason = if text.contains("disk space") {
                "磁盘空间不足"
            } else if text.contains("No subscription") {
                "匿名订阅不可用"
            } else if text.contains("Failed to log") || text.contains("No Connection") {
                "Steam 登录失败"
            } else {
                "未收到专服安装成功标记"
            };
            return Err(format!("{reason} ({code})"));
        }
        if stopping() || changed.elapsed() >= IDLE {
            disk(terminate_group(&mut child))?;
            return Err("专服任务已中断或连续 15 分钟无进度".into());
        }
        thread::sleep(Duration::from_millis(200))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_and_broken_manifests() {
        let dir = std::env::temp_dir().join(format!("acf-{}", std::process::id()));
        let p = dir.join(".candidate");
        fs::create_dir_all(p.join("steamapps")).unwrap();
        let text="\"AppState\"\n{\n\"appid\" \"343050\"\n\"buildid\" \"0\"\n\"InstalledDepots\"\n{\n}\n}\n";
        fs::write(p.join(MANIFEST), text).unwrap();
        assert!(!quarantine(&dir, &p, false).unwrap());
        assert!(quarantine(&dir, &p, true).unwrap());
        assert_eq!(
            fs::read_to_string(dir.join("appmanifest_343050.acf.bak")).unwrap(),
            text
        );
        assert!(!valid_structure(text.trim_end_matches(['\n', '}'])));
        assert!(!valid_structure(&text.replace("343050", "322330")));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn content_summary() {
        assert_eq!(
            content_host("https://cache5.st.dl.eccdnx.com/depot/123?token=secret"),
            Some("cache5.st.dl.eccdnx.com")
        );
        assert!(content_host("127.0.0.1:80 secret.example.com").is_none());
    }
    #[test]
    fn recover_publication() {
        let p = std::env::temp_dir().join(format!("game-{}", std::process::id()));
        fs::create_dir_all(p.join(".previous")).unwrap();
        fs::write(p.join(".previous/version.txt"), "1024").unwrap();
        state(&p, "running:publish").unwrap();
        recover(&p).unwrap();
        assert_eq!(version(&p.join("vanilla")), "1024");
        assert_eq!(read_status(&p), "interrupted");
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn parse_game() {
        assert_eq!(
            progress(" Update state (0x61) downloading, progress: 12.50 (125 / 1000)"),
            Some(("下载", 125, 1000))
        );
        assert!(progress("Update state validating, progress: 0 (0 / 0)").is_none());
        assert_eq!(
            build_id("\"appid\" \"343050\"\n\"buildid\" \"1234\""),
            Some("1234")
        );
        assert!(build_id("\"appid\" \"322330\"\n\"buildid\" \"1234\"").is_none());
        assert!(Job::parse(b"game-instx\n").is_none());
    }
}

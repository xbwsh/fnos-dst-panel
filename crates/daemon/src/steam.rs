//! Only the daemon owns SteamCMD. A single filesystem lock also gates fnOS stop.
pub mod catalog;
mod console;
mod download;
pub mod game;
pub mod jit;
pub mod schema;
pub mod updates;
pub mod workshop;
use dst_dst::{binary, loader, quote};
use dst_protocol::route::Route;
pub mod task;
fn stopping() -> bool {
    task::cancelled() || dst_protocol::stopping()
}
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const URL: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz";
// Reviewed Valve bootstrap. Do not execute a different download silently.
const SHA256: &str = "cebf0046bfd08cf45da6bc094ae47aa39ebf4155e5ede41373b579b8f1071e7c";
const LIVE: &str = "steamcmd";
const PREVIOUS: &str = ".steam-previous";
const STAGE: &str = ".steam-stage";
const LOG: &str = "steam-task.log";
const STATUS: &str = "steam-task.status";

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Install,
    Update,
    Verify,
}
impl Action {
    pub fn parse(req: &[u8]) -> Option<Self> {
        match req {
            b"steam-inst\n" => Some(Self::Install),
            b"steam-updt\n" => Some(Self::Update),
            b"steam-test\n" => Some(Self::Verify),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Install => "安装",
            Self::Update => "更新",
            Self::Verify => "验证",
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn log(dir: &Path, msg: &str) {
    if let Ok(mut file) = File::options()
        .create(true)
        .append(true)
        .open(dir.join(LOG))
    {
        let _ = writeln!(file, "{} {}", now(), msg);
    }
}
fn state(dir: &Path, s: &str) -> io::Result<()> {
    let tmp = dir.join("steam-task.tmp");
    fs::write(&tmp, s)?;
    fs::rename(tmp, dir.join(STATUS))
}
fn lock(dir: &Path) -> io::Result<File> {
    let f = File::options()
        .create(true)
        .append(true)
        .open(dir.join("steam.lock"))?;
    f.try_lock()?;
    Ok(f)
}
fn installed(p: &Path) -> bool {
    binary(&p.join("steamcmd.sh")) && binary(&p.join("linux32/steamcmd"))
}
fn read_status(dir: &Path) -> String {
    fs::read_to_string(dir.join(STATUS)).unwrap_or_default()
}
fn restore(dir: &Path) -> io::Result<()> {
    let old = dir.join(PREVIOUS);
    let live = dir.join(LIVE);
    if !live.exists() && old.is_dir() {
        fs::rename(old, live)?;
    }
    Ok(())
}

pub fn recover(dir: &Path) -> io::Result<()> {
    let Ok(_lock) = lock(dir) else { return Ok(()) };
    restore(dir)?;
    game::recover(&dir.join("installs"))?;
    if read_status(dir).starts_with("running") {
        log(dir, "上次任务中断，请检查安装状态后重试。");
        state(dir, "interrupted")?;
    }
    Ok(())
}

fn tools() -> Vec<&'static str> {
    [
        "curl",
        "tar",
        "gzip",
        "sha256sum",
        "bash",
        "cp",
        "basename",
        "uname",
    ]
    .into_iter()
    .filter(|name| {
        !["/usr/bin", "/bin", "/usr/local/bin"]
            .iter()
            .any(|base| binary(&Path::new(base).join(name)))
    })
    .collect()
}
fn tail(p: &Path) -> String {
    let Ok(mut file) = File::open(p) else {
        return String::new();
    };
    let end = file.metadata().map(|m| m.len()).unwrap_or_default();
    let _ = file.seek(SeekFrom::Start(end.saturating_sub(8192)));
    let mut bytes = Vec::new();
    let _ = file.take(8192).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).replace('\r', "\n")
}
fn logs(dir: &Path) -> String {
    let lines = tail(&dir.join(LOG));
    lines
        .lines()
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(quote)
        .collect::<Vec<_>>()
        .join(",")
}
pub fn info(dir: &Path) -> String {
    let status = read_status(dir);
    let live = dir.join(LIVE);
    let missing = tools().join(", ");
    let archive = dir.join(STAGE).join("bootstrap.tar.gz");
    let bytes = fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    let ready = fs::read_to_string(live.join(".verified")).unwrap_or_default();
    let mut fields = ready.split_whitespace();
    let ts = fields
        .next()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let version = fields.next().unwrap_or("");
    format!(
        r#"{{"protocol":1,"status":{},"installed":{},"ld32":{},"missing":{},"bytes":{},"checked":{},"version":{},"logs":[{}],"game":{},"updates":{},"control":{}}}"#,
        quote(&status),
        installed(&live),
        loader().is_some(),
        quote(&missing),
        bytes,
        ts,
        quote(version),
        logs(dir),
        game::info(&dir.join("installs")),
        updates::info(),
        task::info()
    )
}

fn reject(msg: &str) -> String {
    format!(
        r#"{{"protocol":1,"accepted":false,"error":{}}}"#,
        quote(msg)
    )
}
pub fn start(dir: PathBuf, action: Action, route: Route) -> String {
    let Ok(guard) = lock(&dir) else {
        return reject("请先停止所有房间，并等待下载或维护任务结束");
    };
    if stopping() {
        return reject("应用正在停用");
    }
    if restore(&dir).is_err() {
        return reject("无法恢复旧版本，请检查数据目录");
    }
    if installed(&dir.join(LIVE)) != (action != Action::Install) {
        return reject("安装状态已变化，请刷新后再试");
    }
    if File::create(dir.join(LOG)).is_err() || state(&dir, "running").is_err() {
        return reject("数据目录写入失败");
    }
    log(&dir, &format!("开始{} SteamCMD", action.name()));
    let root = dir.clone();
    task::begin("steam");
    let result = thread::Builder::new()
        .name("steamcmd".into())
        .spawn(move || {
            let _guard = guard;
            let result = run(&root, action, &route);
            let result = if task::seal() {
                result
            } else {
                Err("已取消".into())
            };
            let final_state = match result {
                Ok(()) => {
                    log(&root, "完成，SteamCMD 已通过启动验证。");
                    "ok"
                }
                Err(e) => {
                    if action == Action::Install
                        && read_status(&root) == "running:bootstrap"
                        && fs::write(root.join(STAGE).join("retry"), SHA256).is_ok()
                    {
                        log(
                            &root,
                            "已保留启动包和可用缓存。重试时由 SteamCMD 判断可复用的部分。",
                        );
                    }
                    if task::cancelled() {
                        log(
                            &root,
                            "已取消 SteamCMD 任务。可重新发起，已缓存的更新包可复用。",
                        );
                        "cancelled"
                    } else if stopping() {
                        log(&root, "应用停用，已中断任务。重新启用后可重试。");
                        "interrupted"
                    } else {
                        log(&root, &format!("失败：{e}"));
                        "failed"
                    }
                }
            };
            if final_state == "ok" || !root.join(STAGE).join("retry").is_file() {
                let _ = fs::remove_dir_all(root.join(STAGE));
            }
            let _ = state(&root, final_state);
            task::clear();
        });
    if result.is_err() {
        task::clear();
        let _ = state(&dir, "failed");
        return reject("无法创建后台任务");
    }
    r#"{"protocol":1,"accepted":true}"#.into()
}

fn command(name: &str, cwd: &Path) -> Command {
    let mut cmd = Command::new(name);
    cmd.current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("LANG", "C")
        .env("HOME", cwd)
        .stdin(Stdio::null());
    cmd
}
fn terminate_group(child: &mut std::process::Child) -> io::Result<()> {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    // Only a dedicated, unreaped child group created with process_group(0).
    if unsafe { kill(-(child.id() as i32), 9) } != 0 {
        let _ = child.kill();
    }
    child.wait().map(|_| ())
}
fn interruptible(cmd: &mut Command) -> io::Result<std::process::Output> {
    interruptible_until(cmd, stopping)
}
fn interruptible_until(
    cmd: &mut Command,
    stop: impl Fn() -> bool,
) -> io::Result<std::process::Output> {
    if stop() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut child = cmd
        .process_group(0)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    // Drain curl's bounded manifest/probe while waiting, even on small pipes.
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.take(65537).read_to_end(&mut buf).map(|_| buf)
    });
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if stop() {
            terminate_group(&mut child)?;
            let _ = reader.join();
            return Err(io::ErrorKind::Interrupted.into());
        }
        thread::sleep(Duration::from_millis(100));
    };
    Ok(std::process::Output {
        status,
        stdout: reader.join().map_err(|_| io::ErrorKind::Other)??,
        stderr: vec![],
    })
}
fn checked(cmd: &mut Command, msg: &str) -> Result<(), String> {
    let status = interruptible(cmd)
        .map(|o| o.status)
        .map_err(|e| format!("{msg} ({e})"))?;
    if !status.success() {
        return Err(format!("{msg} ({status})"));
    }
    Ok(())
}
fn disk<T>(r: io::Result<T>) -> Result<T, String> {
    r.map_err(|e| format!("文件操作失败，请检查权限和空间 ({e})"))
}
fn clean(p: &Path) -> Result<(), String> {
    if p.try_exists().map_err(|e| e.to_string())? {
        disk(fs::remove_dir_all(p))?
    }
    Ok(())
}
fn phase(dir: &Path, key: &str, label: &str) -> Result<(), String> {
    if stopping() || (key == "publish" && !task::seal()) {
        return Err("正在停用".into());
    }
    disk(state(dir, &format!("running:{key}")))?;
    log(dir, label);
    Ok(())
}
fn detect_version(s: &str) -> Option<&str> {
    s.lines()
        .filter_map(|line| line.split_once("Steam Console Client (c) Valve Corporation - version "))
        .map(|(_, v)| v.trim())
        .find(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}
const IDLE: Duration = Duration::from_secs(15 * 60);

struct Watchdog {
    changed: Instant,
    kb: Option<u64>,
    phase: String,
}
impl Watchdog {
    fn observe(&mut self, line: &str, at: Instant) {
        if let Some((_, suffix)) = line.split_once("Downloading update") {
            // Valve may print a line in multiple writes. Ignore incomplete counters.
            let Some((_, count)) = suffix.split_once('(') else {
                return;
            };
            let Some((count, _)) = count.split_once(" of ") else {
                return;
            };
            let Ok(kb) = count.trim().replace(',', "").parse::<u64>() else {
                return;
            };
            if self.kb.is_none_or(|old| kb > old) {
                self.changed = at;
                self.kb = Some(kb);
            }
            self.phase.clear();
        } else if let Some(phase) = [
            "Verifying installation",
            "Extracting package",
            "Installing update",
        ]
        .into_iter()
        .find(|p| line.contains(p))
        {
            if self.phase != phase {
                self.phase = phase.into();
                self.changed = at;
                self.kb = None;
            }
        }
    }
    fn expired(&self, at: Instant) -> bool {
        at.duration_since(self.changed) >= IDLE
    }
}

fn run(dir: &Path, action: Action, route: &Route) -> Result<(), String> {
    phase(dir, "check", "检查 32 位加载器和系统工具")?;
    let ld = loader().ok_or("缺少 32 位动态加载器，请检查 fnOS 的 32 位兼容环境")?;
    let missing = tools();
    if !missing.is_empty() {
        return Err(format!("缺少工具：{}", missing.join(", ")));
    }
    let stage = dir.join(STAGE);
    let live = dir.join(LIVE);
    let prev = dir.join(PREVIOUS);
    let work = stage.join("client");
    let retry = action == Action::Install
        && fs::read_to_string(stage.join("retry")).as_deref().ok() == Some(SHA256);
    let cache = stage.join("package-cache");
    if retry {
        disk(fs::remove_file(stage.join("retry")))?;
        let package = work.join("package");
        if package.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            disk(fs::rename(package, &cache))?;
        }
        clean(&work)?;
        log(dir, "复用上次启动包，重新校验后加载可用缓存");
    } else {
        clean(&stage)?;
    }
    disk(fs::create_dir_all(&work))?;
    if action == Action::Verify {
        phase(dir, "copy", "在临时副本中验证，原安装保持不变")?;
        checked(
            command("cp", dir).arg("-a").arg(live.join(".")).arg(&work),
            "复制失败，请检查可用空间",
        )?;
    } else {
        if *route == Route::Import && dir.join("steam-import/bootstrap").is_file() {
            disk(fs::rename(
                dir.join("steam-import/bootstrap"),
                stage.join("bootstrap.tar.gz"),
            ))?;
        } else if !retry {
            phase(dir, "download", "从 Valve 下载 Linux 启动包")?;
            let mut curl = command("curl", &stage);
            curl.arg("--disable");
            route.configure(&mut curl);
            checked(
                curl.args([
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--connect-timeout",
                    "15",
                    "--speed-limit",
                    "1",
                    "--speed-time",
                    "120",
                    "--max-filesize",
                    "16777216",
                    "--retry",
                    "2",
                    "--retry-max-time",
                    "150",
                    "--output",
                    "bootstrap.tar.gz",
                    URL,
                ]),
                "下载失败，请检查 DNS、网络和系统时间",
            )?;
        }
        phase(dir, "extract", "检查启动包 SHA-256 并解压")?;
        let hash = disk(
            command("sha256sum", &stage)
                .arg("bootstrap.tar.gz")
                .output(),
        )?;
        if !hash.status.success()
            || String::from_utf8_lossy(&hash.stdout)
                .split_whitespace()
                .next()
                != Some(SHA256)
        {
            return Err("启动包校验不匹配，已停止。若 Valve 更换了启动包，请更新应用。".into());
        }
        checked(
            command("tar", &stage).args(["-xzf", "bootstrap.tar.gz", "-C", "client"]),
            "启动包解压失败",
        )?;
        if cache.is_dir() {
            clean(&work.join("package"))?;
            disk(fs::rename(cache, work.join("package")))?;
        }
    }
    if !installed(&work) {
        return Err("启动脚本或 linux32/steamcmd 缺失或不可执行".into());
    }
    phase(dir, "deps", "检测 SteamCMD 所需的 32 位共享库")?;
    let libs = disk(
        command(ld.to_str().unwrap(), &work)
            .env("LD_LIBRARY_PATH", work.join("linux32"))
            .args(["--list", "./linux32/steamcmd"])
            .output(),
    )?;
    if !libs.status.success() {
        let err = String::from_utf8_lossy(&libs.stderr);
        let detail = err.lines().next().unwrap_or("请检查 lib32gcc 和 glibc");
        return Err(format!("32 位依赖检查失败：{detail}"));
    }
    let mut runtime = Vec::new();
    if action != Action::Verify && *route != Route::Official {
        match download::prepare(dir, &work, route) {
            Err(e) => {
                if stopping() || matches!(route, Route::Proxy(_) | Route::Import) {
                    return Err(e);
                }
                log(dir, &format!("{e}，由 SteamCMD 自行下载剩余文件"));
            }
            Ok(files) => {
                runtime = files;
                if *route == Route::Import {
                    let _ = fs::remove_dir_all(dir.join("steam-import"));
                }
            }
        }
    }
    phase(
        dir,
        "bootstrap",
        "执行 SteamCMD +quit，连续 15 分钟未检测到下载进度或阶段变化才超时",
    )?;
    let out = stage.join("startup.log");
    // The pinned bootstrap's shell wrapper execs itself on exit 42. Run
    // its first process separately so cleanup cannot discard the next set.
    let first = if runtime.is_empty() {
        "./steamcmd.sh"
    } else {
        "./linux32/steamcmd"
    };
    let mut cmd = command(first, &work);
    if !runtime.is_empty() {
        cmd.env("LD_LIBRARY_PATH", work.join("linux32"));
    }
    cmd.process_group(0)
        .arg("+quit")
        .env("HOME", &stage)
        .env("USER", "dstpanel");
    let (mut child, mut console) = disk(console::Console::spawn(&mut cmd, dir, out.clone()))?;
    let mut last = String::new();
    let mut watch = Watchdog {
        changed: Instant::now(),
        kb: None,
        phase: String::new(),
    };
    let status = loop {
        let status = disk(child.try_wait())?;
        let contents = console.sample();
        if let Some(line) = contents.lines().rev().map(str::trim).find(|s| {
            s.contains("Downloading update")
                || s.contains("Verifying installation")
                || s.contains("Extracting package")
                || s.contains("Installing update")
        }) {
            if line != last {
                watch.observe(line, Instant::now());
                log(dir, line);
                last = line.into()
            }
        }
        if let Some(status) = status {
            if stopping() {
                return Err("启动已中断".into());
            }
            if status.code() == Some(42) && !runtime.is_empty() {
                log(dir, "首轮更新完成，载入已校验的 SteamRT64 缓存");
                for p in runtime.drain(..) {
                    download::stage_package(dir, &work, &p)?
                }
                (child, console) = disk(console::Console::spawn(
                    command("./steamcmd.sh", &work)
                        .process_group(0)
                        .arg("+quit")
                        .env("HOME", &stage)
                        .env("USER", "dstpanel"),
                    dir,
                    out.clone(),
                ))?;
                last.clear();
                watch = Watchdog {
                    changed: Instant::now(),
                    kb: None,
                    phase: String::new(),
                };
                continue;
            }
            break status;
        }
        if stopping() || watch.expired(Instant::now()) {
            disk(terminate_group(&mut child))?;
            return Err("SteamCMD 连续 15 分钟未检测到进展，请检查网络后重试".into());
        }
        thread::sleep(Duration::from_millis(200));
    };
    let output = console.sample();
    let version = detect_version(&output);
    if !status.success() || version.is_none() || output.contains("Fatal Error") {
        let reason = output
            .lines()
            .rev()
            .find(|s| {
                s.contains("Fatal Error")
                    || s.contains("error while loading")
                    || s.contains("Permission denied")
            })
            .unwrap_or("未确认 Steam 控制台已就绪，请检查联网、执行权限和 32 位依赖");
        return Err(format!("启动验证失败 ({status}) {reason}"));
    }
    let v = version.unwrap();
    log(dir, &format!("测试副本启动成功，版本 {v}"));
    if action == Action::Verify {
        // +quit may update the test copy. Never attribute its version to the live directory.
        log(dir, "验证完成；测试副本可能已自动更新，不改变现用版本。");
        return Ok(());
    }
    phase(dir, "publish", "切换到已通过验证的版本")?;
    disk(fs::write(work.join(".verified"), format!("{} {v}", now())))?;
    clean(&prev)?;
    if live.exists() {
        disk(fs::rename(&live, &prev))?
    }
    if let Err(e) = fs::rename(&work, &live) {
        disk(restore(dir))?;
        return Err(format!("切换失败，已恢复原目录 ({e})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_download_and_stall() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut watch = Watchdog {
            changed: start,
            kb: None,
            phase: String::new(),
        };
        watch.observe(
            "[ 64%] Downloading update (27,700 of 42,739 KB)...",
            at(565),
        );
        watch.observe("[ 65%] Downloading update (28,077 of", at(585));
        watch.observe(
            "[ 65%] Downloading update (28,077 of 42,739 KB)...",
            at(605),
        );
        watch.observe(
            "[ 65%] Downloading update (28,078 of 42,739 KB)...",
            at(1300),
        );
        assert!(!watch.expired(at(1505)));
        watch.observe(
            "[ 65%] Downloading update (28,078 of 42,739 KB)...",
            at(2199),
        );
        assert!(watch.expired(at(2200)));
        watch.observe("Verifying installation", at(2201));
        assert!(!watch.expired(at(2202)));
    }
    #[test]
    fn version() {
        assert_eq!(detect_version("Steam Console Client (c) Valve Corporation - version 1736555432\r\nLoading Steam API...OK"),Some("1736555432"));
        assert_eq!(detect_version("Fatal Error"), None);
    }
    #[test]
    fn rollback() {
        let root = std::env::temp_dir().join(format!("dst-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join(PREVIOUS)).unwrap();
        state(&root, "running:publish").unwrap();
        recover(&root).unwrap();
        assert!(root.join(LIVE).is_dir());
        assert_eq!(read_status(&root), "interrupted");
        let _guard = lock(&root).unwrap();
        assert!(lock(&root).is_err());
        fs::remove_dir_all(root).unwrap()
    }
}

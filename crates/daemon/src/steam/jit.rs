//! Upstream Linux releases with pinned offline fallback. Never run its installer or rewrite the Steam depot.
use super::{command, game, interruptible_until, lock, task::Run};
use dst_dst::quote;
use dst_protocol::stopping;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread,
};
const VERSION: &str = "3.4.3";
mod release;

const SHA: &str = "ffcd56105b119d152264def40e3236f778ca9b1b86077b19f56f24b8dfd8cb21";
pub const STUB: &str = "bin64/linux/lib64/libInjector.so";
const LIBS: [&str; 4] = [
    STUB,
    "libInjector.so",
    "plugins/plugin_core_vm/plugin_core_vm.so",
    "deps/liblua51DS.so",
];
pub struct Engine {
    star: bool,
    job: Mutex<Job>,
    checking: AtomicBool,
    failed: AtomicBool,
}
// Metadata refreshes may run concurrently with other engines or Steam tasks.
// Keep each engine's cancellation token local to its own job.
struct Job {
    run: Option<Run>,
    message: String,
}
pub static JIT: Engine = Engine::new(false);
pub static STAR: Engine = Engine::new(true);
pub fn recover(root: &Path) -> Result<()> {
    let dir = STAR.dir(root);
    if dir.is_symlink() {
        return Err("StarveJIT 目录异常");
    }
    io(fs::create_dir_all(dir))?;
    JIT.recover(root)?;
    STAR.recover(root)
}
pub fn schedule(root: PathBuf) {
    for engine in [&JIT, &STAR] {
        release::schedule(root.clone(), engine)
    }
}
type Result<T> = std::result::Result<T, &'static str>;
fn io<T>(v: std::io::Result<T>) -> Result<T> {
    v.map_err(|_| "无法写入引擎目录，请检查空间和权限")
}
impl Engine {
    const fn new(star: bool) -> Self {
        Self {
            star,
            job: Mutex::new(Job {
                run: None,
                message: String::new(),
            }),
            checking: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        }
    }
    fn dir(&self, root: &Path) -> PathBuf {
        if self.star {
            root.join("starvejit")
        } else {
            root.to_owned()
        }
    }
    fn slot(&self) -> &'static str {
        if self.star {
            "starvejit.tar.gz"
        } else {
            "linux_Mod.zip"
        }
    }
    fn pin(&self) -> (&'static str, u64, &'static str) {
        if self.star {
            (
                "1.2.2",
                1234879,
                "72f7cfe2e1d1b74e478d6c7c5982d0c3ffcc9c772e5199abbad90ae9465fe389",
            )
        } else {
            (VERSION, 55514667, SHA)
        }
    }
    fn phase(&'static self, message: &str) {
        self.job.lock().unwrap().message = message.into()
    }
    fn installed(&'static self, root: &Path) -> bool {
        let dir = self.dir(root).join("engine");
        !dir.is_symlink()
            && fs::read_to_string(dir.join("release"))
                .is_ok_and(|s| release::number(&s) >= release::number(self.pin().0))
    }
    pub fn info(&'static self, root: &Path) -> String {
        let job = self.job.lock().unwrap();
        let live = self.dir(root).join("engine");
        let version = fs::read_to_string(live.join("release")).unwrap_or_default();
        let target = release::target(root, self);
        let checked = fs::read_to_string(live.join("build")).unwrap_or_default();
        let build = game::build(&root.join("installs/vanilla"));
        let bytes = fs::metadata(self.dir(root).join(".jit-work/package.zip"))
            .map(|m| m.len())
            .unwrap_or(0);
        format!(
            r#"{{"version":"{}","sha256":"{}","size":{},"checking":{},"checkFailed":{},"checkedAt":{},"autoUpdate":{},"updateAvailable":{},"installed":{},"busy":{},"message":{},"bytes":{},"changed":{},"control":{}}}"#,
            target.version,
            target.sha,
            target.size,
            self.checking.load(Ordering::Relaxed),
            self.failed.load(Ordering::Relaxed),
            target.checked,
            self.dir(root).join(".jit-auto").is_file(),
            target.newer(root, self),
            quote(&version),
            job.run.is_some(),
            quote(&job.message),
            bytes,
            !version.is_empty() && (build.is_empty() || checked != build),
            job.run.as_ref().map_or_else(|| "null".into(), Run::info)
        )
    }
    pub fn recover(&'static self, root: &Path) -> Result<()> {
        let old = self.dir(root).join(".jit-old");
        if old.is_dir() && !self.dir(root).join("engine").exists() {
            io(fs::rename(old, self.dir(root).join("engine")))?
        }
        Ok(())
    }
    fn cleanup(dir: &Path) -> Result<()> {
        if dir.is_symlink() {
            return Err("引擎目录异常");
        }
        if dir.is_dir() {
            io(fs::remove_dir_all(dir))?
        }
        Ok(())
    }
    fn cancelled(&'static self) -> bool {
        stopping()
            || self
                .job
                .lock()
                .unwrap()
                .run
                .as_ref()
                .is_some_and(Run::cancelled)
    }
    fn seal(&'static self) -> bool {
        self.job.lock().unwrap().run.as_mut().is_some_and(Run::seal)
    }
    pub fn start(&'static self, root: &Path, request: &str) -> Result<()> {
        let (op, args) = request
            .split_once('\n')
            .map_or((request, None), |(op, args)| (op, Some(args)));
        // Only the background scheduler may install without a user-selected release.
        if op == "automatic" || (args.is_some() && !matches!(op, "install" | "import" | "cancel")) {
            return Err("引擎操作无效");
        }
        self.start_job(root, op, args)
    }
    fn start_job(&'static self, root: &Path, op: &str, args: Option<&str>) -> Result<()> {
        let mut job = self.job.lock().unwrap();
        if op == "cancel" {
            return job
                .run
                .as_mut()
                .ok_or("当前没有引擎任务")?
                .cancel(args.ok_or("缺少引擎任务编号，请刷新页面")?);
        }
        if job.run.is_some() {
            return Err("已有引擎任务进行中");
        }
        if op == "auto-on" || op == "auto-off" {
            if op == "auto-on" {
                if !self.installed(root) {
                    return Err("请先安装引擎");
                }
                io(fs::write(self.dir(root).join(".jit-auto"), "1"))?;
                job.message = "已启用自动更新".into();
            } else {
                self.disable_auto(root)?;
                job.message = "已关闭自动更新".into();
            }
            return Ok(());
        }
        if !matches!(
            op,
            "install" | "import" | "remove" | "check" | "refresh" | "automatic"
        ) {
            return Err("引擎操作无效");
        }
        let guard = if op == "refresh" {
            None
        } else {
            let guard = lock(root).map_err(|_| "请先停止所有房间并等待其他任务结束")?;
            self.recover(root)?;
            Some(guard)
        };
        // Compare the confirmation while locked and pass this exact release
        // to the worker. Never re-read the cache later to select a download.
        let target = if matches!(op, "install" | "import" | "automatic") {
            let target = release::target(root, self);
            if op == "automatic" {
                if !self.dir(root).join(".jit-auto").is_file() || !target.newer(root, self) {
                    return Err("无需更新");
                }
            } else if args.and_then(|s| s.split_once('\n'))
                != Some((target.version.as_str(), target.sha.as_str()))
            {
                return Err("引擎版本或校验信息已变化，请刷新并重新确认安装");
            }
            Some(target)
        } else {
            None
        };
        if stopping() {
            return Err("应用正在停用");
        }
        let root = root.to_owned();
        let op = op.to_string();
        let mut run = Run::new(if self.star { "starvejit" } else { "jit" });
        if matches!(op.as_str(), "remove" | "check") {
            // These operations touch the live directory immediately.
            run.seal();
        }
        job.run = Some(run);
        job.message = "正在准备…".into();
        self.checking.store(op == "refresh", Ordering::Relaxed);
        drop(job);
        if thread::Builder::new()
            .spawn(move || {
                let _guard = guard;
                let result = self.execute(&root, &op, target.as_ref());
                let mut job = self.job.lock().unwrap();
                let cancelled = job.run.take().is_some_and(|run| run.cancelled());
                if op == "refresh" {
                    self.failed
                        .store(!cancelled && result.is_err(), Ordering::Relaxed);
                }
                self.checking.store(false, Ordering::Relaxed);
                job.message = match result {
                    _ if cancelled && op == "refresh" => "已取消检查",
                    _ if cancelled => "已取消，原引擎保持不变",
                    Ok(m) | Err(m) => m,
                }
                .to_string();
            })
            .is_err()
        {
            self.checking.store(false, Ordering::Relaxed);
            let mut job = self.job.lock().unwrap();
            job.run = None;
            job.message.clear();
            return Err("无法启动引擎任务");
        }
        Ok(())
    }
    fn disable_auto(&'static self, root: &Path) -> Result<()> {
        match fs::remove_file(self.dir(root).join(".jit-auto")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => io(r),
        }
    }
    fn execute(
        &'static self,
        root: &Path,
        op: &str,
        target: Option<&release::Release>,
    ) -> Result<&'static str> {
        if op == "refresh" {
            return release::refresh(root, self);
        }
        let live = self.dir(root).join("engine");
        let old = self.dir(root).join(".jit-old");
        let work = self.dir(root).join(".jit-work");
        Self::cleanup(&old)?;
        Self::cleanup(&work)?;
        if op == "remove" {
            self.disable_auto(root)?;
            Self::cleanup(&live)?;
            let _ = fs::remove_file(root.join("steam-import").join(self.slot()));
            return Ok("已移除引擎，房间配置和存档已保留");
        }
        if op == "check" {
            if self.check(root)?.1.is_some() {
                return Ok("私有运行库检查通过，实际引擎请在房间启动后查看");
            }
            return Ok("动态库检查通过，实际引擎请在房间启动后查看");
        }
        let target = target.ok_or("缺少引擎安装信息")?;
        io(fs::create_dir(&work))?;
        let result = self.stage(root, &work, op, target);
        if result.is_err() || stopping() || !self.seal() {
            Self::cleanup(&work)?;
            result?;
            return Err("已取消，原引擎保持不变");
        }
        if live.is_dir() {
            io(fs::rename(&live, &old))?
        }
        if fs::rename(&work, &live).is_err() {
            self.recover(root)?;
            return Err("发布失败，已保留旧版本");
        }
        Self::cleanup(&old)?;
        if op == "import" {
            let _ = fs::remove_file(root.join("steam-import").join(self.slot()));
        }
        Ok("组件已安装，房间设置未更改。可在房间配置中选择运行引擎。")
    }
    fn stage(
        &'static self,
        root: &Path,
        work: &Path,
        op: &str,
        target: &release::Release,
    ) -> Result<()> {
        if release::number(&target.version)
            < release::number(
                &fs::read_to_string(self.dir(root).join("engine/release")).unwrap_or_default(),
            )
        {
            return Err("拒绝降级，请先检查更新");
        }
        let file = work.join("package.zip");
        if op == "import" {
            let src = root.join("steam-import").join(self.slot());
            if src.is_symlink() || !src.is_file() {
                return Err("请先选择对应的官方引擎包");
            }
            io(fs::rename(src, &file))?;
        } else {
            self.phase("正在从 GitHub 下载");
            let out = interruptible_until(
                command("curl", work).args([
                    "--disable",
                    "--fail",
                    "--silent",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--connect-timeout",
                    "15",
                    "--max-time",
                    "1800",
                    "--max-filesize",
                    &target.size.to_string(),
                    "--retry",
                    "2",
                    "-o",
                    "package.zip",
                    &target.url(),
                ]),
                || self.cancelled(),
            );
            if !out.is_ok_and(|v| v.status.success()) {
                return Err("下载失败，请检查网络或使用离线导入");
            }
        }
        self.phase("正在核对 SHA-256");
        let interruptible =
            |cmd: &mut std::process::Command| interruptible_until(cmd, || self.cancelled());
        let out = interruptible(command("sha256sum", work).arg("package.zip"))
            .map_err(|_| "缺少 sha256sum")?;
        if io(fs::metadata(&file))?.len() != target.size
            || !out.status.success()
            || out.stdout.split(|b| *b == b' ').next() != Some(target.sha.as_bytes())
        {
            return Err("校验失败，请使用页面指定版本的官方引擎包");
        }
        if self.cancelled() {
            return Err("已取消");
        }
        self.phase("正在解压和检查动态库");
        if self.star {
            // Only extract the known runtime files, never the installer or reporter.
            let prefix = format!("StarveJIT-v{}-linux-x64-dst-server", target.version);
            let out = interruptible(command("tar", work).args([
                "-xzf",
                "package.zip",
                "--strip-components=1",
                &format!("{prefix}/libstarvejit.so"),
                &format!("{prefix}/libstarvejit_dst.so"),
                &format!("{prefix}/LICENSE"),
            ]));
            if !out.is_ok_and(|o| o.status.success()) {
                return Err("StarveJIT 解压失败，请检查 tar 和发布包结构");
            }
        } else {
            let unpack =
                interruptible(command("unzip", work).args(["-q", "package.zip"])).or_else(|e| {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        return Err(e);
                    }
                    interruptible(command("python3", work).args([
                        "-m",
                        "zipfile",
                        "-e",
                        "package.zip",
                        ".",
                    ]))
                });
            if !unpack.is_ok_and(|v| v.status.success()) {
                return Err("解压失败，请检查空间及 unzip 或 python3");
            }

            io(fs::create_dir(work.join("mods")))?;
            io(fs::rename(work.join("Mod"), work.join("mods/luajit")))?;
        }
        io(fs::remove_file(file))?;
        io(fs::write(work.join("release"), &target.version))?;
        self.inspect(root, work)?;
        Ok(())
    }
    pub fn check(&'static self, root: &Path) -> Result<(PathBuf, Option<PathBuf>)> {
        if !self.installed(root) {
            return Err("请在安装与更新中安装所选引擎");
        }
        if self.star
            && fs::read_to_string(self.dir(root).join("engine/release"))
                .is_ok_and(|v| v == self.pin().0)
        {
            let game_dir = root.join("installs/vanilla");
            let version = game::version(&game_dir);
            if !version.is_empty() && version != "765779" {
                return Err("StarveJIT v1.2.2 需要游戏版本 765779，请检查专服和引擎版本");
            }
            // The upstream injector silently skips nonmatching ELF builds.
            let file =
                fs::File::open(game_dir.join("bin64/dontstarve_dedicated_server_nullrenderer_x64"))
                    .map_err(|_| "无法读取 Linux 专服程序")?;
            use std::io::Read;
            let mut header = Vec::new();
            file.take(65536)
                .read_to_end(&mut header)
                .map_err(|_| "无法读取专服构建标识")?;
            if !matches_star_122(&header) {
                return Err(
                    "专服构建标识不匹配，StarveJIT v1.2.2 仅适配 Linux x64 游戏版本 765779",
                );
            }
        }
        self.inspect(root, &self.dir(root).join("engine"))
    }
    fn inspect(&'static self, root: &Path, dir: &Path) -> Result<(PathBuf, Option<PathBuf>)> {
        let game = root.join("installs/vanilla");
        let bin = game.join("bin64");
        if !bin
            .join("dontstarve_dedicated_server_nullrenderer_x64")
            .is_file()
        {
            return Err("请先安装原版专服");
        }
        let module = if self.star {
            dir.to_owned()
        } else {
            dir.join("mods/luajit")
        };
        if !self.star
            && (!module.join("modmain.lua").is_file()
                || !module.join("plugins/jit_runtime.lua").is_file())
        {
            return Err("缺少 LuaJIT 配套 Mod，请重新安装");
        }
        if module.is_symlink()
            || module
                .as_os_str()
                .as_encoded_bytes()
                .iter()
                .any(|b| b.is_ascii_whitespace() || *b == b':')
        {
            return Err("引擎路径不能包含空白、冒号或链接");
        }
        let paths = std::env::join_paths(self.star.then_some(module.clone()).into_iter().chain([
            bin.clone(),
            bin.join("lib64"),
            game.join("lib64"),
        ]))
        .map_err(|_| "专服路径无效")?;
        let ld = [
            "/lib64/ld-linux-x86-64.so.2",
            "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
        ]
        .into_iter()
        .find(|v| Path::new(v).is_file())
        .ok_or("缺少 64 位 glibc 加载器")?;
        let verify = |loader: &Path, search: &std::ffi::OsStr| -> Result<()> {
            let files: &[&str] = if self.star {
                &["libstarvejit.so", "libstarvejit_dst.so"]
            } else {
                &LIBS
            };
            for lib in files {
                let p = module.join(lib);
                if p.is_symlink() || !p.is_file() {
                    return Err("引擎文件不完整，请重新安装");
                }
                let out = command(loader.to_str().ok_or("运行库路径无效")?, &bin)
                    .env("LD_LIBRARY_PATH", search)
                    .arg("--list")
                    .arg(p)
                    .output()
                    .map_err(|_| "无法检查引擎运行库")?;
                check_loader(out.status.success(), &out.stdout, &out.stderr)?;
            }
            Ok(())
        };
        let version = command(ld, &bin).arg("--version").output().ok();
        let old = version.is_some_and(|v| old_glibc(&String::from_utf8_lossy(&v.stdout)));
        let compat = if !old && verify(Path::new(ld), &paths).is_ok() {
            None
        } else {
            let exe = io(std::env::current_exe())?;
            let libs = exe.parent().ok_or("无法定位应用目录")?.join("jit-libs");
            let loader = libs.join("ld-linux-x86-64.so.2");
            if !loader.is_file() || !libs.join("patchelf").is_file() {
                return Err("缺少私有运行库，请升级完整安装包");
            }
            let search = std::env::join_paths(
                std::iter::once(libs.clone()).chain(std::env::split_paths(&paths)),
            )
            .map_err(|_| "私有运行库路径无效")?;
            verify(&loader, &search)?;
            Some(libs)
        };
        io(fs::write(dir.join("build"), game::build(&game)))?;
        Ok((module, compat))
    }
}

#[test]
fn engine_target_must_match_confirmation() {
    let root = std::env::temp_dir().join(format!("jit-target-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for engine in [&JIT, &STAR] {
        let (version, _, sha) = engine.pin();
        for op in ["install", "import"] {
            for request in [
                op.into(),
                format!("{op}\n0.0.1\n{sha}"),
                format!("{op}\n{version}\n{}", "0".repeat(64)),
                format!("{op}\n{version}\n{sha}\nextra"),
            ] {
                assert!(engine
                    .start(&root, &request)
                    .unwrap_err()
                    .contains("重新确认"));
            }
        }
        assert!(engine.start(&root, "automatic").is_err());
        assert_eq!(engine.start_job(&root, "automatic", None), Err("无需更新"));
        assert!(engine.job.lock().unwrap().run.is_none());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn engine_cancel_is_scoped_and_exclusive_with_publication() {
    static TEST: Engine = Engine::new(false);
    let root = Path::new(".");
    let begin = || {
        let run = Run::new("jit");
        let info = json::parse(&run.info()).unwrap();
        TEST.job.lock().unwrap().run = Some(run);
        format!("cancel\n{}", info["id"].as_str().unwrap())
    };
    let first = begin();
    assert!(TEST.start(root, "cancel").is_err());
    assert!(TEST.start(root, &first).is_ok());
    assert!(!TEST.seal());
    let second = begin();
    assert!(TEST.start(root, &first).is_err());
    assert!(TEST.seal());
    assert!(TEST.start(root, &second).is_err());
    let third = begin();
    let accepted = thread::spawn(move || TEST.start(Path::new("."), &third).is_ok());
    let published = TEST.seal();
    assert_ne!(published, accepted.join().unwrap());
    TEST.job.lock().unwrap().run = None;
    assert!(TEST.start(root, &second).is_err());
}
// Linux ELF NT_GNU_BUILD_ID note from StarveJIT v1.2.2 dst/sj_dst_inject.c.
fn matches_star_122(header: &[u8]) -> bool {
    let note=b"\x04\0\0\0\x14\0\0\0\x03\0\0\0GNU\0\xf8\xa0\xfb\x2c\xa6\xc3\x6a\x0f\x98\x18\x6e\x6e\xb3\xf9\xf3\x5d\x97\x78\xb7\x6e";
    header.starts_with(b"\x7fELF\x02\x01") && header.windows(note.len()).any(|s| s == note)
}
#[test]
fn matching_linux_note() {
    let mut elf=b"\x7fELF\x02\x01padding\x04\0\0\0\x14\0\0\0\x03\0\0\0GNU\0\xf8\xa0\xfb\x2c\xa6\xc3\x6a\x0f\x98\x18\x6e\x6e\xb3\xf9\xf3\x5d\x97\x78\xb7\x6e".to_vec();
    assert!(matches_star_122(&elf));
    elf.pop();
    assert!(!matches_star_122(&elf));
}
fn old_glibc(version: &str) -> bool {
    let Some(v) = version
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().last())
    else {
        return false;
    };
    let mut parts = v.split('.').map(|s| s.parse::<u32>().ok());
    matches!(
        (parts.next(), parts.next()),
        (Some(Some(2)), Some(Some(0..=37)))
    )
}
fn check_loader(success: bool, out: &[u8], err: &[u8]) -> Result<()> {
    // ld.so --list can return version errors only on stderr.
    for bytes in [out, err] {
        let line = String::from_utf8_lossy(bytes);
        if line.contains("not found") || line.contains("cannot open shared object") {
            return Err(if line.contains("GLIBCXX_") {
                "C++ 运行库版本不满足引擎要求"
            } else if line.contains("GLIBC_") {
                "glibc 版本不满足引擎要求"
            } else {
                "缺少引擎动态库，请检查专服依赖"
            });
        }
    }
    if !success {
        return Err("引擎动态库检查失败，请检查专服依赖");
    }
    Ok(())
}
#[test]
fn detect_loader_errors_even_on_success() {
    assert!(old_glibc("ld.so (Debian GLIBC 2.36-9) 2.36\nCopyright"));
    assert!(!old_glibc("ld.so (Debian GLIBC 2.41) 2.41"));
    assert!(check_loader(
        true,
        b"libm.so.6 => /lib/libm.so.6",
        b"libm.so.6: version GLIBC_2.38 not found"
    )
    .is_err());
    assert!(check_loader(true, b"libc.so.6 => /lib/libc.so.6", b"").is_ok());
}

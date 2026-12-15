//! Upstream Linux releases with pinned offline fallback. Never run its installer or rewrite the Steam depot.
use super::{command, game, interruptible, lock, stopping};
use dst_dst::quote;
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
pub use release::schedule;
const SHA: &str = "ffcd56105b119d152264def40e3236f778ca9b1b86077b19f56f24b8dfd8cb21";
pub const STUB: &str = "bin64/linux/lib64/libInjector.so";
const LIBS: [&str; 4] = [
    STUB,
    "libInjector.so",
    "plugins/plugin_core_vm/plugin_core_vm.so",
    "deps/liblua51DS.so",
];
static JOB: Mutex<(bool, String)> = Mutex::new((false, String::new()));
static CHECK_FAILED: AtomicBool = AtomicBool::new(false);
static CHECKING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
type Result<T> = std::result::Result<T, &'static str>;
fn io<T>(v: std::io::Result<T>) -> Result<T> {
    v.map_err(|_| "无法写入引擎目录，请检查空间和权限")
}
fn phase(message: &str) {
    JOB.lock().unwrap().1 = message.into()
}
fn installed(root: &Path) -> bool {
    let dir = root.join("engine");
    !dir.is_symlink()
        && fs::read_to_string(dir.join("release"))
            .is_ok_and(|s| release::number(&s) >= release::number(VERSION))
}
pub fn info(root: &Path) -> String {
    let job = JOB.lock().unwrap();
    let live = root.join("engine");
    let version = fs::read_to_string(live.join("release")).unwrap_or_default();
    let target = release::target(root);
    let checked = fs::read_to_string(live.join("build")).unwrap_or_default();
    let build = game::build(&root.join("installs/vanilla"));
    let bytes = fs::metadata(root.join(".jit-work/package.zip"))
        .map(|m| m.len())
        .unwrap_or(0);
    format!(
        r#"{{"version":"{}","size":{},"checking":{},"checkFailed":{},"checkedAt":{},"autoUpdate":{},"updateAvailable":{},"installed":{},"busy":{},"message":{},"bytes":{},"changed":{}}}"#,
        target.version,
        target.size,
        CHECKING.load(Ordering::Relaxed),
        CHECK_FAILED.load(Ordering::Relaxed),
        target.checked,
        root.join(".jit-auto").is_file(),
        target.newer(root),
        quote(&version),
        job.0,
        quote(&job.1),
        bytes,
        !version.is_empty() && (build.is_empty() || checked != build)
    )
}
pub fn recover(root: &Path) -> Result<()> {
    let old = root.join(".jit-old");
    if old.is_dir() && !root.join("engine").exists() {
        io(fs::rename(old, root.join("engine")))?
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
fn cancelled() -> bool {
    stopping() || CANCEL.load(Ordering::Relaxed)
}
pub fn start(root: &Path, op: &str) -> Result<()> {
    let mut job = JOB.lock().unwrap();
    if op == "cancel" {
        if !job.0 {
            return Err("当前没有引擎任务");
        }
        CANCEL.store(true, Ordering::Relaxed);
        return Ok(());
    }
    if job.0 {
        return Err("已有引擎任务进行中");
    }
    if op == "auto-on" || op == "auto-off" {
        if op == "auto-on" {
            if !installed(root) {
                return Err("请先安装引擎");
            }
            io(fs::write(root.join(".jit-auto"), "1"))?;
            job.1 = "已启用自动更新".into();
        } else {
            disable_auto(root)?;
            job.1 = "已关闭自动更新".into();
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
        recover(root)?;
        if op == "automatic"
            && (!root.join(".jit-auto").is_file() || !release::target(root).newer(root))
        {
            return Err("无需更新");
        }
        Some(guard)
    };
    if stopping() {
        return Err("应用正在停用");
    }
    let root = root.to_owned();
    let op = op.to_string();
    CANCEL.store(false, Ordering::Relaxed);
    *job = (true, "正在准备…".into());
    CHECKING.store(op == "refresh", Ordering::Relaxed);
    drop(job);
    if thread::Builder::new()
        .spawn(move || {
            let _guard = guard;
            let result = execute(&root, &op);
            if op == "refresh" {
                CHECK_FAILED.store(result.is_err(), Ordering::Relaxed);
            }
            CHECKING.store(false, Ordering::Relaxed);
            let message = match result {
                Ok(m) => m,
                Err(m) => m,
            };
            *JOB.lock().unwrap() = (false, message.to_string());
        })
        .is_err()
    {
        CHECKING.store(false, Ordering::Relaxed);
        *JOB.lock().unwrap() = (false, String::new());
        return Err("无法启动引擎任务");
    }
    Ok(())
}
fn disable_auto(root: &Path) -> Result<()> {
    match fs::remove_file(root.join(".jit-auto")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => io(r),
    }
}
fn execute(root: &Path, op: &str) -> Result<&'static str> {
    if op == "refresh" {
        return release::refresh(root);
    }
    let live = root.join("engine");
    let old = root.join(".jit-old");
    let work = root.join(".jit-work");
    cleanup(&old)?;
    cleanup(&work)?;
    if op == "remove" {
        disable_auto(root)?;
        cleanup(&live)?;
        let _ = fs::remove_file(root.join("steam-import/linux_Mod.zip"));
        return Ok("已移除 LuaJIT，房间配置和存档已保留");
    }
    if op == "check" {
        if check(root)?.1.is_some() {
            return Ok("私有运行库检查通过，实际引擎请在房间启动后查看");
        }
        return Ok("动态库检查通过，实际引擎请在房间启动后查看");
    }
    io(fs::create_dir(&work))?;
    let result = stage(root, &work, op);
    if result.is_err() || cancelled() {
        cleanup(&work)?;
        if cancelled() {
            return Err("已取消，原引擎保持不变");
        }
        result?;
    }
    if live.is_dir() {
        io(fs::rename(&live, &old))?
    }
    if fs::rename(&work, &live).is_err() {
        recover(root)?;
        return Err("发布失败，已保留旧版本");
    }
    cleanup(&old)?;
    if op == "import" {
        let _ = fs::remove_file(root.join("steam-import/linux_Mod.zip"));
    }
    Ok("组件已安装，房间设置未更改。需要时可在房间配置中开启 LuaJIT 优化。")
}
fn stage(root: &Path, work: &Path, op: &str) -> Result<()> {
    let target = release::target(root);
    if release::number(&target.version)
        < release::number(&fs::read_to_string(root.join("engine/release")).unwrap_or_default())
    {
        return Err("拒绝降级，请先检查更新");
    }
    let file = work.join("package.zip");
    if op == "import" {
        let src = root.join("steam-import/linux_Mod.zip");
        if src.is_symlink() || !src.is_file() {
            return Err("请先选择官方 linux_Mod.zip");
        }
        io(fs::rename(src, &file))?;
    } else {
        phase("正在从 GitHub 下载");
        let out = super::interruptible_until(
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
            cancelled,
        );
        if !out.is_ok_and(|v| v.status.success()) {
            return Err("下载失败，请检查网络或使用离线导入");
        }
    }
    phase("正在核对 SHA-256");
    let out = interruptible(command("sha256sum", work).arg("package.zip"))
        .map_err(|_| "缺少 sha256sum")?;
    if io(fs::metadata(&file))?.len() != target.size
        || !out.status.success()
        || out.stdout.split(|b| *b == b' ').next() != Some(target.sha.as_bytes())
    {
        return Err("校验失败，请使用页面指定版本的官方 linux_Mod.zip");
    }
    if cancelled() {
        return Err("已取消");
    }
    phase("正在解压和检查动态库");
    let unpack = interruptible(command("unzip", work).args(["-q", "package.zip"])).or_else(|e| {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e);
        }
        interruptible(command("python3", work).args(["-m", "zipfile", "-e", "package.zip", "."]))
    });
    if !unpack.is_ok_and(|v| v.status.success()) {
        return Err("解压失败，请检查空间及 unzip 或 python3");
    }
    io(fs::remove_file(file))?;
    io(fs::create_dir(work.join("mods")))?;
    io(fs::rename(work.join("Mod"), work.join("mods/luajit")))?;
    io(fs::write(work.join("release"), &target.version))?;
    inspect(root, work)?;
    Ok(())
}
pub fn check(root: &Path) -> Result<(PathBuf, Option<PathBuf>)> {
    if !installed(root) {
        return Err("请在安装与更新中安装当前版本 LuaJIT");
    }
    inspect(root, &root.join("engine"))
}
fn inspect(root: &Path, dir: &Path) -> Result<(PathBuf, Option<PathBuf>)> {
    let game = root.join("installs/vanilla");
    let bin = game.join("bin64");
    if !bin
        .join("dontstarve_dedicated_server_nullrenderer_x64")
        .is_file()
    {
        return Err("请先安装原版专服");
    }
    let module = dir.join("mods/luajit");
    if !module.join("modmain.lua").is_file() || !module.join("plugins/jit_runtime.lua").is_file() {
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
    let paths = std::env::join_paths([bin.clone(), bin.join("lib64"), game.join("lib64")])
        .map_err(|_| "专服路径无效")?;
    let ld = [
        "/lib64/ld-linux-x86-64.so.2",
        "/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
    ]
    .into_iter()
    .find(|v| Path::new(v).is_file())
    .ok_or("缺少 64 位 glibc 加载器")?;
    let verify = |loader: &Path, search: &std::ffi::OsStr| -> Result<()> {
        for lib in LIBS {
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

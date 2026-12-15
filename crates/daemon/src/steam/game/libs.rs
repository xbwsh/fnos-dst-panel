//! Resolve known runtime names in the candidate only. Never alias an OpenSSL
//! libcurl to the GnuTLS ABI or modify the host's linker configuration.
use super::*;
use std::os::unix::fs::symlink;

const NAMES: [&str; 4] = [
    "libcurl-gnutls.so.4",
    "libstdc++.so.6",
    "libgcc_s.so.1",
    "libcurl.so.4",
];
const ROOTS: [&str; 5] = [
    "/usr/lib/x86_64-linux-gnu",
    "/lib/x86_64-linux-gnu",
    "/usr/lib64",
    "/lib64",
    "/usr/local/lib",
];

fn compatible(file: &Path) -> bool {
    let mut h = [0; 20];
    File::open(file)
        .and_then(|mut f| f.read_exact(&mut h))
        .is_ok()
        && &h[..6] == b"\x7fELF\x02\x01"
        && h[16..20] == [3, 0, 62, 0]
}
fn system_lib(name: &str) -> Option<PathBuf> {
    for root in ROOTS {
        let root = Path::new(root);
        let exact = root.join(name);
        if compatible(&exact) {
            return Some(exact);
        }
        let Ok(entries) = root.read_dir() else {
            continue;
        };
        let mut choices = entries.flatten().map(|v| v.path()).filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix(name))
                .and_then(|s| s.strip_prefix('.'))
                .is_some_and(|suffix| suffix.split('.').all(digits))
                && compatible(p)
        });
        // Leave ambiguous version selection to the NAS administrator.
        if let Some(p) = choices.next() {
            if choices.next().is_none() {
                return Some(p);
            }
        }
    }
    None
}
fn missing(line: &str) -> Option<&'static str> {
    if !(line.contains("cannot open shared object file") || line.contains("=> not found")) {
        return None;
    }
    NAMES.into_iter().find(|n| {
        line.split(|c: char| c.is_whitespace() || c == ':')
            .any(|s| s == *n)
    })
}
fn link(bin: &Path, name: &str, source: &Path) -> Result<(), String> {
    let dest = bin.join("lib64");
    if bin.is_symlink() || dest.is_symlink() {
        return Err("候选库目录包含链接，已停止修复".into());
    }
    disk(fs::create_dir_all(&dest))?;
    let file = dest.join(name);
    if file.is_symlink() && !file.exists() {
        disk(fs::remove_file(&file))?
    }
    if file.exists() {
        return Err(format!("保留现有 {name}，请检查库版本"));
    }
    disk(symlink(source, file))
}
pub(super) fn check(dir: &Path, p: &Path, ld: &str, exe: &Path) -> Result<(), String> {
    let bin = p.join("bin64");
    let paths = std::env::join_paths([bin.clone(), bin.join("lib64"), p.join("lib64")])
        .map_err(|_| "专服路径无效")?;
    let mut fixed = Vec::new();
    loop {
        let out = disk(
            command(ld, &bin)
                .env("LD_LIBRARY_PATH", &paths)
                .arg("--list")
                .arg(exe)
                .output(),
        )?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if out.status.success() && !stdout.contains("not found") {
            let mut note = "x86_64 · 动态库检查通过".to_string();
            if !fixed.is_empty() {
                note.push_str(&format!(" · 已修复 {}", fixed.join("、")))
            }
            return disk(fs::write(p.join(".dst-deps"), note));
        }
        let err = stdout
            .lines()
            .find(|l| l.contains("not found"))
            .or_else(|| stderr.lines().next())
            .unwrap_or("无法加载共享库");
        let fail = || {
            format!(
                "64 位依赖检查失败：{}",
                err.replace(exe.to_string_lossy().as_ref(), "专服")
            )
        };
        let name = missing(err)
            .filter(|s| !fixed.contains(s))
            .ok_or_else(fail)?;
        let source = system_lib(name)
            .ok_or_else(|| format!("64 位依赖检查失败：系统未找到匹配的 {name}，未修改现用版本"))?;
        link(&bin, name, &source)?;
        fixed.push(name);
        log(dir, &format!("已在候选目录补齐 {name}，重新检查动态库"));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_abi() {
        assert_eq!(missing("server: error while loading shared libraries: libcurl-gnutls.so.4: cannot open shared object file"),Some("libcurl-gnutls.so.4"));
        assert_eq!(missing("libcurl.so.4 => not found"), Some("libcurl.so.4"));
        assert_eq!(missing("evil.so.4 => not found"), None);
        assert_eq!(
            missing("libstdc++.so.6: version GLIBCXX_3.4.9 not found"),
            None
        );
    }
}

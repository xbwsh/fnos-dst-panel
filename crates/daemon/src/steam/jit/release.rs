use super::{command, io, Engine, Result};
#[cfg(test)]
use super::{JIT, SHA, STAR};

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, UNIX_EPOCH},
};
const INVALID: &str = "上游正式版缺少可信的 Linux 包信息或格式已变化，已保留原版本";
const CACHE: &str = ".jit-release.json";
pub struct Release {
    star: bool,
    pub version: String,
    pub size: u64,
    pub sha: String,
    pub checked: u64,
}
pub fn number(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.');
    let mut result = [0; 3];
    for part in &mut result {
        let s = parts.next()?;
        *part = s.parse().ok()?;
        if s != part.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(result)
}
impl Release {
    pub fn url(&self) -> String {
        if self.star {
            return format!("https://github.com/f1sherb0y/StarveJIT/releases/download/v{0}/StarveJIT-v{0}-linux-x64-dst-server.tar.gz",self.version);
        }
        format!(
            "https://github.com/fesily/DontStarveLuaJIT2/releases/download/v{}/linux_Mod.zip",
            self.version
        )
    }
    pub fn newer(&self, root: &Path, engine: &'static Engine) -> bool {
        engine.installed(root)
            && number(&self.version)
                > number(
                    &fs::read_to_string(engine.dir(root).join("engine/release"))
                        .unwrap_or_default(),
                )
    }
    fn parse(bytes: &[u8], engine: &'static Engine) -> Result<Self> {
        let (pin, size_pin, sha_pin) = engine.pin();
        let v =
            json::parse(std::str::from_utf8(bytes).map_err(|_| INVALID)?).map_err(|_| INVALID)?;
        if v["draft"] != false || v["prerelease"] != false {
            return Err(INVALID);
        }
        let version = v["tag_name"]
            .as_str()
            .and_then(|s| s.strip_prefix('v'))
            .ok_or(INVALID)?;
        if number(version) < number(pin) {
            return Err(INVALID);
        }
        let asset = if engine.star {
            format!("StarveJIT-v{version}-linux-x64-dst-server.tar.gz")
        } else {
            "linux_Mod.zip".to_owned()
        };
        let mut assets = v["assets"]
            .members()
            .filter(|a| a["name"] == asset.as_str());
        let a = assets.next().ok_or(INVALID)?;
        let size = a["size"].as_u64().ok_or(INVALID)?;
        let sha = a["digest"]
            .as_str()
            .and_then(|v| v.strip_prefix("sha256:"))
            .ok_or(INVALID)?;
        let r = Self {
            star: engine.star,
            version: version.into(),
            size,
            sha: sha.to_ascii_lowercase(),
            checked: 0,
        };
        if assets.next().is_some()
            || !(1..=96 * 1024 * 1024).contains(&size)
            || sha.len() != 64
            || !sha.bytes().all(|b| b.is_ascii_hexdigit())
            || a["browser_download_url"] != r.url()
            || (version == pin && (r.sha != sha_pin || size != size_pin))
        {
            return Err(INVALID);
        }
        Ok(r)
    }
}
pub fn target(root: &Path, engine: &'static Engine) -> Release {
    let path = engine.dir(root).join(CACHE);
    if let Some(mut r) = fs::read(&path)
        .ok()
        .and_then(|v| Release::parse(&v, engine).ok())
    {
        r.checked = fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        return r;
    }
    Release {
        star: engine.star,
        version: engine.pin().0.into(),
        size: engine.pin().1,
        sha: engine.pin().2.into(),
        checked: 0,
    }
}
pub fn refresh(root: &Path, engine: &'static Engine) -> Result<&'static str> {
    engine.phase("正在查询 GitHub 正式版");
    let tmp = engine.dir(root).join(".jit-release.tmp");
    let out = super::super::interruptible_until(
        command("curl", &engine.dir(root)).args([
            "--disable",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "8",
            "--max-time",
            "25",
            "--max-filesize",
            "1048576",
            "--user-agent",
            "dstpanel",
            "-o",
            ".jit-release.tmp",
            if engine.star {
                "https://api.github.com/repos/f1sherb0y/StarveJIT/releases/latest"
            } else {
                "https://api.github.com/repos/fesily/DontStarveLuaJIT2/releases/latest"
            },
        ]),
        || engine.cancelled(),
    );
    if engine.cancelled() {
        return Err("已取消检查");
    }
    if !out.is_ok_and(|o| o.status.success()) || io(fs::metadata(&tmp))?.len() > 1048576 {
        return Err("检查失败，请检查 GitHub 连接或稍后重试。已保留原版本信息");
    }
    let new = Release::parse(&io(fs::read(&tmp))?, engine)?;
    let prev = target(root, engine);
    if number(&new.version) < number(&prev.version)
        || (new.version == prev.version && new.sha != prev.sha)
    {
        return Err("上游版本倒退或同版本摘要变化，已拒绝更新");
    }
    if dst_protocol::stopping() || !engine.seal() {
        return Err("已取消检查");
    }
    io(fs::rename(tmp, engine.dir(root).join(CACHE)))?;
    Ok(if new.newer(root, engine) {
        "发现新版本，安装前请停止全部房间"
    } else {
        "已检查正式版"
    })
}
pub fn schedule(root: PathBuf, engine: &'static Engine) {
    std::thread::spawn(move || {
        let mut retry = Instant::now();
        let mut check_retry = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(60));
            if dst_protocol::stopping() {
                continue;
            }
            if !engine.dir(&root).join(".jit-auto").is_file()
                || !engine.installed(&root)
                || Instant::now() < retry
            {
                continue;
            }
            let release = target(&root, engine);
            let age = std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                .checked_sub(release.checked)
                .unwrap_or(u64::MAX);
            if age >= 86400 {
                if Instant::now() >= check_retry && engine.start(&root, "refresh").is_ok() {
                    check_retry = Instant::now() + Duration::from_secs(3600);
                }
            } else if release.newer(&root, engine) {
                if engine.start_job(&root, "automatic", None).is_ok() {
                    retry = Instant::now() + Duration::from_secs(86400)
                }
            }
        }
    });
}
#[test]
fn validates_assets() {
    let mut v = json::object! {"tag_name":"v3.10.0","draft":false,"prerelease":false,"assets":[{"name":"linux_Mod.zip","size":123,"digest":format!("sha256:{SHA}"),"browser_download_url":"https://github.com/fesily/DontStarveLuaJIT2/releases/download/v3.10.0/linux_Mod.zip"}]};
    assert!(Release::parse(v.to_string().as_bytes(), &JIT).is_ok());
    assert!(number("3.10.0") > number("3.9.9"));
    assert!(number("3.4.4-rc").is_none());
    for (key, val) in [
        ("size", json::JsonValue::from(100663297)),
        ("digest", json::JsonValue::Null),
        (
            "browser_download_url",
            json::JsonValue::from("https://example.org"),
        ),
    ] {
        let mut bad = v.clone();
        bad["assets"][0][key] = val;
        assert!(Release::parse(bad.to_string().as_bytes(), &JIT).is_err());
    }
    v["prerelease"] = true.into();
    assert!(Release::parse(v.to_string().as_bytes(), &JIT).is_err());
}

#[test]
fn star_release_is_scoped() {
    let (v, size, sha) = STAR.pin();
    let mut doc = json::object! {draft:false,prerelease:false,tag_name:format!("v{v}"),assets:[{name:format!("StarveJIT-v{v}-linux-x64-dst-server.tar.gz"),size:size,digest:format!("sha256:{sha}"),browser_download_url:format!("https://github.com/f1sherb0y/StarveJIT/releases/download/v{v}/StarveJIT-v{v}-linux-x64-dst-server.tar.gz")}]};
    assert!(Release::parse(doc.dump().as_bytes(), &STAR).is_ok());
    assert!(Release::parse(doc.dump().as_bytes(), &JIT).is_err());
    doc["assets"][0]["digest"] = format!("sha256:{SHA}").into();
    assert!(Release::parse(doc.dump().as_bytes(), &STAR).is_err());
}

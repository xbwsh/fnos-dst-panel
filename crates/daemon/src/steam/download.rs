use super::*;
use dst_protocol::route::SLOTS;
const OFFICIAL: &str = "https://cdn.steamstatic.com/client/";
const FASTLY: &str = "https://client-update.fastly.steamstatic.com/";
const CN: &str = "https://media.st.dl.eccdnx.com/client/";
const MAX: u64 = 96 * 1024 * 1024;
#[derive(Debug)]
pub(super) struct Package {
    slot: &'static str,
    name: String,
    sha: String,
    size: u64,
}
fn parse(text: &str, platform: &str) -> Option<Vec<Package>> {
    let mut items = Vec::new();
    if !text.trim_start().starts_with(&format!("\"{platform}\"")) {
        return None;
    }
    let slots = match platform {
        "linux" => &SLOTS[..4],
        "steamrt64" => &SLOTS[4..7],
        _ => return None,
    };
    for slot in slots {
        let (_, rest) = text.split_once(&format!("\"{slot}\""))?;
        let block = rest.trim_start().strip_prefix('{')?.split_once('}')?.0;
        let field = |k: &str| {
            block.lines().find_map(|l| {
                let (key, val) = l.trim().split_once(char::is_whitespace)?;
                (key == format!("\"{k}\""))
                    .then_some(val.trim().strip_prefix('"')?.strip_suffix('"')?)
            })
        };
        let (name, sha, size) = if let Some(v) = field("zipvz") {
            (v, field("sha2vz")?, v.rsplit_once('_')?.1)
        } else {
            (field("file")?, field("sha2")?, field("size")?)
        };
        let size = size.parse::<u64>().ok()?;
        if !(1..=MAX).contains(&size)
            || sha.len() != 64
            || !sha.bytes().all(|b| b.is_ascii_hexdigit())
            || name.len() > 160
            || !name.starts_with(&format!("{slot}.zip."))
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._".contains(&b))
        {
            return None;
        }
        items.push(Package {
            slot,
            name: name.into(),
            sha: sha.into(),
            size,
        });
    }
    Some(items)
}
fn curl(cache: &Path, route: &Route) -> Command {
    let mut cmd = command("curl", cache);
    cmd.args([
        "--disable",
        "--fail",
        "--silent",
        "--proto",
        "=https",
        "--connect-timeout",
        "8",
    ]);
    route.configure(&mut cmd);
    cmd
}
fn manifest(cache: &Path, route: &Route, platform: &str) -> Result<Vec<Package>, String> {
    let sources = if platform == "linux" {
        [OFFICIAL, FASTLY]
    } else {
        [FASTLY, OFFICIAL]
    };
    for base in sources {
        let Ok(out) = interruptible(
            curl(cache, route)
                .args(["--max-time", "15", "--max-filesize", "65536"])
                .arg(format!("{base}steam_cmd_{platform}")),
        ) else {
            continue;
        };
        if out.status.success() && out.stdout.len() <= 65536 {
            if let Some(list) = std::str::from_utf8(&out.stdout)
                .ok()
                .and_then(|s| parse(s, platform))
            {
                return Ok(list);
            }
        }
    }
    Err(format!("无法取得可识别的 Valve {platform} 更新清单"))
}
fn ranked(dir: &Path, cache: &Path, route: &Route, target: &Package) -> Vec<&'static str> {
    if matches!(route, Route::Proxy(_)) {
        return vec![OFFICIAL, FASTLY];
    }
    let mut times = thread::scope(|scope| {
        let handles = [OFFICIAL, CN, FASTLY].map(|base| {
            scope.spawn(move || {
                let start = Instant::now();
                let pass = interruptible(
                    curl(cache, route)
                        .args([
                            "--range",
                            "0-65535",
                            "--max-filesize",
                            "65536",
                            "--max-time",
                            "12",
                        ])
                        .arg(format!("{base}{}", target.name)),
                )
                .is_ok_and(|o| o.status.success() && o.stdout.len() == 65536);
                (base, if pass { start.elapsed() } else { Duration::MAX })
            })
        });
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect::<Vec<_>>()
    });
    times.sort_by_key(|(base, t)| {
        (
            *t == Duration::MAX,
            route == &Route::China && *base != CN,
            *t,
        )
    });
    for (base, t) in &times {
        let result = if *t == Duration::MAX {
            "未完成测速".to_string()
        } else {
            format!("64 KiB 用时 {} ms", t.as_millis())
        };
        log(dir, &format!("{base} {result}"));
    }
    times.into_iter().map(|(base, _)| base).collect()
}
fn length(path: &Path) -> u64 {
    fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .unwrap_or_default()
}
fn valid(path: &Path, p: &Package) -> bool {
    length(path) == p.size
        && command("sha256sum", path.parent().unwrap())
            .arg(path)
            .output()
            .is_ok_and(|o| {
                o.status.success()
                    && String::from_utf8_lossy(&o.stdout).split_whitespace().next() == Some(&p.sha)
            })
}
fn fetch(cache: &Path, p: &Package, route: &Route, bases: &[&str]) -> Result<(), String> {
    let part = cache.join(p.slot);
    let id = cache.join(format!("{}.sha", p.slot));
    if fs::read_to_string(&id).ok().as_ref() != Some(&p.sha) {
        disk(File::create(&part))?;
        disk(fs::write(id, &p.sha))?;
    }
    if valid(&part, p) {
        return Ok(());
    }
    if route == &Route::Import {
        return Err(format!("导入包 {} 缺失或 SHA-256 不符", p.slot));
    }
    for base in bases {
        if stopping() {
            return Err("下载已中断".into());
        }
        if length(&part) >= p.size {
            disk(File::create(&part))?;
        }
        let mut cmd = curl(cache, route);
        cmd.args([
            "--speed-limit",
            "1024",
            "--speed-time",
            "45",
            "--max-time",
            "1800",
            "--max-filesize",
        ])
        .arg(p.size.to_string())
        .arg("--output")
        .arg(p.slot);
        if length(&part) > 0 {
            cmd.args(["--continue-at", "-"]);
        }
        let result = interruptible(cmd.arg(format!("{base}{}", p.name))).map(|o| o.status);
        if valid(&part, p) {
            return Ok(());
        }
        if length(&part) >= p.size || result.is_ok_and(|s| s.code() == Some(33)) {
            disk(File::create(&part))?;
        }
    }
    Err(format!("{} 下载或校验失败", p.slot))
}
pub(super) fn stage_package(dir: &Path, work: &Path, p: &Package) -> Result<(), String> {
    let package = work.join("package");
    if package.is_symlink() {
        return Err("缓存目录异常".into());
    }
    disk(fs::create_dir_all(&package))?;
    let dest = package.join(&p.name);
    if dest.exists() || dest.is_symlink() {
        disk(fs::remove_file(&dest))?;
    }
    disk(fs::copy(dir.join("steam-cache").join(p.slot), dest))?;
    Ok(())
}
pub(super) fn prepare(dir: &Path, work: &Path, route: &Route) -> Result<Vec<Package>, String> {
    let cache = dir.join("steam-cache");
    disk(fs::create_dir_all(&cache))?;
    phase(dir, "probe", "读取 Valve 官方清单，检查更新缓存")?;
    // The legacy bootstrap upgrades itself first, then switches to Steam Runtime.
    // Both manifests share the same public archive. Keep a single copy.
    let mut files = Vec::new();
    for platform in ["linux", "steamrt64"] {
        if stopping() {
            return Err("下载已中断".into());
        }
        match manifest(&cache, route, platform) {
            Ok(list) => files.extend(list),
            Err(e) if matches!(route, Route::Smart | Route::China) => log(dir, &e),
            Err(e) => return Err(e),
        }
    }
    if files.is_empty() {
        return Err("清单获取失败".into());
    }
    let package = work.join("package");
    if package.is_symlink() {
        return Err("缓存目录异常".into());
    }
    disk(fs::create_dir_all(&package))?;
    for p in &files {
        let part = cache.join(p.slot);
        let source = if route == &Route::Import {
            dir.join("steam-import").join(p.slot)
        } else {
            package.join(&p.name)
        };
        if route == &Route::Import && !valid(&source, p) {
            return Err(format!("{} 导入文件缺失或与 Valve 清单不符", p.slot));
        }
        if valid(&source, p) {
            disk(fs::copy(&source, &part))?;
            disk(fs::write(cache.join(format!("{}.sha", p.slot)), &p.sha))?;
        }
    }
    let bases = if route == &Route::Import || files.iter().all(|p| valid(&cache.join(p.slot), p)) {
        vec![]
    } else {
        ranked(
            dir,
            &cache,
            route,
            files.iter().max_by_key(|p| p.size).unwrap(),
        )
    };
    if let Some(first) = bases.first() {
        log(dir, &format!("优先线路 {first}"))
    }
    phase(
        dir,
        "prefetch",
        "并行预取更新文件，按 Valve 清单核验 SHA-256",
    )?;
    let total: u64 = files.iter().map(|p| p.size).sum();
    let bytes = || {
        files
            .iter()
            .map(|p| length(&cache.join(p.slot)).min(p.size))
            .sum::<u64>()
    };
    let mut runtime = Vec::new();
    thread::scope(|scope| -> Result<(), String> {
        let mut last = bytes();
        let mut at = Instant::now();
        let workers = files
            .iter()
            .map(|p| scope.spawn(|| fetch(&cache, p, route, &bases)))
            .collect::<Vec<_>>();
        while workers.iter().any(|h| !h.is_finished()) {
            thread::sleep(Duration::from_millis(500));
            if at.elapsed() >= Duration::from_secs(2) {
                let n = bytes();
                let speed =
                    (n.saturating_sub(last) as f64 / 1024. / at.elapsed().as_secs_f64()) as u64;
                log(
                    dir,
                    &format!(
                        "预取 {}% · {} / {} KiB · {} KiB/s",
                        n * 100 / total,
                        n / 1024,
                        total / 1024,
                        speed
                    ),
                );
                last = n;
                at = Instant::now();
            }
        }
        let mut result = Ok(());
        for (i, (p, h)) in files.iter().zip(workers).enumerate() {
            if stopping() {
                return Err("下载已中断".into());
            }
            match h.join().map_err(|_| "下载线程中断")? {
                Ok(()) => {
                    if p.slot.ends_with("_steamrt64") {
                        runtime.push(i)
                    } else {
                        stage_package(dir, work, p)?
                    }
                    log(dir, &format!("{} 校验通过", p.slot));
                }
                Err(e) if matches!(route, Route::Smart | Route::China) => {
                    log(dir, &format!("{e}，交由 SteamCMD 下载"))
                }
                Err(e) => result = Err(e),
            }
        }
        result
    })?;
    Ok(files
        .into_iter()
        .enumerate()
        .filter_map(|(i, p)| runtime.contains(&i).then_some(p))
        .collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valve_manifest() {
        let s = include_str!("../../../../tests/steam_cmd_linux.fixture");
        let parse = |text: &str| self::parse(text, "linux");
        let list = parse(s).unwrap();
        assert_eq!(list.len(), 4);
        assert_eq!(list[1].size, 25291215);
        assert_eq!(list[0].size, 60349);
        assert!(parse(&s.replace("steamcmd_bins_linux.zip.vz", "../evil")).is_none());
        assert!(parse(&s.replace("25291215", "99999999999")).is_none());
        assert!(parse(&s.replace("sha2vz", "invalid")).is_none());
        let rt = self::parse(
            include_str!("../../../../tests/steam_cmd_steamrt64.fixture"),
            "steamrt64",
        )
        .unwrap();
        assert_eq!(rt.iter().map(|p| p.size).sum::<u64>() / 1024, 42739);
    }
}

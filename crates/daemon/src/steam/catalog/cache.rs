//! Disposable display data only. Never used to decide what to download or enable.
use super::*;
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Condvar, OnceLock},
};

fn hash(s: &str) -> String {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}
fn dir(root: &Path) -> PathBuf {
    root.join("workshop-cache-v1")
}
fn path(root: &Path, key: &str) -> PathBuf {
    dir(root).join(format!("{}.json", hash(key)))
}
static WRITER: Mutex<()> = Mutex::new(());
fn write(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let _guard = WRITER.lock().unwrap();
    let parent = file.parent().unwrap();
    if parent.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fs::create_dir_all(parent)?;
    let tmp = parent.join(".pending");
    if tmp.exists() {
        fs::remove_file(&tmp)?
    }
    let mut f = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(bytes)?;
    fs::rename(tmp, file)
}
fn put(root: &Path, key: &str, data: &J) {
    let body = object! {key:key,at:now(),data:data.clone()}.dump();
    if body.len() < 900_000 {
        let _ = write(&path(root, key), body.as_bytes());
    }
}
fn read(root: &Path, key: &str) -> Option<(u64, J)> {
    let file = path(root, key);
    if dir(root).is_symlink() || file.is_symlink() {
        return None;
    }
    let mut text = String::new();
    File::open(file)
        .ok()?
        .take(900_000)
        .read_to_string(&mut text)
        .ok()?;
    let mut entry = json::parse(&text).ok()?;
    if entry["key"] != key || !entry["data"].is_object() {
        return None;
    }
    Some((
        now().checked_sub(entry["at"].as_u64()?)?,
        entry["data"].take(),
    ))
}
pub(super) fn prune(root: &Path) {
    let folder = dir(root);
    if folder.is_symlink() {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let file = entry.path();
        let Some(stem) = file.file_stem().and_then(|v| v.to_str()) else {
            continue;
        };
        if stem.len() != 16
            || !stem.bytes().all(|b| b.is_ascii_hexdigit())
            || !matches!(
                file.extension().and_then(|v| v.to_str()),
                Some("json" | "img")
            )
        {
            continue;
        }
        if let Ok(m) = entry.metadata() {
            items.push((m.modified().unwrap_or(UNIX_EPOCH), m.len(), file))
        }
    }
    items.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut sizes = [0u64; 2];
    for (time, len, p) in items {
        let image = p.extension().unwrap() == "img";
        let size = &mut sizes[image as usize];
        *size += len;
        if *size > if image { 128 << 20 } else { 32 << 20 }
            || time.elapsed().is_ok_and(|v| v.as_secs() > 90 * 86400)
        {
            let _ = fs::remove_file(p);
        }
    }
}

// Only queries with no side effects can be shared. A stale response accompanies
// a background ticket so the caller can paint immediately.
pub(super) struct Preview {
    pub data: Option<J>,
    pub work: String,
    pub fresh: bool,
}
pub(super) fn prepare(root: &Path, input: &str, cfg: &Settings) -> R<Option<Preview>> {
    let Some((op, arg)) = input.split_once('\n') else {
        return Ok(None);
    };
    if matches!(op, "library" | "local") {
        if arg.split(',').count() > 40 || !arg.split(',').all(workshop::valid) {
            return Err("无效查询编号");
        }
        let mut rows = J::new_array();
        let mut missing = Vec::new();
        let mut oldest = 0;
        for id in arg.split(',') {
            if let Some((age, row)) = read(root, &format!("item:{id}")) {
                oldest = oldest.max(age);
                let current = age < 86400 && row["expired"] != true;
                let _ = rows.push(row);
                if current {
                    continue;
                }
            }
            missing.push(id);
        }
        if op == "local" {
            return Ok(Some(Preview {
                data: Some(object! {protocol:1,rows:rows,cacheAge:oldest,missing:missing}),
                work: String::new(),
                fresh: true,
            }));
        }
        let data = if rows.is_empty() {
            None
        } else {
            Some(object! {protocol:1,rows:rows,cacheAge:oldest})
        };
        return Ok(Some(Preview {
            data,
            work: format!("library\n{}", missing.join(",")),
            fresh: missing.is_empty(),
        }));
    }
    let ttl = match op {
        "profile" if workshop::valid(arg) => 21600,
        "trend" | "lastupdated" | "mostrecent" if !cfg.key.is_empty() => {
            if arg.ends_with('\n') {
                900
            } else {
                300
            }
        }
        _ => return Ok(None),
    };
    let mut fresh = false;
    let mut data = read(root, input).map(|(age, mut data)| {
        fresh = age < ttl
            && data["expired"] != true
            && !(op == "profile" && !cfg.key.is_empty() && data["notice"].as_str().is_some());
        data["cacheAge"] = age.into();
        data
    });
    if op == "profile" && data.is_none() {
        if let Some((age, row)) = read(root, &format!("item:{arg}")) {
            data = Some(object! {protocol:1,detail:row,cacheAge:age,notice:"当前为本地摘要"});
        }
    }
    Ok(Some(Preview {
        data,
        work: input.to_owned(),
        fresh,
    }))
}

// Invalidation keeps the previous copy readable during an outage.
pub(super) fn expire(root: &Path, id: &str) {
    for key in [format!("item:{id}"), format!("profile\n{id}")] {
        if let Some((age, mut data)) = read(root, &key) {
            data["expired"] = true.into();
            let body = object! {key:key.as_str(),at:now()-age,data:data}.dump();
            let _ = write(&path(root, &key), body.as_bytes());
        }
    }
}
pub(super) fn store(root: &Path, query: &str, data: &J) {
    if query.starts_with("profile\n") {
        if data["detail"].is_object()
            && !(data["notice"].as_str().is_some()
                && read(root, query).is_some_and(|(_, d)| d["detail"]["complete"] == true))
        {
            put(root, query, data)
        }
        return;
    }
    if data["rows"].is_empty() {
        return;
    }
    if query.starts_with("library\n") || query.starts_with("check\n") {
        for row in data["rows"].members() {
            if let Some(id) = row["id"].as_str().filter(|s| workshop::valid(s)) {
                if let Some((_, d)) = read(root, &format!("profile\n{id}")) {
                    if row["updated"]
                        .as_u64()
                        .is_some_and(|at| at > d["detail"]["updated"].as_u64().unwrap_or_default())
                    {
                        expire(root, id)
                    }
                }
                put(root, &format!("item:{id}"), row)
            }
        }
    } else if matches!(
        query.split('\n').next(),
        Some("trend" | "lastupdated" | "mostrecent")
    ) {
        put(root, query, data)
    }
}

type Images = (Mutex<VecDeque<String>>, Condvar);
static IMAGES: OnceLock<Images> = OnceLock::new();
fn cover(root: &Path, row: &mut J, download: bool) {
    let Some(url) = row["image"].as_str().filter(|v| safe_image(v)) else {
        return;
    };
    let key = hash(url);
    let file = dir(root).join(format!("{key}.img"));
    let local = fs::symlink_metadata(&file).ok().filter(|m| m.is_file());
    if download
        && !local
            .as_ref()
            .and_then(|m| m.modified().ok()?.elapsed().ok())
            .is_some_and(|age| age.as_secs() < 604800)
    {
        if let Some((queue, signal)) = IMAGES.get() {
            let mut q = queue.lock().unwrap();
            if q.len() < 256 && !q.iter().any(|s| s == url) {
                q.push_back(url.into());
                signal.notify_one()
            }
        }
    }
    if local.is_some() {
        row["image"] = format!("/app/dstpanel/cover/{key}").into()
    }
}
pub(super) fn present(root: &Path, data: &mut J, library: bool) {
    if data["detail"].is_object() {
        cover(root, &mut data["detail"], true)
    }
    for row in data["rows"].members_mut() {
        cover(root, row, library)
    }
}
pub(super) fn start(root: PathBuf) {
    let (queue, signal) = IMAGES.get_or_init(|| (Mutex::new(VecDeque::new()), Condvar::new()));
    let _ = thread::Builder::new()
        .name("workshop-covers".into())
        .spawn(move || {
            let mut failed = std::collections::HashMap::<String, Instant>::new();
            loop {
                let url = {
                    let mut q = queue.lock().unwrap();
                    while q.is_empty() {
                        q = signal.wait(q).unwrap()
                    }
                    q.pop_front().unwrap()
                };
                failed.retain(|_, t| t.elapsed().as_secs() < 300);
                if failed.contains_key(&url) {
                    continue;
                }
                if download_cover(&root, &url).is_none() {
                    if failed.len() >= 512 {
                        failed.clear()
                    }
                    failed.insert(url, Instant::now());
                }
            }
        });
}
fn download_cover(root: &Path, url: &str) -> Option<()> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !safe_image(url)
        || !matches!(
            parsed.host_str(),
            Some("images.steamusercontent.com" | "steamuserimages-a.akamaihd.net")
        )
    {
        return None;
    }
    let generation = GENERATION.load(Ordering::SeqCst);
    let cfg = Settings::load(root).ok()?;
    let client = pooled(&cfg, None, Some(generation)).ok()?;
    let response = client.get(parsed).send().ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let mut bytes = Vec::new();
    response.take(2_097_153).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 2_097_152
        || dst_protocol::cover_type(&bytes).is_none()
        || generation != GENERATION.load(Ordering::SeqCst)
    {
        return None;
    }
    write(&dir(root).join(format!("{}.img", hash(url))), &bytes).ok()
}

#[test]
fn display_cache_reopen_expire_and_merge() {
    let root = std::env::temp_dir().join(format!("display-{}", std::process::id()));
    let cfg = Settings {
        key: "x".repeat(32),
        ..Default::default()
    };
    let data = object! {protocol:1,rows:[{id:"123",name:"one"},{id:"456",name:"two"}]};
    store(&root, "check\n123,456", &data);
    let ready = request(&root, "library\n123,456").unwrap();
    assert!(
        ready.starts_with("{\"protocol\":1,") && !ready.contains("ticket") && ready.contains("two")
    );
    for query in [
        "check\n123",
        "plan\n123",
        "refresh-profile\n123",
        "test-details",
        "test-search",
    ] {
        assert!(prepare(&root, query, &cfg).unwrap().is_none())
    }
    let detail = object! {protocol:1,detail:{id:"123",name:"details",complete:true}};
    store(&root, "profile\n123", &detail);
    assert!(request(&root, "profile\n123").unwrap().contains("details"));
    expire(&root, "123");
    let partial = prepare(&root, "library\n123,456,789", &cfg)
        .unwrap()
        .unwrap();
    assert_eq!(partial.work, "library\n123,789");
    let local = json::parse(&request(&root, "local\n123,456,789").unwrap()).unwrap();
    assert_eq!(local["rows"].len(), 2);
    assert_eq!(local["missing"].dump(), r#"["123","789"]"#);
    assert!(local["ticket"].is_null());
    assert_eq!(partial.data.unwrap()["rows"].len(), 2);
    let old = prepare(&root, "profile\n123", &cfg).unwrap().unwrap();
    assert!(!old.fresh && old.data.unwrap()["detail"]["name"] == "details");
    let term = "trend\n1\nfood";
    store(&root, term, &data);
    assert!(prepare(&root, term, &cfg).unwrap().unwrap().fresh);
    assert!(prepare(&root, term, &Settings::default())
        .unwrap()
        .is_none());
    let file = path(&root, term);
    write(
        &file,
        object! {key:term,at:now()-301,data:data}.dump().as_bytes(),
    )
    .unwrap();
    assert!(!prepare(&root, term, &cfg).unwrap().unwrap().fresh);
    write(&file, b"{").unwrap();
    assert!(prepare(&root, term, &cfg).unwrap().unwrap().data.is_none());
    assert!(prepare(&root, "library\n../", &cfg).is_err());
    let url = "https://images.steamusercontent.com/test.png";
    let mut row = object! {image:url};
    write(
        &dir(&root).join(format!("{}.img", hash(url))),
        b"\x89PNG\r\n\x1a\n",
    )
    .unwrap();
    cover(&root, &mut row, false);
    assert!(row["image"]
        .as_str()
        .unwrap()
        .starts_with("/app/dstpanel/cover/"));
    assert!(dst_protocol::cover_type(b"<svg/>").is_none());
    prune(&root);
    fs::remove_dir_all(root).unwrap();
}

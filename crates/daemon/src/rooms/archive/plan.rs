use super::*;
use json::JsonValue as J;

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub(super) fn load(base: &Path) -> J {
    read(base.join("schedule.json"))
        .ok()
        .and_then(|s| json::parse(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| object! {hours:0,keep:7,next:0})
}
fn store(base: &Path, v: &J) -> Result<()> {
    let temp = base.join(".schedule-tmp");
    if temp.is_file() {
        disk(fs::remove_file(&temp))?
    }
    write(temp.clone(), &v.dump())?;
    disk(fs::rename(temp, base.join("schedule.json")))?;
    sync(base)
}
pub(super) fn configure(base: &Path, key: &str) -> Result<()> {
    let (h, k) = key.split_once(':').ok_or(IO)?;
    let hours = h
        .parse::<u64>()
        .ok()
        .filter(|v| matches!(v, 0 | 1 | 3 | 6 | 12 | 24))
        .ok_or(IO)?;
    let keep = k
        .parse::<usize>()
        .ok()
        .filter(|v| (1..=50).contains(v))
        .ok_or(IO)?;
    let mut v = load(base);
    v["hours"] = hours.into();
    v["keep"] = keep.into();
    v["next"] = (if hours == 0 { 0 } else { now() + hours * 3600 }).into();
    store(base, &v)
}
pub(super) fn due(v: &J) -> bool {
    matches!(v["hours"].as_u64(), Some(1 | 3 | 6 | 12 | 24))
        && v["next"].as_u64().is_some_and(|t| t <= now())
}
pub(super) fn tick(root: &Path, blocked: &Blocked) {
    for id in 1..=LIMIT {
        if blocked.contains_key(&id) {
            continue;
        }
        let r = room(root, id);
        let base = r.join("backups");
        if !busy(id) && base.is_dir() && due(&load(&base)) {
            if let Ok(rev) = read(r.join("config/.revision")) {
                let _ = action(root, &format!("{id}\n{rev}\ndue\n"));
            }
        }
    }
}
// Select only previously published scheduled records. In particular, the
// incoming backup always wins, even at equal timestamps or after clock skew.
pub(super) fn rotation(base: &Path, scheduled: bool) -> Result<Vec<String>> {
    let mut old = vec![];
    let mut count = 0;
    for ent in disk(fs::read_dir(base))? {
        let key = disk(ent)?.file_name().to_string_lossy().into_owned();
        if !valid(&key) {
            continue;
        }
        count += 1;
        if count > MAX_BACKUPS || (!scheduled && count == MAX_BACKUPS) {
            return Err(FULL);
        }
        if scheduled {
            if let Ok(v) = info(base, &key) {
                if v["kind"] == "scheduled" {
                    old.push((v["at"].as_u64().unwrap_or(0), key));
                }
            }
        }
    }
    if !scheduled {
        return Ok(vec![]);
    }
    if count == MAX_BACKUPS && old.is_empty() {
        return Err("已满 500 份且没有可轮换的定时备份，请先下载并清理旧备份");
    }
    let keep = load(base)["keep"].as_usize().unwrap_or(7).clamp(1, 50);
    let remove = (old.len() + 1)
        .saturating_sub(keep)
        .max(usize::from(count == MAX_BACKUPS));
    old.sort_unstable();
    Ok(old.into_iter().take(remove).map(|(_, key)| key).collect())
}
pub(super) fn run(base: &Path, world: &Path, check: impl FnOnce() -> Result<()>) -> Result<()> {
    let mut cfg = load(base);
    let result = publish(base, world, "scheduled", check);
    let t = now();
    cfg["last"] = t.into();
    cfg["message"] = result.err().unwrap_or("定时备份完成").into();
    cfg["next"] = (t + if result.is_ok() {
        cfg["hours"].as_u64().unwrap_or(24) * 3600
    } else {
        300
    })
    .into();
    store(base, &cfg)?;
    result
}
pub(super) fn fingerprint(world: &Path) -> Result<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn walk(dir: &Path, h: &mut DefaultHasher, depth: usize) -> Result<()> {
        if depth > 48 {
            return Err(IO);
        }
        let mut files = vec![];
        for entry in disk(fs::read_dir(dir))? {
            files.push(disk(entry)?.path())
        }
        files.sort_unstable();
        for path in files {
            let m = disk(fs::symlink_metadata(&path))?;
            path.hash(h);
            (
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            )
                .hash(h);
            if m.is_dir() {
                walk(&path, h, depth + 1)?
            } else if !m.is_file() || m.nlink() != 1 {
                return Err(IO);
            }
        }
        Ok(())
    }
    let mut h = DefaultHasher::new();
    for name in SHARDS {
        let shard = world.join(name);
        let p = shard.join("save");
        if folder(&shard)? && folder(&p)? {
            name.hash(&mut h);
            walk(&p, &mut h, 0)?
        }
    }
    Ok(h.finish())
}
pub(super) fn snapshots(world: &Path) -> Result<Vec<J>> {
    let mut result = vec![];
    let save = world.join("Master/save");
    let sessions = save.join("session");
    if !folder(world)? || !folder(&world.join("Master"))? || !folder(&save)? || !folder(&sessions)?
    {
        return Ok(result);
    }
    let index = read(save.join("shardindex"))
        .unwrap_or_default()
        .replace([' ', '\n', '\t'], "");
    let active = index
        .split_once("session_id=\"")
        .and_then(|(_, v)| v.split_once('"'))
        .map(|v| v.0);
    let mut dirs = vec![];
    for e in disk(fs::read_dir(sessions))? {
        let entry = disk(e)?;
        if disk(entry.file_type())?.is_dir() && active.is_none_or(|v| entry.file_name() == v) {
            dirs.push(entry.path())
        }
    }
    if dirs.len() != 1 {
        return Ok(result);
    }
    for e in disk(fs::read_dir(&dirs[0]))? {
        let entry = disk(e)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.is_empty()
            && name.bytes().all(|v| v.is_ascii_digit())
            && disk(entry.file_type())?.is_file()
        {
            let m = disk(entry.metadata())?;
            result.push(object! {number:name,at:m.mtime(),bytes:m.len()});
        }
    }
    result.sort_by_key(|v| {
        std::cmp::Reverse(v["number"].as_str().and_then(|s| s.parse::<u64>().ok()))
    });
    result.truncate(20);
    Ok(result)
}
pub(super) fn rewind(base: &Path, world: &Path, id: u16, count: u8) -> Result<()> {
    let before = fingerprint(world)?;
    create_kind(base, world, "rollback")?;
    if before != fingerprint(world)? {
        return Err("存档正在变化，未提交回档");
    }
    runtime::rewind(id, count)
}

use super::*;
use json::JsonValue as J;

const INVALID: &str = "备份计划损坏，已暂停定时备份。确认间隔和保留份数后可重建计划";
const READ_ERROR: &str = "备份计划无法读取，已暂停定时备份。请检查文件权限或磁盘状态";
const CHANGED: &str = "备份计划已更改，请刷新列表后重新设置";
const COMPLETE: &str = "定时备份完成";
const UNCHANGED: &str = "存档未变化，已核对上次备份并跳过本次打包";
const EMPTY: &str = "尚无存档，本次已跳过";

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn hours_valid(hours: u64) -> bool {
    matches!(hours, 0 | 1 | 3 | 6 | 12 | 24)
}

// Keep the user-configured revision independent of timer updates. Existing
// schedules with no revision get a deterministic value until their first edit.
fn initial(hours: u64, keep: u64, next: u64) -> J {
    object! {hours:hours,keep:keep,next:next,rev:format!("{hours:016x}{keep:016x}")}
}
fn damaged(reason: &str, stamp: &str) -> J {
    // The form values are suggestions only. Never run a damaged schedule.
    object! {error:reason,repairable:reason!=READ_ERROR,rev:stamp,hours:3,keep:24,next:0}
}
pub(super) fn load(base: &Path) -> J {
    let file = base.join("schedule.json");
    let m = match fs::symlink_metadata(&file) {
        Ok(m) if m.is_file() => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let Some(dir) = base.parent() else {
                return initial(0, 7, 0);
            };
            let marker = dir.join("config/.default-backup");
            return match fs::symlink_metadata(&marker) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => initial(0, 7, 0),
                Ok(m) if m.is_file() => {
                    match read(marker).ok().and_then(|s| s.trim().parse::<u64>().ok()) {
                        Some(t) => initial(3, 24, t.saturating_add(10800)),
                        None => damaged(INVALID, "marker"),
                    }
                }
                _ => damaged(READ_ERROR, "unreadable"),
            };
        }
        _ => return damaged(READ_ERROR, "unreadable"),
    };
    let stamp = format!(
        "damaged-{}-{}-{}-{}",
        m.ino(),
        m.len(),
        m.ctime(),
        m.ctime_nsec()
    );
    if m.len() > 16384 {
        return damaged(INVALID, &stamp);
    }
    let Ok(bytes) = fs::read(&file) else {
        return damaged(READ_ERROR, "unreadable");
    };
    let Some(v) = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|s| json::parse(s).ok())
    else {
        return damaged(INVALID, &stamp);
    };
    let (Some(h), Some(k), Some(n)) = (v["hours"].as_u64(), v["keep"].as_u64(), v["next"].as_u64())
    else {
        return damaged(INVALID, &stamp);
    };
    if !hours_valid(h)
        || !(1..=50).contains(&k)
        || n > 253402300799
        || (h == 0 && n != 0)
        || v.has_key("rev") && !v["rev"].as_str().is_some_and(valid)
    {
        return damaged(INVALID, &stamp);
    }
    let mut out = initial(h, k, n);
    if v.has_key("rev") {
        out["rev"] = v["rev"].clone()
    }
    if let Some(t) = v["last"].as_u64() {
        out["last"] = t.into()
    }
    if let Some(msg) = v["message"].as_str() {
        out["message"] = msg.chars().take(256).collect::<String>().into()
    }
    if let Some(b) = v["failed"].as_bool() {
        out["failed"] = b.into()
    }
    if let Some(id) = v["previous"].as_str().filter(|s| valid(s)) {
        out["previous"] = id.into()
    }
    out
}

fn store(base: &Path, v: &J) -> Result<()> {
    replace_file(base, "schedule.json", ".schedule-tmp", &v.dump())
}

pub(super) fn configure(base: &Path, key: &str, repair: bool) -> Result<()> {
    let mut fields = key.splitn(3, ':');
    let hours = fields
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| hours_valid(n))
        .ok_or("备份间隔无效")?;
    let keep = fields
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| (1..=50).contains(n))
        .ok_or("请保留 1 到 50 份定时备份")?;
    let expected = fields.next().ok_or(CHANGED)?;
    let mut v = load(base);
    if v["rev"] != expected || repair != v.has_key("error") {
        return Err(CHANGED);
    }
    if repair {
        if v["error"] == READ_ERROR {
            return Err(READ_ERROR);
        }
        if expected != "marker" {
            // Preserve the original bytes, even for malformed JSON. Link only
            // a regular file; the successful rename will replace the old name.
            let damaged = base.join("schedule.json");
            if !disk(fs::symlink_metadata(&damaged))?.is_file() {
                return Err(READ_ERROR);
            }
            disk(fs::hard_link(
                damaged,
                base.join(format!("schedule-{}.damaged", generation()?)),
            ))?;
            sync(base)?;
        }
        v = J::new_object();
    }
    v["rev"] = generation()?.into();
    v["hours"] = hours.into();
    v["keep"] = keep.into();
    v["next"] = (if hours == 0 { 0 } else { now() + hours * 3600 }).into();
    store(base, &v)
}

pub(super) fn due(v: &J) -> bool {
    !v.has_key("error")
        && matches!(v["hours"].as_u64(), Some(1 | 3 | 6 | 12 | 24))
        && v["next"].as_u64().is_some_and(|t| t <= now())
}
pub(super) fn tick(root: &Path, blocked: &Blocked) {
    for id in 1..=LIMIT {
        if blocked.contains_key(&id) || busy(id) {
            continue;
        }
        let r = room(root, id);
        let base = r.join("backups");
        if folder(&base).is_err() {
            continue;
        }
        let op = if retention::pending(&base) {
            "resume"
        } else if due(&load(&base)) {
            "due"
        } else {
            continue;
        };
        if let Ok(rev) = read(r.join("config/.revision")) {
            let _ = action(root, &format!("{id}\n{rev}\n{op}\n"));
        }
    }
}
fn perform(
    base: &Path,
    world: &Path,
    cfg: &mut J,
    check: impl FnOnce() -> Result<()>,
) -> Result<&'static str> {
    retention::resume(base)?;
    if saves(world)?.is_empty() {
        if cfg.has_key("previous") {
            return Err("未找到上次备份的存档，已保留原备份，请检查世界文件");
        }
        check()?;
        return Ok(EMPTY);
    }
    // Only skip if we still have the exact previous scheduled package. A
    // removed or damaged file must not suppress future backup attempts.
    if let Some(id) = cfg["previous"].as_str() {
        if let Ok(entry) = info(base, id) {
            if entry["kind"] == "scheduled"
                && entry["fingerprint"] == format!("{:016x}", fingerprint(world)?).as_str()
                && entry["sha256"] == digest(&base.join(id))?.as_str()
            {
                check()?;
                return Ok(UNCHANGED);
            }
        }
    }
    let id = publish(base, world, "scheduled", None, check)?;
    cfg["previous"] = id.into();
    Ok(COMPLETE)
}
pub(super) fn run(
    base: &Path,
    world: &Path,
    check: impl FnOnce() -> Result<()>,
) -> Result<&'static str> {
    let mut cfg = load(base);
    if cfg.has_key("error") {
        return Err(INVALID);
    }
    let result = perform(base, world, &mut cfg, check);
    let t = now();
    cfg["last"] = t.into();
    cfg["failed"] = result.is_err().into();
    cfg["message"] = result.unwrap_or_else(|msg| msg).into();
    cfg["next"] = (t + if result.is_ok() {
        cfg["hours"].as_u64().ok_or(INVALID)? * 3600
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

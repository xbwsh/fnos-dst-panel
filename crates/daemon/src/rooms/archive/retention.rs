//! Retain only verified replacements of the same kind. A small write-ahead
//! record ties any pending removals to the exact incoming package and digest.
use super::*;

const JOURNAL: &str = ".rotation";
const DELETING: &str = ".pruning";
const LOCKED: &str = "备份已锁定，请先解锁再删除";
const INTERRUPTED: &str = "轮换记录异常，未清理备份，请检查磁盘和备份目录";
const CLEANUP: &str = "新备份已保留，旧包清理失败，请检查权限和磁盘空间，后台将重试";

pub(super) fn locked(dir: &Path) -> Result<bool> {
    match fs::symlink_metadata(dir.join(".locked")) {
        Ok(m) if m.is_file() => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(IO),
    }
}
pub(super) fn set_lock(dir: &Path, value: bool) -> Result<()> {
    if !folder(dir)? {
        return Err(BAD);
    }
    let path = dir.join(".locked");
    if locked(dir)? != value {
        if value {
            write(path, "1")?
        } else {
            disk(fs::remove_file(path))?
        }
        sync(dir)?;
    }
    Ok(())
}
pub(super) fn ensure_unlocked(dir: &Path) -> Result<()> {
    if locked(dir)? {
        Err(LOCKED)
    } else {
        Ok(())
    }
}
pub(super) fn pending(base: &Path) -> bool {
    !matches!(fs::symlink_metadata(base.join(JOURNAL)),Err(e) if e.kind()==io::ErrorKind::NotFound)
}
fn rotating(kind: &str) -> bool {
    matches!(kind, "scheduled" | "protect" | "rollback")
}

/// Locked items occupy a physical slot but are outside all retention counts.
/// A prior version could leave 501 records between publish and cleanup. Only
/// accept a new replacement if *all* excess slots can be reclaimed safely.
pub(super) fn rotation(base: &Path, kind: &str, preserve: Option<&str>) -> Result<Vec<String>> {
    let keep = match kind {
        "scheduled" => {
            let cfg = plan::load(base);
            if cfg.has_key("error") {
                return Err("定时备份计划异常，已暂停轮换");
            }
            cfg["keep"].as_usize().ok_or(IO)?
        }
        "protect" | "rollback" => 5,
        _ => 0,
    };
    let mut records = vec![];
    let mut count = 0usize;
    for entry in disk(fs::read_dir(base))? {
        let entry = disk(entry)?;
        let key = entry.file_name().to_string_lossy().into_owned();
        if !valid(&key) {
            continue;
        }
        count += 1;
        if count > MAX_BACKUPS + 1 || keep == 0 && count >= MAX_BACKUPS {
            return Err(FULL);
        }
        if keep > 0 {
            if let Ok(v) = info(base, &key) {
                if v["kind"] == kind && !locked(&entry.path())? {
                    let file = disk(fs::symlink_metadata(entry.path().join("world.tar.gz")))?;
                    records.push((
                        v["at"].as_u64().unwrap_or(0),
                        file.mtime(),
                        file.mtime_nsec(),
                        key,
                    ));
                }
            }
        }
    }
    if keep == 0 {
        return Ok(vec![]);
    }
    let remove = (records.len() + 1)
        .saturating_sub(keep)
        .max((count + 1).saturating_sub(MAX_BACKUPS));
    // Do not evict a backup that is itself currently being restored.
    records.retain(|(_, _, _, id)| Some(id.as_str()) != preserve);
    if remove > records.len() {
        return Err(if kind == "scheduled" {
            "已满 500 份且没有可轮换的定时备份，请先下载并清理旧备份"
        } else {
            FULL
        });
    }
    records.sort_unstable();
    Ok(records
        .into_iter()
        .take(remove)
        .map(|(_, _, _, key)| key)
        .collect())
}

pub(super) fn stage(base: &Path, data: &json::JsonValue, old: &[String]) -> Result<()> {
    if old.is_empty() {
        return Ok(());
    }
    for id in old {
        let previous = info(base, id)?;
        for field in ["master", "caves"] {
            if data["kind"] == "scheduled" && previous[field] == true && data[field] != true {
                return Err("新包缺少旧备份中的世界，已暂停轮换，请核对存档或锁定需保留的旧包");
            }
        }
    }
    let record = format!(
        "{}\n{}\n{}\n{}",
        data["id"],
        data["kind"],
        data["sha256"],
        old.join("\n")
    );
    replace_file(base, JOURNAL, ".rotation-tmp", &record)
}
pub(super) fn resume(base: &Path) -> Result<()> {
    if !pending(base) {
        return Ok(());
    }
    let journal = base.join(JOURNAL);
    let meta = disk(fs::symlink_metadata(&journal))?;
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return Err(INTERRUPTED);
    }
    let text = disk(fs::read_to_string(&journal))?;
    let mut lines = text.lines();
    let key = lines.next().ok_or(INTERRUPTED)?;
    let kind = lines.next().ok_or(INTERRUPTED)?;
    let sha = lines.next().ok_or(INTERRUPTED)?;
    let old: Vec<_> = lines.collect();
    if !valid(key)
        || !rotating(kind)
        || sha.len() != 64
        || old.is_empty()
        || old.len() > MAX_BACKUPS + 1
        || old.iter().any(|k| !valid(k) || *k == key)
    {
        return Err(INTERRUPTED);
    }
    let fresh = base.join(key);
    let trash = base.join(DELETING);
    // A crash before publication, or an explicitly deleted new backup, must
    // never permit removal of additional old records.
    if folder(&fresh)? {
        let data = info(base, key)?;
        if data["kind"] != kind || data["sha256"] != sha || digest(&fresh)? != sha {
            return Err(BAD);
        }
        for id in old {
            let dir = base.join(id);
            if !folder(&dir)? || locked(&dir)? {
                continue;
            }
            let v = info(base, id)?;
            if v["kind"] != kind {
                return Err(INTERRUPTED);
            }
            // Never delete in place. A partial remove_dir_all is retried on
            // the private trash directory without needing the old metadata.
            clear(&trash).map_err(|_| CLEANUP)?;
            fs::rename(&dir, &trash).map_err(|_| CLEANUP)?;
            sync(base)?;
        }
    }
    clear(&trash).map_err(|_| CLEANUP)?;
    sync(base)?;
    disk(fs::remove_file(journal))?;
    sync(base)
}

mod import;
mod plan;
mod retention;
#[cfg(test)]
mod retention_tests;
use super::*;
use json::object;
use std::{collections::BTreeMap, process::Command, sync::Mutex};
const SHARDS: [&str; 2] = ["Master", "Caves"];
const BAD: &str = "备份损坏或校验失败，未替换存档";
const BUSY: &str = "正在处理存档，请稍后再试";
const MAX_BACKUPS: usize = 500;
const FULL: &str = "已满 500 份，请先下载并清理旧备份，为新备份或保护备份留出位置";
static JOBS: Mutex<BTreeMap<u16, (&'static str, &'static str, bool)>> = Mutex::new(BTreeMap::new());

fn valid(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}
fn pending_upload(root: &Path, key: &str) -> Result<PathBuf> {
    let dir = root.parent().ok_or(IO)?.join("archive-inbox");
    let path = dir.join(key);
    if !valid(key)
        || !folder(&dir)?
        || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.nlink() == 1)
    {
        return Err("上传文件不存在，请重新选择");
    }
    Ok(path)
}

// Only an unclaimed ticket may be discarded. Rename before handing it to
// the worker, keeping it inside the inbox quota and crash-expiry sweep.
struct ClaimedUpload(PathBuf);
impl ClaimedUpload {
    fn take(root: &Path, key: &str) -> Result<Self> {
        let pending = pending_upload(root, key)?;
        let claimed = pending.with_file_name(format!(".import-{}", generation()?));
        disk(fs::rename(pending, &claimed))?;
        Ok(Self(claimed))
    }
}
impl Drop for ClaimedUpload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn folder(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(IO),
    }
}
fn inspect(p: &Path, depth: usize) -> Result<bool> {
    if depth > 48 {
        return Err(IO);
    }
    let mut any = false;
    for entry in disk(fs::read_dir(p))? {
        let entry = disk(entry)?;
        let kind = disk(entry.file_type())?;
        if kind.is_dir() {
            any |= inspect(&entry.path(), depth + 1)?
        } else if kind.is_file() && disk(entry.metadata())?.nlink() == 1 {
            any = true
        } else {
            return Err("存档包含链接或特殊文件，已中止");
        }
    }
    Ok(any)
}
fn saves(world: &Path) -> Result<Vec<String>> {
    let mut paths = vec![];
    if folder(world)? {
        for name in SHARDS {
            let shard = world.join(name);
            let save = shard.join("save");
            if folder(&shard)? && folder(&save)? && inspect(&save, 0)? {
                paths.push(format!("{name}/save"));
            }
        }
    }
    Ok(paths)
}
fn command(tool: &str, cwd: &Path) -> Command {
    let mut c = Command::new(tool);
    c.current_dir(cwd).env_clear().env("PATH", "/usr/bin:/bin");
    c
}
fn digest(dir: &Path) -> Result<String> {
    let out = disk(command("sha256sum", dir).arg("world.tar.gz").output())?;
    if !out.status.success() {
        return Err(BAD);
    }
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .filter(|s| s.len() == 64)
        .map(str::to_owned)
        .ok_or(BAD)
}
fn sync(dir: &Path) -> Result<()> {
    disk(fs::File::open(dir).and_then(|f| f.sync_all()))
}
fn replace_file(base: &Path, name: &str, temp: &str, data: &str) -> Result<()> {
    let pending = base.join(temp);
    if pending.is_file() && !pending.is_symlink() {
        disk(fs::remove_file(&pending))?
    }
    write(pending.clone(), data)?;
    disk(fs::rename(pending, base.join(name)))?;
    sync(base)
}
pub(super) fn ensure_deletable(base: &Path) -> Result<()> {
    if !folder(base)? {
        return Ok(());
    }
    for ent in disk(fs::read_dir(base))? {
        let ent = disk(ent)?;
        if valid(&ent.file_name().to_string_lossy()) {
            if !folder(&ent.path())? {
                return Err(BAD);
            }
            if retention::locked(&ent.path())? {
                return Err("房间含锁定备份，请在存档管理中解锁后再删除房间");
            }
        }
    }
    Ok(())
}
fn clear(p: &Path) -> Result<()> {
    if folder(p)? {
        disk(fs::remove_dir_all(p))?
    }
    Ok(())
}
#[cfg(test)]
fn create(base: &Path, world: &Path, auto: bool) -> Result<()> {
    create_kind(base, world, if auto { "protect" } else { "manual" })
}
fn create_kind(base: &Path, world: &Path, kind: &str) -> Result<()> {
    publish(base, world, kind, None, || Ok(())).map(drop)
}
fn publish(
    base: &Path,
    world: &Path,
    kind: &str,
    preserve: Option<&str>,
    check: impl FnOnce() -> Result<()>,
) -> Result<String> {
    retention::resume(base)?;
    let auto = kind == "protect";
    let before = plan::fingerprint(world)?;
    let paths = saves(world)?;
    if paths.is_empty() {
        return if auto {
            Ok(String::new())
        } else {
            Err("尚无存档，请先进入世界并正常保存后停服")
        };
    }
    if kind == "scheduled" && !paths.iter().any(|p| p == "Master/save") {
        return Err("未找到地面存档，已保留原备份，请检查世界文件");
    }
    let rotation = retention::rotation(base, kind, preserve)?;
    let stage = base.join(".writing");
    clear(&stage)?;
    private_dir(&stage)?;
    let file = stage.join("world.tar.gz");
    let output = disk(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file),
    )?;
    if !disk(
        command("tar", world)
            .arg("-czf")
            .arg("-")
            .args(&paths)
            .stdout(output)
            .status(),
    )?
    .success()
    {
        return Err("压缩失败，请检查 tar、gzip 和磁盘空间");
    }
    sync(&file)?;
    if before != plan::fingerprint(world)? {
        return Err("检测到游戏写档，本次备份已取消，请稍后重试");
    }
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| IO)?
        .as_secs();
    let key = generation()?;
    let issue = if kind == "scheduled" || !rotation.is_empty() {
        import::check_replacement(&file)?
    } else {
        match import::check_export(&file) {
            Err(e) if e == IO || e == BAD => return Err(e),
            Err(reason) => reason,
            Ok(()) => "",
        }
    };
    let info = object! {id:key.as_str(),at:at,auto:auto,kind:kind,master:paths.iter().any(|s|s.starts_with("Master")),caves:paths.iter().any(|s|s.starts_with("Caves")),bytes:disk(file.metadata())?.len(),sha256:digest(&stage)?,importIssue:issue,fingerprint:format!("{before:016x}")};
    write(stage.join("info"), &info.dump())?;
    sync(&stage)?;
    check()?;
    retention::stage(base, &info, &rotation)?;
    disk(fs::rename(stage, base.join(&key)))?;
    sync(base)?;
    retention::resume(base)?;
    Ok(key)
}
fn info(base: &Path, key: &str) -> Result<json::JsonValue> {
    let dir = base.join(key);
    if !valid(key)
        || !folder(&dir)?
        || !disk(fs::symlink_metadata(dir.join("world.tar.gz")))?.is_file()
    {
        return Err(BAD);
    }
    let data = json::parse(&read(dir.join("info"))?).map_err(|_| BAD)?;
    if data["id"] != key {
        return Err(BAD);
    }
    Ok(data)
}

// Check older packages on demand, outside the list/dispatcher path. Read
// access and local restores remain available without a metadata upgrade.
fn check_old(base: &Path, key: &str) -> Result<()> {
    let mut data = info(base, key)?;
    let dir = base.join(key);
    let damaged = digest(&dir)? != data["sha256"].as_str().ok_or(BAD)?;
    let issue = if damaged {
        "备份文件校验值不符，请勿恢复"
    } else {
        import::check_export(&dir.join("world.tar.gz"))
            .err()
            .unwrap_or("")
    };
    data["importIssue"] = issue.into();
    data["damaged"] = damaged.into();
    replace_file(&dir, "info", ".info-check", &data.dump())?;
    if damaged {
        Err(BAD)
    } else {
        Ok(())
    }
}

// A directory rename commits the pair. Until then old directories win, even after daemon restart.
fn rollback(base: &Path, world: &Path) -> Result<()> {
    let tx = base.join(".restore");
    if !folder(&tx)? {
        return Ok(());
    }
    for name in SHARDS {
        let old = tx.join(name);
        let shard = world.join(name);
        if !folder(&shard)? {
            if folder(&old)? {
                private_dir(&shard)?
            } else {
                continue;
            }
        }
        let save = shard.join("save");
        if folder(&old)? {
            clear(&save)?;
            disk(fs::rename(old, &save))?;
        } else if tx.join(format!("empty-{name}")).is_file() {
            clear(&save)?
        }
        sync(&shard)?;
    }
    clear(&tx)
}
pub(super) fn recover_world(root: &Path, id: u16) -> Result<()> {
    if busy(id) {
        return Ok(());
    }
    let base = room(root, id).join("backups");
    if !folder(&base)? {
        return Ok(());
    }
    if folder(&base.join(".restore"))? {
        rollback(&base, &world_path(root, id)?)?;
    }
    {
        for p in [".restored", ".unpack", ".writing"] {
            let dir = base.join(p);
            if folder(&dir)? {
                clear(&dir)?
            }
        }
    }
    Ok(())
}
fn sync_tree(dir: &Path) -> Result<()> {
    for ent in disk(fs::read_dir(dir))? {
        let p = disk(ent)?.path();
        if p.is_dir() {
            sync_tree(&p)?
        } else {
            sync(&p)?
        }
    }
    sync(dir)
}
fn restore(base: &Path, world: &Path, key: &str) -> Result<()> {
    let data = info(base, key)?;
    // Avoid a costly unpack when there is no slot for the mandatory
    // protection copy. An empty target still needs no protection backup.
    if let Err(e) = retention::rotation(base, "protect", Some(key)) {
        if e != FULL || !saves(world)?.is_empty() {
            return Err(e);
        }
    }
    let dir = base.join(key);
    if digest(&dir)? != data["sha256"].as_str().ok_or(BAD)? {
        return Err(BAD);
    }
    let stage = base.join(".unpack");
    private_dir(&stage)?;
    let archive = disk(fs::File::open(dir.join("world.tar.gz")))?;
    if !disk(
        command("tar", &stage)
            .arg("-xzf")
            .arg("-")
            .stdin(archive)
            .status(),
    )?
    .success()
    {
        return Err(BAD);
    }
    let paths = saves(&stage)?;
    for path in &paths {
        sync_tree(&stage.join(path))?;
    }
    if paths.is_empty()
        || paths.iter().any(|s| s.starts_with("Master")) != (data["master"] == true)
        || paths.iter().any(|s| s.starts_with("Caves")) != (data["caves"] == true)
    {
        return Err(BAD);
    }
    publish(base, world, "protect", Some(key), || Ok(()))?;
    let tx = base.join(".restore");
    private_dir(&tx)?;
    sync(base)?;
    for name in SHARDS {
        let shard = world.join(name);
        private_dir(&shard)?;
        let save = shard.join("save");
        if folder(&save)? {
            disk(fs::rename(&save, tx.join(name)))?
        } else {
            write(tx.join(format!("empty-{name}")), "")?
        }
        sync(&tx)?;
        let incoming = stage.join(name).join("save");
        if folder(&incoming)? {
            disk(fs::rename(incoming, save))?
        }
        sync(&shard)?;
    }
    disk(fs::rename(tx, base.join(".restored")))?;
    sync(base)
}
pub(super) fn forget(id: u16) {
    JOBS.lock().unwrap().remove(&id);
}
pub(super) fn busy(id: u16) -> bool {
    JOBS.lock()
        .unwrap()
        .get(&id)
        .is_some_and(|v| !v.0.is_empty())
}
pub(super) fn action(root: &Path, input: &str) -> Result<String> {
    let fields = input.split('\n').collect::<Vec<_>>();
    let [id, rev, op, key] = fields.as_slice() else {
        return Err(IO);
    };
    let id = id
        .parse::<u16>()
        .ok()
        .filter(|v| (1..=LIMIT).contains(v))
        .ok_or(IO)?;
    let room = room(root, id);
    let cfg = room.join("config");
    if !folder(&cfg)? || read(cfg.join(".revision"))? != *rev {
        return Err("房间已变化，请刷新");
    }
    if *op == "discard-upload" {
        disk(fs::remove_file(pending_upload(root, key)?))?;
        return Ok(object! {protocol:1,discarded:true}.dump());
    }
    let base = room.join("backups");
    private_dir(&base)?;
    let world = world_path(root, id)?;
    let mut jobs = JOBS.lock().unwrap();
    let (task, message, failed) = jobs.get(&id).copied().unwrap_or_default();
    if *op == "list" {
        let mut items = vec![];
        for ent in disk(fs::read_dir(&base))? {
            let key = disk(ent)?.file_name().to_string_lossy().into_owned();
            if valid(&key) {
                let dir = base.join(&key);
                let mut item = info(&base, &key).unwrap_or_else(|_| object! {id:key,broken:true});
                item["locked"] = (!matches!(folder(&dir), Ok(true))
                    || retention::locked(&dir).unwrap_or(true))
                .into();
                items.push(item);
            }
        }
        items.sort_by_key(|row| std::cmp::Reverse(row["at"].as_u64()));
        let snapshots = if task.is_empty() {
            plan::snapshots(&world).unwrap_or_default()
        } else {
            vec![]
        };
        return Ok(object! {protocol:1,items:items,task:task,message:message,failed:failed,schedule:plan::load(&base),snapshots:snapshots}.dump());
    }
    if !task.is_empty() {
        return Err(BUSY);
    }
    if matches!(*op, "schedule" | "repair") {
        plan::configure(&base, key, *op == "repair")?;
        return Ok(object! {protocol:1,saved:true}.dump());
    }
    if matches!(*op, "lock" | "unlock") && valid(key) {
        retention::set_lock(&base.join(key), *op == "lock")?;
        jobs.remove(&id);
        return Ok(object! {protocol:1,saved:true}.dump());
    }
    let mut source = None;
    let mut upload = None;
    let mut count = 0;
    let task = match *op {
        "create" if key.is_empty() => "备份",
        "restore" if valid(key) => "恢复",
        "check" if valid(key) => "检查导入兼容性",
        "due" if plan::due(&plan::load(&base)) => "定时备份",
        "resume" if key.is_empty() && retention::pending(&base) => "恢复备份轮换",
        "import" => {
            upload = Some(ClaimedUpload::take(root, key)?);
            "导入"
        }
        "migrate" => {
            let (from, backup) = key.split_once(':').ok_or(IO)?;
            let from = from
                .parse::<u16>()
                .ok()
                .filter(|v| *v != id && (1..=LIMIT).contains(v))
                .ok_or(IO)?;
            let src = super::room(root, from).join("backups");
            if !valid(backup) || !folder(&src)? {
                return Err(BAD);
            }
            info(&src, backup)?;
            source = Some((src, backup.to_owned()));
            "迁移"
        }
        "rewind" => {
            count = key
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=10).contains(n))
                .ok_or("仅支持回退 1 至 10 次保存")?;
            if !runtime::can_rewind(id) {
                return Err("请先启动已配置的世界并等待地面控制台就绪后再回档");
            }
            "回档"
        }
        "delete" if valid(key) => {
            let dir = base.join(key);
            if !folder(&dir)? {
                return Err(BAD);
            }
            retention::ensure_unlocked(&dir)?;
            disk(fs::remove_dir_all(dir))?;
            sync(&base)?;
            jobs.remove(&id);
            return Ok(object! {protocol:1,deleted:true}.dump());
        }
        _ => return Err(IO),
    };
    if *op == "restore" {
        if runtime::active(id) {
            return Err("请先正常停止房间");
        }
        private_dir(world.parent().ok_or(IO)?)?;
        private_dir(&world)?;
    }
    let epoch = if matches!(*op, "create" | "due") {
        runtime::backup_epoch(id)?
    } else {
        None
    };
    // The dispatcher returns before the archive worker finishes. Keep the
    // shutdown barrier through rollback, cleanup and final status publication.
    let guard = dst_protocol::archive_guard(root.parent().ok_or(IO)?)
        .map_err(|_| "无法取得存档锁，请检查应用状态和磁盘空间")?;
    let operation = op.to_string();
    let key = key.to_string();
    jobs.insert(id, (task, "", false));
    if std::thread::Builder::new()
        .spawn(move || {
            let _guard = guard;
            let check = || {
                if runtime::backup_epoch(id)? != epoch {
                    return Err("房间运行状态已变化，请稍后重新备份");
                }
                Ok(())
            };
            let mut scheduled = "";
            let result = match operation.as_str() {
                "create" => publish(&base, &world, "manual", None, check).map(drop),
                "due" => plan::run(&base, &world, check).map(|msg| scheduled = msg),
                "resume" => retention::resume(&base),
                "check" => check_old(&base, &key),
                "restore" => restore(&base, &world, &key),
                "rewind" => plan::rewind(&base, &world, id, count),
                "import" => upload
                    .as_ref()
                    .ok_or(IO)
                    .and_then(|p| import::import(&base, &p.0)),
                "migrate" => source
                    .as_ref()
                    .ok_or(IO)
                    .and_then(|(src, id)| import::migrate(&base, src, id)),
                _ => Err(IO),
            };
            drop(upload);
            let _ = clear(&base.join(".writing"));
            let cleanup = rollback(&base, &world)
                .and_then(|_| clear(&base.join(".restored")))
                .and_then(|_| clear(&base.join(".unpack")));
            let failed = result.is_err() || cleanup.is_err();
            let status = match cleanup {
                Err(_) => "清理或回滚未完成，请检查磁盘并刷新",
                Ok(()) => result.err().unwrap_or(match operation.as_str() {
                    "restore" => "恢复完成，请核对模组后再启动",
                    "check" => "已检查，请查看备份记录中的导入状态",
                    "import" => "已导入为本地备份，尚未替换当前世界",
                    "migrate" => "已复制为本地备份，尚未替换当前世界",
                    "rewind" => "回档指令已写入地面控制台，请进游戏核对进度",
                    "due" => scheduled,
                    "resume" => "备份轮换已恢复",
                    _ => "备份完成",
                }),
            };
            JOBS.lock().unwrap().insert(id, ("", status, failed));
        })
        .is_err()
    {
        jobs.remove(&id);
        return Err(IO);
    }
    Ok(object! {protocol:1,task:task}.dump())
}
pub(super) fn tick(root: &Path, blocked: &Blocked) {
    plan::tick(root, blocked)
}
#[test]
fn discard_only_unclaimed_archive_tickets() {
    let root = std::env::temp_dir().join(generation().unwrap());
    let rooms = root.join("rooms");
    let config = room(&rooms, 1).join("config");
    let inbox = root.join("archive-inbox");
    private_dir(&config).unwrap();
    private_dir(&inbox).unwrap();
    write(config.join(".revision"), "rev").unwrap();
    let ticket = generation().unwrap();
    let file = inbox.join(&ticket);
    write(file.clone(), "zip").unwrap();
    let discard = |key: &str| action(&rooms, &format!("1\nrev\ndiscard-upload\n{key}"));
    assert!(discard("../rooms").is_err());
    assert!(action(&rooms, &format!("1\nold\ndiscard-upload\n{ticket}")).is_err());
    discard(&ticket).unwrap();
    assert!(!file.exists());
    write(file.clone(), "archive").unwrap();
    let claimed = ClaimedUpload::take(&rooms, &ticket).unwrap();
    assert!(discard(&ticket).is_err());
    assert!(ClaimedUpload::take(&rooms, &ticket).is_err());
    symlink(&claimed.0, &file).unwrap();
    assert!(discard(&ticket).is_err());
    assert_eq!(read(claimed.0.clone()).unwrap(), "archive");
    let path = claimed.0.clone();
    drop(claimed);
    assert!(!path.exists());
    clear(&root).unwrap();
}
#[test]
fn archive_round_trip_and_interruption() {
    let root = std::env::temp_dir().join(generation().unwrap());
    let world = root.join("world");
    let base = root.join("backups");
    private_dir(&base).unwrap();
    for name in SHARDS {
        let dir = world.join(name).join("save/session");
        private_dir(&dir).unwrap();
        write(dir.join("day"), name).unwrap();
    }
    write(world.join("cluster_token.txt"), "private").unwrap();
    create(&base, &world, false).unwrap();
    let key = fs::read_dir(&base)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name()
        .to_string_lossy()
        .into_owned();
    assert!(!valid("../bad"));
    let file = base.join(&key).join("world.tar.gz");
    let list = command("tar", &base)
        .arg("-tzf")
        .arg(&file)
        .output()
        .unwrap();
    assert!(list.status.success());
    assert!(!String::from_utf8_lossy(&list.stdout).contains("token"));
    let day = world.join("Master/save/session/day");
    fs::write(&day, "new").unwrap();
    clear(&world.join("Caves/save")).unwrap();
    restore(&base, &world, &key).unwrap();
    assert_eq!(read(day.clone()).unwrap(), "Master");
    assert_eq!(read(world.join("Caves/save/session/day")).unwrap(), "Caves");
    clear(&base.join(".restored")).unwrap();
    clear(&base.join(".unpack")).unwrap();
    assert_eq!(fs::read_dir(&base).unwrap().count(), 2);
    fs::write(file, "damaged").unwrap();
    assert!(restore(&base, &world, &key).is_err());
    let tx = base.join(".restore");
    private_dir(&tx).unwrap();
    fs::rename(world.join("Master/save"), tx.join("Master")).unwrap();
    private_dir(&world.join("Master/save")).unwrap();
    rollback(&base, &world).unwrap();
    assert_eq!(read(day.clone()).unwrap(), "Master");
    symlink(
        world.join("cluster_token.txt"),
        world.join("Master/save/link"),
    )
    .unwrap();
    assert!(create(&base, &world, false).is_err());
    clear(&root).unwrap();
}

#[test]
fn archive_commands() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let cfg = room(&root, 31).join("config");
    private_dir(&cfg).unwrap();
    write(cfg.join(".revision"), "rev").unwrap();
    let save = world_path(&root, 31).unwrap().join("Master/save");
    private_dir(&save).unwrap();
    write(save.join("data"), "old").unwrap();
    assert!(action(&root, "31\nstale\ncreate\n").is_err());
    assert!(action(&root, "31\nrev\ndelete\n../bad").is_err());
    let send = |op: &str, key: &str| {
        let msg = format!("archive\n31\nrev\n{op}\n{key}");
        let answer = handle(&root, Some(&msg)).unwrap();
        assert!(answer.starts_with("{\"protocol\":1,"));
        for _ in 0..1000 {
            if !busy(31) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("archive timeout")
    };
    // Simulate the shutdown script after draining all active workers.
    let exclusive = fs::File::create(base.join("archive.lock")).unwrap();
    exclusive.try_lock().unwrap();
    assert!(action(&root, "31\nrev\ncreate\n").is_err());
    assert!(!busy(31));
    drop(exclusive);
    send("create", "");
    let list = || json::parse(&action(&root, "31\nrev\nlist\n").unwrap()).unwrap();
    let data = list();
    let id = data["items"][0]["id"].as_str().unwrap();
    assert_eq!(
        data["items"][0]["importIssue"],
        "地面缺少有效索引或数字快照"
    );
    // Older metadata is readable and can be checked without replacing the
    // archive or touching live progress.
    let record = room(&root, 31).join("backups").join(id).join("info");
    let mut old = data["items"][0].clone();
    old.remove("importIssue");
    fs::write(record, old.dump()).unwrap();
    assert!(list()["items"][0]["importIssue"].is_null());
    send("check", id);
    assert_eq!(
        list()["items"][0]["importIssue"],
        "地面缺少有效索引或数字快照"
    );
    fs::write(save.join("data"), "new").unwrap();
    send("restore", id);
    assert_eq!(read(save.join("data")).unwrap(), "old");
    assert_eq!(list()["items"].len(), 2);
    send("delete", id);
    assert_eq!(list()["items"].len(), 1);
    forget(31);
    clear(&base).unwrap();
}

#[cfg(test)]
mod transfer_tests {
    use super::*;
    fn configure(base: &Path, key: &str) -> Result<()> {
        let current = plan::load(base);
        plan::configure(base, &format!("{key}:{}", current["rev"]), false)
    }
    fn zip_fixture(file: &Path, names: &[&str]) {
        let mut z = zip::ZipWriter::new(fs::File::create(file).unwrap());
        for name in names {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
    }
    #[test]
    fn exported_package_matches_external_checks() {
        let root = std::env::temp_dir().join(generation().unwrap());
        let world = root.join("world");
        let imported = root.join("imported");
        let master = world.join("Master/save/session/ABC");
        let caves = world.join("Caves/save");
        for p in [&master, &caves, &imported] {
            private_dir(p).unwrap();
        }
        write(master.join("000002"), "data").unwrap();
        write(caves.join("shardindex"), "").unwrap();
        for valid in [false, true] {
            let base = root.join(if valid { "complete" } else { "partial" });
            private_dir(&base).unwrap();
            if valid {
                fs::write(caves.join("shardindex"), "index").unwrap();
            }
            create(&base, &world, false).unwrap();
            let id = fs::read_dir(&base)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .file_name()
                .into_string()
                .unwrap();
            let data = info(&base, &id).unwrap();
            let file = base.join(&id).join("world.tar.gz");
            assert!(file.is_file());
            let result = import::import(&imported, &file);
            let expected = if valid {
                ""
            } else {
                "洞穴缺少有效索引或数字快照"
            };
            assert_eq!(data["importIssue"], expected);
            assert_eq!(result.err().unwrap_or(""), expected);
            if valid {
                assert_eq!(
                    read(imported.join(".unpack/Caves/save/shardindex")).unwrap(),
                    "index"
                );
                assert_eq!(
                    read(imported.join(".unpack/Master/save/session/ABC/000002")).unwrap(),
                    "data"
                );
                // A sparse extension crosses the upload boundary without
                // allocating 512 MiB in the memory-backed test filesystem.
                fs::OpenOptions::new()
                    .write(true)
                    .open(&file)
                    .unwrap()
                    .set_len(512 * 1024 * 1024 + 1)
                    .unwrap();
                assert_eq!(
                    import::check_export(&file),
                    Err("压缩包超过 512 MiB 上传上限")
                );
                assert_eq!(
                    import::import(&imported, &file),
                    Err("压缩包超过 512 MiB 上传上限")
                );
            }
            clear(&imported.join(".unpack")).unwrap();
        }
        clear(&root).unwrap();
    }
    #[test]
    fn full_room_rotates_only_after_verified_publication() {
        let root = std::env::temp_dir().join(generation().unwrap());
        let world = root.join("world");
        let base = root.join("archive");
        private_dir(&base).unwrap();
        private_dir(&world.join("Master/save")).unwrap();
        write(world.join("Master/save/shardindex"), "test").unwrap();
        configure(&base, "1:1").unwrap();
        for i in 1..=MAX_BACKUPS {
            let id = format!("{i:032x}");
            let path = base.join(&id);
            private_dir(&path).unwrap();
            fs::write(path.join("world.tar.gz"), "old").unwrap();
            fs::write(path.join("info"), object! {id:id,kind:"manual"}.dump()).unwrap();
        }
        assert!(plan::run(&base, &world, || Ok(()))
            .unwrap_err()
            .contains("没有可轮换"));
        let first = format!("{:032x}", 1);
        // Keep the previously published item even if its clock is ahead of
        // the incoming one. Only remove it on successful rotation.
        fs::write(
            base.join(&first).join("info"),
            object! {id:first.as_str(),kind:"scheduled",at:9999999999u64}.dump(),
        )
        .unwrap();
        assert_eq!(create(&base, &world, false), Err(FULL));
        assert_eq!(create(&base, &world, true), Err(FULL));
        assert_eq!(
            plan::run(&base, &world, || Err("测试发布中止")),
            Err("测试发布中止")
        );
        assert_eq!(read(base.join(&first).join("world.tar.gz")).unwrap(), "old");
        plan::run(&base, &world, || Ok(())).unwrap();
        assert!(!base.join(first).exists());
        let items = fs::read_dir(&base)
            .unwrap()
            .filter_map(|e| info(&base, &e.unwrap().file_name().to_string_lossy()).ok())
            .collect::<Vec<_>>();
        assert_eq!(items.len(), MAX_BACKUPS);
        assert_eq!(
            items.iter().filter(|v| v["kind"] == "manual").count(),
            MAX_BACKUPS - 1
        );
        assert_eq!(items.iter().filter(|v| v["kind"] == "scheduled").count(), 1);
        // The total quota is still enforced if configured retention exceeds
        // the number of slots left by non-scheduled records.
        configure(&base, "1:7").unwrap();
        plan::run(&base, &world, || Ok(())).unwrap();
        assert_eq!(
            retention::rotation(&base, "scheduled", None).unwrap().len(),
            1
        );
        clear(&root).unwrap();
    }
    #[test]
    fn zip_import_migrate_and_restore() {
        let root = std::env::temp_dir().join(generation().unwrap());
        let from = root.join("from");
        let to = root.join("to");
        let world = root.join("world");
        for p in [&from, &to, &world] {
            private_dir(p).unwrap()
        }
        let input = root.join("world.zip");
        zip_fixture(
            &input,
            &[
                "Cluster_1/Master/save/session/ABCD/0000000002",
                "Cluster_1/Master/save/session/ABCD/0000000001",
                "Cluster_1/Caves/save/shardindex",
                "Cluster_1/cluster_token.txt",
                "Cluster_1/Master/modoverrides.lua",
            ],
        );
        import::import(&from, &input).unwrap();
        assert!(!from.join(".unpack/cluster_token.txt").exists());
        assert!(!from.join(".unpack/Master/modoverrides.lua").exists());
        clear(&from.join(".unpack")).unwrap();
        let id = |p: &Path| {
            fs::read_dir(p)
                .unwrap()
                .find_map(|e| {
                    let v = e.unwrap().file_name().to_string_lossy().into_owned();
                    valid(&v).then_some(v)
                })
                .unwrap()
        };
        let key = id(&from);
        assert_eq!(info(&from, &key).unwrap()["kind"], "import");
        import::migrate(&to, &from, &key).unwrap();
        clear(&to.join(".unpack")).unwrap();
        assert_eq!(info(&to, &id(&to)).unwrap()["kind"], "migration");
        restore(&to, &world, &id(&to)).unwrap();
        assert_eq!(read(world.join("Caves/save/shardindex")).unwrap(), "x");
        assert_eq!(plan::snapshots(&world).unwrap()[0]["number"], "0000000002");
        assert!(from.join(key).is_dir());
        assert!(runtime::rewind(29, 0).is_err());
        assert!(runtime::rewind(29, 11).is_err());
        assert!(runtime::rewind(29, 1).is_err());
        clear(&root).unwrap()
    }
    #[test]
    fn reject_bad_uploads() {
        let root = std::env::temp_dir().join(generation().unwrap());
        private_dir(&root).unwrap();
        let file = root.join("upload.zip");
        for names in [
            vec!["Master/save/../../escaped"],
            vec!["Master/save/data"],
            vec!["cluster_token.txt"],
            vec!["A/Master/save/shardindex", "B/Caves/save/shardindex"],
        ] {
            zip_fixture(&file, &names);
            assert!(import::import(&root, &file).is_err());
            assert!(!root.join(".unpack/escaped").exists());
            clear(&root.join(".unpack")).unwrap()
        }
        clear(&root).unwrap()
    }
    #[test]
    fn scheduled_retention() {
        let root = std::env::temp_dir().join(generation().unwrap());
        let world = root.join("world");
        let base = root.join("archive");
        private_dir(&base).unwrap();
        private_dir(&world.join("Master/save")).unwrap();
        write(world.join("Master/save/shardindex"), "test").unwrap();
        configure(&base, "1:1").unwrap();
        assert!(!plan::due(&plan::load(&base)));
        assert!(configure(&base, "1:0").is_err());
        create(&base, &world, false).unwrap();
        create(&base, &world, true).unwrap();
        plan::run(&base, &world, || Ok(())).unwrap();
        plan::run(&base, &world, || Ok(())).unwrap();
        let mut kinds: Vec<_> = fs::read_dir(&base)
            .unwrap()
            .filter_map(|e| info(&base, &e.unwrap().file_name().to_string_lossy()).ok())
            .map(|v| v["kind"].to_string())
            .collect();
        kinds.sort();
        assert_eq!(kinds, ["manual", "protect", "scheduled"]);
        let cfg = plan::load(&base);
        assert_eq!(
            cfg["next"].as_u64().unwrap() - cfg["last"].as_u64().unwrap(),
            3600
        );
        configure(&base, "0:1").unwrap();
        assert_eq!(plan::load(&base)["next"], 0);
        clear(&root).unwrap()
    }
}

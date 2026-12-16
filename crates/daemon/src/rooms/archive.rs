use super::*;
use json::object;
use std::{collections::BTreeMap, process::Command, sync::Mutex};
const SHARDS: [&str; 2] = ["Master", "Caves"];
const BAD: &str = "备份损坏或校验失败，未替换存档";
const BUSY: &str = "正在处理存档，请稍后再试";
static JOBS: Mutex<BTreeMap<u16, (&'static str, &'static str)>> = Mutex::new(BTreeMap::new());

fn valid(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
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
fn clear(p: &Path) -> Result<()> {
    if folder(p)? {
        disk(fs::remove_dir_all(p))?
    }
    Ok(())
}
fn create(base: &Path, world: &Path, auto: bool) -> Result<()> {
    let paths = saves(world)?;
    if paths.is_empty() {
        return if auto {
            Ok(())
        } else {
            Err("尚无存档，请先进入世界并正常保存后停服")
        };
    }
    if disk(fs::read_dir(base))?
        .filter(|e| {
            e.as_ref()
                .is_ok_and(|v| valid(&v.file_name().to_string_lossy()))
        })
        .take(500)
        .count()
        >= 500
    {
        return Err("单房间最多保留 500 份备份，请先下载并清理旧备份");
    }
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
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| IO)?
        .as_secs();
    let key = generation()?;
    let info = object! {id:key.as_str(),at:at,auto:auto,master:paths.iter().any(|s|s.starts_with("Master")),caves:paths.iter().any(|s|s.starts_with("Caves")),bytes:disk(file.metadata())?.len(),sha256:digest(&stage)?};
    write(stage.join("info"), &info.dump())?;
    sync(&stage)?;
    disk(fs::rename(stage, base.join(key)))?;
    sync(base)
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
    create(base, world, true)?;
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
    let base = room.join("backups");
    private_dir(&base)?;
    let world = world_path(root, id)?;
    let mut jobs = JOBS.lock().unwrap();
    let (task, message) = jobs.get(&id).copied().unwrap_or_default();
    if *op == "list" {
        let mut items = vec![];
        for ent in disk(fs::read_dir(&base))? {
            let key = disk(ent)?.file_name().to_string_lossy().into_owned();
            if valid(&key) {
                items.push(info(&base, &key).unwrap_or_else(|_| object! {id:key,broken:true}));
            }
        }
        items.sort_by_key(|row| std::cmp::Reverse(row["at"].as_u64()));
        return Ok(object! {protocol:1,items:items,task:task,message:message}.dump());
    }
    if !task.is_empty() {
        return Err(BUSY);
    }
    let task = match *op {
        "create" if key.is_empty() => "备份",
        "restore" if valid(key) => "恢复",
        "delete" if valid(key) => {
            let dir = base.join(key);
            if !folder(&dir)? {
                return Err(BAD);
            }
            disk(fs::remove_dir_all(dir))?;
            jobs.remove(&id);
            return Ok(object! {protocol:1,deleted:true}.dump());
        }
        _ => return Err(IO),
    };
    if runtime::active(id) {
        return Err("请先正常停止房间");
    }
    if !folder(&world)? {
        return Err("尚无存档目录，请先启动房间并保存");
    }
    let key = key.to_string();
    jobs.insert(id, (task, ""));
    if std::thread::Builder::new()
        .spawn(move || {
            let result = if task == "备份" {
                create(&base, &world, false)
            } else {
                restore(&base, &world, &key)
            };
            let _ = clear(&base.join(".writing"));
            let status = match rollback(&base, &world)
                .and_then(|_| clear(&base.join(".restored")))
                .and_then(|_| clear(&base.join(".unpack")))
            {
                Err(_) => "清理或回滚未完成，请检查磁盘并刷新",
                Ok(()) => result.err().unwrap_or(if task == "备份" {
                    "备份完成"
                } else {
                    "恢复完成，请核对模组后再启动"
                }),
            };
            JOBS.lock().unwrap().insert(id, ("", status));
        })
        .is_err()
    {
        jobs.remove(&id);
        return Err(IO);
    }
    Ok(object! {protocol:1,task:task}.dump())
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
    send("create", "");
    let list = || json::parse(&action(&root, "31\nrev\nlist\n").unwrap()).unwrap();
    let data = list();
    let id = data["items"][0]["id"].as_str().unwrap();
    fs::write(save.join("data"), "new").unwrap();
    send("restore", id);
    assert_eq!(read(save.join("data")).unwrap(), "old");
    assert_eq!(list()["items"].len(), 2);
    send("delete", id);
    assert_eq!(list()["items"].len(), 1);
    forget(31);
    clear(&base).unwrap();
}

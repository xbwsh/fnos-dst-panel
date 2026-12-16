//! Shared snapshots of the two override maps, independent of room lifetimes.
use super::*;
use json::{object, JsonValue as J};

const FILE: &str = "world-presets-v1.json";
const TEMP: &str = ".world-presets.pending";
const MAX_COUNT: usize = 64;
const MAX_WORLD: usize = 8192;
// Bound both the file and list response well below the 1 MiB IPC limit.
const MAX_BYTES: usize = MAX_COUNT * (MAX_WORLD + 1024);
const DAMAGED: &str = "世界预设文件损坏或不兼容，已保留原文件，请检查或恢复 world-presets-v1.json";
const CHANGED: &str = "预设已更改或删除，请刷新预设列表后重试";
const DUPLICATE: &str = "已有同名预设，请更换名称或选择覆盖原预设";
const FULL: &str = "最多可保存 64 份世界预设，请先删除不再使用的预设";

fn entry(id: &str, rev: &str, name: &str, m: &str, c: &str) -> Result<J> {
    if ![id, rev]
        .iter()
        .all(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(DAMAGED);
    }
    if name.trim().is_empty()
        || name.trim().chars().count() > 32
        || name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err("预设名称需为 1 至 32 字，不能包含换行或控制字符");
    }
    if m.len() + c.len() > MAX_WORLD {
        return Err("世界预设过大，请减少选项后重试");
    }
    let master = encode(&parse(m, false)?);
    let caves = encode(&parse(c, true)?);
    Ok(object! {id:id, rev:rev, name:name.trim(), worldM:master, worldC:caves})
}

fn load(root: &Path) -> Result<Vec<J>> {
    let path = root.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(m) if m.is_file() && m.nlink() == 1 && m.len() <= MAX_BYTES as u64 => {}
        _ => return Err(DAMAGED),
    }
    let data = json::parse(&disk(fs::read_to_string(path))?).map_err(|_| DAMAGED)?;
    if !data.is_array() || data.len() > MAX_COUNT {
        return Err(DAMAGED);
    }
    // Parse only the five expected fields. Never return arbitrary file
    // contents to the UI or silently replace an unreadable library.
    let mut rows = Vec::new();
    for row in data.members() {
        let field = |k: &str| row[k].as_str().ok_or(DAMAGED);
        let item = entry(
            field("id")?,
            field("rev")?,
            field("name")?,
            field("worldM")?,
            field("worldC")?,
        )
        .map_err(|_| DAMAGED)?;
        if row.len() != 5
            || rows
                .iter()
                .any(|old: &J| old["id"] == item["id"] || old["name"] == item["name"])
        {
            return Err(DAMAGED);
        }
        rows.push(item);
    }
    Ok(rows)
}

fn store(root: &Path, dir: &fs::File, rows: &[J]) -> Result<()> {
    let contents = json::stringify(rows.to_vec());
    if contents.len() > MAX_BYTES {
        return Err(FULL);
    }
    let pending = root.join(TEMP);
    // A crash before rename leaves only an uncommitted temporary file.
    if pending.is_file() && !pending.is_symlink() {
        disk(fs::remove_file(&pending))?;
    }
    write(pending.clone(), &contents)?;
    disk(fs::rename(pending, root.join(FILE)))?;
    dir.sync_all()
        .map_err(|_| "预设已写入但同步失败，请先刷新预设列表核对")
}

pub(in crate::rooms) fn action(root: &Path, args: &str) -> Result<String> {
    private_dir(root)?;
    // Serialize read/check/rename, including submissions from separate tabs.
    let dir = disk(fs::File::open(root))?;
    dir.try_lock().map_err(|_| "预设正在保存，请稍后重试")?;
    let mut rows = load(root)?;
    let fields: Vec<_> = args.split('\n').collect();
    let current = |id: &str, rev: &str| {
        rows.iter()
            .position(|r| r["id"] == id && r["rev"] == rev)
            .ok_or(CHANGED)
    };
    let selected = match fields.as_slice() {
        ["list"] => None,
        ["create", name, m, c] => {
            if rows.len() == MAX_COUNT {
                return Err(FULL);
            }
            Some(entry(&generation()?, &generation()?, name, m, c)?)
        }
        ["update", id, rev, name, m, c] => {
            rows.remove(current(id, rev)?);
            Some(entry(id, &generation()?, name, m, c)?)
        }
        ["delete", id, rev] => {
            rows.remove(current(id, rev)?);
            None
        }
        _ => return Err("世界预设操作或字段无效"),
    };
    if let Some(item) = selected {
        if rows.iter().any(|r| r["name"] == item["name"]) {
            return Err(DUPLICATE);
        }
        rows.insert(0, item);
    }
    if args != "list" {
        store(root, &dir, &rows)?;
    }
    Ok(object! {protocol:1,presets:rows}.dump())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_survive_room_deletion_and_reject_stale_edits() {
        let base = std::env::temp_dir().join(generation().unwrap());
        let rooms = base.join("rooms");
        let call = |s: &str| handle(&rooms, Some(s)).map(|body| json::parse(&body).unwrap());
        assert!(call("preset\nlist").unwrap()["presets"].is_empty());
        let created = call(
            "preset\ncreate\n  联机 \"测试\"  \nworld_size=huge,hunger=default\nearthquakes=never",
        )
        .unwrap();
        let row = &created["presets"][0];
        assert_eq!(row["name"], "联机 \"测试\"");
        assert_eq!(row["worldM"], "hunger=default,world_size=huge");
        assert_eq!(row["worldC"], "earthquakes=never");
        assert!(!room(&rooms, 1).exists());
        let body = format!(
            "world\n{}\n{}\n0\n\n测试\n\nsurvival\n6\nfalse\ntrue\ntrue\nset\npassword\nset\ntoken",
            row["worldM"], row["worldC"]
        );
        let data = call(&body).unwrap();
        let rev = data["rooms"][0]["rev"].as_str().unwrap();
        let first = format!("{}\n{}", row["id"], row["rev"]);
        let updated = call(&format!("preset\nupdate\n{first}\n新版\n\n")).unwrap();
        assert_eq!(updated["presets"][0]["id"], row["id"]);
        assert_ne!(updated["presets"][0]["rev"], row["rev"]);
        assert_eq!(
            call(&format!("preset\nupdate\n{first}\n冲突\n\n")).unwrap_err(),
            CHANGED
        );
        assert_eq!(
            call(&format!("preset\ndelete\n{first}")).unwrap_err(),
            CHANGED
        );
        let cfg = room(&rooms, 1).join("config");
        assert_eq!(read(cfg.join(".revision")).unwrap(), rev);
        assert!(read(cfg.join(".world"))
            .unwrap()
            .contains("world_size=huge"));
        call(&format!("delete\n1\n{rev}\n测试")).unwrap();
        assert_eq!(call("preset\nlist").unwrap(), updated);
        let file = fs::read_to_string(rooms.join(FILE)).unwrap();
        assert!(!file.contains("password") && !file.contains("token"));
        let cleared = call(&format!(
            "preset\ndelete\n{}\n{}",
            row["id"], updated["presets"][0]["rev"]
        ))
        .unwrap();
        assert!(cleared["presets"].is_empty());
        assert_eq!(call("preset\nlist").unwrap(), cleared);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn templates_validate_both_worlds_and_preserve_last_commit() {
        let root = std::env::temp_dir().join(generation().unwrap());
        let call = |s: &str| action(&root, s);
        let first = call("create\n测试\n\n").unwrap();
        for invalid in [
            "create\n    \n\n",
            "create\nbad\tname\n\n",
            "create\n 测试 \n\n",
            "create\nworld\nearthquakes=never\n",
            "create\nworld\n\nhunger=default",
            "create\nworld\nwinter=bad\n",
            "create\nworld\n\n\nextra",
            "create\nworld\nwinter=default,winter=default\n",
            "create\nworld\nwinter=noseason,summer=noseason,spring=noseason,autumn=noseason\n",
        ] {
            assert!(call(invalid).is_err(), "{invalid}");
        }
        assert!(call(&format!("create\n{}\n\n", "界".repeat(33))).is_err());
        assert_eq!(call("list").unwrap(), first);
        let pending = root.join(TEMP);
        fs::create_dir(&pending).unwrap();
        assert!(call("create\n未提交\n\n").is_err());
        assert_eq!(call("list").unwrap(), first);
        fs::remove_dir(&pending).unwrap();
        fs::write(&pending, "partial").unwrap();
        let dir = fs::File::open(&root).unwrap();
        dir.try_lock().unwrap();
        assert!(call("create\n并发\n\n").is_err());
        drop(dir);
        for i in 1..MAX_COUNT {
            call(&format!("create\n预设{i}\n\n")).unwrap();
        }
        assert_eq!(call("create\n满额\n\n"), Err(FULL));
        fs::write(root.join(FILE), "[").unwrap();
        assert_eq!(call("create\n失败\n\n"), Err(DAMAGED));
        assert_eq!(fs::read_to_string(root.join(FILE)).unwrap(), "[");
        fs::remove_dir_all(root).unwrap();
    }
}

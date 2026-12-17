//! Only the daemon writes managed room templates. No world saves live in config/.
use dst_dst::quote;
mod archive;
mod bench;
mod mods;
mod runtime;
mod world;
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{symlink, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

const LIMIT: u16 = 32;
const IO: &str = "无法读写房间配置，请检查应用数据目录和可用空间";
type Result<T> = std::result::Result<T, &'static str>;
// Commands may include validated Workshop IDs in their error messages.
type ActionResult<T> = std::result::Result<T, String>;
type Blocked = std::collections::BTreeMap<u16, &'static str>;
fn disk<T>(v: io::Result<T>) -> Result<T> {
    v.map_err(|_| IO)
}
fn private_dir(path: &Path) -> Result<()> {
    disk(fs::create_dir_all(path))?;
    if path.is_symlink() {
        return Err(IO);
    }
    disk(fs::set_permissions(path, fs::Permissions::from_mode(0o700)))
}
fn write(p: PathBuf, s: &str) -> Result<()> {
    let mut f = disk(
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(p),
    )?;
    disk(f.write_all(s.as_bytes()))?;
    disk(f.sync_all())
}
fn read(p: PathBuf) -> Result<String> {
    if p.is_symlink() || disk(p.metadata())?.len() > 16384 {
        return Err(IO);
    }
    disk(fs::read_to_string(p))
}
fn room(root: &Path, id: u16) -> PathBuf {
    root.join(format!("room-{id:03}"))
}
fn generation() -> Result<String> {
    let mut b = [0; 16];
    disk(fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)))?;
    Ok(format!("{:032x}", u128::from_ne_bytes(b)))
}
fn field<'a>(ini: &'a str, key: &str) -> Result<&'a str> {
    ini.lines()
        .filter_map(|l| l.split_once('='))
        .find_map(|(k, v)| (k.trim() == key).then(|| v.trim()))
        .ok_or("房间配置不完整")
}
fn boolean(s: &str) -> Result<bool> {
    s.parse().map_err(|_| "开关值错误")
}
fn secret(action: &str, new: &str, old: &str) -> Result<String> {
    match (action, new.is_empty()) {
        ("keep", true) => Ok(old.into()),
        ("clear", true) => Ok(String::new()),
        ("set", false) => Ok(new.into()),
        _ => Err("请检查密码或令牌的修改方式"),
    }
}
fn game_port(id: u16) -> u16 {
    10999 + (id - 1) * 2
}
#[test]
fn separate_rooms_and_clear_credentials() {
    let root = std::env::temp_dir().join(generation().unwrap());
    let new = [
        "0", "", "测试", "", "survival", "6", "false", "true", "true", "set", "abc", "set", "xyz",
    ]
    .join("\n");
    assert!(handle(&root, Some(&new.replace("测试", " "))).is_err());
    assert!(handle(&root, Some(&new.replace('6', "7"))).is_err());
    handle(&root, Some(&new)).unwrap();
    assert!(handle(&root, Some(&new))
        .unwrap()
        .contains("\"port\":11001"));
    let dir = room(&root, 1).join("config");
    assert_eq!(
        fs::metadata(dir.join("cluster.ini"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let rev = read(dir.join(".revision")).unwrap();
    let query = format!("password\n1\n{rev}");
    assert_eq!(
        handle(&root, Some(&query)).unwrap(),
        r#"{"protocol":1,"password":"abc"}"#
    );
    assert!(handle(&root, Some("password\n2\nbad")).is_err());
    assert!(!handle(&root, None).unwrap().contains("\"password\":"));
    let edit = [
        "1", &rev, "测试", "", "survival", "6", "false", "true", "true", "clear", "", "clear", "",
    ]
    .join("\n");
    handle(&root, Some(&edit)).unwrap();
    assert!(handle(&root, Some(&query)).is_err());
    assert!(!dir.join("cluster_token.txt").exists());
    assert_eq!(
        field(&read(dir.join("cluster.ini")).unwrap(), "cluster_password").unwrap(),
        ""
    );
    assert!(room(&root, 2).join("config/cluster_token.txt").exists());
    fs::remove_dir_all(root).unwrap();
}
fn revision(cfg: &Path) -> Result<String> {
    let rev = read(cfg.join(".revision"))?;
    if rev.len() != 32 || !rev.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err("房间版本记录损坏，请检查房间配置");
    }
    Ok(rev)
}
fn summary(root: &Path, id: u16) -> Result<Option<String>> {
    let p = room(root, id).join("config");
    if !disk(p.try_exists())? {
        return Ok(None);
    }
    if p.is_symlink() {
        return Err(IO);
    }
    let ini = read(p.join("cluster.ini"))?;
    let value = |k| field(&ini, k);
    let shared = uses_global(&p)?;
    let token = if shared {
        !global_rev(root)?.is_empty()
    } else {
        p.join("cluster_token.txt").is_file()
    };
    Ok(Some(format!(
        r#"{{"id":{},"rev":{},"name":{},"desc":{},"mode":{},"players":{},"pvp":{},"pause":{},"caves":{},"locked":{},"token":{},"shared":{},"port":{},"auto":{},"jit":{},"starvejit":{},"fallback":{},{},{},{}}}"#,
        id,
        quote(&revision(&p)?),
        quote(value("cluster_name")?),
        quote(value("cluster_description")?),
        quote(value("game_mode")?),
        value("max_players")?.parse::<u8>().map_err(|_| IO)?,
        boolean(value("pvp")?)?,
        boolean(value("pause_when_empty")?)?,
        boolean(value("shard_enabled")?)?,
        !value("cluster_password")?.is_empty(),
        token,
        shared,
        game_port(id),
        p.join(".auto").is_file(),
        p.join(".jit").is_file(),
        starvejit(&p),
        !p.join(".strict").is_file(),
        mods::summary(&p)?,
        runtime::overview(id, &p),
        world::summary(root, id, &p)?
    )))
}
fn room_issue(root: &Path, id: u16, message: &'static str) -> String {
    let phase = runtime::status(id);
    let active = !matches!(phase, "" | "failed");
    let mut issue = json::object! {id:id,message:message,active:active,phase:phase};
    let dir = room(root, id);
    let cfg = dir.join("config");
    if active && !dir.is_symlink() && !cfg.is_symlink() {
        if let Ok(rev) = revision(&cfg) {
            issue["rev"] = rev.into();
        }
    }
    issue.dump()
}
fn world_path(root: &Path, id: u16) -> Result<PathBuf> {
    let worlds = root.parent().ok_or(IO)?.join("worlds");
    if worlds.is_symlink() {
        return Err(IO);
    }
    Ok(room(&worlds, id))
}
fn discarded(root: &Path, id: u16) -> PathBuf {
    root.join(format!(".deleting-{id:03}"))
}
fn next_slot(root: &Path, blocked: &Blocked) -> Option<u16> {
    (1..=LIMIT).find(|&id| {
        let dir = room(root, id);
        let Ok(world) = world_path(root, id) else {
            return false;
        };
        !blocked.contains_key(&id)
            && matches!(dir.join("config").try_exists(), Ok(false))
            && !dir.join("config").is_symlink()
            && !world.is_symlink()
            && matches!(world.try_exists(), Ok(false))
            && !discarded(root, id).exists()
    })
}
fn delete_room(root: &Path, input: &str) -> Result<()> {
    let fields: Vec<_> = input.split('\n').collect();
    let ["delete", id, rev, name] = fields.as_slice() else {
        return Err("删除确认不完整");
    };
    let id = id
        .parse::<u16>()
        .ok()
        .filter(|id| (1..=LIMIT).contains(id))
        .ok_or("房间编号无效")?;
    if archive::busy(id) {
        return Err("存档任务尚未完成");
    }
    if runtime::active(id) {
        return Err("请先停止房间再删除");
    }
    let dir = room(root, id);
    let cfg = dir.join("config");
    if cfg.is_symlink() || read(cfg.join(".revision"))? != *rev {
        return Err("房间已变化，请刷新后再删除");
    }
    if field(&read(cfg.join("cluster.ini"))?, "cluster_name")? != *name {
        return Err("房间名称不一致");
    }
    archive::ensure_deletable(&dir.join("backups"))?;
    let world = world_path(root, id)?;
    let dest = discarded(root, id);
    if world.is_symlink() || dest.is_symlink() || disk(dest.try_exists())? {
        return Err(IO);
    }
    // Stage the world first. The room rename commits the deletion.
    let staged = dir.join(".removed-world");
    let has_world = disk(world.try_exists())?;
    if has_world {
        if !world.is_dir() {
            return Err(IO);
        }
        disk(fs::rename(&world, &staged))?;
    }
    if fs::rename(&dir, &dest).is_err() {
        if has_world {
            disk(fs::rename(staged, world))?;
        }
        return Err(IO);
    }
    runtime::forget(id);
    runtime::forget_journal(&dir.join("config"));
    archive::forget(id);
    // Renaming committed the deletion. Failed cleanup will be retried by recovery.
    let _ = fs::remove_dir_all(dest);
    Ok(())
}
fn recover(root: &Path) -> Result<Blocked> {
    private_dir(root)?;
    let mut blocked = Blocked::new();
    for id in 1..=LIMIT {
        if let Err(reason) = recover_slot(root, id) {
            blocked.insert(id, reason);
        }
    }
    Ok(blocked)
}
// A queue tick bypasses handle(). Recover and inspect both shards again on
// the same dispatcher as room edits, immediately before a library mutation.
pub(crate) fn workshop_references(base: &Path) -> Result<std::collections::BTreeSet<String>> {
    let root = base.join("rooms");
    if !recover(&root)?.is_empty() {
        return Err("部分房间尚未恢复，无法核对模组引用");
    }
    mods::references(&root)
}
fn recover_slot(root: &Path, id: u16) -> Result<()> {
    let p = room(root, id);
    let dest = discarded(root, id);
    if dest.is_symlink() {
        return Err(IO);
    }
    if disk(dest.try_exists())? {
        fs::remove_dir_all(dest).map_err(|_| "房间已移除，清理未完成，刷新时将重试")?;
    }
    if p.is_symlink() {
        return Err(IO);
    }
    if !disk(p.try_exists())? {
        return Ok(());
    }
    let old = p.join(".old");
    let current = p.join("config");
    if !p.is_dir()
        || current.is_symlink()
        || old.is_symlink()
        || p.join(".pending").is_symlink()
        || disk(current.try_exists())? && !current.is_dir()
    {
        return Err(IO);
    }
    // An incomplete create may only leave .pending. Never reclaim a slot
    // holding archives, plans or other state from a missing room.
    if !disk(current.try_exists())? && !old.is_dir() {
        for item in disk(fs::read_dir(&p))? {
            if disk(item)?.file_name() != ".pending" {
                return Err("房间配置缺失，但仍有备份或其他数据，已保留该编号，请先恢复或迁出数据");
            }
        }
    }
    archive::recover_world(root, id)?;
    let staged = p.join(".removed-world");
    if staged.is_symlink() {
        return Err(IO);
    }
    if staged.is_dir() {
        let world = world_path(root, id)?;
        if world.is_symlink() || disk(world.try_exists())? {
            return Err(IO);
        }
        disk(fs::rename(staged, world))?;
    }
    if old.is_dir() && !disk(current.try_exists())? {
        disk(fs::rename(&old, &current))?
    }
    for tmp in [old, p.join(".pending")] {
        if tmp.is_dir() {
            disk(fs::remove_dir_all(tmp))?
        }
    }
    Ok(())
}
fn shard(dir: &Path, id: u16, cave: bool) -> Result<()> {
    let name = if cave { "Caves" } else { "Master" };
    let path = dir.join(name);
    private_dir(&path)?;
    let port = game_port(id) + u16::from(cave);
    let steam = 27016 + 2 * (port - 10999);
    write(path.join("server.ini"),&format!("[NETWORK]\nserver_port = {port}\n\n[SHARD]\nis_master = {}\nname = {name}\nid = {}\n\n[STEAM]\nmaster_server_port = {steam}\nauthentication_port = {}\n\n[ACCOUNT]\nencode_user_path = true\n",!cave,if cave{2}else{1},steam+1))?;

    Ok(())
}
// Relative links let one atomic rename rotate the token across all opted-in rooms.
const GLOBAL_LINK: &str = "../../default.token";
fn uses_global(config: &Path) -> Result<bool> {
    let p = config.join("cluster_token.txt");
    if !p.is_symlink() {
        return Ok(false);
    }
    if disk(fs::read_link(p))? != Path::new(GLOBAL_LINK) {
        return Err(IO);
    }
    Ok(true)
}
fn global_rev(root: &Path) -> Result<String> {
    let p = root.join("default.token");
    if p.is_symlink() {
        return Err(IO);
    }
    if !disk(p.try_exists())? {
        return Ok(String::new());
    }
    let m = disk(p.metadata())?;
    if !m.is_file() || m.len() == 0 {
        return Err(IO);
    }
    Ok(format!("{}-{}-{}", m.ino(), m.ctime(), m.ctime_nsec()))
}
fn save_global(root: &Path, body: &str) -> Result<()> {
    for id in 1..=LIMIT {
        if runtime::active(id) && uses_global(&room(root, id).join("config"))? {
            return Err("请先停止使用全局令牌的房间");
        }
    }
    let fields: Vec<_> = body.split('\n').collect();
    let ["global", rev, op, value] = fields.as_slice() else {
        return Err("全局令牌字段不完整");
    };
    if *rev != global_rev(root)? {
        return Err("全局令牌已更改，请刷新后重试");
    }
    let file = root.join("default.token");
    match *op {
        "clear" if value.is_empty() && !rev.is_empty() => {
            for id in 1..=LIMIT {
                let p = room(root, id).join("config");
                if p.is_symlink() {
                    return Err(IO);
                }
                if uses_global(&p)? {
                    return Err("请先将引用全局令牌的房间改为独立令牌或稍后填写");
                }
            }
            disk(fs::remove_file(file))
        }
        "set"
            if !value.is_empty()
                && value.len() <= 2048
                && !value.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            let tmp = root.join(".default.pending");
            if tmp.is_file() {
                disk(fs::remove_file(&tmp))?
            }
            write(tmp.clone(), value)?;
            disk(fs::rename(tmp, file))
        }
        _ => Err("请粘贴完整令牌，不含空格或换行"),
    }
}
fn starvejit(config: &Path) -> bool {
    fs::read_to_string(config.join(".jit")).is_ok_and(|s| s == "starvejit")
}
fn save(root: &Path, body: &str, blocked: &Blocked) -> ActionResult<()> {
    let (settings, body) = if let Some(rest) = body.strip_prefix("modopts\n") {
        let (raw, rest) = rest.split_once('\n').ok_or("模组配置不完整")?;
        (Some(raw), rest)
    } else {
        (None, body)
    };
    let (selected, body) = if let Some(rest) = body.strip_prefix("modset\n") {
        let (m, rest) = rest.split_once('\n').ok_or("缺少地面模组")?;
        let (c, rest) = rest.split_once('\n').ok_or("缺少洞穴模组")?;
        (Some((m, c)), rest)
    } else {
        (None, body)
    };
    let (input, body) = if let Some(rest) = body.strip_prefix("world\n") {
        let (m, rest) = rest.split_once('\n').ok_or("缺少地面配置")?;
        let (c, rest) = rest.split_once('\n').ok_or("缺少洞穴配置")?;
        (Some((m, c)), rest)
    } else {
        (None, body)
    };
    // Older clients still send a five-bit option line. Consume it without applying it.
    let body = if let Some(rest) = body.strip_prefix("jitopts\n") {
        let (old, rest) = rest.split_once('\n').ok_or("缺少旧版引擎选项")?;
        if old.len() != 5 || !old.bytes().all(|b| matches!(b, b'0' | b'1')) {
            return Err("旧版引擎选项无效".into());
        }
        rest
    } else {
        body
    };
    let star = body.starts_with("starvejit\n") || body.starts_with("starvejit-strict\n");
    let (jit, strict, body) = if let Some(rest) = body.strip_prefix("jit\n") {
        (true, false, rest)
    } else if let Some(rest) = body.strip_prefix("starvejit\n") {
        (true, false, rest)
    } else if let Some(rest) = body.strip_prefix("starvejit-strict\n") {
        (true, true, rest)
    } else if let Some(rest) = body.strip_prefix("strict\n") {
        (true, true, rest)
    } else {
        (false, false, body)
    };
    let (auto, body) = if let Some(rest) = body.strip_prefix("auto\n") {
        (true, rest)
    } else {
        (false, body)
    };
    let fields: Vec<_> = body.split('\n').collect();
    let [id, rev, name, desc, mode, players, pvp, pause, caves, pass_op, pass, token_op, token] =
        fields.as_slice()
    else {
        return Err("房间字段不完整".into());
    };
    if fields.iter().any(|v| {
        v.chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    }) {
        return Err("字段不能包含控制字符".into());
    }
    let mut id = id.parse::<u16>().map_err(|_| "房间编号无效")?;
    let create = id == 0;
    if id > LIMIT {
        return Err("房间编号无效".into());
    }
    let name = name.trim();
    let desc = desc.trim();
    if name.is_empty() || name.chars().count() > 48 || desc.chars().count() > 140 {
        return Err("名称需为 1 至 48 字，描述最多 140 字".into());
    }
    if !matches!(*mode, "survival" | "endless" | "wilderness") {
        return Err("游戏模式无效".into());
    }
    let players = players
        .parse::<u8>()
        .ok()
        .filter(|v| (1..=6).contains(v))
        .ok_or("人数需为 1 至 6")?;
    let (pvp, pause, caves) = (boolean(pvp)?, boolean(pause)?, boolean(caves)?);
    if token.len() > 2048
        || token.chars().any(char::is_whitespace)
        || pass.chars().count() > 64
        || pass.trim() != *pass
    {
        return Err("请检查令牌或房间密码的长度和空格".into());
    }
    if create {
        if !rev.is_empty() {
            return Err("新房间不应指定版本".into());
        }
        id = next_slot(root, blocked).ok_or("没有可用的房间编号，请检查房间数量及遗留存档")?;
    } else if let Some(reason) = blocked.get(&id) {
        return Err((*reason).into());
    }
    if archive::busy(id) {
        return Err("存档任务尚未完成".into());
    }
    if runtime::active(id) {
        return Err("请先停止房间再修改配置".into());
    }
    let p = room(root, id);
    private_dir(&p)?;
    let current = p.join("config");
    if current.is_symlink() {
        return Err(IO.into());
    }
    let mut oldpass = String::new();
    let mut oldtoken = String::new();
    let mut shared = false;
    let key = if create {
        generation()?
    } else {
        if read(current.join(".revision"))? != *rev {
            return Err("房间已被其他页面修改，请刷新后再编辑".into());
        }
        let ini = read(current.join("cluster.ini"))?;
        oldpass = field(&ini, "cluster_password")?.into();
        shared = uses_global(&current)?;
        if !shared && current.join("cluster_token.txt").is_file() {
            oldtoken = read(current.join("cluster_token.txt"))?
        }
        field(&ini, "cluster_key")?.to_owned()
    };
    let pass = secret(pass_op, pass, &oldpass)?;
    let token = match *token_op {
        "global" if token.is_empty() => {
            if global_rev(root)?.is_empty() {
                return Err("请先配置全局令牌".into());
            }
            shared = true;
            String::new()
        }
        op => {
            if op != "keep" {
                shared = false
            }
            secret(op, token, &oldtoken)?
        }
    };
    let pending = p.join(".pending");
    private_dir(&pending)?;
    let ini=format!("[GAMEPLAY]\ngame_mode = {mode}\nmax_players = {players}\npvp = {pvp}\npause_when_empty = {pause}\n\n[NETWORK]\ncluster_name = {name}\ncluster_description = {desc}\ncluster_password = {pass}\ncluster_language = zh\nlan_only_cluster = false\noffline_cluster = false\n\n[MISC]\nconsole_enabled = true\n\n[SHARD]\nshard_enabled = {caves}\nbind_ip = 127.0.0.1\nmaster_ip = 127.0.0.1\nmaster_port = {}\ncluster_key = {key}\n",10887+id);
    write(pending.join("cluster.ini"), &ini)?;
    write(pending.join(".revision"), &generation()?)?;
    // Only newly created rooms opt in. Keep this timestamp in the same
    // directory transaction as the template, including on subsequent edits.
    let marker = ".default-backup";
    if create {
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| IO)?;
        write(pending.join(marker), &created.as_secs().to_string())?;
    } else if disk(current.join(marker).try_exists())? {
        write(pending.join(marker), &read(current.join(marker))?)?;
    }
    if jit {
        write(pending.join(".jit"), if star { "starvejit" } else { "1" })?
    }
    if strict {
        write(pending.join(".strict"), "1")?
    }
    if auto {
        write(pending.join(".auto"), "1")?
    }
    if shared {
        disk(symlink(GLOBAL_LINK, pending.join("cluster_token.txt")))?
    } else if !token.is_empty() {
        write(pending.join("cluster_token.txt"), &token)?
    }
    shard(&pending, id, false)?;
    if caves {
        shard(&pending, id, true)?
    }
    let jit2 = jit && !star;
    mods::save(root, &current, &pending, selected, settings, caves, jit2)?;
    world::save(root, id, &current, &pending, caves, input)?;
    let old = p.join(".old");
    if !create {
        disk(fs::rename(&current, &old))?
    }
    if fs::rename(pending, &current).is_err() {
        if !create {
            disk(fs::rename(old, current))?
        }
        return Err(IO.into());
    }
    if !create {
        // The replacement is already live. Never make clients resubmit it.
        let _ = fs::remove_dir_all(old);
    }
    Ok(())
}
#[test]
fn rotate_default_without_touching_private_rooms() {
    let root = std::env::temp_dir().join(generation().unwrap());
    let send = |s: &str| handle(&root, Some(s));
    let new = [
        "0", "", "测试", "", "survival", "6", "false", "true", "true", "keep", "", "global", "",
    ]
    .join("\n");
    assert!(send(&new).is_err());
    assert!(send("global\n\nset\nbad token").is_err());
    send("global\n\nset\nfirst-secret").unwrap();
    let rev = global_rev(&root).unwrap();
    send(&new).unwrap();
    send(&new).unwrap();
    send(&new.replace("global\n", "set\nprivate-secret")).unwrap();
    assert!(send(&format!("global\n{rev}\nclear\n")).is_err());
    let response = send(&format!("global\n{rev}\nset\nsecond-secret")).unwrap();
    assert!(!response.contains("secret"));
    assert!(send(&format!("global\n{rev}\nset\nstale")).is_err());
    for id in 1..=3 {
        let dir = room(&root, id).join("config");
        assert_eq!(
            fs::read_to_string(dir.join("cluster_token.txt")).unwrap(),
            if id == 3 {
                "private-secret"
            } else {
                "second-secret"
            }
        );
        if id < 3 {
            let version = read(dir.join(".revision")).unwrap();
            send(
                &new.replacen("0\n\n", &format!("{id}\n{version}\n"), 1)
                    .replace("global", "clear"),
            )
            .unwrap();
        }
    }
    send(&format!("global\n{}\nclear\n", global_rev(&root).unwrap())).unwrap();
    assert!(global_rev(&root).unwrap().is_empty());
    assert_eq!(
        read(room(&root, 3).join("config/cluster_token.txt")).unwrap(),
        "private-secret"
    );
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn delete_only_confirmed_room_and_reuse_clean_slot() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let new = "0\n\n一号\n\nsurvival\n4\nfalse\ntrue\nfalse\nkeep\n\nkeep\n";
    handle(&root, Some("global\n\nset\nshared")).unwrap();
    handle(&root, Some(new)).unwrap();
    handle(&root, Some(&new.replace("一号", "二号"))).unwrap();
    let rev = read(room(&root, 1).join("config/.revision")).unwrap();
    let remove = format!("delete\n1\n{rev}\n一号");
    let world = world_path(&root, 1).unwrap();
    private_dir(&world.join("Caves/save")).unwrap();
    disk(symlink(root.join("default.token"), world.join("link"))).unwrap();
    assert!(handle(&root, Some(&remove.replace("一号", "二号"))).is_err());
    assert!(handle(&root, Some("delete\n1\nbad\n一号")).is_err());
    let staged = room(&root, 1).join(".removed-world");
    fs::rename(&world, staged).unwrap();
    recover(&root).unwrap();
    assert!(world.join("Caves/save").exists());
    let list = handle(&root, Some(&remove)).unwrap();
    assert!(list.contains("\"nextPort\":10999") && list.contains("\"port\":11001"));
    assert!(!world.exists() && !room(&root, 1).exists());
    assert_eq!(read(root.join("default.token")).unwrap(), "shared");
    handle(&root, Some(new)).unwrap();
    assert!(handle(&root, Some(&remove)).is_err());
    assert!(room(&root, 1).join("config").exists());
    private_dir(&world_path(&root, 3).unwrap()).unwrap();
    assert_eq!(next_slot(&root, &Blocked::new()), Some(4));
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn damaged_config_does_not_hide_other_room_commits() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let new = "0\n\nAlpha\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nkeep\n";
    let send = |op: Option<&str>| json::parse(&handle(&root, op).unwrap()).unwrap();
    send(Some(new));
    let cfg = room(&root, 1).join("config");
    fs::write(cfg.join(".world"), "corrupted-private-value").unwrap();
    let created = send(Some(&new.replace("Alpha", "Beta")));
    assert_eq!(created["rooms"].len(), 1);
    assert_eq!(created["rooms"][0]["id"], 2);
    assert_eq!(created["roomIssues"][0]["id"], 1);
    assert!(!created.dump().contains("corrupted-private-value"));
    assert_eq!(created["nextPort"], game_port(3));
    let edit = new.replacen(
        "0\n\nAlpha",
        &format!("2\n{}\nUpdated", created["rooms"][0]["rev"]),
        1,
    );
    let updated = send(Some(&edit));
    assert_eq!(updated["rooms"][0]["name"], "Updated");
    let deleted = send(Some(&format!(
        "delete\n2\n{}\nUpdated",
        updated["rooms"][0]["rev"]
    )));
    assert!(deleted["rooms"].is_empty());
    assert_eq!(deleted["roomIssues"].len(), 1);
    assert!(!room(&root, 2).exists());
    fs::write(cfg.join(".world"), "\n").unwrap();
    let repaired = send(None);
    assert_eq!(repaired["rooms"][0]["name"], "Alpha");
    assert!(repaired["roomIssues"].is_empty());
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn orphan_archives_stay_isolated_and_only_new_rooms_enable_backups() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let orphan = room(&root, 1).join("backups");
    private_dir(&orphan).unwrap();
    write(orphan.join("schedule.json"), "preserve").unwrap();
    let new = "0\n\nNew\n\nsurvival\n6\nfalse\ntrue\nfalse\nkeep\n\nkeep\n";
    let receipt = handle(&root, Some(&format!("commit\n{new}"))).unwrap();
    assert_eq!(receipt, r#"{"protocol":1,"saved":true}"#);
    let snapshot = json::parse(&handle(&root, None).unwrap()).unwrap();
    assert_eq!(snapshot["rooms"][0]["id"], 2);
    assert_eq!(snapshot["roomIssues"][0]["id"], 1);
    assert_eq!(read(orphan.join("schedule.json")).unwrap(), "preserve");
    let cfg = room(&root, 2).join("config");
    let marker = cfg.join(".default-backup");
    assert!(read(marker.clone()).unwrap().parse::<u64>().unwrap() > 0);
    let edit = || {
        let rev = read(cfg.join(".revision")).unwrap();
        let body = new.replacen("0\n\n", &format!("2\n{rev}\n"), 1);
        handle(&root, Some(&format!("commit\n{body}"))).unwrap()
    };
    fs::write(&marker, "123").unwrap();
    edit();
    assert_eq!(read(marker.clone()).unwrap(), "123");
    fs::remove_file(&marker).unwrap();
    edit();
    assert!(!marker.exists());
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn failed_recovery_blocks_only_affected_slots() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let new = "0\n\nTest\n\nsurvival\n6\nfalse\ntrue\nfalse\nkeep\n\nkeep\n";
    handle(&root, Some(new)).unwrap();
    let dir = room(&root, 1);
    let rev = read(dir.join("config/.revision")).unwrap();
    private_dir(&dir.join(".removed-world")).unwrap();
    private_dir(&world_path(&root, 1).unwrap()).unwrap();
    symlink(base.join("missing"), room(&root, 2)).unwrap();
    write(root.join("default.token"), "").unwrap();
    let data = json::parse(&handle(&root, Some(new)).unwrap()).unwrap();
    assert_eq!(data["rooms"][0]["id"], 3);
    assert_eq!(data["roomIssues"].len(), 2);
    assert!(!data["globalError"].is_empty());
    for command in [
        format!("delete\n1\n{rev}\nTest"),
        format!("archive\n1\n{rev}\nrestore\n{}", "0".repeat(32)),
        new.replacen("0\n\n", &format!("1\n{rev}\n"), 1),
    ] {
        assert_eq!(handle(&root, Some(&command)).unwrap_err(), IO);
    }
    assert!(dir.join(".removed-world").is_dir());
    assert_eq!(read(dir.join("config/.revision")).unwrap(), rev);
    fs::remove_dir_all(base).unwrap();
}
// A failed recovery must still block access to that slot. Stop is safe
// because it addresses an existing process and independently checks the revision.
fn guard_recovery(root: &Path, blocked: &Blocked, input: &str) -> Result<()> {
    if blocked.is_empty() {
        return Ok(());
    }
    let mut fields = input.split('\n');
    let op = fields.next().unwrap_or_default();
    let target = fields.next().unwrap_or_default();
    if op == "global"
        || (op == "workshop" && target == "remove")
        || input.starts_with("tasks\nsubmit\nremove\n")
    {
        return Err("部分房间尚未恢复，暂时无法核对共享配置，请先处理异常房间");
    }
    if !matches!(op, "archive" | "password" | "delete" | "runtime") {
        return Ok(());
    }
    let id = target.parse::<u16>().map_err(|_| "房间编号无效")?;
    let _rev = fields.next();
    let action = fields.next();
    if let Some(&reason) = blocked.get(&id) {
        if op != "runtime"
            || !matches!(action, Some("stop" | "force"))
            || room(root, id).is_symlink()
        {
            return Err(reason);
        }
    }
    if op == "archive" && action == Some("migrate") {
        let source = fields
            .next()
            .and_then(|s| s.split_once(':'))
            .and_then(|(id, _)| id.parse::<u16>().ok());
        if source.is_some_and(|src| blocked.contains_key(&src)) {
            return Err("来源房间尚未恢复，请先处理异常房间");
        }
    }
    Ok(())
}
fn handle(root: &Path, body: Option<&str>) -> ActionResult<String> {
    if let Some(args) = body.and_then(|input| input.strip_prefix("preset\n")) {
        // Saving a reusable template never commits the room being edited.
        return Ok(world::presets::action(root, args)?);
    }
    let blocked = recover(root)?;
    let base = root.parent().ok_or(IO)?;
    if let Some(input) = body {
        guard_recovery(root, &blocked, input)?;
        // The editor only needs confirmation. A large or slow subsequent
        // inventory refresh must never be reported as a failed commit.
        if let Some(config) = input.strip_prefix("commit\n") {
            save(root, config, &blocked)?;
            return Ok(r#"{"protocol":1,"saved":true}"#.into());
        }
        if input == "archive-tick" {
            archive::tick(root, &blocked);
            return Ok(r#"{"protocol":1,"ok":true}"#.into());
        }
        if let Some(op) = input.strip_prefix("archive\n") {
            return Ok(archive::action(root, op)?);
        }
        if let Some(args) = input.strip_prefix("password\n") {
            let (id, rev) = args.split_once('\n').ok_or("缺少房间版本")?;
            let id = id
                .parse::<u16>()
                .ok()
                .filter(|id| (1..=LIMIT).contains(id))
                .ok_or("房间编号无效")?;
            let dir = room(root, id);
            let cfg = dir.join("config");
            if dir.is_symlink()
                || cfg.is_symlink()
                || rev.is_empty()
                || read(cfg.join(".revision"))? != rev
            {
                return Err("房间已变化，请刷新后重试".into());
            }
            let ini = read(cfg.join("cluster.ini"))?;
            return Ok(format!(
                r#"{{"protocol":1,"password":{}}}"#,
                quote(field(&ini, "cluster_password")?)
            ));
        }
        if let Some(id) = input.strip_prefix("schema\n") {
            return Ok(crate::steam::schema::read(base, id)?);
        }
        if let Some(op) = input.strip_prefix("catalog\n") {
            return Ok(crate::steam::catalog::request(base, op)?);
        }
        if let Some(op) = input.strip_prefix("tasks\n") {
            if let Some(targets) = op.strip_prefix("submit\nremove\n") {
                let used = mods::references(root)?;
                return Ok(crate::steam::workshop::queue::submit_removal(
                    base, targets, &used,
                )?);
            }
            if let Some(key) = op.strip_prefix("inspect\n") {
                return Ok(crate::steam::workshop::queue::inspect(base, key)?);
            }
            crate::steam::workshop::queue::action(base, op)?;
        } else if let Some(op) = input.strip_prefix("workshop\n") {
            mods::action(root, op)?;
        } else if input == "benchmark" {
            bench::start(base)?
        } else if let Some(op) = input.strip_prefix("engine\n") {
            let (engine, op) = match op.strip_prefix("starvejit\n") {
                Some(op) => (&crate::steam::jit::STAR, op),
                None => (&crate::steam::jit::JIT, op),
            };
            engine.start(base, op)?
        } else if input.starts_with("delete\n") {
            delete_room(root, input)?
        } else if input.starts_with("runtime\n") {
            if let Some(logs) = runtime::action(root, input)? {
                return Ok(logs);
            }
        } else if input.starts_with("global\n") {
            save_global(root, input)?
        } else {
            save(root, input, &blocked)?
        }
    }
    // A failed read after a successful mutation must not masquerade as a
    // failed write. Report unhealthy slots separately from usable rooms.
    let mut rooms = Vec::new();
    let mut issues = Vec::new();
    for id in 1..=LIMIT {
        let row = match blocked.get(&id) {
            Some(&reason) => Err(reason),
            None => summary(root, id),
        };
        match row {
            Ok(Some(item)) => rooms.push(item),
            Ok(None) => {}
            Err(reason) => issues.push(room_issue(root, id, reason)),
        }
    }
    let (revision, global_error) = match global_rev(root) {
        Ok(rev) => (rev, ""),
        Err(_) => (
            String::new(),
            "全局令牌读取失败，请检查应用数据目录和文件权限",
        ),
    };
    Ok(format!(
        r#"{{"protocol":1,"rooms":[{}],"nextPort":{},"globalRev":{},"benchmark":{},"starEngine":{},"engine":{},"workshop":{},"roomIssues":[{}],"globalError":{}}}"#,
        rooms.join(","),
        next_slot(root, &blocked)
            .map(game_port)
            .map_or_else(|| "null".into(), |p| p.to_string()),
        quote(&revision),
        bench::status(),
        crate::steam::jit::STAR.info(base),
        crate::steam::jit::JIT.info(base),
        crate::steam::workshop::info(base),
        issues.join(","),
        quote(global_error)
    ))
}
pub fn request(dir: &Path, body: Option<&str>) -> String {
    handle(&dir.join("rooms"), body)
        .unwrap_or_else(|e| format!(r#"{{"protocol":1,"error":{}}}"#, quote(&e)))
}

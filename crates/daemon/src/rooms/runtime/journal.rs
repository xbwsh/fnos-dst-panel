//! Per-room rolling history. The console readers only touch a bounded queue.
//! Alerts have their own retention, independent of the rate of console output.
use super::super::Result;
use json::{object, JsonValue as J};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CURRENT: &str = ".history.jsonl";
const OLDER: &str = ".history.previous.jsonl";
const ALERTS: &str = ".alerts.json";
const LIMIT: usize = 512 * 1024;
const KEEP: usize = 100;
const PAGE: usize = 50;
const BUFFER: usize = 256;
// Each retained Unicode scalar uses at most 4 UTF-8 bytes. Quotes and
// backslashes use 2 bytes when escaped, control characters are stripped.
const CHARS: usize = 350;
const MAX_LINE: usize = CHARS * 4 + 256;
const IO: &str = "无法读写历史日志或告警，请检查房间目录、磁盘空间及权限";
const INVALID: &str = "日志查询参数无效";
const EXPIRED: &str = "记录已轮换或不存在，请刷新后重试";
const FLAGS: i32 = libc::O_NOFOLLOW | libc::O_NONBLOCK;

static BOOKS: Mutex<BTreeMap<PathBuf, Arc<Book>>> = Mutex::new(BTreeMap::new());
static WRITER: OnceLock<bool> = OnceLock::new();

struct Book {
    // Pin the room directory even if it is renamed by a concurrent deletion.
    // No delayed write can recreate a deleted room or enter a reused slot.
    room: File,
    writer: Mutex<()>,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    serial: u64,
    lines: VecDeque<J>,
    alerts: VecDeque<J>,
    dirty: bool,
    missed: usize,
    log_fault: bool,
    alert_fault: bool,
    alerts_readonly: bool,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn valid_id(id: &str) -> bool {
    id.len() == 16
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn shard(s: &str) -> bool {
    matches!(s, "Master" | "Caves" | "Room")
}
fn valid(entry: &J) -> bool {
    entry["id"].as_str().is_some_and(valid_id)
        && entry["time"].as_u64().is_some()
        && entry["shard"].as_str().is_some_and(shard)
        && matches!(entry["level"].as_str(), Some("info" | "warning" | "error"))
        && entry["message"]
            .as_str()
            .is_some_and(|s| s.len() <= CHARS * 4)
}
fn check(file: &File) -> Result<u64> {
    let m = file.metadata().map_err(|_| IO)?;
    if !m.is_file() || m.nlink() != 1 || m.len() > LIMIT as u64 {
        return Err(IO);
    }
    Ok(m.len())
}
fn contents(path: PathBuf) -> Result<Option<Vec<u8>>> {
    let file = match File::options().read(true).custom_flags(FLAGS).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    };
    let mut bytes = Vec::with_capacity(check(&file)? as usize);
    file.take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > LIMIT {
        return Err(IO);
    }
    Ok(Some(bytes))
}

impl Book {
    fn path(&self, name: &str) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.room.as_raw_fd())).join(name)
    }
    fn load(room: File) -> Result<Self> {
        let mut book = Book {
            room,
            writer: Mutex::new(()),
            state: Mutex::new(State::default()),
        };
        let alerts = book.read_alerts();
        let state = book.state.get_mut().unwrap();
        // Opaque cursors remain unique across process restarts and clock changes.
        let mut seed = [0; 8];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut seed))
            .map_err(|_| IO)?;
        state.serial = u64::from_ne_bytes(seed);
        // A damaged alert snapshot must not hide the crash logs needed to
        // diagnose it. Keep the bad file untouched until an operator repairs it.
        match alerts {
            Ok(items) => state.alerts = items,
            Err(_) => state.alerts_readonly = true,
        }
        Ok(book)
    }
    fn read_alerts(&self) -> Result<VecDeque<J>> {
        if let Some(bytes) = contents(self.path(ALERTS))? {
            let data = json::parse(std::str::from_utf8(&bytes).map_err(|_| IO)?).map_err(|_| IO)?;
            if !data.is_array()
                || data.len() > KEEP
                || data.members().any(|e| {
                    !valid(e)
                        || e["level"] == "info"
                        || e["ack"].as_bool().is_none()
                        || e.len() != 6
                })
            {
                return Err(IO);
            }
            return Ok(data.members().cloned().collect());
        }
        Ok(VecDeque::new())
    }
    fn add(&self, world: &str, level: &str, text: &str) {
        if !shard(world) || !matches!(level, "info" | "warning" | "error") {
            return;
        }
        // The runtime removes room-specific secrets before capture. Also
        // suppress obvious credential assignments printed by third-party mods.
        let mut message: String = text
            .chars()
            .take(CHARS)
            .filter(|c| !c.is_control())
            .collect();
        let lower = message.to_ascii_lowercase();
        if [
            "cluster_token",
            "cluster_password",
            "cluster_key",
            "authorization:",
            "access_token=",
            "apikey=",
        ]
        .iter()
        .any(|k| lower.contains(k))
        {
            message = "[含敏感配置的日志已隐藏]".into();
        }
        if !message.is_empty() {
            self.state.lock().unwrap().push(world, level, &message);
        }
    }
    fn append(&self, lines: VecDeque<J>) -> Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        let mut out = String::new();
        for entry in lines {
            out.push_str(&entry.dump());
            out.push('\n');
        }
        if out.len() > LIMIT {
            return Err(IO);
        }
        let path = self.path(CURRENT);
        let mut file = File::options()
            .read(true)
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(FLAGS)
            .open(&path)
            .map_err(|_| IO)?;
        let len = check(&file)?;
        let mut tail = [0u8; 1];
        if len > 0 {
            file.seek(SeekFrom::End(-1))
                .and_then(|_| file.read_exact(&mut tail))
                .map_err(|_| IO)?;
        }
        if len as usize + out.len() > LIMIT || (len > 0 && tail[0] != b'\n') {
            fs::rename(&path, self.path(OLDER)).map_err(|_| IO)?;
            file = File::options()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&path)
                .map_err(|_| IO)?;
        }
        file.write_all(out.as_bytes())
            .and_then(|_| file.sync_data())
            .map_err(|_| IO)
    }
    fn save_alerts(&self, entries: VecDeque<J>) -> Result<()> {
        let bytes = json::stringify(Vec::from(entries));
        if bytes.len() > LIMIT {
            return Err(IO);
        }
        let tmp = self.path(".alerts.tmp");
        // Never truncate existing data or follow a symlink while replacing a snapshot.
        match fs::remove_file(&tmp) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return Err(IO),
        }
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|_| IO)?;
        file.write_all(bytes.as_bytes())
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(tmp, self.path(ALERTS)))
            .and_then(|_| self.room.sync_all())
            .map_err(|_| IO)
    }
    fn flush(&self) {
        let _writer = self.writer.lock().unwrap();
        let (lines, alerts) = {
            let mut state = self.state.lock().unwrap();
            if state.lines.is_empty() && !state.dirty {
                return;
            }
            if state.missed != 0 {
                if state.lines.len() >= BUFFER {
                    state.lines.pop_front();
                    state.missed = state.missed.saturating_add(1);
                }
                let missed = std::mem::take(&mut state.missed);
                state.push("Room", "info", &format!("日志写入积压，已省略 {missed} 行"));
            }
            let alerts = std::mem::take(&mut state.dirty).then(|| state.alerts.clone());
            (std::mem::take(&mut state.lines), alerts)
        };
        let count = lines.len();
        let write_error = self.append(lines).is_err();
        let alert_error = alerts.is_some_and(|items| self.save_alerts(items).is_err());
        let mut state = self.state.lock().unwrap();
        if write_error {
            state.missed = state.missed.saturating_add(count);
        }
        state.dirty |= alert_error;
        if count > 0 {
            state.log_fault = write_error;
        }
        state.alert_fault = alert_error;
    }
    fn ack(&self, id: &str) -> Result<String> {
        let _writer = self.writer.lock().unwrap();
        let mut snapshot = {
            let state = self.state.lock().unwrap();
            if state.alerts_readonly {
                return Err("原告警记录损坏或无法读取，修复 .alerts.json 后请重启应用");
            }
            state.alerts.clone()
        };
        let pos = snapshot.iter().position(|e| e["id"] == id).ok_or(EXPIRED)?;
        for item in snapshot.iter_mut().take(pos + 1) {
            item["ack"] = true.into();
        }
        // Only mark the snapshot after commit. Later alerts stay unread even
        // if a burst has evicted the old cursor during disk I/O.
        let ids: Vec<_> = snapshot
            .iter()
            .take(pos + 1)
            .map(|e| e["id"].clone())
            .collect();
        if let Err(reason) = self.save_alerts(snapshot) {
            self.state.lock().unwrap().alert_fault = true;
            return Err(reason);
        }
        let mut state = self.state.lock().unwrap();
        state.alert_fault = false;
        for entry in &mut state.alerts {
            if ids.contains(&entry["id"]) {
                entry["ack"] = true.into();
            }
        }
        Ok(object! {protocol:1,accepted:true}.dump())
    }
    fn page(&self, alerts: bool, world: &str, before: &str) -> Result<String> {
        let _writer = self.writer.lock().unwrap();
        let mut found = before.is_empty();
        let mut rows = Vec::new();
        let mut take = |entry: J| {
            if !world.is_empty() && entry["shard"] != world {
                return false;
            }
            if !found {
                found = entry["id"] == before;
                return false;
            }
            rows.push(entry);
            rows.len() > PAGE
        };
        let live = {
            let state = self.state.lock().unwrap();
            if alerts {
                state.alerts.clone()
            } else {
                state.lines.clone()
            }
        };
        if !live.into_iter().rev().any(&mut take) && !alerts {
            'files: for name in [CURRENT, OLDER] {
                let Some(bytes) = contents(self.path(name))? else {
                    continue;
                };
                // A power fault may leave an unterminated final line.
                for line in bytes.split_inclusive(|b| *b == b'\n').rev() {
                    if line.last() != Some(&b'\n') {
                        continue;
                    }
                    if line.len() > MAX_LINE {
                        return Err(IO);
                    }
                    let entry =
                        json::parse(std::str::from_utf8(line).map_err(|_| IO)?).map_err(|_| IO)?;
                    if !valid(&entry) || entry.len() != 5 {
                        return Err(IO);
                    }
                    if take(entry) {
                        break 'files;
                    }
                }
            }
        }
        if !found {
            return Err(EXPIRED);
        }
        let more = rows.len() > PAGE;
        rows.truncate(PAGE);
        Ok(object! {protocol:1,records:rows,more:more}.dump())
    }
}
impl State {
    fn push(&mut self, world: &str, level: &str, message: &str) {
        self.serial = self.serial.wrapping_add(1);
        let mut entry = object! {id:format!("{:016x}",self.serial),time:now(),shard:world,level:level,message:message};
        if self.lines.len() >= BUFFER {
            self.lines.pop_front();
            self.missed = self.missed.saturating_add(1);
        }
        if level == "info" {
            self.lines.push_back(entry);
        } else {
            self.lines.push_back(entry.clone());
            entry["ack"] = false.into();
            if self.alerts.len() >= KEEP {
                self.alerts.pop_front();
            }
            self.alerts.push_back(entry);
            self.dirty = !self.alerts_readonly;
        }
    }
}
fn cached(config: &Path) -> Option<Arc<Book>> {
    BOOKS.lock().unwrap().get(config).cloned()
}
fn book(config: &Path) -> Result<Arc<Book>> {
    let dir = config.parent().ok_or(IO)?;
    let current = fs::symlink_metadata(dir).map_err(|_| IO)?;
    if !current.is_dir() || !fs::symlink_metadata(config).is_ok_and(|m| m.is_dir()) {
        return Err(IO);
    }
    if let Some(book) = cached(config) {
        let existing = book.room.metadata().map_err(|_| IO)?;
        if (existing.dev(), existing.ino()) == (current.dev(), current.ino()) {
            return Ok(book);
        }
        forget(config);
    }
    let handle = File::options()
        .read(true)
        .custom_flags(FLAGS | libc::O_DIRECTORY)
        .open(dir)
        .map_err(|_| IO)?;
    let fresh = Arc::new(Book::load(handle)?);
    let mut map = BOOKS.lock().unwrap();
    Ok(map.entry(config.to_owned()).or_insert(fresh).clone())
}
pub(super) fn init(config: &Path) {
    if book(config).is_err() {
        return;
    }
    WRITER.get_or_init(|| {
        thread::Builder::new()
            .name("room-journal".into())
            .spawn(|| loop {
                thread::sleep(Duration::from_secs(1));
                let books: Vec<_> = BOOKS.lock().unwrap().values().cloned().collect();
                for book in books {
                    book.flush();
                }
            })
            .is_ok()
    });
}
pub(super) fn event(config: &Path, world: &str, level: &str, message: &str) {
    if let Some(book) = cached(config) {
        book.add(world, level, message);
    }
}
pub(super) fn line(config: &Path, world: &str, text: &str) {
    event(config, world, "info", text)
}
pub(super) fn flush(config: &Path) {
    if let Some(book) = cached(config) {
        book.flush()
    }
}
pub(super) fn forget(config: &Path) {
    BOOKS.lock().unwrap().remove(config);
}
pub(super) fn overview(config: &Path) -> String {
    let Ok(book) = book(config) else {
        return r#""alertCount":0,"lastAlert":null,"journalError":true"#.into();
    };
    let state = book.state.lock().unwrap();
    let mut unread = state.alerts.iter().rev().filter(|e| e["ack"] == false);
    let count = unread.clone().count();
    let latest = unread.next().map(J::dump).unwrap_or_else(|| "null".into());
    let fault = state.log_fault
        || state.alert_fault
        || state.alerts_readonly
        || WRITER.get() == Some(&false);
    format!(r#""alertCount":{count},"lastAlert":{latest},"journalError":{fault}"#)
}
pub(super) fn action(config: &Path, op: &str) -> Result<String> {
    let parts: Vec<_> = op.split(':').collect();
    match parts.as_slice() {
        ["ack", id] if valid_id(id) => book(config)?.ack(id),
        [kind @ ("alerts" | "journal")] => book(config)?.page(*kind == "alerts", "", ""),
        [kind @ ("alerts" | "journal"), before] if valid_id(before) => {
            book(config)?.page(*kind == "alerts", "", before)
        }
        ["journal", world, before] if shard(world) && (before.is_empty() || valid_id(before)) => {
            book(config)?.page(false, world, before)
        }
        _ => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn room(case: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("journal-{case}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let cfg = root.join("config");
        fs::create_dir(&cfg).unwrap();
        cfg
    }
    fn read(cfg: &Path, op: &str) -> J {
        let result = action(cfg, op).unwrap();
        assert!(result.starts_with(r#"{"protocol":1,"#));
        json::parse(&result).unwrap()
    }
    fn summary(cfg: &Path) -> J {
        json::parse(&format!("{{{}}}", overview(cfg))).unwrap()
    }
    fn cleanup(cfg: &Path) {
        forget(cfg);
        fs::remove_dir_all(cfg.parent().unwrap()).unwrap();
    }

    #[test]
    fn history_survives_edits_and_restart_without_crossing_shards_or_acknowledging_new_alerts() {
        let cfg = room("restart");
        let dir = cfg.parent().unwrap();
        assert_eq!(summary(&cfg)["alertCount"], 0);
        for n in 0..52 {
            line(&cfg, "Master", &format!("event {n}"));
            line(&cfg, "Caves", "cluster_token=never-show-this");
        }
        event(&cfg, "Caves", "error", "洞穴意外退出");
        let first = read(&cfg, "journal:Master:");
        assert_eq!(first["records"].len(), PAGE);
        assert_eq!(first["records"][0]["message"], "event 51");
        assert_eq!(first["more"], true);
        let id = summary(&cfg)["lastAlert"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        flush(&cfg);
        assert!(!fs::read_to_string(dir.join(CURRENT))
            .unwrap()
            .contains("never-show-this"));
        fs::rename(&cfg, dir.join(".old")).unwrap();
        fs::create_dir(&cfg).unwrap();
        forget(&cfg);
        let rest = read(
            &cfg,
            &format!("journal:Master:{}", first["records"][PAGE - 1]["id"]),
        );
        assert_eq!(rest["records"].len(), 2);
        assert_eq!(rest["records"][0]["message"], "event 1");
        assert_eq!(rest["more"], false);
        assert_eq!(
            read(&cfg, "journal:Caves:")["records"][0]["message"],
            "洞穴意外退出"
        );
        event(&cfg, "Room", "warning", "恢复失败");
        assert_eq!(read(&cfg, &format!("ack:{id}"))["accepted"], true);
        flush(&cfg);
        forget(&cfg);
        let alerts = read(&cfg, "alerts");
        assert_eq!(alerts["records"][0]["ack"], false);
        assert_eq!(alerts["records"][1]["ack"], true);
        assert_eq!(summary(&cfg)["alertCount"], 1);
        assert_eq!(summary(&cfg)["lastAlert"]["message"], "恢复失败");
        for op in [
            "ack:../",
            "journal:Untrusted:",
            "journal:Master:abc",
            "alerts:wrong",
            "alerts:Master:",
            "journal:../../",
        ] {
            assert_eq!(action(&cfg, op), Err(INVALID));
        }
        cleanup(&cfg);
    }

    #[test]
    fn rotation_bounds_storage_and_preserves_recent_alerts_during_log_storms() {
        let cfg = room("rotation");
        let dir = cfg.parent().unwrap();
        book(&cfg).unwrap();
        for _ in 0..KEEP + 1 {
            event(&cfg, "Room", "error", "故障")
        }
        let many = read(&cfg, "alerts");
        let rest = read(&cfg, &format!("alerts:{}", many["records"][PAGE - 1]["id"]));
        assert_eq!(rest["records"].len(), KEEP - PAGE);
        let old = many["records"][0]["id"].clone();
        flush(&cfg);
        let long = "🌲".repeat(8192);
        for _ in 0..4 {
            for _ in 0..BUFFER + 20 {
                line(&cfg, "Master", &long);
            }
            flush(&cfg);
        }
        for path in [CURRENT, OLDER, ALERTS] {
            let m = dir.join(path).metadata().unwrap();
            assert!(m.len() <= LIMIT as u64);
            assert_eq!(m.mode() & 0o777, 0o600);
        }
        forget(&cfg);
        assert_eq!(summary(&cfg)["alertCount"], KEEP);
        assert_eq!(
            read(&cfg, "journal:Master:")["records"][0]["message"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            CHARS
        );
        assert_eq!(action(&cfg, &format!("journal:{old}")), Err(EXPIRED));
        assert!(read(&cfg, "journal:Room:")["records"][0]["message"]
            .as_str()
            .unwrap()
            .contains("省略"));
        cleanup(&cfg);
    }

    #[test]
    fn damaged_alert_file_is_preserved_without_disabling_log_history() {
        let cfg = room("damage");
        let file = cfg.parent().unwrap().join(ALERTS);
        fs::write(&file, "broken").unwrap();
        assert_eq!(summary(&cfg)["journalError"], true);
        line(&cfg, "Master", "a\tb\r\nc");
        event(&cfg, "Caves", "warning", "磁盘异常");
        flush(&cfg);
        let alert = summary(&cfg)["lastAlert"]["id"].clone();
        assert_eq!(summary(&cfg)["alertCount"], 1);
        assert!(action(&cfg, &format!("ack:{alert}")).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "broken");
        forget(&cfg);
        assert_eq!(
            read(&cfg, "journal:Master:")["records"][0]["message"],
            "abc"
        );
        assert_eq!(
            read(&cfg, "journal:Caves:")["records"][0]["level"],
            "warning"
        );
        cleanup(&cfg);
    }

    #[test]
    fn symlinks_and_delayed_writes_cannot_reach_other_files_or_a_reused_slot() {
        let cfg = room("reuse");
        let dir = cfg.parent().unwrap();
        let old = book(&cfg).unwrap();
        fs::write(dir.join("target"), "private").unwrap();
        symlink("target", dir.join(CURRENT)).unwrap();
        line(&cfg, "Master", "cannot append here");
        flush(&cfg);
        assert_eq!(action(&cfg, "journal"), Err(IO));
        assert_eq!(summary(&cfg)["journalError"], true);
        assert_eq!(fs::read_to_string(dir.join("target")).unwrap(), "private");
        fs::remove_file(dir.join(CURRENT)).unwrap();
        let discarded = dir.with_extension("deleting");
        fs::rename(dir, &discarded).unwrap();
        forget(&cfg);
        assert!(book(&cfg).is_err());
        assert!(!dir.exists());
        fs::create_dir_all(&cfg).unwrap();
        old.add("Master", "error", "must stay in old directory");
        old.flush();
        assert!(!dir.join(CURRENT).exists());
        assert_eq!(summary(&cfg)["alertCount"], 0);
        assert_eq!(read(&cfg, "journal")["records"].len(), 0);
        assert!(discarded.join(ALERTS).is_file());
        fs::remove_dir_all(discarded).unwrap();
        cleanup(&cfg);
    }
}

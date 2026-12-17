//! The fnOS admin RPC can manage sharing. The optional player listener can
//! only read the public Klei index and has no route to any panel commands.
mod player;
mod search;

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        net::UnixStream,
    },
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    thread,
};

const PORT: u16 = 18977;
const FILE: &str = "lobby-share.key";
const BAD: &str = "请输入 1 至 64 个字符的房间名，并检查查询区域和页码";
const BUSY: &str = "大厅查询繁忙，请稍后再试";
const SAVE: &str = "无法保存玩家链接，请检查应用私有目录权限和空间";
const BIND: &str = "无法开启玩家查询，请检查 TCP 18977 端口是否被占用";
type Reply = Result<String, &'static str>;

pub(super) fn dispatch(mut s: UnixStream) {
    static ADMIN: AtomicUsize = AtomicUsize::new(0);
    let Some(permit) = Permit::take(&ADMIN, 6) else {
        let _ = s.write_all(error(BUSY).as_bytes());
        return;
    };
    let _ = thread::Builder::new()
        .name("lobby-admin".into())
        .spawn(move || {
            let _permit = permit;
            let mut body = String::new();
            let response = if (&mut s)
                .take(dst_protocol::LOBBY_LIMIT as u64 + 1)
                .read_to_string(&mut body)
                .is_err()
                || body.len() > dst_protocol::LOBBY_LIMIT
            {
                Err(BAD)
            } else if dst_protocol::stopping() {
                Err("应用正在停用")
            } else if body.starts_with("search\n") {
                query(&body)
            } else {
                manage(&body)
            };
            let _ = s.write_all(response.unwrap_or_else(error).as_bytes());
        });
}

struct Permit(&'static AtomicUsize);
impl Permit {
    fn take(counter: &'static AtomicUsize, max: usize) -> Option<Self> {
        counter
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < max).then_some(n + 1)
            })
            .ok()
            .map(|_| Self(counter))
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn error(msg: &str) -> String {
    json::object! {protocol:1,error:msg}.dump()
}
fn query(body: &str) -> Reply {
    let mut fields = body.split('\n');
    let (Some("search"), Some(region), Some(page), Some(refresh), Some(keyword), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Err(BAD);
    };
    let refresh = match refresh {
        "0" => false,
        "1" => true,
        _ => return Err(BAD),
    };
    let page = page
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=10000).contains(n))
        .ok_or(BAD)?;
    if keyword.chars().any(char::is_control)
        || !(1..=64).contains(&keyword.chars().count())
        || keyword.trim().is_empty()
        || !matches!(
            region,
            "all" | "ap-east-1" | "ap-southeast-1" | "us-east-1" | "eu-central-1"
        )
    {
        return Err(BAD);
    }
    search::query(keyword.trim(), region, page, refresh)
}

#[derive(Default)]
struct Share {
    key: String,
    listener: Option<TcpListener>,
    generation: u64,
}
static SHARE: Mutex<Share> = Mutex::new(Share {
    key: String::new(),
    listener: None,
    generation: 0,
});

fn valid(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn load(root: &Path) -> io::Result<String> {
    let f = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join(FILE))?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o077 != 0 || meta.len() != 64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut key = String::new();
    f.take(65).read_to_string(&mut key)?;
    if !valid(&key) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(key)
}
fn replace_key(root: &Path) -> io::Result<String> {
    let mut bytes = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = root.join(format!(".lobby-{}.tmp", std::process::id()));
    // A leftover file from a terminated daemon can be unlinked, never opened for truncation.
    let _ = fs::remove_file(&tmp);
    let mut out = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = out
        .write_all(key.as_bytes())
        .and_then(|_| out.sync_all())
        .and_then(|_| fs::rename(&tmp, root.join(FILE)));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map(|_| key)
}
impl Share {
    fn open(&mut self) -> Result<(), &'static str> {
        if self.listener.is_some() {
            return Ok(());
        }
        let socket = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).map_err(|_| BIND)?;
        socket.set_nonblocking(true).map_err(|_| BIND)?;
        let generation = self.generation.wrapping_add(1);
        thread::Builder::new()
            .name("lobby-listener".into())
            .spawn(move || player::listen(generation))
            .map_err(|_| BIND)?;
        self.generation = generation;
        self.listener = Some(socket);
        Ok(())
    }
    fn snapshot(&self) -> String {
        json::object!{protocol:1,enabled:!self.key.is_empty(),active:self.listener.is_some(),port:PORT,key:self.key.as_str()}.dump()
    }
    fn authorize(&self, key: &str) -> bool {
        self.listener.is_some()
            && valid(key)
            && self.key.len() == key.len()
            && self
                .key
                .bytes()
                .zip(key.bytes())
                .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                == 0
    }
}

pub(super) fn restore() {
    if let Ok(key) = load(&dst_protocol::data()) {
        let mut share = SHARE.lock().unwrap();
        share.key = key;
        // An occupied optional port must never prevent normal room operation.
        let _ = share.open();
    }
}
fn manage(action: &str) -> Reply {
    let root = dst_protocol::data();
    let mut share = SHARE.lock().unwrap();
    match action {
        "status" => (),
        "enable" | "rotate" => {
            if action == "rotate" && share.key.is_empty() {
                return Err("请先开启玩家链接");
            }
            let started = share.listener.is_none();
            share.open()?;
            if share.key.is_empty() || action == "rotate" {
                match replace_key(&root) {
                    Ok(key) => share.key = key,
                    Err(_) => {
                        if started {
                            share.listener = None
                        }
                        return Err(SAVE);
                    }
                }
            }
        }
        "disable" => {
            if let Err(e) = fs::remove_file(root.join(FILE)) {
                if e.kind() != io::ErrorKind::NotFound {
                    return Err(SAVE);
                }
            }
            share.listener = None;
            share.key.clear();
        }
        _ => return Err("无效的大厅查询操作"),
    }
    Ok(share.snapshot())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_is_read_only_and_bounded() {
        for bad in [
            "enable",
            "status",
            "rooms-list\n",
            "search\nall\n0\n0\n1",
            "search\nall\n1\n0\n  ",
            "search\nall\n1\n0\nx\nstatus",
            "search\nall\n1\n2\nx",
            "search\nhttps://example.com\n1\n0\nx",
            "search\nall\n1\n0\ngame\rname",
            &format!("search\nall\n1\n0\n{}", "松".repeat(65)),
        ] {
            assert_eq!(query(bad), Err(BAD));
        }
        assert!(error(BAD).starts_with("{\"protocol\":1,\"error\""));
        assert!(!Share::default().authorize(""));
    }
    #[test]
    fn persisted_key_is_private_replaceable_and_never_follows_links() {
        let root = std::env::temp_dir().join(format!("lobby-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let key = replace_key(&root).unwrap();
        assert!(valid(&key));
        assert_eq!(load(&root).unwrap(), key);
        let next = replace_key(&root).unwrap();
        assert_ne!(key, next);
        fs::rename(root.join(FILE), root.join("original")).unwrap();
        std::os::unix::fs::symlink("original", root.join(FILE)).unwrap();
        assert!(load(&root).is_err());
        replace_key(&root).unwrap();
        assert_eq!(fs::read_to_string(root.join("original")).unwrap(), next);
        fs::remove_dir_all(root).unwrap();
    }
}

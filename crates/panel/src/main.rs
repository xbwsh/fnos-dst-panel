use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
mod icons;
const ROOT: &str = "/app/dstpanel";
fn socket() -> PathBuf {
    PathBuf::from(env::var_os("TRIM_APPDEST").expect("missing TRIM_APPDEST")).join("app.sock")
}

// fnOS provides these headers only after validating its own session.
// Never expose this HTTP handler on TCP or a publicly writable socket.
fn administrator(headers: &str) -> Result<(), &'static str> {
    let mut uid = None;
    let mut role = None;
    for line in headers.lines().skip(1).take_while(|l| !l.is_empty()) {
        let (key, value) = line.split_once(':').ok_or("400 Bad Request")?;
        if key.trim() != key || key.is_empty() {
            return Err("400 Bad Request");
        }
        let slot = if key.eq_ignore_ascii_case("X-Trim-Userid") {
            &mut uid
        } else if key.eq_ignore_ascii_case("X-Trim-Isadmin") {
            &mut role
        } else {
            continue;
        };
        if slot.replace(value.trim()).is_some() {
            return Err("400 Bad Request");
        }
    }
    let id = uid.ok_or("401 Unauthorized")?;
    if !id.bytes().all(|v| v.is_ascii_digit()) || id.parse::<u32>().is_err() {
        return Err("401 Unauthorized");
    }
    if role != Some("true") {
        return Err("403 Forbidden");
    }
    Ok(())
}

fn header<'a>(headers: &'a str, key: &str) -> Option<&'a str> {
    headers
        .lines()
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim())
}

fn archive_upload(mut s: &UnixStream, headers: &str, initial: &[u8]) -> io::Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let len = header(headers, "Content-Length")
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| (1..=512 * 1024 * 1024).contains(n) && *n >= initial.len())
        .ok_or_else(invalid)?;
    if header(headers, "Transfer-Encoding").is_some() {
        return Err(invalid());
    }
    let root = dst_protocol::data();
    let _guard = dst_protocol::archive_guard(&root)?;
    if dst_protocol::stopping() {
        return Err(invalid());
    }
    let dir = root.join("archive-inbox");
    fs::create_dir_all(&dir)?;
    if dir.is_symlink() {
        return Err(invalid());
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let lock = fs::File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(dir.join(".lock"))?;
    lock.try_lock().map_err(|_| invalid())?;
    let mut used = 0u64;
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_name() == ".lock" {
            continue;
        }
        let m = entry.metadata()?;
        if entry.file_name() == ".part" || m.modified()?.elapsed().is_ok_and(|v| v.as_secs() > 3600)
        {
            fs::remove_file(entry.path())?
        } else {
            used = used.saturating_add(m.len())
        }
    }
    if used.saturating_add(len as u64) > 1024 * 1024 * 1024 {
        return Err(invalid());
    }
    let mut rand = [0; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut rand)?;
    let key = format!("{:032x}", u128::from_ne_bytes(rand));
    let tmp = dir.join(".part");
    let mut file = fs::File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(initial)?;
        s.set_read_timeout(Some(Duration::from_secs(15)))?;
        let mut left = len - initial.len();
        let mut buf = [0; 65536];
        let start = Instant::now();
        while left > 0 {
            if start.elapsed().as_secs() > 600 {
                return Err(invalid());
            }
            let n = s.read(&mut buf[..left.min(65536)])?;
            if n == 0 {
                return Err(invalid());
            }
            file.write_all(&buf[..n])?;
            left -= n
        }
        file.sync_all()?;
        fs::rename(&tmp, dir.join(&key))?;
        Ok(key)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn upload(mut s: &UnixStream, headers: &str, initial: &[u8]) -> io::Result<bool> {
    let Some(slot) = header(headers, "X-DST-Slot") else {
        return Ok(false);
    };
    let Some(len) = header(headers, "Content-Length").and_then(|s| s.parse::<usize>().ok()) else {
        return Ok(false);
    };
    if (!dst_protocol::route::SLOTS.contains(&slot)
        && !matches!(slot, "linux_Mod.zip" | "starvejit.tar.gz"))
        || !(1..=96 * 1024 * 1024).contains(&len)
        || initial.len() > len
        || header(headers, "Transfer-Encoding").is_some()
    {
        return Ok(false);
    }
    let root = dst_protocol::data();
    let lock = fs::File::options()
        .append(true)
        .create(true)
        .open(root.join("steam.lock"))?;
    if lock.try_lock().is_err() || dst_protocol::stopping() {
        return Ok(false);
    }
    let dir = root.join("steam-import");
    fs::create_dir_all(&dir)?;
    let tmp = dir.join("upload.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(initial)?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let mut left = len - initial.len();
    let mut buf = [0; 65536];
    while left > 0 {
        if Instant::now() >= deadline || dst_protocol::stopping() {
            return Ok(false);
        }
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        let n = s.read(&mut buf[..left.min(65536)])?;
        if n == 0 {
            return Ok(false);
        }
        file.write_all(&buf[..n])?;
        left -= n;
    }
    fs::rename(tmp, dir.join(slot))?;
    Ok(true)
}
fn serve(mut s: UnixStream) -> io::Result<()> {
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    let end = Instant::now() + Duration::from_secs(3);
    let mut buf = [0; 32768];
    let mut n = 0;
    let pos = loop {
        if n == buf.len() || Instant::now() >= end {
            return Ok(());
        }
        s.set_read_timeout(Some(end.saturating_duration_since(Instant::now())))?;
        let k = s.read(&mut buf[n..])?;
        if k == 0 {
            return Ok(());
        }
        let from = n.saturating_sub(3);
        n += k;
        if let Some(i) = buf[from..n].windows(4).position(|x| x == b"\r\n\r\n") {
            break from + i + 4;
        }
    };
    let Ok(headers) = std::str::from_utf8(&buf[..pos]) else {
        return Ok(());
    };
    let mut parts = headers.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("");
    let uri = parts.next().unwrap_or("").split('?').next().unwrap_or("");
    let mut writer = &s;
    let mut reply = |status: &str, mime: &str, b: &str| -> io::Result<()> {
        let s = &mut writer;
        write!(s,"HTTP/1.1 {status}\r\nContent-Type: {mime}; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; img-src 'self' data: https://images.steamusercontent.com https://steamuserimages-a.akamaihd.net\r\nContent-Length: {}\r\n\r\n",b.len())?;
        s.write_all(b.as_bytes())
    };
    if method == "GET" && uri == "/health" {
        return reply("200 OK", "application/json", "{}");
    }
    if let Err(status) = administrator(headers) {
        return reply(
            status,
            "text/plain",
            "请使用飞牛管理员账号登录后，从飞牛桌面重新打开饥荒联机版开服管理。",
        );
    }
    if method == "POST" {
        let rooms = uri == "/app/dstpanel/api/rooms";
        let lobby = uri == "/app/dstpanel/api/lobby";
        let importing = uri == "/app/dstpanel/api/archive/upload";
        let action = if lobby {
            "lobby"
        } else if rooms || importing {
            "rooms"
        } else {
            "steamcmd"
        };
        // Browser forms cannot add this header. Do not enable cross-origin preflight.
        if !headers
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once(':'))
            .any(|(k, v)| k.eq_ignore_ascii_case("X-DST-Action") && v.trim() == action)
            || headers
                .lines()
                .filter_map(|l| l.split_once(':'))
                .any(|(k, v)| k.eq_ignore_ascii_case("Sec-Fetch-Site") && v.trim() != "same-origin")
        {
            return reply("403 Forbidden", "application/json", "{}");
        }
        if importing {
            return match archive_upload(&s, headers, &buf[pos..n]) {
                Ok(k) => reply("200 OK", "application/json", &format!(r#"{{"key":"{k}"}}"#)),
                Err(_) => reply(
                    "400 Bad Request",
                    "application/json",
                    r#"{"error":"上传失败，请检查文件大小、可用空间或是否有其他上传任务"}"#,
                ),
            };
        }
        if rooms || lobby {
            let limit = if lobby {
                dst_protocol::LOBBY_LIMIT
            } else {
                dst_protocol::ROOM_LIMIT
            };
            let len = header(headers, "Content-Length")
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or_default();
            if !(1..=limit).contains(&len)
                || n - pos > len
                || header(headers, "Transfer-Encoding").is_some()
            {
                return reply(
                    "400 Bad Request",
                    "application/json",
                    r#"{"error":"配置长度无效"}"#,
                );
            }
            let mut message = if lobby {
                dst_protocol::LOBBY
            } else {
                b"rooms-save\n"
            }
            .to_vec();
            message.extend_from_slice(&buf[pos..n]);
            let start = message.len();
            message.resize(11 + len, 0);
            let mut input = &s;
            input.read_exact(&mut message[start..])?;
            return match dst_protocol::request(&message) {
                Ok(body) if body.starts_with("{\"protocol\":1,\"error\"") => {
                    reply("409 Conflict", "application/json", &body)
                }
                Ok(body) => reply("200 OK", "application/json", &body),
                Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
            };
        }
        if uri == "/app/dstpanel/api/steam/import" {
            let socket = s.try_clone()?;
            let result = upload(&socket, headers, &buf[pos..n]).unwrap_or(false);
            return if result {
                reply("200 OK", "application/json", "{}")
            } else {
                reply(
                    "409 Conflict",
                    "application/json",
                    r#"{"error":"上传失败，请检查任务状态、文件大小和磁盘空间"}"#,
                )
            };
        }
        if uri == "/app/dstpanel/api/steam/scan" {
            let scan = match header(headers, "X-DST-Component") {
                None | Some("all") => b"steam-scan\n",
                Some("game") => b"scan-game!\n",
                Some("steam") => b"scan-steam\n",
                _ => return reply("400 Bad Request", "application/json", "{}"),
            };
            return match dst_protocol::request(scan) {
                Ok(body) => reply("202 Accepted", "application/json", &body),
                Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
            };
        }
        if uri == "/app/dstpanel/api/task/cancel" {
            let id = header(headers, "X-DST-Task").unwrap_or("");
            if id.is_empty()
                || id.len() > 64
                || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            {
                return reply(
                    "400 Bad Request",
                    "application/json",
                    r#"{"error":"无效任务编号"}"#,
                );
            }
            let mut payload = [b' '; 75];
            payload[..11].copy_from_slice(b"cancel-job\n");
            payload[11..11 + id.len()].copy_from_slice(id.as_bytes());
            return match dst_protocol::request(&payload) {
                Ok(body) if body.contains("\"accepted\":true") => {
                    reply("202 Accepted", "application/json", &body)
                }
                Ok(body) => reply("409 Conflict", "application/json", &body),
                Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
            };
        }
        if uri.starts_with("/app/dstpanel/api/game/") {
            let mut request = match uri {
                "/app/dstpanel/api/game/install" => *b"game-insta\n",
                "/app/dstpanel/api/game/update" => *b"game-updta\n",
                "/app/dstpanel/api/game/validate" => *b"game-testa\n",
                _ => return reply("404 Not Found", "application/json", "{}"),
            };
            match header(headers, "X-DST-Region").unwrap_or("auto") {
                "china" => request[9] = b'c',
                "auto" => {}
                _ => {
                    return reply(
                        "400 Bad Request",
                        "application/json",
                        r#"{"error":"无效的下载地区"}"#,
                    )
                }
            }
            return match dst_protocol::request(&request) {
                Ok(body) if body.contains("\"accepted\":true") => {
                    reply("202 Accepted", "application/json", &body)
                }
                Ok(body) => reply("409 Conflict", "application/json", &body),
                Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
            };
        }
        let req = match uri {
            "/app/dstpanel/api/steam/install" => b"steam-inst\n",
            "/app/dstpanel/api/steam/update" => b"steam-updt\n",
            "/app/dstpanel/api/steam/verify" => b"steam-test\n",
            _ => return reply("404 Not Found", "application/json", "{}"),
        };
        let mode = header(headers, "X-DST-Route").unwrap_or("smart");
        if mode.len() > 64 || dst_protocol::route::Route::parse(mode).is_none() {
            return reply(
                "400 Bad Request",
                "application/json",
                r#"{"error":"请选择有效线路或输入 HTTP / SOCKS5H 代理地址"}"#,
            );
        }
        let mut payload = [b' '; 75];
        payload[..6].copy_from_slice(b"route-");
        payload[6..11].copy_from_slice(&req[6..]);
        payload[11..11 + mode.len()].copy_from_slice(mode.as_bytes());
        return match dst_protocol::request(&payload) {
            Ok(body) if body.contains("\"accepted\":true") => {
                reply("202 Accepted", "application/json", &body)
            }
            Ok(body) => reply("409 Conflict", "application/json", &body),
            Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
        };
    }
    if method != "GET" {
        return reply("405 Method Not Allowed", "text/plain", "GET or POST only");
    }
    if let Some(path) = uri.strip_prefix("/app/dstpanel/backup/") {
        let open = || -> Option<(fs::File, u16, &str)> {
            let (id, key) = path.split_once('/')?;
            let id = id.parse::<u16>().ok()?;
            if !(1..=32).contains(&id)
                || key.len() != 32
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            let mut dir = dst_protocol::data();
            for name in ["rooms", &format!("room-{id:03}"), "backups", key] {
                dir.push(name);
                if !fs::symlink_metadata(&dir).ok()?.is_dir() {
                    return None;
                }
            }
            let path = dir.join("world.tar.gz");
            if !fs::symlink_metadata(&path).ok()?.is_file() {
                return None;
            }
            Some((fs::File::open(path).ok()?, id, key))
        };
        if let Some((mut file, id, key)) = open() {
            s.set_write_timeout(Some(Duration::from_secs(30)))?;
            write!(writer,"HTTP/1.1 200 OK\r\nContent-Type: application/gzip\r\nContent-Disposition: attachment; filename=\"dst-room-{id}-{key}.tar.gz\"\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",file.metadata()?.len())?;
            io::copy(&mut file, &mut writer)?;
            return Ok(());
        }
        return reply("404 Not Found", "text/plain", "备份不存在");
    }
    if let Some(key) = uri.strip_prefix("/app/dstpanel/cover/") {
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        let load = || -> io::Result<Vec<u8>> {
            if key.len() != 16 || !key.bytes().all(|v| v.is_ascii_hexdigit()) {
                return Err(missing());
            }
            let dir = dst_protocol::data().join("workshop-cache-v1");
            let file = dir.join(format!("{key}.img"));
            if dir.is_symlink() || !fs::symlink_metadata(&file)?.is_file() {
                return Err(missing());
            }
            let mut bytes = Vec::new();
            fs::File::open(file)?
                .take(2_097_153)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 2_097_152 {
                return Err(missing());
            }
            Ok(bytes)
        };
        if let Ok(bytes) = load() {
            if let Some(mime) = dst_protocol::cover_type(&bytes) {
                write!(writer,"HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nCache-Control: private, max-age=3600\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\n\r\n",bytes.len())?;
                return writer.write_all(&bytes);
            }
        }
        return reply("404 Not Found", "text/plain", "");
    }
    if uri == "/app/dstpanel/icon.png" {
        let bytes = include_bytes!("../../../packaging/fnos/ICON_256.PNG");
        write!(writer,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nCache-Control: private, no-cache\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\n\r\n",bytes.len())?;
        return writer.write_all(bytes);
    }
    if let Some(name) = uri.strip_prefix("/app/dstpanel/world-icons/") {
        let Some(bytes) = icons::get(name) else {
            return reply("404 Not Found", "text/plain", "Not found");
        };
        write!(writer,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nCache-Control: private, max-age=604800\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\n\r\n",bytes.len())?;
        return writer.write_all(bytes);
    }
    match uri {
        ROOT | "/app/dstpanel/" | "/app/dstpanel/preview/" | "/app/dstpanel/preview" => reply(
            "200 OK",
            "text/html",
            include_str!("../../../frontend/dist/index.html"),
        ),
        "/app/dstpanel/panel.js" => reply(
            "200 OK",
            "text/javascript",
            include_str!("../../../frontend/dist/panel.js"),
        ),
        "/app/dstpanel/panel.css" => reply(
            "200 OK",
            "text/css",
            include_str!("../../../frontend/dist/panel.css"),
        ),
        "/app/dstpanel/api/rooms" => match dst_protocol::request(b"rooms-list\n") {
            Ok(body) => reply("200 OK", "application/json", &body),
            Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
        },
        "/app/dstpanel/api/steam" => match dst_protocol::request(b"steam-info\n") {
            Ok(body) => reply("200 OK", "application/json", &body),
            Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
        },
        "/app/dstpanel/api/snapshot" => match dst_protocol::snapshot() {
            Ok(body) => reply("200 OK", "application/json", &body),
            Err(_) => reply("503 Service Unavailable", "application/json", "{}"),
        },
        _ => reply("404 Not Found", "text/plain", "Not found"),
    }
}

fn main() -> io::Result<()> {
    let path = socket();
    if env::args().nth(1).as_deref() == Some("check") {
        let mut s = UnixStream::connect(&path)?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut b = [0; 12];
        s.read_exact(&mut b)?;
        return if &b == b"HTTP/1.1 200" {
            Ok(())
        } else {
            Err(io::ErrorKind::InvalidData.into())
        };
    }
    if let Ok(info) = fs::symlink_metadata(&path) {
        if !info.file_type().is_socket() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        match UnixStream::connect(&path) {
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(&path)?,
            _ => return Err(io::ErrorKind::AddrInUse.into()),
        }
    }
    let server = Arc::new(UnixListener::bind(&path)?);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    for _ in 0..6 {
        let sock = server.clone();
        std::thread::spawn(move || {
            for conn in sock.incoming().flatten() {
                let _ = serve(conn);
            }
        });
    }
    loop {
        std::thread::park()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_icon_catalog() {
        for row in include_str!("../../../web/world.tsv").lines() {
            let key = row.split('\t').nth(3).unwrap();
            let png = icons::get(&format!("{key}.png")).unwrap();
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
        assert!(icons::get("../day.png").is_none());
    }
    #[test]
    fn backup_download() {
        const KEY: &str = "1234567890abcdef1234567890abcdef";
        if std::env::var_os("DST_DOWNLOAD_FIXTURE").is_none() {
            let tmp = std::env::temp_dir().join(format!("download-{}", std::process::id()));
            fs::create_dir(&tmp).unwrap();
            let ok = std::process::Command::new(std::env::current_exe().unwrap())
                .env("TRIM_PKGVAR", &tmp)
                .env("TRIM_APPDEST", &tmp)
                .env("DST_DOWNLOAD_FIXTURE", "1")
                .args(["--exact", "tests::backup_download"])
                .status()
                .unwrap();
            fs::remove_dir_all(tmp).unwrap();
            assert!(ok.success());
            return;
        }
        let folder = dst_protocol::data()
            .join("rooms/room-001/backups")
            .join(KEY);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("world.tar.gz");
        fs::write(&file, b"archive-bytes").unwrap();
        let upload = |len: usize, admin: bool| {
            let (mut client, server) = UnixStream::pair().unwrap();
            let headers = if admin {
                "X-Trim-Userid: 1000\r\nX-Trim-Isadmin: true\r\n"
            } else {
                ""
            };
            write!(client,"POST /app/dstpanel/api/archive/upload HTTP/1.1\r\n{headers}X-DST-Action: rooms\r\nContent-Length: {len}\r\n\r\nabc").unwrap();
            client.shutdown(std::net::Shutdown::Write).unwrap();
            serve(server).unwrap();
            let mut response = String::new();
            client.read_to_string(&mut response).unwrap();
            response
        };
        assert!(upload(3, false).starts_with("HTTP/1.1 401"));
        assert!(upload(4, true).starts_with("HTTP/1.1 400"));
        assert!(!dst_protocol::data().join("archive-inbox/.part").exists());
        let ok = upload(3, true);
        assert!(ok.starts_with("HTTP/1.1 200"));
        let ticket = ok
            .split("\"key\":\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        assert_eq!(
            fs::read(dst_protocol::data().join("archive-inbox").join(ticket)).unwrap(),
            b"abc"
        );
        let request = |key: &str, admin: bool| {
            let (mut c, s) = UnixStream::pair().unwrap();
            let headers = if admin {
                "X-Trim-Userid: 1000\r\nX-Trim-Isadmin: true\r\n"
            } else {
                ""
            };
            write!(
                c,
                "GET /app/dstpanel/backup/1/{key} HTTP/1.1\r\n{headers}\r\n"
            )
            .unwrap();
            serve(s).unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        assert!(request(KEY, false).starts_with("HTTP/1.1 401"));
        assert!(request("../file", true).starts_with("HTTP/1.1 404"));
        let response = request(KEY, true);
        assert!(response.contains("Content-Disposition: attachment"));
        assert!(response.ends_with("archive-bytes"));
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", &file).unwrap();
        assert!(request(KEY, true).starts_with("HTTP/1.1 404"));
    }
    #[test]
    fn gateway_roles() {
        for (headers, expected) in [
            ("", 401),
            ("X-Trim-Userid: 1000", 403),
            ("X-Trim-Isadmin: true", 401),
            ("X-Trim-Userid: abc\nX-Trim-Isadmin: true", 401),
            ("X-Trim-Userid: 1000\nX-Trim-Isadmin: false", 403),
            (
                "X-Trim-Userid: 1000\nX-Trim-Isadmin: true\nx-trim-isadmin: false",
                400,
            ),
            ("x-trim-userid: 1000\nx-trim-isadmin: true", 200),
        ] {
            let head = format!("GET /app/dstpanel HTTP/1.1\n{headers}\n\n");
            assert_eq!(
                &administrator(&head).err().unwrap_or("200 OK")[..3],
                expected.to_string()
            );
        }
    }
}

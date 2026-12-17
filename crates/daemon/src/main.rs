mod lobby;
mod network;
mod rooms;
mod steam;
use dst_protocol::{data, snapshot, socket};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    time::{Duration, Instant},
};

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("mod-schema") {
        return steam::schema::worker();
    }
    if std::env::args().nth(1).as_deref() == Some("check") {
        return snapshot().map(|_| ());
    }
    let path = socket();
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if !meta.file_type().is_socket() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        match UnixStream::connect(&path) {
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(&path)?,
            _ => return Err(io::ErrorKind::AddrInUse.into()),
        }
    }
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    steam::recover(&data())?;
    steam::updates::restore(&data());
    steam::jit::recover(&data()).map_err(io::Error::other)?;
    steam::jit::schedule(data());
    steam::catalog::schedule(data());
    steam::workshop::queue::initialize(&data());
    lobby::restore();
    // Submit timers through the same serialized dispatcher as manual room operations.
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(60));
        if dst_protocol::stopping() {
            continue;
        }
        let _ = dst_protocol::request(b"rooms-save\narchive-tick");
    });
    let mut cache = String::new();
    let mut last = Instant::now();
    for conn in listener.incoming() {
        let Ok(mut s) = conn else { continue };
        let timeout = Some(Duration::from_secs(2));
        if s.set_read_timeout(timeout).is_err() || s.set_write_timeout(timeout).is_err() {
            continue;
        }
        let mut req = [0; 11];
        if s.read_exact(&mut req).is_err() {
            continue;
        }
        if &req == dst_protocol::LOBBY {
            // A cold lobby cache can require several seconds of network I/O.
            // Never block the room supervisor, Steam jobs or snapshot polls.
            lobby::dispatch(s);
        } else if matches!(&req, b"rooms-save\n" | b"rooms-list\n" | b"queue-pump\n") {
            let mut body = String::new();
            if &req == b"rooms-save\n"
                && ((&mut s)
                    .take((dst_protocol::ROOM_LIMIT + 1) as u64)
                    .read_to_string(&mut body)
                    .is_err()
                    || body.len() > dst_protocol::ROOM_LIMIT)
            {
                continue;
            }
            // Even listing rooms can run recovery. Workers keep an additional
            // shared guard through cleanup when they outlive this request.
            let root = data();
            let response = match dst_protocol::archive_guard(&root) {
                Ok(_guard) if !dst_protocol::stopping() => {
                    if &req == b"queue-pump\n" {
                        steam::workshop::queue::pump(&root);
                        r#"{"protocol":1,"ok":true}"#.into()
                    } else {
                        rooms::request(&root, (&req == b"rooms-save\n").then_some(body.as_str()))
                    }
                }
                _ => r#"{"protocol":1,"error":"应用正在停用或无法取得存档锁，请稍后重试"}"#.into(),
            };
            let _ = s.write_all(response.as_bytes());
        } else if &req == b"snapshot/1\n" {
            if cache.is_empty() || last.elapsed() >= Duration::from_secs(5) {
                cache = dst_dst::inspect(&data());
                last = Instant::now();
            }
            let _ = s.write_all(cache.as_bytes());
        } else if matches!(&req, b"steam-scan\n" | b"scan-steam\n" | b"scan-game!\n") {
            let _ = s.write_all(steam::updates::start(data(), &req).as_bytes());
        } else if &req == b"steam-info\n" {
            let _ = s.write_all(steam::info(&data()).as_bytes());
        } else if &req == b"cancel-job\n" {
            let mut id = [0; 64];
            if s.read_exact(&mut id).is_err() {
                continue;
            }
            if let Ok(value) = std::str::from_utf8(&id) {
                let _ = s.write_all(steam::task::cancel(value.trim_end()).as_bytes());
            }
        } else if let Some(job) = steam::game::Job::parse(&req) {
            let _ = s.write_all(steam::game::start(data(), job).as_bytes());
        } else {
            let mut route = dst_protocol::route::Route::Smart;
            if &req[..6] == b"route-" {
                let mut value = [0; 64];
                if s.read_exact(&mut value).is_err() {
                    continue;
                }
                let Some(mode) = std::str::from_utf8(&value)
                    .ok()
                    .and_then(|v| dst_protocol::route::Route::parse(v.trim_end()))
                else {
                    continue;
                };
                route = mode;
                req[..6].copy_from_slice(b"steam-");
            }
            if let Some(action) = steam::Action::parse(&req) {
                let _ = s.write_all(steam::start(data(), action, route).as_bytes());
            }
        }
    }
    Ok(())
}

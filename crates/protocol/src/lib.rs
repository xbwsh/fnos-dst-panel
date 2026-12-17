pub mod route;
use std::{
    env,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

pub fn data() -> PathBuf {
    PathBuf::from(env::var_os("TRIM_PKGVAR").expect("TRIM_PKGVAR missing"))
}
pub fn socket() -> PathBuf {
    runtime().join("daemon.sock")
}
pub fn runtime() -> PathBuf {
    PathBuf::from(env::var_os("TRIM_APPDEST").expect("TRIM_APPDEST missing"))
}
pub fn stopping() -> bool {
    runtime().join(".stopping").exists()
}

// fnOS takes this lock exclusively before terminating either service. It is
// independent of steam.lock so a backup can run while the game is online.
pub fn archive_guard(root: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::File::options()
        .create(true)
        .read(true)
        .append(true)
        .mode(0o600)
        .open(root.join("archive.lock"))?;
    file.try_lock_shared()?;
    Ok(file)
}

pub fn snapshot() -> io::Result<String> {
    request(b"snapshot/1\n")
}
pub const ROOM_LIMIT: usize = 32768;
pub const LOBBY_LIMIT: usize = 384;
pub const LOBBY: &[u8; 11] = b"lobby-call\n";
pub fn request(message: &[u8]) -> io::Result<String> {
    let lobby = message.starts_with(LOBBY);
    assert!(
        matches!(message.len(), 11 | 75)
            || (message.starts_with(b"rooms-save\n") && message.len() <= ROOM_LIMIT + 11)
            || (lobby && message.len() <= LOBBY_LIMIT + 11)
    );
    let mut stream = UnixStream::connect(socket())?;
    stream.set_read_timeout(Some(Duration::from_secs(if lobby { 14 } else { 5 })))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(message)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    // A room list can include 32 edited worlds, 256 Workshop entries and
    // job history. Never accept a truncated JSON prefix, even if it ends in }.
    let limit = if message.starts_with(b"rooms-") {
        8 * 1024 * 1024
    } else {
        1024 * 1024
    };
    read_response(stream, limit)
}

fn read_response(stream: impl Read, limit: usize) -> io::Result<String> {
    let mut text = String::new();
    stream.take(limit as u64 + 1).read_to_string(&mut text)?;
    if text.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "daemon response too large",
        ));
    }
    if !text.starts_with("{\"protocol\":1,") || !text.ends_with('}') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

#[test]
fn never_accept_an_overlong_reply_ending_at_a_nested_object() {
    let input = br#"{"protocol":1,"rooms":[{"id":1}]}"#;
    let end = input.len() - 2;
    assert_eq!(input[end - 1], b'}');
    let err = read_response(&input[..], end).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::FileTooLarge);
    assert_eq!(
        read_response(&input[..], input.len()).unwrap().as_bytes(),
        input
    );
}

pub fn cover_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if data.starts_with(b"GIF89a") || data.starts_with(b"GIF87a") {
        Some("image/gif")
    } else {
        None
    }
}

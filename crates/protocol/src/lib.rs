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
pub fn request(message: &[u8]) -> io::Result<String> {
    assert!(
        matches!(message.len(), 11 | 75)
            || (message.starts_with(b"rooms-save\n") && message.len() <= ROOM_LIMIT + 11)
    );
    let mut stream = UnixStream::connect(socket())?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(message)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut text = String::new();
    stream.take(1024 * 1024).read_to_string(&mut text)?;
    if !text.starts_with("{\"protocol\":1,") || !text.ends_with('}') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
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

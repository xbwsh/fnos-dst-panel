//! Linux PTY for line-buffered SteamCMD output. No interactive stdin.
use super::*;
use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
use std::process::Child;

const O_NOCTTY: i32 = 0o400;
const O_NONBLOCK: i32 = 0o4000;
const WINDOW: usize = 16384;

fn pair() -> io::Result<(File, File)> {
    unsafe extern "C" {
        fn grantpt(fd: i32) -> i32;
        fn unlockpt(fd: i32) -> i32;
        fn ptsname_r(fd: i32, buf: *mut u8, size: usize) -> i32;
    }
    let master = File::options()
        .read(true)
        .write(true)
        .custom_flags(O_NOCTTY | O_NONBLOCK)
        .open("/dev/ptmx")?;
    let fd = master.as_raw_fd();
    let mut path = [0u8; 128];
    // master owns fd for every call. ptsname_r writes at most path.len() bytes.
    if unsafe { grantpt(fd) != 0 || unlockpt(fd) != 0 } {
        return Err(io::Error::last_os_error());
    }
    let rc = unsafe { ptsname_r(fd, path.as_mut_ptr(), path.len()) };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc));
    }
    let path = std::ffi::CStr::from_bytes_until_nul(&path)
        .ok()
        .and_then(|v| v.to_str().ok())
        .ok_or(io::ErrorKind::InvalidData)?;
    let slave = File::options()
        .read(true)
        .write(true)
        .custom_flags(O_NOCTTY)
        .open(path)?;
    Ok((master, slave))
}

pub(super) struct Console {
    master: Option<File>,
    bytes: Vec<u8>,
    fallback: PathBuf,
}
impl Console {
    pub(super) fn spawn(
        cmd: &mut Command,
        dir: &Path,
        fallback: PathBuf,
    ) -> io::Result<(Child, Self)> {
        let (master, output) = match pair() {
            Ok((m, s)) => (Some(m), s),
            Err(_) => {
                log(dir, "系统未提供伪终端，使用文件采集进度。");
                (None, File::create(&fallback)?)
            }
        };
        // Drop the parent's slave descriptors immediately after spawn.
        cmd.stdout(output.try_clone()?).stderr(output);
        let child = cmd.spawn();
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        Ok((
            child?,
            Self {
                master,
                bytes: Vec::new(),
                fallback,
            },
        ))
    }
    pub(super) fn sample(&mut self) -> String {
        let Some(m) = &mut self.master else {
            return clean(&tail(&self.fallback));
        };
        let mut buf = [0; 8192];
        // Bound work per poll so a chatty process cannot starve stop/idle checks.
        for _ in 0..32 {
            match m.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => self.bytes.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break, // EAGAIN while live or EIO after the last slave closes.
            }
        }
        let excess = self.bytes.len().saturating_sub(WINDOW);
        if excess > 0 {
            self.bytes.drain(..excess);
        }
        clean(&String::from_utf8_lossy(&self.bytes))
    }
}
fn clean(text: &str) -> String {
    let mut chars = text.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => {
                if chars.next() == Some('[') {
                    for v in chars.by_ref() {
                        if ('@'..='~').contains(&v) {
                            break;
                        }
                    }
                }
            }
            '\r' | '\n' => {
                if !out.ends_with('\n') {
                    out.push('\n')
                }
            }
            '\t' => out.push(' '),
            _ if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_updates() {
        assert_eq!(
            clean("one\r\x1b[2Ktwo\r\n\x1b[32mok\x1b[0m"),
            "one\ntwo\nok"
        );
    }
}

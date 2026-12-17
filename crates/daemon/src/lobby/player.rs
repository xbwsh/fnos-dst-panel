//! Optional LAN-only listener. Never forward requests or fnOS headers to the gateway.
use super::{Permit, SHARE};
use std::{
    io::{self, Read, Write},
    net::{IpAddr, TcpStream},
    sync::atomic::AtomicUsize,
    thread,
    time::{Duration, Instant},
};

const HTML: &str = include_str!("../../../../web/lobby/index.html");
const CSS: &str = include_str!("../../../../web/lobby/lobby.css");
const JS: &str = include_str!("../../../../web/lobby/lobby.js");
const POLICY:&str="default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'; style-src 'self'; script-src 'self'; connect-src 'self'";
const BAD: &str = "400 Bad Request";
const DENIED: &str = "403 Forbidden";
const SLOW: &str = "429 Too Many Requests";

fn local(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(addr) if addr.is_private() || addr.is_loopback())
}

pub(super) fn listen(generation: u64) {
    static CLIENTS: AtomicUsize = AtomicUsize::new(0);
    let mut period = Instant::now();
    let mut count = 0;
    loop {
        let connection = {
            // The listener is nonblocking and held only here. Disabling drops
            // the bound socket synchronously, even during an in-flight query.
            let state = SHARE.lock().unwrap();
            let Some(listener) = &state.listener else {
                return;
            };
            if state.generation != generation {
                return;
            }
            listener.accept()
        };
        if period.elapsed() >= Duration::from_secs(1) {
            period = Instant::now();
            count = 0;
        }
        let Ok((stream, addr)) = connection else {
            thread::sleep(Duration::from_millis(75));
            continue;
        };
        count += 1;
        if count > 32 {
            thread::sleep(Duration::from_millis(40));
            continue;
        }
        if !local(addr.ip()) || dst_protocol::stopping() {
            continue;
        }
        let Some(permit) = Permit::take(&CLIENTS, 12) else {
            continue;
        };
        let _ = thread::Builder::new()
            .name("lobby-player".into())
            .spawn(move || {
                let _permit = permit;
                let _ = serve(stream);
            });
    }
}
fn reply(mut s: &TcpStream, status: &str, mime: &str, body: &str) -> io::Result<()> {
    write!(s,"HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: {mime}; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: {POLICY}\r\n\r\n{body}",body.len())
}

#[derive(Debug)]
enum Request<'a> {
    Static(&'static str, &'static str),
    Search(&'a str, usize),
}

fn parse(head: &str) -> Result<Request<'_>, &'static str> {
    let mut lines = head.split("\r\n");
    let mut request = lines.next().ok_or(BAD)?.split(' ');
    let (Some(verb), Some(path), Some("HTTP/1.1" | "HTTP/1.0"), None) = (
        request.next(),
        request.next(),
        request.next(),
        request.next(),
    ) else {
        return Err(BAD);
    };
    let (mut key, mut length) = (None, None);
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(BAD)?;
        if name.trim() != name || name.is_empty() {
            return Err(BAD);
        }
        let value = value.trim();
        if name.eq_ignore_ascii_case("Authorization") {
            if key.replace(value).is_some() {
                return Err(BAD);
            }
        } else if name.eq_ignore_ascii_case("Content-Length") {
            if length
                .replace(value.parse::<usize>().map_err(|_| BAD)?)
                .is_some()
            {
                return Err(BAD);
            }
        } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
            return Err(BAD);
        } else if name.eq_ignore_ascii_case("Sec-Fetch-Site")
            && verb == "POST"
            && value != "same-origin"
        {
            return Err(DENIED);
        }
    }
    if verb == "GET" && length.unwrap_or(0) != 0 {
        return Err(BAD);
    }
    match (verb, path) {
        ("GET", "/") => Ok(Request::Static("text/html", HTML)),
        ("GET", "/lobby.js") => Ok(Request::Static("text/javascript", JS)),
        ("GET", "/lobby.css") => Ok(Request::Static("text/css", CSS)),
        ("GET", "/favicon.ico") => Ok(Request::Static("image/x-icon", "")),
        ("POST", "/search") => {
            let len = length
                .filter(|n| (1..=dst_protocol::LOBBY_LIMIT).contains(n))
                .ok_or(BAD)?;
            let key = key.and_then(|v| v.strip_prefix("Bearer ")).ok_or(DENIED)?;
            Ok(Request::Search(key, len))
        }
        _ => Err("404 Not Found"),
    }
}
fn serve(mut s: TcpStream) -> io::Result<()> {
    static QUERIES: AtomicUsize = AtomicUsize::new(0);
    let fail = |s: &TcpStream, status: &str| reply(s, status, "application/json", "{}");
    let deadline = Instant::now() + Duration::from_secs(4);
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut bytes = [0u8; 8192];
    let mut n = 0;
    let pos = loop {
        if n == bytes.len() || Instant::now() >= deadline {
            return fail(&s, BAD);
        }
        s.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))?;
        let step = s.read(&mut bytes[n..])?;
        if step == 0 {
            return Ok(());
        }
        let from = n.saturating_sub(3);
        n += step;
        if let Some(i) = bytes[from..n].windows(4).position(|s| s == b"\r\n\r\n") {
            break from + i + 4;
        }
    };
    let Ok(header) = std::str::from_utf8(&bytes[..pos - 4]) else {
        return fail(&s, BAD);
    };
    let (key, len) = match parse(header) {
        Ok(Request::Static(mime, body)) => return reply(&s, "200 OK", mime, body),
        Ok(Request::Search(key, len)) => (key, len),
        Err(status) => return fail(&s, status),
    };
    if n - pos > len {
        return fail(&s, BAD);
    }
    let mut body = [0u8; dst_protocol::LOBBY_LIMIT];
    body[..n - pos].copy_from_slice(&bytes[pos..n]);
    let mut received = n - pos;
    while received < len {
        if Instant::now() >= deadline {
            return fail(&s, BAD);
        }
        s.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))?;
        let count = s.read(&mut body[received..len])?;
        if count == 0 {
            return fail(&s, BAD);
        }
        received += count;
    }
    let authorized = || !dst_protocol::stopping() && SHARE.lock().unwrap().authorize(key);
    if !authorized() {
        return fail(&s, DENIED);
    }
    let Some(_permit) = Permit::take(&QUERIES, 4) else {
        return fail(&s, SLOW);
    };
    let Ok(body) = std::str::from_utf8(&body[..len]) else {
        return fail(&s, BAD);
    };
    let result = super::query(body);
    if !authorized() {
        return fail(&s, DENIED);
    }
    match result {
        Ok(json) => reply(&s, "200 OK", "application/json", &json),
        Err(super::BAD) => fail(&s, BAD),
        Err(_) => fail(&s, "503 Service Unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_accept_admin_routes_or_ambiguous_browser_requests() {
        for line in [
            "GET /app/dstpanel/api/rooms HTTP/1.1",
            "POST /api/lobby HTTP/1.1",
            "GET /../config HTTP/1.1",
            "OPTIONS /search HTTP/1.1",
        ] {
            assert!(parse(line).is_err());
        }
        let post = "POST /search HTTP/1.1\r\nContent-Length: 24\r\nAuthorization: Bearer value";
        assert!(matches!(parse(post), Ok(Request::Search("value", 24))));
        for field in [
            "Content-Length: 24",
            "Transfer-Encoding: chunked",
            "Authorization: Bearer other",
            "Sec-Fetch-Site: cross-site",
        ] {
            assert!(parse(&format!("{post}\r\n{field}")).is_err())
        }
        assert!(
            parse("POST /search HTTP/1.1\r\nContent-Length: 2\r\nX-Trim-Isadmin: true").is_err()
        );
        for ip in ["127.0.0.1", "192.168.31.55", "172.16.3.4", "10.5.6.7"] {
            assert!(local(ip.parse().unwrap()))
        }
        for ip in ["203.0.113.5", "172.32.0.1", "192.0.2.9", "::1"] {
            assert!(!local(ip.parse().unwrap()))
        }
    }
}

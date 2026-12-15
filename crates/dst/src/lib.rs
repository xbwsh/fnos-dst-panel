use std::{env, fs, io::Write, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn field<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    s.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
}
fn number(s: &str, key: &str) -> Option<u64> {
    field(s, key)?.split_whitespace().next()?.parse().ok()
}
fn text(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default()
}
pub fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars().take(150) {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}
pub fn binary(p: &Path) -> bool {
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
fn writable(dir: &Path) -> bool {
    let p = dir.join(format!(".probe-{}", std::process::id()));
    let Ok(mut f) = fs::File::create_new(&p) else {
        return false;
    };
    let ok = f.write_all(b"M0").is_ok();
    drop(f);
    fs::remove_file(p).is_ok() && ok
}
pub fn free_kib(path: &Path) -> Option<u64> {
    let r = Command::new("df")
        .arg("-Pk")
        .arg(path)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !r.status.success() {
        return None;
    }
    let s = String::from_utf8(r.stdout).ok()?;
    let parts: Vec<_> = s.lines().last()?.split_whitespace().collect();
    let pct = parts.iter().position(|v| v.ends_with('%'))?;
    parts.get(pct.checked_sub(1)?)?.parse().ok()
}
fn optional(n: Option<u64>) -> String {
    n.map(|v| v.to_string()).unwrap_or_else(|| "null".into())
}
pub fn loader() -> Option<&'static Path> {
    [
        "/lib/ld-linux.so.2",
        "/lib32/ld-linux.so.2",
        "/lib/i386-linux-gnu/ld-linux.so.2",
    ]
    .into_iter()
    .map(Path::new)
    .find(|p| binary(p))
}
pub fn inspect(dir: &Path) -> String {
    let cpu = text("/proc/cpuinfo");
    let mem = text("/proc/meminfo");
    let cores = cpu
        .lines()
        .filter(|s| {
            s.split_once(':')
                .is_some_and(|(k, _)| k.trim() == "processor")
        })
        .count();
    let load = text("/proc/loadavg")
        .split_whitespace()
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n >= 0.)
        .map_or("null".to_string(), |n| n.to_string());
    let sys = env::var("TRIM_SYS_VERSION").unwrap_or_default();
    let game = dir.join("installs/vanilla/bin64/dontstarve_dedicated_server_nullrenderer_x64");
    let steam = dir.join("steamcmd/steamcmd.sh");
    format!(
        concat!(
            r#"{{"protocol":1,"arch":{},"cpu":{},"cores":{},"system":{},"kernel":{},"#,
            r#""load1":{},"total":{},"available":{},"disk":{},"writable":{},"steam":{},"game":{},"ld32":{}}}"#
        ),
        quote(env::consts::ARCH),
        quote(field(&cpu, "model name").unwrap_or("未知")),
        cores,
        quote(&sys),
        quote(text("/proc/sys/kernel/osrelease").trim()),
        load,
        optional(number(&mem, "MemTotal")),
        optional(number(&mem, "MemAvailable")),
        optional(free_kib(dir)),
        writable(dir),
        binary(&steam),
        binary(&game),
        loader().is_some()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proc_units() {
        assert_eq!(number("MemTotal: 2048 kB", "MemTotal"), Some(2048));
        assert_eq!(number("", "MemTotal"), None);
    }
    #[test]
    fn escape() {
        assert_eq!(quote("a\"\nb"), "\"a\\\" b\"");
    }
}

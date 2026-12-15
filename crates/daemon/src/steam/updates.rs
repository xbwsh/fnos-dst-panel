//! Read-only update hints. Downloads and installs always use the original Steam workflows.
use super::{command, interruptible_until, now};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};
#[derive(Default, Copy, Clone)]
struct Check {
    busy: bool,
    failed_at: u64,
    at: u64,
    value: Option<u64>,
}
const EMPTY: Check = Check {
    busy: false,
    failed_at: 0,
    at: 0,
    value: None,
};
static STEAM: Mutex<Check> = Mutex::new(EMPTY);
static GAME: Mutex<Check> = Mutex::new(EMPTY);
pub fn info() -> String {
    let s = *STEAM.lock().unwrap();
    let g = *GAME.lock().unwrap();
    json::object!{busy:s.busy||g.busy,steamBusy:s.busy,gameBusy:g.busy,steamAt:s.at,gameAt:g.at,steamFailedAt:s.failed_at,gameFailedAt:g.failed_at,steam:s.value,game:g.value}.dump()
}
fn fetch(dir: &Path, url: &str) -> Option<String> {
    let r = interruptible_until(
        command("curl", dir).args([
            "--disable",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "6",
            "--max-time",
            "12",
            "--max-filesize",
            "65536",
            "--user-agent",
            "dstpanel",
            url,
        ]),
        dst_protocol::stopping,
    )
    .ok()?;
    if !r.status.success() || r.stdout.len() > 65536 {
        return None;
    }
    String::from_utf8(r.stdout).ok()
}
fn number(s: &str) -> Option<u64> {
    s.parse::<u64>()
        .ok()
        .filter(|v| *v > 0 && *v <= 9_007_199_254_740_991 && v.to_string() == s)
}
fn client(text: &str) -> Option<u64> {
    let mut parts = text.split_whitespace();
    if parts.next()? != r#""steamrt64""# || parts.next()? != "{" || parts.next()? != r#""version""# {
        return None;
    }
    number(parts.next()?.strip_prefix('"')?.strip_suffix('"')?)
}
fn public_build(text: &str) -> Option<u64> {
    let value = json::parse(text).ok()?;
    number(value["data"]["343050"]["depots"]["branches"]["public"]["buildid"].as_str()?)
}
const GAME_CACHE: &str = ".game-version-cache";
const STEAM_CACHE: &str = ".steam-version-cache";
fn cached(dir: &Path, name: &str) -> Option<Check> {
    let raw = std::fs::read_to_string(dir.join(name)).ok()?;
    let (at, value) = raw.split_once(' ')?;
    let at = number(at)?;
    if at > now() {
        return None;
    }
    Some(Check {
        at,
        value: Some(number(value)?),
        ..EMPTY
    })
}
pub fn restore(dir: &Path) {
    *STEAM.lock().unwrap() = cached(dir, STEAM_CACHE).unwrap_or_default();
    *GAME.lock().unwrap() = cached(dir, GAME_CACHE).unwrap_or_default();
}
impl Check {
    fn finish(&mut self, dir: &Path, name: &str, value: Option<u64>) {
        self.busy = false;
        let Some(v) = value else {
            self.failed_at = now();
            return;
        };
        self.at = now();
        self.failed_at = 0;
        self.value = Some(v);
        let tmp = dir.join(format!("{name}.tmp"));
        // A cache write failure must not prevent the current result from being displayed.
        if std::fs::write(&tmp, format!("{} {v}", self.at)).is_ok() {
            let _ = std::fs::rename(tmp, dir.join(name));
        }
    }
}
fn launch(
    dir: PathBuf,
    name: &'static str,
    slot: &'static Mutex<Check>,
    query: fn(&Path) -> Option<u64>,
) {
    let mut state = slot.lock().unwrap();
    if state.busy {
        return;
    }
    state.busy = true;
    if thread::Builder::new()
        .spawn(move || {
            let value = query(&dir);
            slot.lock().unwrap().finish(&dir, name, value);
        })
        .is_err()
    {
        state.busy = false;
        state.failed_at = now();
    }
}
pub fn start(dir: PathBuf, req: &[u8]) -> &'static str {
    if req != b"scan-steam\n" {
        launch(dir.clone(), GAME_CACHE, &GAME, |path| {
            fetch(path, "https://api.steamcmd.net/v1/info/343050").and_then(|t| public_build(&t))
        });
    }
    if req != b"scan-game!\n" {
        launch(dir, STEAM_CACHE, &STEAM, |path| {
            [
                "https://cdn.steamstatic.com/client/steam_cmd_steamrt64",
                "https://client-update.fastly.steamstatic.com/steam_cmd_steamrt64",
            ]
            .iter()
            .find_map(|url| fetch(path, url).and_then(|t| client(&t)))
        });
    }
    r#"{"protocol":1,"accepted":true}"#
}
#[test]
fn retains_last_success_after_failure_and_restart() {
    let dir = std::env::temp_dir().join(format!("dst-cache-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut state = EMPTY;
    state.finish(&dir, GAME_CACHE, Some(12345));
    state.finish(&dir, GAME_CACHE, None);
    assert!(state.failed_at > 0);
    assert_eq!(state.value, Some(12345));
    let restored = cached(&dir, GAME_CACHE).unwrap();
    assert_eq!(restored.at, state.at);
    assert_eq!(restored.value, state.value);
    assert!(cached(&dir, STEAM_CACHE).is_none());
    std::fs::write(dir.join(GAME_CACHE), "bad data").unwrap();
    assert!(cached(&dir, GAME_CACHE).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn compares_only_the_public_build_and_linux_runtime() {
    assert_eq!(
        client("\"steamrt64\"\r\n{\n\"version\" \"1794537082\"\n}"),
        Some(1794537082)
    );
    assert_eq!(client("\"linux\" { \"version\" \"100\" }"), None);
    let app = r#"{"data":{"343050":{"depots":{"branches":{"public":{"buildid":"123"},"beta":{"buildid":"999"}}}}}}"#;
    assert_eq!(public_build(app), Some(123));
    assert_eq!(public_build(&app.replace("public", "unstable")), None);
    assert_eq!(public_build(&app.replace("343050", "322330")), None);
    assert_eq!(public_build("unavailable"), None);
}

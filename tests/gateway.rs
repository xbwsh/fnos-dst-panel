//! Disposable Linux smoke-test peer for the packaged socket.
use std::{
    env,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

fn request(path: &str, headers: &str, status: u16) -> String {
    send(path, headers, status, "")
}
fn send(path: &str, headers: &str, status: u16, body: &str) -> String {
    let mut s =
        UnixStream::connect(PathBuf::from(env::var_os("TRIM_APPDEST").unwrap()).join("app.sock"))
            .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    let (method, path) = if let Some(rest) = path.strip_prefix("POST ") {
        ("POST", rest)
    } else {
        ("GET", path)
    };
    let packet = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n{body}");
    s.write_all(packet.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out)
        .unwrap_or_else(|e| panic!("{path} expected {status}, request size {}: {e}", body.len()));
    assert!(
        out.starts_with(&format!("HTTP/1.1 {status} ")),
        "{path} expected {status}: {out}"
    );
    out
}

// The player socket is disabled until explicitly requested and must never
// accept fnOS management operations, even with a valid read-only link.
fn check_lobby(admin: &str, first: bool) {
    use std::net::TcpStream;
    let path = "POST /app/dstpanel/api/lobby";
    let call = |body: &str, status| {
        send(
            path,
            &format!(
                "{admin}X-DST-Action: lobby\r\nContent-Length: {}\r\n",
                body.len()
            ),
            status,
            body,
        )
    };
    let address = "127.0.0.1:18977";
    let player = |verb: &str, key: &str, body: &str, code: u16| {
        let mut tcp = TcpStream::connect(address).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
        write!(tcp,"{verb} HTTP/1.1\r\nHost: localhost\r\nX-Trim-Isadmin: true\r\nAuthorization: Bearer {key}\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        let mut response = String::new();
        tcp.read_to_string(&mut response).unwrap();
        assert!(
            response.starts_with(&format!("HTTP/1.1 {code} ")),
            "unexpected player response {verb}"
        );
        response
    };
    let key = |data: String| {
        let value = data
            .split_once("\"key\":\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap()
            .to_owned();
        assert_eq!(value.len(), 64);
        assert!(data.contains("\"active\":true"));
        value
    };
    request(path, "", 401);
    request(
        path,
        "X-Trim-Userid: 1001\r\nX-Trim-Isadmin: false\r\nX-DST-Action: lobby\r\n",
        403,
    );
    request(path, admin, 403);
    request(
        path,
        &format!("{admin}X-DST-Action: lobby\r\nSec-Fetch-Site: cross-site\r\n"),
        403,
    );
    // A refused oversized upload need not be sent after the headers.
    request(
        path,
        &format!("{admin}X-DST-Action: lobby\r\nContent-Length: 385\r\n"),
        400,
    );
    call("search\nlocalhost\n1\n0\ninvalid", 409);
    call("search\nall\n1\n0\n", 409);
    call("launch", 409);
    let status = call("status", 200);
    if first {
        assert!(status.contains("\"enabled\":false"));
        assert!(TcpStream::connect(address).is_err());
        let conflict = std::net::TcpListener::bind(address).unwrap();
        call("enable", 409);
        assert!(call("status", 200).contains("\"enabled\":false"));
        drop(conflict);
        let old = key(call("enable", 200));
        let html = player("GET /", "", "", 200);
        assert!(
            html.contains("/lobby.js")
                && html.contains("frame-ancestors 'none'")
                && !html.contains(&old)
        );
        player("GET /lobby.css", "", "", 200);
        player("GET /lobby.js", "", "", 200);
        player("GET /app/dstpanel/api/rooms", &old, "", 404);
        player("POST /search", "", "status", 403);
        player("POST /search", &old, "disable", 400);
        let current = key(call("rotate", 200));
        assert_ne!(old, current);
        player("POST /search", &old, "search\nall\n1\n0\nA", 403);
        let public = player(
            "POST /search",
            &current,
            "search\nap-east-1\n1\n0\n松林",
            200,
        );
        assert!(public.contains("\"regions\":[") && !public.contains(&current));
        assert!(call("search\nap-east-1\n1\n0\n松林", 200).contains("\"pageSize\":20"));
        assert_eq!(key(call("status", 200)), current);
        println!("LOBBY_PLAYER_OK");
    } else {
        let restored = key(status);
        player("POST /search", &restored, "status", 400);
        assert!(call("disable", 200).contains("\"active\":false"));
        assert!(TcpStream::connect(address).is_err());
        call("rotate", 409);
        let fresh = key(call("enable", 200));
        assert_ne!(fresh, restored);
        player("POST /search", &restored, "status", 403);
        call("disable", 200);
        println!("LOBBY_REVOKE_OK");
    }
}

// A dedicated room keeps the existing stop/save assertions for room 2 intact.
// Exercise the same runtime API on either side of the real daemon restart.
fn check_shard_lifecycle(
    base: &std::path::Path,
    first_run: bool,
    store: impl Fn(&str, u16) -> String,
    overview: impl Fn() -> String,
) {
    if first_run {
        store(
            "auto\n0\n\n独立洞穴\n\nsurvival\n4\nfalse\ntrue\ntrue\nset\nfake-password\nglobal\n",
            200,
        );
    }
    let rev = std::fs::read_to_string(base.join("rooms/room-006/config/.revision")).unwrap();
    let dir = base.join("worlds/room-006");
    let op = |name: &str, status| store(&format!("runtime\n6\n{rev}\n{name}"), status);
    let card = || {
        let all = overview();
        let row = all
            .split_once(r#""id":6,"rev":"#)
            .expect("missing room 6")
            .1;
        row.split_once(r#""worldM":"#).unwrap().0.to_string()
    };
    let wait = |query: &str, expected: &[&str]| {
        let mut data = String::new();
        for _ in 0..160 {
            data = if query.is_empty() {
                card()
            } else {
                op(query, 200)
            };
            assert!(!data.contains("fake-"), "secret in {query}");
            if expected.iter().all(|s| data.contains(s)) {
                return data;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("missing {expected:?} in {query}: {data}")
    };
    if !first_run {
        wait("alerts", &[r#""ack":true"#, r#""shard":"Caves""#]);
        wait("", &[r#""alertCount":0"#]);
        let history = wait("journal:Caves:", &["cave fault marker", "READY Caves"]);
        assert!(!history.contains("READY Master"));
        println!("SHARD_HISTORY_RESTORED_OK");
        return;
    }
    let pid = |shard: &str| std::fs::read_to_string(dir.join(shard).join("pid")).unwrap();
    let master_alone = [
        r#""masterPhase":"running""#,
        r#""cavesPhase":"""#,
        r#""phase":"running""#,
    ];
    let both = [r#""masterPhase":"running""#, r#""cavesPhase":"running""#];
    op("start-caves", 409);
    store("runtime\n6\nwrong-revision\nstart-master", 409);
    op("start-master", 200);
    wait("", &master_alone);
    assert!(!dir.join("Caves/pid").exists());
    op("start-caves:invalid", 409);
    let original = pid("Master");
    let runtime_rev = card()
        .split_once(r#""runtimeRev":""#)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    op(&format!("restart-master:{runtime_rev}"), 200);
    wait("", &master_alone);
    let master = pid("Master");
    assert_ne!(master, original);
    // The visible phase and room config revision are the same, but a
    // confirmation from the old process must not affect its successor.
    op(&format!("start-caves:{runtime_rev}"), 409);
    assert!(!dir.join("Caves/pid").exists());
    let master_saves = || std::fs::read_to_string(dir.join("Master/saves")).unwrap();
    assert_eq!(master_saves().lines().count(), 1);
    op("start-caves", 200);
    wait("", &both);
    op("start-caves", 409);
    op("stop-master", 409);
    op("restart-master", 409);
    op("force-caves", 409);
    let cave = pid("Caves");
    op("restart-caves", 200);
    wait("", &both);
    assert_ne!(pid("Caves"), cave);
    op("stop-caves", 200);
    wait("", &master_alone);
    assert_eq!(
        std::fs::read_to_string(dir.join("Caves/saves"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    wait("", &[r#""alertCount":0"#]);
    op("start-caves", 200);
    wait("", &both);
    let before = pid("Caves");
    let crash = || {
        std::fs::write(dir.join("Caves/crash-on-probe"), "1").unwrap();
        wait(
            "",
            &[r#""cavesPhase":"backoff""#, r#""masterPhase":"running""#],
        );
        assert_eq!(pid("Master"), master);
    };
    crash();
    wait("", &both);
    assert_ne!(pid("Caves"), before);
    crash();
    op("stop-caves", 200);
    wait("", &master_alone);
    assert_eq!(pid("Master"), master);
    assert_eq!(master_saves().lines().count(), 1);
    op("stop-master", 200);
    wait("", &[r#""phase":"""#, r#""masterPhase":"""#]);
    assert_eq!(master_saves().lines().count(), 2);
    let history = wait("journal:Master:", &["READY Master"]);
    assert!(!history.contains("READY Caves"));
    wait("journal:Caves:", &["cave fault marker", "READY Caves"]);
    let alerts = wait("alerts", &[r#""shard":"Caves""#, r#""ack":false"#]);
    let id = alerts
        .split_once(r#""records":["#)
        .unwrap()
        .1
        .split_once(r#""id":""#)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    assert!(!id.is_empty());
    assert!(op(&format!("ack:{id}"), 200).contains(r#""accepted":true"#));
    wait("", &[r#""alertCount":0"#]);
    let record = wait("alerts", &[r#""ack":true"#]);
    assert!(!record.contains(r#""ack":false"#));
    println!("ISOLATED_CAVES_OK");
}

fn main() {
    let admin = "X-Trim-Userid: 1000\r\nX-Trim-Isadmin: true\r\nX-Trim-Username: test\r\n";
    let api = "/app/dstpanel/api/snapshot";
    request("/app/dstpanel", "", 401);
    request(api, "X-Trim-Userid: 1001\r\nX-Trim-Isadmin: false\r\n", 403);
    request(api, "Authorization: Bearer legacy\r\n", 401);
    request("/api/snapshot", admin, 404);
    request("/app/dstpanel/world-icons/day.png", "", 401);
    request("/app/dstpanel/world-icons/unknown.png", admin, 404);
    {
        let mut sock = UnixStream::connect(
            PathBuf::from(env::var_os("TRIM_APPDEST").unwrap()).join("app.sock"),
        )
        .unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
        write!(
            sock,
            "GET /app/dstpanel/world-icons/day.png?v=17 HTTP/1.1\r\nHost: localhost\r\n{admin}\r\n"
        )
        .unwrap();
        let mut bytes = Vec::new();
        sock.read_to_end(&mut bytes).unwrap();
        assert!(bytes.starts_with(b"HTTP/1.1 200 OK"));
        assert!(bytes.ends_with(include_bytes!("../web/world-icons/day.png")));
    }
    let preview = "/app/dstpanel/preview/";
    request(preview, "", 401);
    request("/app/dstpanel/panel.js", "", 401);
    request("/app/dstpanel/icon.png", "", 401);
    assert!(request(preview, admin, 200).contains("/app/dstpanel/panel.js"));
    assert!(request("/app/dstpanel/panel.js", admin, 200).contains("运行概览"));
    assert!(request("/app/dstpanel/panel.css", admin, 200).contains(".shell"));
    let html = request("/app/dstpanel/?desktop=1", admin, 200);
    assert!(
        html.contains("饥荒联机版开服管理")
            && html.contains("/app/dstpanel/panel.js")
            && html.contains("/app/dstpanel/panel.css")
    );
    assert!(html.contains("style-src 'self' 'unsafe-inline'"));
    assert!(!html.contains("新版预览"));
    request("/app/dstpanel/panel.css", "", 401);
    assert!(request(api, admin, 200).contains("\"writable\":true"));
    let steam = "/app/dstpanel/api/steam";
    let install = "POST /app/dstpanel/api/steam/install";
    let auth = format!("{admin}X-DST-Action: steamcmd\r\n");
    if env::var_os("BEGIN_INSTALL").is_some() {
        request(install, &auth, 202);
        return;
    }
    request(install, "", 401);
    request(install, admin, 403);
    request(
        install,
        &format!("{auth}Sec-Fetch-Site: cross-site\r\n"),
        403,
    );
    request(
        install,
        "X-Trim-Userid: 1010\r\nX-Trim-Isadmin: false\r\nX-DST-Action: steamcmd\r\n",
        403,
    );
    request("POST /app/dstpanel/api/steam/other", &auth, 404);
    request("POST /app/dstpanel/api/steam/scan", admin, 403);
    let first = request(steam, admin, 200);
    check_lobby(admin, first.contains("\"installed\":false"));
    if std::path::Path::new("/scan-mock").exists() {
        let scan = "POST /app/dstpanel/api/steam/scan";
        request(scan, &format!("{auth}X-DST-Component: unknown\r\n"), 400);
        if first.contains("\"steamAt\":0") {
            request(scan, &format!("{auth}X-DST-Component: game\r\n"), 202);
            for _ in 0..40 {
                let data = request(steam, admin, 200);
                assert!(data.contains("\"steamAt\":0"), "{data}");
                if data.contains("\"game\":27075230") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(request(steam, admin, 200).contains("\"game\":27075230"));
            println!("SINGLE_SCAN_OK");
        }
        request(scan, &auth, 202);
        for _ in 0..40 {
            let data = request(steam, admin, 200);
            if data.contains("\"steam\":1794537082") && data.contains("\"game\":27075230") {
                println!("SCAN_OK");
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(request(steam, admin, 200).contains("\"game\":27075230"));
    }
    if env::var_os("OFFLINE_STEAM_TEST").is_some() {
        let rooms = "/app/dstpanel/api/rooms";
        let save = "POST /app/dstpanel/api/rooms";
        request(rooms, "", 401);
        request(save, admin, 403);
        let store = |b: &str, code| {
            send(
                save,
                &format!(
                    "{admin}X-DST-Action: rooms\r\nContent-Length: {}\r\n",
                    b.len()
                ),
                code,
                b,
            )
        };
        let root = PathBuf::from(env::var_os("TRIM_PKGVAR").unwrap()).join("rooms/room-001/config");
        if request(rooms, admin, 200).contains("\"rooms\":[]") {
            let sample = "preset\ncreate\nAutumn\nspecialevent=none\n";
            let created = store(sample, 200);
            assert!(created.contains(r#""worldM":"specialevent=none""#));
            assert!(created.contains(r#""worldC":"""#));
            store(sample, 409);
            assert!(store("preset\nlist", 200).contains("Autumn"));
            assert!(!request(rooms, admin, 200).contains("Autumn"));
            println!("WORLD_PRESETS_OK");
            assert!(store("benchmark", 200).contains("\"benchmark\""));
            store("benchmark", 409);
            let mut tested = false;
            for _ in 0..60 {
                let data = request(rooms, admin, 200);
                if data.contains("\"result\":{\"single\":") && !data.contains("\"writeUs\":null") {
                    tested = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(tested);
            let global = store("global\n\nset\nfake-global", 200);
            assert!(global.contains("\"globalRev\":\"") && !global.contains("fake-global"));
            store("global\n\nset\nfake-stale", 409);
            let body = [
                "0",
                "",
                "林间",
                "说明",
                "survival",
                "6",
                "false",
                "true",
                "true",
                "set",
                "fake-secret",
                "set",
                "fake-token",
            ]
            .join("\n");
            let receipt = store(&format!("commit\n{body}"), 200);
            assert!(receipt.contains(r#"{"protocol":1,"saved":true}"#));
            assert!(!receipt.contains("\"rooms\""));
            let response = request(rooms, admin, 200);
            assert!(response.contains("\"port\":10999") && !response.contains("fake-"));
            assert!(root.join("Caves/worldgenoverride.lua").is_file());
            let rev = response
                .split_once("\"rev\":\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            let query = format!("password\n1\n{rev}");
            let secret = store(&query, 200);
            assert!(secret.contains(r#"{"protocol":1,"password":"fake-secret"}"#));
            assert!(!secret.contains("fake-token") && !secret.contains("fake-global"));
            let edit = [
                "1",
                rev,
                "松林小屋",
                "",
                "endless",
                "4",
                "true",
                "true",
                "false",
                "keep",
                "",
                "keep",
                "",
            ]
            .join("\n");
            store(&edit, 200);
            store(&query, 409);
            store(&edit, 409);
        }
        let saved = request(rooms, admin, 200);
        assert!(
            saved.contains("松林小屋")
                && saved.contains("\"token\":true")
                && !saved.contains("fake-")
        );
        assert!(!root.join("Caves").exists());
        assert!(std::fs::read_to_string(root.join("cluster.ini"))
            .unwrap()
            .contains("fake-secret"));
        assert_eq!(
            std::fs::read_to_string(root.join("cluster_token.txt")).unwrap(),
            "fake-token"
        );
        let wait = |expected: &str| {
            for _ in 0..120 {
                let result = request(steam, admin, 200);
                if !result.contains("\"status\":\"running") {
                    assert!(
                        result.contains(&format!("\"status\":\"{expected}\"")),
                        "{result}"
                    );
                    return result;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("task timeout");
        };
        if first.contains("\"installed\":false") {
            request(install, &format!("{auth}X-DST-Route: file:///tmp\r\n"), 400);
            request(
                "POST /app/dstpanel/api/steam/import",
                &format!("{auth}X-DST-Slot: ../x\r\nContent-Length: 2\r\n"),
                409,
            );
            request("POST /app/dstpanel/api/steam/verify", &auth, 409);
            std::fs::write("/tmp/mock-stall", b"yes").unwrap();
            request(install, &format!("{auth}X-DST-Route: china\r\n"), 202);
            request(install, &auth, 409);
            let failed = wait("failed");
            assert!(
                failed.contains("已保留启动包")
                    && failed.contains("steamcmd_linux 校验通过")
                    && failed.contains("优先线路 https://media.st.dl.eccdnx.com"),
                "{failed}"
            );
            std::fs::rename("/tmp/mock-stall", "/tmp/mock-resume").unwrap();
            std::fs::write("/tmp/invalid-download", b"yes").unwrap();
            request(install, &auth, 202);
            let success = wait("ok");
            std::fs::remove_file("/tmp/invalid-download").unwrap();
            std::fs::remove_file("/tmp/mock-resume").unwrap();
            assert!(success.contains("\"version\":\"123456\""), "{success}");
            let game = "POST /app/dstpanel/api/game/install";
            let update_game = "POST /app/dstpanel/api/game/update";
            let repair = "POST /app/dstpanel/api/game/validate";
            let wait_game = |expected: &str| {
                for _ in 0..160 {
                    let out = request(steam, admin, 200);
                    if !out.contains("\"task\":\"running") {
                        assert!(out.contains(&format!("\"task\":\"{expected}\"")), "{out}");
                        return out;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                panic!("game timed out")
            };
            request(game, admin, 403);
            request(game, &format!("{auth}X-DST-Region: other\r\n"), 400);
            request(repair, &auth, 409);
            request(game, &format!("{auth}X-DST-Region: china\r\n"), 202);
            request("POST /app/dstpanel/api/steam/verify", &auth, 409);
            let installed = wait_game("ok");
            assert!(
                installed.contains("自动分区重试")
                    && installed.contains("\"build\":\"800\"")
                    && installed.contains("下载 12.5%"),
                "{installed}"
            );
            request(game, &auth, 409);
            let cancel = "POST /app/dstpanel/api/task/cancel";
            request(cancel, admin, 403);
            request(cancel, &auth, 400);
            let mut stale = "stale".to_string();
            for (target, flag, kind) in [
                (
                    "POST /app/dstpanel/api/steam/update",
                    "/tmp/slow-curl",
                    "steam",
                ),
                (
                    "POST /app/dstpanel/api/steam/update",
                    "/tmp/slow-parts",
                    "steam",
                ),
                (
                    "POST /app/dstpanel/api/steam/verify",
                    "/tmp/slow-bootstrap",
                    "steam",
                ),
                (update_game, "/tmp/slow-game", "game"),
            ] {
                let parts = flag == "/tmp/slow-parts";
                let cache = PathBuf::from(env::var_os("TRIM_PKGVAR").unwrap()).join("steam-cache");
                if parts {
                    std::fs::rename(&cache, cache.with_file_name("warm-cache")).unwrap();
                }
                std::fs::write(flag, b"1").unwrap();
                request(target, &format!("{auth}X-DST-Region: china\r\n"), 202);
                let mut pid = String::new();
                for _ in 0..100 {
                    if let Ok(s) = std::fs::read_to_string("/tmp/slow.pid") {
                        if s.lines().count() == if parts { 7 } else { 1 } {
                            pid = s.trim().to_string();
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                assert!(!pid.is_empty(), "worker did not start: {target}");
                let before = request(steam, admin, 200);
                let id = before
                    .split_once("\"control\":{\"id\":\"")
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap();
                assert!(id.starts_with(kind));
                request(cancel, &format!("{auth}X-DST-Task: {stale}\r\n"), 409);
                request(cancel, &format!("{auth}X-DST-Task: {id}\r\n"), 202);
                let after = if kind == "steam" {
                    wait("cancelled")
                } else {
                    wait_game("cancelled")
                };
                assert!(
                    after.contains("\"build\":\"800\"")
                        && after.contains("\"installed\":true")
                        && (kind != "game" || !after.contains("自动分区重试")),
                    "{after}"
                );
                for worker in pid.lines() {
                    assert!(!std::path::Path::new(&format!("/proc/{worker}/exe")).exists());
                }
                if parts {
                    assert_eq!(std::fs::read(cache.join("steamcmd_linux")).unwrap(), b"ab");
                }
                std::fs::remove_file(flag).unwrap();
                std::fs::remove_file("/tmp/slow.pid").unwrap();
                stale = id.to_owned();
                println!("cancel OK {flag}");
            }
            request(cancel, &format!("{auth}X-DST-Task: {stale}\r\n"), 409);
            request(repair, &auth, 202);
            assert!(wait_game("ok").contains("\"build\":\"801\""));
            std::fs::write("/tmp/no-lib", b"1").unwrap();
            request(update_game, &auth, 202);
            let error = wait_game("failed");
            assert!(error.contains("64 位依赖检查失败") && error.contains("\"build\":\"801\""));
            std::fs::remove_file("/tmp/no-lib").unwrap();
            request(update_game, &auth, 202);
            assert!(wait_game("ok").contains("\"build\":\"800\""));
            std::fs::write("/tmp/break-acf", b"1").unwrap();
            std::fs::write("/tmp/fix-lib", b"1").unwrap();
            request(update_game, &auth, 202);
            let repaired = wait_game("ok");
            assert!(
                repaired.contains("已备份候选目录")
                    && repaired.contains("已修复 libcurl-gnutls.so.4")
                    && repaired.contains("\"build\":\"801\""),
                "{repaired}"
            );
            let root = PathBuf::from(env::var_os("TRIM_PKGVAR").unwrap()).join("installs");
            assert_eq!(
                std::fs::read_to_string(root.join("appmanifest_343050.acf.bak")).unwrap(),
                "broken\n"
            );
            assert!(root
                .join("vanilla/bin64/lib64/libcurl-gnutls.so.4")
                .is_symlink());
            std::fs::remove_file("/tmp/break-acf").unwrap();
            std::fs::remove_file("/tmp/fix-lib").unwrap();
            request("POST /app/dstpanel/api/steam/verify", &auth, 202);
            wait("ok");
            request("POST /app/dstpanel/api/steam/update", &auth, 202);
            wait("ok");
            let update = "POST /app/dstpanel/api/steam/update";
            let import = format!("{auth}X-DST-Route: import\r\n");
            let upload = |slot: &str, body: &str| {
                send(
                    "POST /app/dstpanel/api/steam/import",
                    &format!("{auth}X-DST-Slot: {slot}\r\nContent-Length: 4\r\n"),
                    200,
                    body,
                )
            };
            for slot in [
                "steamcmd_public_all",
                "steamcmd_linux",
                "steamcmd_bins_linux",
                "steamcmd_siteserverui_linux",
                "steamcmd_bins_steamrt64",
                "steamcmd_siteserverui_steamrt64",
                "steamcmd_steamrt64",
            ] {
                upload(slot, "abcd");
            }
            upload("steamcmd_linux", "bad!");
            request(update, &import, 202);
            assert!(wait("failed").contains("与 Valve 清单不符"));
            upload("steamcmd_linux", "abcd");
            request(update, &import, 202);
            assert!(wait("ok").contains("steamcmd_linux 校验通过"));
            std::fs::write("/tmp/no-manifest", b"1").unwrap();
            request(update, &auth, 202);
            assert!(wait("ok").contains("由 SteamCMD 自行下载"));
            std::fs::remove_file("/tmp/no-manifest").unwrap();
            std::fs::write("/tmp/invalid-download", b"yes").unwrap();
            request("POST /app/dstpanel/api/steam/update", &auth, 202);
            let failed = wait("failed");
            assert!(failed.contains("校验不匹配") && failed.contains("\"installed\":true"));
        } else {
            assert!(first.contains("\"installed\":true") && first.contains("校验不匹配"));
        }
        // Disposable Linux VM only. Stand in for the existing fake Steam depot.
        let base = PathBuf::from(env::var_os("TRIM_PKGVAR").unwrap());
        let exe = base.join("installs/vanilla/bin64/dontstarve_dedicated_server_nullrenderer_x64");
        if std::path::Path::new("/browse-fixture").exists() {
            let network_rev = |body: &str| {
                body.split_once("\"rev\":\"")
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap()
                    .to_owned()
            };
            let initial = network_rev(&store("catalog\nnetwork", 200));
            store(
                &format!("catalog\nsave\n{initial}\nhttp://invalid/path:80\nkeep"),
                409,
            );
            let cfg = store(
                &format!("catalog\nsave\n{initial}\nsocks5h://proxy.test:1080\n0123456789abcdef0123456789abcdef"),
                200,
            );
            assert!(cfg.contains("\"hasKey\":true") && !cfg.contains("abcdef"));
            let old = store("catalog\nnetwork", 200);
            assert!(
                old.contains("\"hasKey\":true")
                    && old.contains("\"dns\":\"smart\"")
                    && !old.contains("abcdef")
            );
            let current = network_rev(&old);
            assert_ne!(initial, current);
            store(
                &format!("catalog\nconfigure\n{initial}\n\nkeep\n1\nsmart\n60\n1"),
                409,
            );
            store("catalog\nsave\n\nkeep", 409);
            assert_eq!(network_rev(&store("catalog\nnetwork", 200)), current);
            store(
                &format!("catalog\nconfigure\n{current}\n\nkeep\n1\ninvalid\n30\n1"),
                409,
            );
            let response = store(
                &format!("catalog\nconfigure\n{current}\nhttp://127.0.0.1:1\n\n1\nsystem\n0\n0"),
                200,
            );
            assert!(response.contains("\"hasKey\":false") && response.contains("\"interval\":0"));
            assert!(store("catalog\ndiagnose", 200).contains("\"running\":true"));
            let mut status = String::new();
            for _ in 0..80 {
                status = store("catalog\nnetwork", 200);
                if status.contains("\"running\":false") {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            assert!(
                status.contains("\"running\":false")
                    && !status.contains("\"at\":0")
                    && status.contains("指定代理")
                    && status.contains("物品详情 API")
                    && !status.contains("steamcommunity.com")
                    && !status.contains("关键词 API"),
                "{status}"
            );
            let latest = network_rev(&status);
            store(
                &format!("catalog\nconfigure\n{latest}\n\n\n1\nsmart\n30\n1"),
                200,
            );
            println!("CATALOG_OK");
        }
        let script = base.join("steamcmd/steamcmd.sh");
        let backup = std::fs::read(&script).unwrap();
        std::fs::write(&script,r#"#!/bin/sh
set -e
test "$1" = +force_install_dir
test "$5" = +workshop_download_item
test "$6" = 322330
if test "$7" = 456; then sleep 30; exit 1; fi
w="$2/steamapps/workshop"
mkdir -p "$w/content/322330/$7"
echo 'name = "Workshop Test"' > "$w/content/322330/$7/modinfo.lua"
echo 'configuration_options={{name="toggle",default=false,options={{description="off",data=false},{description="on",data=true}}}}' >> "$w/content/322330/$7/modinfo.lua"
if test "$7" = 789; then echo 'client_only_mod = true; -- HUD' >> "$w/content/322330/$7/modinfo.lua"; fi
echo '"AppWorkshop" { "appid" "322330" "WorkshopItemsInstalled" { "123" { "manifest" "123" "size" "321" } "321" { "manifest" "321" "size" "321" } "789" { "manifest" "789" "size" "321" } } }' > "$w/appworkshop_322330.acf"
echo "Success. Downloaded item $7 to mock"
"#).unwrap();
        let wait_mod = |stage: &str| {
            for _ in 0..100 {
                let data = request(rooms, admin, 200);
                if data.contains(&format!("\"stage\":\"{stage}\"")) {
                    return data;
                }
                assert!(!data.contains("\"stage\":\"failed\""), "{data}");
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            panic!("workshop timeout: {stage}")
        };
        store("workshop\nadd\n../bad", 409);
        let active = store("workshop\nadd\n456", 200);
        let task = active
            .split_once("\"id\":\"workshop-")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        request(
            "POST /app/dstpanel/api/task/cancel",
            &format!("{auth}X-DST-Task: workshop-{task}\r\n"),
            202,
        );
        wait_mod("cancelled");
        assert!(!base.join("workshop/456").exists());
        store("workshop\nadd\n789", 200);
        assert!(wait_mod("failed").contains("仅供客户端"));
        assert!(!base.join("workshop/789").exists());
        store("workshop\nadd\n123", 200);
        assert!(wait_mod("done").contains("\"name\":\"Workshop Test\""));
        assert!(store("schema\n123", 200).contains("\"key\":\"toggle\""));
        store("workshop\nupdate\n123", 200);
        assert!(wait_mod("done").contains("\"update\":true"));
        store("workshop\nadd\n123", 409);
        store("workshop\nremove\n123", 200);
        // The browser closes after submitting. Only the daemon is allowed to advance the queue.
        if std::path::Path::new("/browse-fixture").exists() {
            let journal = base.join("workshop-tasks-v1.json");
            fn task_key(data: &str) -> &str {
                let key = data
                    .split_once(r#""key":""#)
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap();
                assert!(!key.is_empty());
                key
            }
            let removal_history = |key: &str| {
                let snapshot = request(rooms, admin, 200);
                let history = snapshot.split_once(r#""tasks":["#).unwrap().1;
                assert!(history.contains(&format!(r#""key":"{key}""#)));
                assert!(history.contains(r#""mode":"remove""#));
                assert!(history.contains(r#""entries":["#));
                assert_eq!(history.matches(r#""state":"done""#).count(), 3);
                for id in ["123", "321"] {
                    assert!(history.contains(&format!(r#""manifest":"{id}""#)));
                }
            };
            // The second invocation runs after an actual app stop and restart.
            if first.contains(r#""installed":true"#) {
                let persisted = std::fs::read_to_string(&journal).unwrap();
                let key = task_key(&persisted);
                removal_history(key);
                store(&format!("tasks\nclear\n{key}"), 200);
                println!("REMOVE_HISTORY_RESTORED_OK");
            }
            let wait_background = |marker: &str, n: usize| {
                let mut data = String::new();
                for _ in 0..160 {
                    data = std::fs::read_to_string(&journal).unwrap();
                    if data.matches(marker).count() == n {
                        return data;
                    }
                    std::thread::sleep(Duration::from_millis(100))
                }
                panic!("background queue timeout: {data}")
            };
            store("tasks\nsubmit\nadd\n789,123", 200);
            let queued = wait_background("\"state\":\"waiting\"", 2);
            for row in queued.split("\"key\":\"").skip(1) {
                let key = row.split('"').next().unwrap();
                let approval = row
                    .split_once("\"approval\":\"")
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap();
                store(&format!("tasks\napprove\n{key}\n{approval}"), 200);
            }
            let history = wait_background("\"state\":\"done\"", 1);
            assert!(
                history.contains("\"state\":\"failed\"") && base.join("workshop/123").is_dir(),
                "{history}"
            );
            store("tasks\nclear", 200);
            println!("BACKGROUND_QUEUE_OK");

            store("workshop\nadd\n321", 200);
            wait_mod("done");
            // One stale version rejects the entire submission, including the valid first item.
            store("tasks\nsubmit\nremove\n123:123,321:999", 409);
            assert_eq!(std::fs::read_to_string(&journal).unwrap(), "[]");
            for id in ["123", "321"] {
                assert!(base.join("workshop").join(id).is_dir());
            }
            let receipt = store("tasks\nsubmit\nremove\n123:123,321:321", 200);
            assert!(receipt.contains(r#""accepted":true"#));
            let key = task_key(&receipt);
            // The submit socket is closed. Observe only the file, never the
            // HTTP API, until both entries and the parent job have finished.
            let completed = wait_background(r#""state":"done""#, 3);
            assert!(completed.contains(&format!(r#""key":"{key}""#)));
            for id in ["123", "321"] {
                assert!(!base.join("workshop").join(id).exists());
            }
            removal_history(key);
            // Legacy retries must never replay a destructive operation.
            store(&format!("tasks\nretry\n{key}"), 409);
            println!("BACKGROUND_REMOVE_OK");
        }
        std::fs::write(&script, backup).unwrap();
        println!("WORKSHOP_OK");
        let fixture = std::path::Path::new("/jit-fixture.zip");
        let engine_body = |op: &str| {
            let mut body = format!("engine\n{op}");
            if matches!(op.rsplit('\n').next(), Some("install" | "import")) {
                let data = request(rooms, admin, 200);
                let key = if op.starts_with("starvejit\n") {
                    "\"starEngine\":{"
                } else {
                    "\"engine\":{"
                };
                let info = data.split_once(key).unwrap().1.split('}').next().unwrap();
                for field in ["\"version\":\"", "\"sha256\":\""] {
                    body.push('\n');
                    body.push_str(info.split_once(field).unwrap().1.split('"').next().unwrap());
                }
            }
            body
        };
        let engine = |op: &str| {
            store(&engine_body(op), 200);
            for _ in 0..700 {
                let data = request(rooms, admin, 200);
                if data
                    .split_once(if op.starts_with("starvejit\n") {
                        "\"starEngine\":{"
                    } else {
                        "\"engine\":{"
                    })
                    .is_some_and(|(_, engine)| {
                        engine.split('}').next().unwrap().contains("\"busy\":false")
                    })
                {
                    return data;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("engine timeout")
        };
        if first.contains("\"installed\":false") {
            assert_eq!(
                std::fs::read(&exe).unwrap(),
                std::fs::read("/bin/busybox").unwrap()
            );
            if fixture.exists() {
                let target = base.join("steam-import/linux_Mod.zip");
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::copy(fixture, &target).unwrap();
                store("engine\nimport", 409);
                store(&format!("engine\nimport\n3.4.3\n{}", "0".repeat(64)), 409);
                assert!(target.exists());
                let result = engine("import");
                assert!(result.contains("\"installed\":\"3.4.3\""), "{result}");
                assert!(engine("check").contains("检查通过"));
                std::fs::write(&target, b"invalid").unwrap();
                let result = engine("import");
                assert!(
                    result.contains("校验失败") && result.contains("\"installed\":\"3.4.3\""),
                    "{result}"
                );
                assert_eq!(
                    std::fs::read(&exe).unwrap(),
                    std::fs::read("/bin/busybox").unwrap()
                );
                assert!(engine("auto-on").contains("\"autoUpdate\":true"));
                assert!(engine("auto-off").contains("\"autoUpdate\":false"));
                if std::path::Path::new("/jit-next.json").exists() {
                    let old_confirmation = engine_body("install");
                    let lock = std::fs::File::open(base.join("steam.lock")).unwrap();
                    lock.lock_shared().unwrap();
                    let status = engine("refresh");
                    assert!(status.contains("\"updateAvailable\":true"), "{status}");
                    assert!(status.contains("\"version\":\"3.4.4\""));
                    store(&engine_body("install"), 409);
                    drop(lock);
                    assert!(store(&old_confirmation, 409).contains("重新确认"));
                    store("engine\nautomatic", 409);
                    println!("JIT_TARGET_OK");
                    let mut previous = "stale".to_owned();
                    for _ in 0..2 {
                        std::fs::write("/tmp/slow-curl", "1").unwrap();
                        store(&engine_body("install"), 200);
                        for _ in 0..80 {
                            if std::path::Path::new("/tmp/slow.pid").exists() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        assert!(std::path::Path::new("/tmp/slow.pid").exists());
                        let data = request(rooms, admin, 200);
                        let current = data
                            .split_once("\"engine\":{")
                            .unwrap()
                            .1
                            .split_once("\"control\":{\"id\":\"")
                            .unwrap()
                            .1
                            .split('"')
                            .next()
                            .unwrap();
                        assert!(current.starts_with("jit-"));
                        store("engine\ncancel", 409);
                        store(&format!("engine\ncancel\n{previous}"), 409);
                        let stopped = engine(&format!("cancel\n{current}"));
                        assert!(
                            stopped.contains("已取消，原引擎保持不变")
                                && stopped.contains("\"installed\":\"3.4.3\"")
                        );
                        store(&format!("engine\ncancel\n{current}"), 409);
                        std::fs::remove_file("/tmp/slow-curl").unwrap();
                        std::fs::remove_file("/tmp/slow.pid").unwrap();
                        previous = current.to_owned();
                    }
                    println!("JIT_CANCEL_OK");
                    let updated = engine("install");
                    assert!(updated.contains("\"installed\":\"3.4.4\""), "{updated}");
                    assert!(updated.contains("\"updateAvailable\":false"));
                    println!("JIT_UPDATE_OK");
                }
                if std::path::Path::new("/sj-fixture.tgz").exists() {
                    if std::path::Path::new("/sj-release.json").exists() {
                        let meta = engine("starvejit\nrefresh");
                        assert!(meta.contains("已检查正式版"), "{meta}");
                        let installed = engine("starvejit\ninstall");
                        assert!(installed.contains("\"installed\":\"1.2.2\""), "{installed}");
                        let result = engine("starvejit\ncheck");
                        assert!(result.contains("765779"), "{result}");
                        println!("STAR_UPDATE_OK");
                    }
                    let file = base.join("steam-import/starvejit.tar.gz");
                    std::fs::copy("/sj-fixture.tgz", &file).unwrap();
                    let result = engine("starvejit\nimport");
                    assert!(result.contains("\"installed\":\"1.2.2\""), "{result}");
                    assert!(base.join("starvejit/engine/libstarvejit_dst.so").is_file());
                    assert!(base.join("engine/mods/luajit/libInjector.so").is_file());
                    assert!(!base
                        .join("starvejit/engine/StarveJIT/starvejit-reporter")
                        .exists());
                    std::fs::write(&file, b"broken").unwrap();
                    let failed = engine("starvejit\nimport");
                    assert!(
                        failed.contains("校验失败") && failed.contains("\"installed\":\"1.2.2\"")
                    );
                    assert!(engine("starvejit\nremove").contains("已移除"));
                    assert!(base.join("engine/mods/luajit/libInjector.so").is_file());
                    println!("STAR_ARCHIVE_OK");
                }
                assert!(engine("remove").contains("已移除"));
                println!("JIT_ARCHIVE_OK")
            }
            std::fs::write(
                &exe,
                r#"#!/bin/sh
set -eu
test "$1 $2 $4 $5 $6 $8" = "-console -persistent_storage_root -conf_dir worlds -cluster -shard"
dir="$3/$5/$7/$9"
test -s "$dir/server.ini"
if test -f /tmp/crash-solo && test "$7" = room-001; then exit 17; fi
if test -f /tmp/crash-auto && test "$7" = room-003; then exit 17; fi
cat "$3/$5/$7/cluster_token.txt"
echo
if test "$7" = room-006; then echo "fake-password"; fi
echo "READY $9"
echo $$ > "$dir/pid"
while read -r command; do
if test "$7/$9" = room-006/Caves && test -f "$dir/crash-on-probe"; then
  rm "$dir/crash-on-probe"
  echo "cave fault marker"
  exit 18
fi
case "$command" in
"local k="*"print(k..'B')"*)
 marker=$(echo "$command" | cut -d "'" -f 2)
 echo "$marker"R
 echo "$marker"W\|6\|autumn\|day\|1234
 echo "$marker"T\|60\|60000\|\|1
 echo "$marker"B
 if test "$9" = Master && ! test -f "$dir/kicked"; then
   echo "$marker"'KU_ab-CD|e69dbe|77696c736f6e'
 fi
 echo "$marker"E;;
"local k="*) :;;
*"TheNet:Kick"*) touch "$dir/kicked";echo KICKED;;
*) break;;
esac
done
test "$command" = "c_shutdown(true)"
echo saved >> "$dir/saves"
"#,
            )
            .unwrap();
            store(
                &[
                    "0",
                    "",
                    "测试双层",
                    "",
                    "survival",
                    "4",
                    "false",
                    "true",
                    "true",
                    "keep",
                    "",
                    "global",
                    "",
                ]
                .join("\n"),
                200,
            );
        }
        let cfg = base.join("rooms/room-002/config");
        let rev = std::fs::read_to_string(cfg.join(".revision")).unwrap();
        let job = |op: &str, code| store(&format!("runtime\n2\n{rev}\n{op}"), code);
        let wait_for = |key: &str, count| {
            for _ in 0..100 {
                let logs = job("logs", 200);
                assert!(!logs.contains("fake-"));
                if logs.matches(key).count() >= count {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("missing {key}: {}", job("logs", 200))
        };
        let occupied = std::net::UdpSocket::bind("0.0.0.0:11001").unwrap();
        assert!(job("start", 409).contains("UDP"));
        drop(occupied);
        job("start", 200);
        wait_for("READY Master", 1);
        wait_for("READY Caves", 1);
        job("start", 409);
        if first.contains("\"installed\":false") {
            for _ in 0..60 {
                if job("players", 200).contains("KU_ab-CD") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let roster = job("players", 200);
            assert!(
                roster.contains("松")
                    && roster.contains("wilson")
                    && roster.contains("\"complete\":true"),
                "{roster}"
            );
            job("kick:KU_inactive", 409);
            job("kick:KU_ab-CD')", 409);
            job("kick:KU_ab-CD", 200);
            wait_for("KICKED", 1);
            store(
                "auto\n0\n\n自动重启\n\nsurvival\n4\nfalse\ntrue\nfalse\nkeep\n\nglobal\n",
                200,
            );
            let third =
                std::fs::read_to_string(base.join("rooms/room-003/config/.revision")).unwrap();
            let auto = |op: &str| store(&format!("runtime\n3\n{third}\n{op}"), 200);
            let phase = |expected: &str| {
                for _ in 0..100 {
                    if auto("logs").contains(expected) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                panic!("expected {expected}, {}", auto("logs"));
            };
            std::fs::write("/tmp/crash-auto", "1").unwrap();
            auto("start");
            phase("backoff");
            auto("stop");
            phase("\"phase\":\"\"");
            auto("start");
            phase("backoff");
            std::fs::remove_file("/tmp/crash-auto").unwrap();
            phase("READY Master");
            auto("stop");
            phase("\"phase\":\"\"");
            let metrics = job("players", 200);
            assert!(
                !metrics.contains("\"rss\":null")
                    && !metrics.contains("\"cpu\":null")
                    && metrics.contains("\"shards\":[{"),
                "{metrics}"
            );
            println!("PLAYER_STATS_RECOVERY_OK");
            store(
                "jit\n0\n\n回退\n\nsurvival\n4\nfalse\ntrue\nfalse\nkeep\n\nglobal\n",
                200,
            );
            let r4 = std::fs::read_to_string(base.join("rooms/room-004/config/.revision")).unwrap();
            let fallback = |op: &str| store(&format!("runtime\n4\n{r4}\n{op}"), 200);
            fallback("start");
            for _ in 0..60 {
                if fallback("logs").contains("READY Master") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let output = fallback("logs");
            assert!(
                output.contains("已回退原版") && output.contains("READY Master"),
                "{output}"
            );
            let summary = request(rooms, admin, 200);
            let card = summary
                .split_once(r#""id":4,"#)
                .unwrap()
                .1
                .split(r#""worldM":"#)
                .next()
                .unwrap();
            assert!(
                card.contains(r#""reverted":true"#)
                    && card.contains(r#""fallbackReason":""#)
                    && !card.contains(r#""fallbackReason":"""#)
            );
            assert!(!card.contains("fake-"));
            fallback("stop");
            store(
                "strict\n0\n\n严格\n\nsurvival\n4\nfalse\ntrue\nfalse\nkeep\n\nglobal\n",
                200,
            );
            let r5 = std::fs::read_to_string(base.join("rooms/room-005/config/.revision")).unwrap();
            let strict = |op: &str| store(&format!("runtime\n5\n{r5}\n{op}"), 200);
            strict("start");
            for _ in 0..60 {
                if strict("logs").contains("failed") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(strict("logs").contains("failed"));
            store("engine\nremove", 409);
            println!("JIT_FALLBACK_OK");
        }
        check_shard_lifecycle(&base, first.contains("\"installed\":false"), store, || {
            request(rooms, admin, 200)
        });
        let single_rev =
            std::fs::read_to_string(base.join("rooms/room-001/config/.revision")).unwrap();
        let single = |op: &str| store(&format!("runtime\n1\n{single_rev}\n{op}"), 200);
        std::fs::write("/tmp/crash-solo", "1").unwrap();
        single("start");
        for _ in 0..80 {
            if single("logs").contains("\"phase\":\"failed\"") {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(single("logs").contains("\"phase\":\"failed\""));
        std::fs::remove_file("/tmp/crash-solo").unwrap();
        wait_for("\"phase\":\"running\"", 1);
        assert!(job("history", 200).contains("1234"));
        let metrics = request(rooms, admin, 200);
        assert!(metrics.contains(r#""day":7,"season":"autumn","period":"day""#));
        assert!(metrics.contains(r#""sampleState":"#));
        job("lua-test", 200);
        job("lua-test", 409);
        assert!(store(&format!("delete\n2\n{rev}\n测试双层"), 409).contains("停止"));
        assert!(store(
            &format!("2\n{rev}\n测试\n\nsurvival\n4\nfalse\ntrue\ntrue\nkeep\n\nkeep\n"),
            409
        )
        .contains("停止"));
        request("POST /app/dstpanel/api/game/update", &auth, 409);
        job("restart", 200);
        wait_for("READY Caves", 2);
        wait_for("READY Master", 2);
        job("stop", 200);
        wait_for("\"phase\":\"\"", 1);
        for shard in ["Master", "Caves"] {
            let saves = base.join("worlds/room-002").join(shard).join("saves");
            assert!(std::fs::read_to_string(saves).unwrap().lines().count() >= 2);
        }
        job("start", 200);
        wait_for("READY Master", 1);
        wait_for("READY Caves", 1);
        println!("ROOM_RUNTIME_OK");
    }
    println!("gateway smoke OK");
}

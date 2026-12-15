//! Workshop queries and per-host routing. SteamCMD and global NAS settings are untouched.
use super::*;
use json::{object, JsonValue as J};
use std::{
    io::Write,
    net::{IpAddr, TcpStream, ToSocketAddrs},
    os::unix::fs::OpenOptionsExt,
    sync::Mutex,
};
type R<T> = Result<T, &'static str>;
const INVALID: &str = "Steam 暂未返回可识别的工坊数据，请稍后重试";
const COMMUNITY: &str = "steamcommunity.com";
const API: &str = "api.steampowered.com";
const LIMIT: usize = 4194304;
#[derive(Default, Clone)]
struct Settings {
    key: String,
    proxy: String,
}
fn proxy_ok(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    let Some((scheme, addr)) = s.split_once("://") else {
        return false;
    };
    let Some((host, port)) = addr.rsplit_once(':') else {
        return false;
    };
    matches!(scheme, "http" | "socks5h")
        && host.len() <= 253
        && !host.is_empty()
        && (host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) || host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .is_some_and(|s| s.parse::<std::net::Ipv6Addr>().is_ok()))
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}
impl Settings {
    fn load(root: &Path) -> R<Self> {
        let path = root.join(".workshop-network");
        if path.is_symlink() {
            return Err("网络配置文件异常");
        }
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path).map_err(|_| "无法读取网络配置")?;
        let mut cfg = Self::default();
        cfg.apply(&raw)?;
        Ok(cfg)
    }
    fn apply(&mut self, text: &str) -> R<()> {
        let (proxy, key) = text.split_once('\n').ok_or("网络配置不完整")?;
        if !proxy_ok(proxy) {
            return Err("代理地址应为 http://主机:端口 或 socks5h://主机:端口，不含账号和密码");
        }
        if key != "keep" {
            if !key.is_empty() && (key.len() != 32 || !key.bytes().all(|v| v.is_ascii_hexdigit())) {
                return Err("Steam Web API Key 应为 32 位十六进制字符");
            }
            self.key = key.into()
        }
        self.proxy = proxy.into();
        Ok(())
    }
    fn status(&self) -> String {
        object! {protocol:1,proxy:self.proxy.clone(),hasKey:!self.key.is_empty()}.dump()
    }
    fn save(&self, root: &Path) -> io::Result<()> {
        let tmp = root.join(".workshop-network.tmp");
        if tmp.is_file() && !tmp.is_symlink() {
            fs::remove_file(&tmp)?
        }
        let mut f = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        write!(f, "{}\n{}", self.proxy, self.key)?;
        f.sync_all()?;
        fs::rename(tmp, root.join(".workshop-network"))
    }
}
struct Query {
    id: u64,
    result: Option<String>,
    at: Instant,
}
static QUERIES: Mutex<Vec<Query>> = Mutex::new(Vec::new());
struct Cached {
    key: String,
    data: String,
    at: Instant,
}
static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());
static ROUTES: Mutex<Vec<(&'static str, IpAddr, Instant)>> = Mutex::new(Vec::new());
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
use std::sync::atomic::Ordering;
pub fn request(root: &Path, input: &str) -> R<String> {
    let mut all = QUERIES.lock().unwrap();
    all.retain(|q| q.at.elapsed().as_secs() < 150);
    if let Some(id) = input.strip_prefix("poll\n") {
        let pos = all
            .iter()
            .position(|q| q.id.to_string() == id)
            .ok_or("查询已过期，请重试")?;
        if all[pos].result.is_some() {
            return Ok(all.swap_remove(pos).result.unwrap());
        }
        return Ok(r#"{"protocol":1,"pending":true}"#.into());
    }
    let mut cfg = Settings::load(root)?;
    if input == "settings" {
        return Ok(cfg.status());
    }
    if let Some(text) = input.strip_prefix("save\n") {
        cfg.apply(text)?;
        cfg.save(root).map_err(|_| "无法保存网络配置")?;
        GENERATION.fetch_add(1, Ordering::SeqCst);
        CACHE.lock().unwrap().clear();
        ROUTES.lock().unwrap().clear();
        return Ok(cfg.status());
    }
    if all.iter().filter(|q| q.result.is_none()).count() >= 4 {
        return Err("查询繁忙，请稍后重试");
    }
    if all.len() >= 24 {
        if let Some(i) = all.iter().position(|q| q.result.is_some()) {
            all.swap_remove(i);
        }
    }
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let root = root.to_owned();
    let query = input.to_owned();
    let generation = GENERATION.load(Ordering::SeqCst);
    thread::Builder::new()
        .spawn(move || {
            let data = lookup(&root, &query, &cfg, generation)
                .unwrap_or_else(|e| object! {protocol:1,error:e}.dump());
            if let Some(q) = QUERIES.lock().unwrap().iter_mut().find(|q| q.id == id) {
                q.result = Some(data)
            }
        })
        .map_err(|_| "无法启动工坊查询线程")?;
    all.push(Query {
        id,
        result: None,
        at: Instant::now(),
    });
    Ok(object! {protocol:1,ticket:id.to_string()}.dump())
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Browse,
    Details,
    Search,
}
impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Browse => "工坊网页",
            Self::Details => "物品详情 API",
            Self::Search => "关键词 API",
        }
    }
    fn host(self) -> &'static str {
        if self == Self::Browse {
            COMMUNITY
        } else {
            API
        }
    }
}
fn lookup(root: &Path, input: &str, cfg: &Settings, generation: u64) -> Result<String, String> {
    let probe = match input {
        "test-web" => Some(Kind::Browse),
        "test-details" => Some(Kind::Details),
        "test-search" => Some(Kind::Search),
        _ => None,
    };
    let query = match probe {
        Some(Kind::Details) => "check\n3014076942",
        Some(_) => "trend\n1\n",
        None => input,
    };
    let kind = if let Some(ids) = query.strip_prefix("check\n") {
        if ids.split(',').count() > 40 || !ids.split(',').all(workshop::valid) {
            return Err("无效查询编号".into());
        }
        Kind::Details
    } else {
        let parts: Vec<_> = query.split('\n').collect();
        let [sort, page, term] = parts.as_slice() else {
            return Err(INVALID.into());
        };
        if !matches!(*sort, "trend" | "mostrecent" | "lastupdated")
            || !page.parse::<u16>().is_ok_and(|p| p > 0 && p <= 1000)
            || term.len() > 240
        {
            return Err("搜索条件无效".into());
        }
        probe.unwrap_or(if cfg.key.is_empty() {
            Kind::Browse
        } else {
            Kind::Search
        })
    };
    if kind == Kind::Search && cfg.key.is_empty() {
        return Err("未配置 Steam Web API Key".into());
    }
    let cacheable = probe.is_none() && kind != Kind::Details;
    let cached = if cacheable {
        CACHE
            .lock()
            .unwrap()
            .iter()
            .find(|c| c.key == query && c.at.elapsed().as_secs() < 3600)
            .map(|c| (c.at.elapsed().as_secs(), c.data.clone()))
    } else {
        None
    };
    if let Some((age, data)) = &cached {
        if *age < 180 {
            return Ok(mark_cache(data, *age, ""));
        }
    }
    let mut data = fetch(root, kind, query, cfg, probe.is_some(), generation);
    if kind == Kind::Search && probe.is_none() {
        if let Err(first) = data {
            data = fetch(root, Kind::Browse, query, cfg, false, generation)
                .map(|mut v| {
                    v["notice"] = format!("{first}，已切换至公开工坊").into();
                    v
                })
                .map_err(|e| format!("{first}；{e}"));
        }
    }
    match data {
        Ok(v) => {
            let result = v.dump();
            if cacheable && !v["rows"].is_empty() {
                let mut cache = CACHE.lock().unwrap();
                if generation == GENERATION.load(Ordering::SeqCst) {
                    cache.retain(|c| c.key != query);
                    if cache.len() >= 32 {
                        cache.remove(0);
                    }
                    cache.push(Cached {
                        key: query.into(),
                        data: result.clone(),
                        at: Instant::now(),
                    })
                }
            }
            Ok(result)
        }
        Err(err) => match cached {
            Some((age, v)) => Ok(mark_cache(&v, age, &err)),
            None => Err(err),
        },
    }
}
fn mark_cache(text: &str, age: u64, reason: &str) -> String {
    let mut data = json::parse(text).unwrap_or(J::Null);
    data["cacheAge"] = age.into();
    if !reason.is_empty() {
        data["notice"] = format!("{reason}，正在展示历史结果").into()
    }
    data.dump()
}
// Race TCP handshakes only for addresses returned by the NAS resolver. Only a
// verified HTTPS response with a usable payload can populate the preferred route.
fn fastest(host: &'static str, exclude: Option<IpAddr>) -> Option<IpAddr> {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::Builder::new()
        .spawn(move || {
            if let Ok(addrs) = (host, 443).to_socket_addrs() {
                for addr in addrs.filter(|a| Some(a.ip()) != exclude).take(4) {
                    let tx = tx.clone();
                    let _ = thread::Builder::new().spawn(move || {
                        if TcpStream::connect_timeout(&addr, Duration::from_secs(2)).is_ok() {
                            let _ = tx.send(addr.ip());
                        }
                    });
                }
            }
        })
        .ok()?;
    rx.recv_timeout(Duration::from_secs(3)).ok()
}
fn failure(code: i32, http: u16) -> (String, bool) {
    let msg = match code {
        5 => "无法解析代理地址",
        6 => "DNS 域名解析失败",
        7 => "无法建立连接，请检查出口或代理端口",
        28 => "连接或响应超时",
        35 => "TLS 握手失败",
        51 | 60 | 77 => "证书校验失败，请检查 NAS 时间和证书信任链",
        63 => "响应超过 4 MiB 限制",
        97 => "代理协商失败，请检查代理协议",
        _ if http >= 300 => {
            return (
                format!(
                    "HTTP {http} · {}",
                    match http {
                        401 | 403 => "访问被拒绝，请检查授权或访问限制",
                        429 => "请求过于频繁，请稍后重试",
                        500..=599 => "上游服务异常",
                        _ => "未取得有效响应",
                    }
                ),
                matches!(http, 500 | 502 | 503 | 504),
            )
        }
        _ => {
            return (
                format!("请求失败（curl {code}）"),
                matches!(code, 18 | 52 | 55 | 56),
            )
        }
    };
    (msg.into(), matches!(code, 5 | 6 | 7 | 28 | 35))
}
fn fetch(
    root: &Path,
    kind: Kind,
    query: &str,
    cfg: &Settings,
    probe: bool,
    generation: u64,
) -> Result<J, String> {
    let host = kind.host();
    let direct = cfg.proxy.is_empty();
    let label = kind.label();
    let start = Instant::now();
    let mut node = if !direct {
        None
    } else if probe {
        fastest(host, None)
    } else {
        ROUTES
            .lock()
            .unwrap()
            .iter()
            .find(|(h, _, t)| *h == host && t.elapsed().as_secs() < 600)
            .map(|(_, ip, _)| *ip)
    };
    let mut retry = false;
    loop {
        let mut cmd = command("curl", root);
        cmd.args([
            "--disable",
            "-fsS",
            "--proto",
            "=https",
            "--max-filesize",
            "4194304",
            "--connect-timeout",
            "10",
            "--max-time",
            "24",
            "--write-out",
            "\n%{http_code}",
            "--user-agent",
            "dstpanel/0.7",
        ]);
        let route = if !direct {
            cmd.args(["--proxy", &cfg.proxy]);
            "指定代理"
        } else if let Some(ip) = node {
            let addr = match ip {
                IpAddr::V4(v) => v.to_string(),
                IpAddr::V6(v) => format!("[{v}]"),
            };
            cmd.args(["--resolve", &format!("{host}:443:{addr}")]);
            "优选直连"
        } else if retry {
            cmd.arg("-4");
            "IPv4 直连"
        } else {
            "自动直连"
        };
        if kind == Kind::Details {
            let ids: Vec<_> = query[6..].split(',').collect();
            cmd.args(["-d", &format!("itemcount={}", ids.len())]);
            for (n, id) in ids.iter().enumerate() {
                cmd.args(["-d", &format!("publishedfileids%5B{n}%5D={id}")]);
            }
            cmd.arg("https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/");
        } else {
            let mut parts = query.split('\n');
            let (sort, page, term) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            cmd.arg("-G");
            if kind == Kind::Search {
                let rank = match sort {
                    "mostrecent" => 1,
                    "lastupdated" => 21,
                    _ => 3,
                };
                cmd.stdin(Stdio::piped()).args(["--data-urlencode","key@-","--data-urlencode",&format!("search_text={term}"),&format!("https://{API}/IPublishedFileService/QueryFiles/v1/?appid=322330&query_type={rank}&days=7&page={page}&numperpage=30&language=6&return_tags=true&return_short_description=true")]);
            } else {
                cmd.args(["--data-urlencode",&format!("searchtext={term}"),&format!("https://{COMMUNITY}/workshop/browse/?appid=322330&l=schinese&browsesort={sort}&p={page}")]);
            }
        }
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "无法启动 curl，请检查 NAS 运行环境")?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(cfg.key.as_bytes());
        }
        let out = child
            .wait_with_output()
            .map_err(|_| "无法读取 curl 返回数据")?;
        let pos = out
            .stdout
            .iter()
            .rposition(|b| *b == b'\n')
            .ok_or_else(|| {
                format!(
                    "{label} · {}",
                    failure(out.status.code().unwrap_or(-1), 0).0
                )
            })?;
        let (body, status) = (&out.stdout[..pos], &out.stdout[pos + 1..]);
        let http = std::str::from_utf8(status)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        if out.status.success() && http == 200 && body.len() <= LIMIT {
            let mut data = std::str::from_utf8(body)
                .ok()
                .and_then(|text| parse(text, kind).ok())
                .ok_or_else(|| format!("{label} · 已连接，但返回内容无法识别"))?;
            if let Some(ip) = node {
                let mut routes = ROUTES.lock().unwrap();
                if generation == GENERATION.load(Ordering::SeqCst) {
                    routes.retain(|(h, _, _)| *h != host);
                    routes.push((host, ip, Instant::now()))
                }
            }
            data["source"] = label.into();
            data["route"] = route.into();
            data["ms"] = (start.elapsed().as_millis() as u64).into();
            data["retried"] = retry.into();
            return Ok(data);
        }
        let (reason, transient) = failure(out.status.code().unwrap_or(-1), http);
        if !transient || retry || dst_protocol::stopping() {
            return Err(format!(
                "{label} · {route} · {reason}{}",
                if retry { "（已重试）" } else { "" }
            ));
        }
        if direct {
            ROUTES.lock().unwrap().retain(|(h, _, _)| *h != host);
            node = fastest(host, node)
        }
        thread::sleep(Duration::from_millis(450));
        retry = true
    }
}
#[test]
fn network_inputs() {
    let mut cfg = Settings::default();
    assert!(cfg.apply("http://127.0.0.1:8080\nkeep").is_ok());
    assert!(cfg
        .apply("socks5h://proxy.lan:1080\n0123456789abcdef0123456789abcdef")
        .is_ok());
    assert!(!cfg.status().contains("0123456"));
    for s in [
        "http://a@b:80",
        "file:///tmp:80",
        "http://a\nb:80",
        "http://a:0",
    ] {
        assert!(!proxy_ok(s))
    }
    assert!(failure(28, 0).1);
    assert!(!failure(60, 0).1);
    assert!(failure(22, 503).1);
    assert!(!failure(22, 429).1);
    let data=parse(r#"{"response":{"total":45,"publishedfiledetails":[{"consumer_appid":322330,"publishedfileid":"123","title":"Test"}]}}"#,Kind::Search).unwrap();
    assert_eq!(data["pages"], 2);
    assert_eq!(data["rows"][0]["name"], "Test");
}
fn parse(text: &str, kind: Kind) -> R<J> {
    let check = kind != Kind::Browse;
    let mut data = if check {
        json::parse(text).map_err(|_| INVALID)?["response"].take()
    } else {
        let raw = text
            .split_once("id=\"valve-ssr-data\"")
            .and_then(|(_, s)| s.split_once('>'))
            .and_then(|(_, s)| s.split_once("</script>"))
            .ok_or(INVALID)?
            .0;
        let page = json::parse(raw).map_err(|_| INVALID)?;
        let mut cache = json::parse(page["renderContext"]["queryData"].as_str().ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        cache["queries"]
            .members_mut()
            .find(|q| q["queryKey"][0] == "workshop_browse")
            .ok_or(INVALID)?["state"]["data"]
            .take()
    };
    let pages = if kind == Kind::Search {
        data["total"]
            .as_u32()
            .unwrap_or(0)
            .div_ceil(30)
            .clamp(1, 1000)
    } else {
        data["total_pages"].as_u32().unwrap_or(1).clamp(1, 1000)
    };
    if kind == Kind::Search && data["total"].as_u32() == Some(0) {
        return Ok(object! {protocol:1,rows:[],pages:1});
    }
    let files = data[if check {
        "publishedfiledetails"
    } else {
        "results"
    }]
    .take();
    if !files.is_array() {
        return Err(INVALID);
    }
    let mut rows = J::new_array();
    for item in files.members().take(40) {
        let id = item["publishedfileid"].as_str().unwrap_or_default();
        if !workshop::valid(id)
            || item[if kind == Kind::Details {
                "consumer_app_id"
            } else {
                "consumer_appid"
            }]
            .as_u32()
                != Some(322330)
        {
            continue;
        }
        let author = data["creator_player_link_details"]
            .members()
            .map(|v| &v["public_data"])
            .find(|v| v["steamid"] == item["creator"])
            .and_then(|v| v["persona_name"].as_str())
            .unwrap_or("");
        let field = |key: &str, n| {
            item[key]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(n)
                .collect::<String>()
        };
        let image = field("preview_url", 512);
        let safe = image.starts_with("https://images.steamusercontent.com/")
            || image.starts_with("https://steamuserimages-a.akamaihd.net/");
        let _ = rows.push(object! {
            id: id,
            name: field("title",120),
            author: author.chars().take(80).collect::<String>(),
            description: field(if kind==Kind::Details{"description"}else{"short_description"},320),
            image: if safe{image}else{String::new()},
            bytes: item["file_size"].as_str().and_then(|s|s.parse::<u64>().ok()).unwrap_or(0),
            updated: item["time_updated"].as_u64().unwrap_or(0),
            manifest: field("hcontent_file",22),
            legacy: !field("file_url",1).is_empty(),
            client: item["tags"].members().any(|v|v["tag"]=="client_only_mod")
        });
    }
    Ok(object! {protocol:1,rows:rows,pages:pages})
}
#[test]
fn read_public_catalog() {
    for (name, check) in [("/browse-fixture", false), ("/details-fixture", true)] {
        if let Ok(text) = fs::read_to_string(name) {
            let data = parse(&text, if check { Kind::Details } else { Kind::Browse }).unwrap();
            assert!(data["rows"].len() > 0);
            assert!(!data["rows"][0]["manifest"].is_empty());
        }
    }
    let data = object! {total_pages:2,results:[{publishedfileid:"123",consumer_appid:322330,title:"测试",preview_url:"https://invalid.example/"}]};
    let cache = object! {queries:[{queryKey:["workshop_browse"],state:{data:data.clone()}}]};
    let html = format!(
        "<script id=\"valve-ssr-data\">{}</script>",
        object! {renderContext:{queryData:cache.dump()}}.dump()
    );
    let reply = parse(&html, Kind::Browse).unwrap();
    assert_eq!(reply["rows"][0]["name"], "测试");
    assert_eq!(reply["rows"][0]["image"], "");
    assert!(parse("blocked", Kind::Browse).is_err());
}

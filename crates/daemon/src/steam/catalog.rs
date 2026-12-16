//! Workshop queries and per-host routing. SteamCMD and global NAS settings are untouched.
use super::*;
use crate::network::{self, Policy, Pool};
use json::{object, JsonValue as J};
use reqwest::blocking::Client;
use std::{io::Write, net::IpAddr, os::unix::fs::OpenOptionsExt, sync::Mutex};
type R<T> = Result<T, &'static str>;
mod cache;
pub(crate) mod dependencies;
mod profile;
const INVALID: &str = "Steam 暂未返回可识别的工坊数据，请稍后重试";
const API: &str = "api.steampowered.com";
const LIMIT: usize = 4194304;
pub(crate) const QUERY_EXPIRED: &str = "查询已过期，请重试";
#[derive(Default, Clone)]
struct Settings {
    rev: String,
    key: String,
    proxy: String,
    user: String,
    password: String,
    policy: Policy,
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
    matches!(scheme, "http" | "socks5" | "socks5h")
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
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    rev: "initial".into(),
                    ..Self::default()
                });
            }
            Err(_) => return Err("无法读取网络配置"),
        };
        // The revision belongs to the file actually read, contains no secret
        // material and survives daemon restarts. Each save replaces the inode.
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata().map_err(|_| "无法读取网络配置")?;
        let mut cfg = Self {
            rev: format!("{}-{}-{}", m.ino(), m.ctime(), m.ctime_nsec()),
            ..Self::default()
        };
        let raw = io::read_to_string(file).map_err(|_| "无法读取网络配置")?;
        cfg.configure(&raw)?;
        Ok(cfg)
    }
    fn configure(&mut self, raw: &str) -> R<()> {
        let mut fields = raw.splitn(7, '\n');
        let proxy = fields.next().unwrap_or_default();
        let key = fields.next().ok_or("网络配置不完整")?;
        let rest: Vec<_> = fields.collect();
        if !rest.is_empty() {
            if rest.len() < 4 {
                return Err("缺少网络选项");
            }
            self.policy = Policy::parse(&rest[..4].join("\n"))?;
        }
        self.set_proxy(proxy, rest.get(4).copied())?;
        self.apply(&format!("{proxy}\n{key}"))
    }
    fn set_proxy(&mut self, proxy: &str, credentials: Option<&str>) -> R<()> {
        if !proxy_ok(proxy) {
            return Err("请检查代理协议、主机和端口");
        }
        if let Some(raw) = credentials {
            let auth = json::parse(raw).map_err(|_| "代理认证格式无效")?;
            let user = auth["user"].as_str().ok_or("请填写代理用户名")?;
            if user.is_empty() {
                if !auth["password"].is_null() {
                    return Err("请填写代理用户名");
                }
                self.user.clear();
                self.password.clear();
            } else {
                if proxy.is_empty()
                    || user.len() > 255
                    || user.chars().any(char::is_control)
                    || (proxy.starts_with("http:") && user.contains(':'))
                {
                    return Err("代理用户名无效，HTTP 用户名不能含冒号");
                }
                if let Some(pass) = auth["password"].as_str() {
                    if pass.is_empty() || pass.len() > 255 || pass.chars().any(char::is_control) {
                        return Err("代理密码需为 1 至 255 字节，不能含控制字符");
                    }
                    self.password = pass.into();
                } else if !auth["password"].is_null()
                    || self.proxy != proxy
                    || self.user != user
                    || self.password.is_empty()
                {
                    return Err("请重新填写代理密码");
                }
                self.user = user.into();
            }
        } else if self.proxy != proxy {
            self.user.clear();
            self.password.clear();
        }
        self.proxy = proxy.into();
        Ok(())
    }
    fn view(&self) -> J {
        object! {rev:self.rev.clone(),proxy:self.proxy.clone(),proxyUser:self.user.clone(),hasProxyPassword:!self.password.is_empty(),hasKey:!self.key.is_empty(),enabled:self.policy.enabled,dns:self.policy.dns.clone(),interval:self.policy.interval,failover:self.policy.failover}
    }
    fn apply(&mut self, text: &str) -> R<()> {
        let (proxy, key) = text.split_once('\n').ok_or("网络配置不完整")?;
        if !proxy_ok(proxy) {
            return Err("请检查代理协议、主机和端口");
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
        object! {protocol:1,rev:self.rev.clone(),proxy:self.proxy.clone(),hasKey:!self.key.is_empty()}.dump()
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
        write!(f, "{}\n{}\n{}", self.proxy, self.key, self.policy.encode())?;
        if !self.user.is_empty() {
            let auth = object! {user:self.user.clone(),password:self.password.clone()};
            write!(f, "\n{}", auth.dump())?;
        }
        f.sync_all()?;
        fs::rename(tmp, root.join(".workshop-network"))
    }
}
struct Query {
    shared: Option<(u64, String)>,
    id: u64,
    result: Option<String>,
    at: Instant,
}
static QUERIES: Mutex<Vec<Query>> = Mutex::new(Vec::new());
static CLIENTS: Mutex<Vec<(u64, Option<IpAddr>, Instant, Client)>> = Mutex::new(Vec::new());
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
use std::sync::atomic::Ordering;
pub fn request(root: &Path, input: &str) -> R<String> {
    let mut all = QUERIES.lock().unwrap();
    all.retain(|q| q.at.elapsed().as_secs() < 150);
    if let Some(id) = input.strip_prefix("poll\n") {
        let pos = all
            .iter()
            .position(|q| q.id.to_string() == id)
            .ok_or(QUERY_EXPIRED)?;
        if all[pos].result.is_some() {
            return Ok(if all[pos].shared.is_some() {
                all[pos].result.clone().unwrap()
            } else {
                all.swap_remove(pos).result.unwrap()
            });
        }
        return Ok(r#"{"protocol":1,"pending":true}"#.into());
    }
    let mut cfg = Settings::load(root)?;
    if input == "settings" {
        return Ok(cfg.status());
    }
    if input == "network" {
        return Ok(snapshot(&cfg));
    }
    if input == "diagnose" {
        check_all(cfg.clone(), GENERATION.load(Ordering::SeqCst))?;
        return Ok(snapshot(&cfg));
    }
    if let Some(text) = input
        .strip_prefix("save\n")
        .or_else(|| input.strip_prefix("configure\n"))
    {
        // All mutations, including the old save verb, run under QUERIES.
        // Reject outdated pages before processing proxy or API credentials.
        let (rev, fields) = text.split_once('\n').ok_or("请刷新页面再保存网络设置")?;
        if rev != cfg.rev {
            return Err("网络设置已被其他页面修改，请重新载入后再保存");
        }
        cfg.configure(fields)?;
        cfg.save(root).map_err(|_| "无法保存网络配置")?;
        cfg = Settings::load(root)?;
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        CLIENTS.lock().unwrap().clear();
        API_POOL.reset(generation);
        SEARCH_POOL.reset(generation);
        *HEALTH.lock().unwrap() = Health {
            last: Some(Instant::now()),
            ..Default::default()
        };
        return Ok(if input.starts_with("save\n") {
            cfg.status()
        } else {
            snapshot(&cfg)
        });
    }
    let generation = GENERATION.load(Ordering::SeqCst);
    let preview = cache::prepare(root, input, &cfg)?;
    let shared = preview.as_ref().map(|p| (generation, p.work.clone()));
    let mut immediate = object! {protocol:1};
    let mut hit = false;
    let work = if let Some(p) = preview {
        if let Some(mut data) = p.data {
            cache::present(
                root,
                &mut data,
                input.starts_with("library\n") || input.starts_with("local\n"),
            );
            if p.fresh {
                return Ok(data.dump());
            }
            immediate = data;
            hit = true;
        }
        if let Some(q) = all
            .iter()
            .find(|q| q.shared == shared && q.result.is_none())
        {
            immediate["ticket"] = q.id.to_string().into();
            return Ok(immediate.dump());
        }
        if let Some(q) = all.iter().rev().find(|q| {
            q.shared == shared
                && q.result
                    .as_ref()
                    .is_some_and(|s| s.starts_with("{\"protocol\":1,\"error\":"))
                && q.at.elapsed().as_secs() < 60
        }) {
            if hit {
                immediate["notice"] = "暂时无法刷新，显示本地缓存".into();
                return Ok(immediate.dump());
            }
            return Ok(q.result.clone().unwrap());
        }
        p.work
    } else {
        input.to_owned()
    };
    if all.iter().filter(|q| q.result.is_none()).count()
        >= if work.starts_with("library\n") { 2 } else { 4 }
    {
        if hit {
            immediate["notice"] = "查询繁忙，显示本地缓存".into();
            return Ok(immediate.dump());
        }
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
    let testing = if let Some(raw) = input.strip_prefix("test-proxy\n") {
        let (proxy, auth) = raw.split_once('\n').ok_or("代理参数不完整")?;
        if proxy.is_empty() {
            return Err("请填写代理地址");
        }
        cfg.set_proxy(proxy, Some(auth))?;
        cfg.key.clear();
        true
    } else {
        false
    };
    let query = if testing { String::new() } else { work };
    let base = root.to_owned();
    thread::Builder::new()
        .spawn(move || {
            let data = if testing {
                let start = Instant::now();
                execute(Kind::Details, "check\n3014076942", &cfg, None, None)
                    .map(|_| object! {protocol:1,ms:start.elapsed().as_millis() as u64}.dump())
                    .map_err(|e| e.message)
            } else if let Some(item) = query
                .strip_prefix("profile\n")
                .or_else(|| query.strip_prefix("refresh-profile\n"))
            {
                profile::load(item, &cfg, generation)
            } else if let Some(item) = query.strip_prefix("plan\n") {
                dependencies::preview(&base, item, &cfg, generation, id)
            } else {
                if let Some(ids) = query.strip_prefix("library\n") {
                    lookup(&format!("check\n{ids}"), &cfg, generation)
                } else {
                    lookup(&query, &cfg, generation)
                }
            }
            .map(|text| {
                if testing
                    || query.starts_with("plan\n")
                    || generation != GENERATION.load(Ordering::SeqCst)
                {
                    return text;
                }
                let Ok(mut data) = json::parse(&text) else {
                    return text;
                };
                cache::store(
                    &base,
                    query.strip_prefix("refresh-").unwrap_or(&query),
                    &data,
                );
                cache::present(&base, &mut data, query.starts_with("library\n"));
                data.dump()
            })
            .unwrap_or_else(|e| object! {protocol:1,error:e}.dump());
            if let Some(q) = QUERIES.lock().unwrap().iter_mut().find(|q| q.id == id) {
                q.result = Some(data)
            }
        })
        .map_err(|_| "无法启动工坊查询线程")?;
    all.push(Query {
        shared,
        id,
        result: None,
        at: Instant::now(),
    });
    immediate["ticket"] = id.to_string().into();
    Ok(immediate.dump())
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Dependencies,
    Profile,
    PublicProfile,
    Details,
    Search,
}
impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Dependencies => "前置模组 API",
            Self::Details | Self::Profile | Self::PublicProfile => "物品详情 API",
            Self::Search => "关键词 API",
        }
    }
}
fn lookup(input: &str, cfg: &Settings, generation: u64) -> Result<String, String> {
    let probe = match input {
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
        Kind::Search
    };
    if kind == Kind::Search && cfg.key.is_empty() {
        return Err("请先在「网络设置与诊断」配置 Steam Web API Key，再搜索名称或查看排行".into());
    }
    fetch(kind, query, cfg, probe.is_some(), generation).map(|data| data.dump())
}
static API_POOL: Pool = Pool::new(API);
static SEARCH_POOL: Pool = Pool::new(API);
impl Kind {
    fn pool(self) -> &'static Pool {
        match self {
            Self::Details | Self::Dependencies | Self::Profile | Self::PublicProfile => &API_POOL,
            Self::Search => &SEARCH_POOL,
        }
    }
}
fn build_request(
    client: &Client,
    kind: Kind,
    query: &str,
    cfg: &Settings,
) -> reqwest::blocking::RequestBuilder {
    if matches!(kind, Kind::Dependencies | Kind::Profile) {
        let mut req = client
            .get("https://api.steampowered.com/IPublishedFileService/GetDetails/v1/")
            .query(&[
                ("key", cfg.key.as_str()),
                ("includechildren", "true"),
                ("includetags", "true"),
                ("language", "6"),
                (
                    "short_description",
                    if kind == Kind::Profile {
                        "false"
                    } else {
                        "true"
                    },
                ),
                (
                    "includevotes",
                    if kind == Kind::Profile {
                        "true"
                    } else {
                        "false"
                    },
                ),
            ]);
        for (index, id) in query.split(',').enumerate() {
            req = req.query(&[(format!("publishedfileids[{index}]"), id)])
        }
        return req;
    }
    if matches!(kind, Kind::Details | Kind::PublicProfile) {
        let ids: Vec<_> = query[6..].split(',').collect();
        let mut form = vec![("itemcount".to_string(), ids.len().to_string())];
        for (index, id) in ids.iter().enumerate() {
            form.push((format!("publishedfileids[{index}]"), id.to_string()))
        }
        return client
            .post("https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/")
            .form(&form);
    }
    let mut fields = query.split('\n');
    let sort = fields.next().unwrap_or("trend");
    let page = fields.next().unwrap_or("1");
    let term = fields.next().unwrap_or("");
    let rank = match sort {
        "mostrecent" => "1",
        "lastupdated" => "21",
        _ => "3",
    };
    client
        .get("https://api.steampowered.com/IPublishedFileService/QueryFiles/v1/")
        .query(&[
            ("appid", "322330"),
            ("query_type", rank),
            ("days", "7"),
            ("page", page),
            ("numperpage", "30"),
            ("language", "6"),
            ("return_tags", "true"),
            ("excludedtags[0]", "client_only_mod"),
            ("return_short_description", "true"),
            ("key", cfg.key.as_str()),
            ("search_text", term),
        ])
}
struct Failure {
    message: String,
    retry: bool,
    penalize: bool,
}
fn fail(msg: &str) -> Failure {
    Failure {
        message: msg.to_string(),
        retry: !msg.contains("代理认证"),
        penalize: true,
    }
}
fn status_error(http: u16) -> Failure {
    let reason = match http {
        401 | 403 => "访问被拒绝，请检查授权或访问限制",
        429 => "请求过于频繁，请稍后重试",
        500..=599 => "上游服务异常",
        _ => "未取得有效响应",
    };
    Failure {
        message: format!("HTTP {http} · {reason}"),
        retry: matches!(http, 500 | 502 | 503 | 504),
        penalize: false,
    }
}
fn pooled(cfg: &Settings, node: Option<IpAddr>, generation: Option<u64>) -> R<Client> {
    if let Some(g) = generation {
        let mut clients = CLIENTS.lock().unwrap();
        clients.retain(|(old, _, at, _)| *old == g && at.elapsed().as_secs() < 600);
        if let Some((_, _, _, client)) = clients.iter().find(|(_, ip, _, _)| *ip == node) {
            return Ok(client.clone());
        }
    }
    let client = network::client(
        API,
        node,
        &cfg.proxy,
        (!cfg.user.is_empty()).then_some((&cfg.user, &cfg.password)),
        14,
    )?;
    if let Some(g) = generation {
        let mut clients = CLIENTS.lock().unwrap();
        if g == GENERATION.load(Ordering::SeqCst) {
            if clients.len() >= 8 {
                clients.remove(0);
            }
            clients.push((g, node, Instant::now(), client.clone()));
        }
    }
    Ok(client)
}
fn execute(
    kind: Kind,
    query: &str,
    cfg: &Settings,
    node: Option<IpAddr>,
    generation: Option<u64>,
) -> Result<J, Failure> {
    let client = pooled(cfg, node, generation).map_err(fail)?;
    let response = build_request(&client, kind, query, cfg)
        .send()
        .map_err(|e| fail(network::classify(e)))?;
    if response.status().as_u16() != 200 {
        return Err(status_error(response.status().as_u16()));
    }
    let mut bytes = Vec::new();
    response
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| fail("接收响应失败或超时"))?;
    if bytes.len() > LIMIT {
        return Err(Failure {
            message: "响应超过 4 MiB 限制".into(),
            retry: false,
            penalize: false,
        });
    }
    std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| parse(text, kind).ok())
        .ok_or_else(|| fail("已连接，但返回内容无法识别"))
}
fn routes(
    cfg: &Settings,
    rank: impl FnOnce() -> Result<Vec<IpAddr>, String>,
) -> Result<Vec<Option<IpAddr>>, String> {
    let retry = cfg.policy.failover;
    if !cfg.proxy.is_empty() || !cfg.policy.enabled {
        return Ok(vec![None; if retry { 2 } else { 1 }]);
    }
    // Reserve the final attempt for normal hostname resolution only when permitted.
    let fallback = retry && matches!(cfg.policy.dns.as_str(), "smart" | "system");
    let ips = match rank() {
        Ok(ips) => ips,
        Err(_) if fallback => return Ok(vec![None]),
        Err(e) => return Err(e),
    };
    let limit = if !retry {
        1
    } else if fallback {
        2
    } else {
        3
    };
    let mut targets: Vec<_> = ips.into_iter().take(limit).map(Some).collect();
    if fallback {
        targets.push(None);
    } else if retry && targets.len() == 1 {
        targets.push(targets[0]);
    }
    Ok(targets)
}

fn fetch(
    kind: Kind,
    query: &str,
    cfg: &Settings,
    probe: bool,
    generation: u64,
) -> Result<J, String> {
    let label = kind.label();
    let targets = routes(cfg, || {
        kind.pool().ranked(&cfg.policy.dns, generation, probe)
    })
    .map_err(|msg| format!("{label} · {msg}"))?;
    let mut last = String::new();
    for (n, ip) in targets.into_iter().enumerate() {
        let route = if ip.is_some() {
            "优选直连"
        } else if !cfg.proxy.is_empty() {
            "指定代理"
        } else if cfg.policy.enabled {
            "系统直连回退"
        } else {
            "系统直连"
        };
        if n > 0 {
            thread::sleep(Duration::from_millis(350))
        }
        if generation != GENERATION.load(Ordering::SeqCst) || dst_protocol::stopping() {
            return Err("设置或运行状态已变更".into());
        }
        let start = Instant::now();
        let result = execute(kind, query, cfg, ip, (!probe).then_some(generation));
        let elapsed = start.elapsed().as_millis() as u64;
        match result {
            Ok(mut data) => {
                if let Some(ip) = ip {
                    kind.pool().report(generation, ip, Some(elapsed))
                }
                data["source"] = label.into();
                data["route"] = ip
                    .map(|v| format!("{route} · {v}"))
                    .unwrap_or_else(|| route.into())
                    .into();
                data["ms"] = elapsed.into();
                data["retried"] = (n > 0).into();
                return Ok(data);
            }
            Err(e) => {
                last = format!(
                    "{label} · {route} · {}{}",
                    e.message,
                    if n > 0 { "（已重试）" } else { "" }
                );
                if let Some(ip) = ip.filter(|_| e.penalize) {
                    kind.pool().report(generation, ip, None)
                }
                if !e.retry {
                    break;
                }
            }
        }
    }
    Err(last)
}

#[derive(Default)]
struct Health {
    running: bool,
    last: Option<Instant>,
    results: Vec<(Kind, J)>,
}
static HEALTH: Mutex<Health> = Mutex::new(Health {
    running: false,
    last: None,
    results: Vec::new(),
});
fn services(cfg: &Settings) -> Vec<Kind> {
    let mut kinds = vec![Kind::Details];
    if !cfg.key.is_empty() {
        kinds.push(Kind::Search)
    }
    kinds
}
fn snapshot(cfg: &Settings) -> String {
    let health = HEALTH.lock().unwrap();
    let mut rows = J::new_array();
    for kind in services(cfg) {
        let mut row = health
            .results
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| object! {at:0});
        row["host"] = API.into();
        row["label"] = kind.label().into();
        row["nodes"] = kind.pool().status();
        let _ = rows.push(row);
    }
    object! {protocol:1,config:cfg.view(),running:health.running,services:rows}.dump()
}
fn check_all(cfg: Settings, generation: u64) -> R<()> {
    let mut health = HEALTH.lock().unwrap();
    if generation != GENERATION.load(Ordering::SeqCst) || health.running {
        return Ok(());
    }
    health.running = true;
    if thread::Builder::new()
        .name("steam-health".into())
        .spawn(move || {
            for kind in services(&cfg) {
                if dst_protocol::stopping() || generation != GENERATION.load(Ordering::SeqCst) {
                    break;
                }
                let query = if kind == Kind::Details {
                    "check\n3014076942"
                } else {
                    "trend\n1\n"
                };
                let mut result = match fetch(kind, query, &cfg, true, generation) {
                    Ok(v) => object! {ms:v["ms"].clone(),route:v["route"].clone(),error:""},
                    Err(e) => object! {error:e},
                };
                result["at"] = now().into();
                let mut h = HEALTH.lock().unwrap();
                if generation != GENERATION.load(Ordering::SeqCst) {
                    return;
                }
                h.results.retain(|(k, _)| *k != kind);
                h.results.push((kind, result));
            }
            let mut h = HEALTH.lock().unwrap();
            if generation == GENERATION.load(Ordering::SeqCst) {
                h.running = false;
                h.last = Some(Instant::now())
            }
        })
        .is_err()
    {
        health.running = false;
        return Err("检测线程启动失败");
    }
    Ok(())
}
pub(super) fn after_install(root: &Path, ids: &[&str]) {
    if dst_protocol::stopping() || ids.is_empty() {
        return;
    }
    for id in ids {
        cache::expire(root, id)
    }
    // The daemon owns this work even if the initiating browser is closed.
    let _ = request(root, &format!("library\n{}", ids.join(",")));
    if let Some(main) = ids.last() {
        let _ = request(root, &format!("profile\n{main}"));
    }
}
pub fn schedule(root: PathBuf) {
    cache::start(root.clone());
    let _ = thread::Builder::new()
        .name("network-timer".into())
        .spawn(move || {
            let boot = Instant::now();
            let mut cleanup = None;
            loop {
                thread::sleep(Duration::from_secs(30));
                if dst_protocol::stopping() {
                    continue;
                }
                let generation = GENERATION.load(Ordering::SeqCst);
                let Ok(cfg) = Settings::load(&root) else {
                    continue;
                };
                if cleanup.is_none_or(|at: Instant| at.elapsed().as_secs() >= 300) {
                    cache::prune(&root);
                    cleanup = Some(Instant::now())
                }
                let interval = cfg.policy.interval;
                if interval != 0
                    && HEALTH
                        .lock()
                        .unwrap()
                        .last
                        .unwrap_or(boot)
                        .elapsed()
                        .as_secs()
                        >= interval * 60
                {
                    let _ = check_all(cfg, generation);
                }
            }
        });
}

#[test]
fn independent_api_routes() {
    assert!(!std::ptr::eq(Kind::Details.pool(), Kind::Search.pool()));
    let mut cfg = Settings::default();
    let ip: IpAddr = "1.1.1.1".parse().unwrap();
    let unavailable = || Err("timeout".to_string());
    assert_eq!(routes(&cfg, unavailable).unwrap(), vec![None]);
    assert_eq!(
        routes(&cfg, || Ok(vec![ip; 3])).unwrap(),
        vec![Some(ip), Some(ip), None]
    );
    cfg.policy.failover = false;
    assert!(routes(&cfg, unavailable).is_err());
    assert_eq!(routes(&cfg, || Ok(vec![ip; 3])).unwrap(), vec![Some(ip)]);
    cfg.policy.failover = true;
    cfg.policy.dns = "ali".into();
    assert!(routes(&cfg, unavailable).is_err());
    cfg.proxy = "http://proxy.lan:8080".into();
    assert_eq!(routes(&cfg, || panic!()).unwrap(), vec![None, None]);
    assert!(!status_error(403).retry);
}

#[test]
fn network_requests() {
    let mut cfg = Settings::default();
    cfg.apply("http://127.0.0.1:8080\nkeep").unwrap();
    cfg.apply("socks5h://proxy.lan:1080\n0123456789abcdef0123456789abcdef")
        .unwrap();
    assert!(!cfg.status().contains("0123456"));
    for s in [
        "http://a@b:80",
        "file:///tmp:80",
        "http://a\nb:80",
        "http://a:0",
    ] {
        assert!(!proxy_ok(s))
    }
    assert!(status_error(503).retry);
    assert!(!status_error(429).retry);
    let client = network::client(API, None, "", None, 3).unwrap();
    let req = build_request(&client, Kind::Search, "trend\n1\n中文 & #", &cfg)
        .build()
        .unwrap();
    assert_eq!(req.url().host_str(), Some(API));
    assert!(req.url().query_pairs().any(|(_, v)| v == "中文 & #"));
    assert!(req
        .url()
        .query_pairs()
        .any(|(k, v)| k == "key" && v == cfg.key));
    assert!(req
        .url()
        .query_pairs()
        .any(|(k, v)| k == "excludedtags[0]" && v == "client_only_mod"));
    assert_eq!(services(&cfg).len(), 2);
    let profile = build_request(&client, Kind::Profile, "123", &cfg)
        .build()
        .unwrap();
    let fields: std::collections::HashMap<_, _> = profile.url().query_pairs().collect();
    assert_eq!(fields["includevotes"], "true");
    assert_eq!(fields["short_description"], "false");
    assert_eq!(fields["includechildren"], "true");
    assert_eq!(fields["publishedfileids[0]"], "123");
    let public = build_request(&client, Kind::PublicProfile, "check\n123", &cfg)
        .build()
        .unwrap();
    assert!(public.url().query().is_none());
    assert_eq!(
        public.body().unwrap().as_bytes().unwrap(),
        b"itemcount=1&publishedfileids%5B0%5D=123"
    );
    let deps = build_request(&client, Kind::Dependencies, "123,456", &cfg)
        .build()
        .unwrap();
    assert_eq!(deps.url().path(), "/IPublishedFileService/GetDetails/v1/");
    assert!(deps
        .url()
        .query_pairs()
        .any(|(k, v)| k == "publishedfileids[1]" && v == "456"));
    assert!(deps
        .url()
        .query_pairs()
        .any(|(k, v)| k == "includechildren" && v == "true"));
    let req = build_request(&client, Kind::Details, "check\n123,456", &cfg)
        .build()
        .unwrap();
    assert_eq!(req.url().host_str(), Some(API));
    assert!(req.url().query().is_none());
    assert_eq!(
        req.body().unwrap().as_bytes().unwrap(),
        b"itemcount=2&publishedfileids%5B0%5D=123&publishedfileids%5B1%5D=456"
    );
    let data=parse(r#"{"response":{"total":45,"publishedfiledetails":[{"consumer_appid":322330,"publishedfileid":"123","title":"Test"}]}}"#,Kind::Search).unwrap();
    assert_eq!(data["pages"], 2);
    assert_eq!(data["rows"][0]["name"], "Test");
}
fn client_tag(item: &J) -> bool {
    item["tags"].members().any(|v| {
        v["tag"]
            .as_str()
            .or_else(|| v.as_str())
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("client_only_mod"))
    })
}
fn safe_image(image: &str) -> bool {
    image.starts_with("https://images.steamusercontent.com/")
        || image.starts_with("https://steamuserimages-a.akamaihd.net/")
}
fn parse(text: &str, kind: Kind) -> R<J> {
    let mut data = json::parse(text).map_err(|_| INVALID)?["response"].take();
    if matches!(kind, Kind::Profile | Kind::PublicProfile) {
        return if data["publishedfiledetails"].is_array() {
            Ok(data)
        } else {
            Err(INVALID)
        };
    }
    let pages = if kind == Kind::Search {
        data["total"]
            .as_u32()
            .unwrap_or(0)
            .div_ceil(30)
            .clamp(1, 1000)
    } else {
        1
    };
    if kind == Kind::Search && data["total"].as_u32() == Some(0) {
        return Ok(object! {protocol:1,rows:[],pages:1});
    }
    let files = data["publishedfiledetails"].take();
    if !files.is_array() {
        return Err(INVALID);
    }
    if kind == Kind::Dependencies {
        return Ok(object! {files:files});
    }
    let mut rows = J::new_array();
    let mut client_ids = J::new_array();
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
        // Keep an explanation for ID lookups even if Steam ignores the exclusion filter.
        if client_tag(item) {
            let _ = client_ids.push(id);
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
        let safe = safe_image(&image);
        let _ = rows.push(object! {
            id: id,
            name: field("title",120),
            author: author.chars().take(80).collect::<String>(),
            description: field(if kind==Kind::Details{"description"}else{"short_description"},320),
            image: if safe{image}else{String::new()},
            bytes: item["file_size"].as_str().and_then(|s|s.parse::<u64>().ok()).unwrap_or(0),
            updated: item["time_updated"].as_u64().unwrap_or(0),
            manifest: field("hcontent_file",22),
            legacy: !field("file_url",1).is_empty()
        });
    }
    Ok(object! {protocol:1,rows:rows,pages:pages,clientIds:client_ids})
}
#[test]
fn filter_client_mods() {
    for kind in [Kind::Search, Kind::Details] {
        let input = object! {response:{total:32,publishedfiledetails:[
            {publishedfileid:"123",consumer_appid:322330,consumer_app_id:322330,tags:[{tag:"client_only_mod"}]},
            {publishedfileid:"456",consumer_appid:322330,consumer_app_id:322330,tags:[{tag:"all_clients_require_mod"}]},
            {publishedfileid:"789",consumer_appid:322330,consumer_app_id:322330,title:"client_only_mod"}
        ]}};
        let reply = parse(&input.dump(), kind).unwrap();
        assert_eq!(reply["clientIds"][0], "123");
        assert_eq!(reply["rows"].len(), 2);
        assert_eq!(reply["rows"][0]["id"], "456");
        assert_eq!(reply["pages"], if kind == Kind::Search { 2 } else { 1 });
    }
}
#[test]
fn requires_key_for_search_only() {
    let cfg = Settings::default();
    assert!(matches!(services(&cfg).as_slice(), [Kind::Details]));
    for query in [
        "trend\n1\n",
        "mostrecent\n1\n中文",
        "lastupdated\n1\n",
        "test-search",
    ] {
        assert!(lookup(query, &cfg, 0)
            .unwrap_err()
            .contains("Steam Web API Key"));
    }
    assert!(lookup("test-web", &cfg, 0).is_err());
}

#[test]
fn read_api_catalog() {
    if let Ok(text) = fs::read_to_string("/details-fixture") {
        let data = parse(&text, Kind::Details).unwrap();
        assert!(!data["rows"][0]["manifest"].is_empty());
    }
    let data = object! {response:{total:1,publishedfiledetails:[{publishedfileid:"123",consumer_appid:322330,title:"测试",preview_url:"https://invalid.example/"}]}};
    let reply = parse(&data.dump(), Kind::Search).unwrap();
    assert_eq!(reply["rows"][0]["name"], "测试");
    assert_eq!(reply["rows"][0]["image"], "");
    assert!(parse("<html></html>", Kind::Search).is_err());
}

#[test]
fn proxy_credentials_bound_and_private() {
    let root = std::env::temp_dir().join(format!("proxy-cfg-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let mut cfg = Settings::default();
    cfg.configure("http://proxy:80\nkeep\n1\nsmart\n30\n1")
        .unwrap();
    let auth = r#"{"user":"user","password":"p@:%40"}"#;
    let keep = r#"{"user":"user","password":null}"#;
    cfg.set_proxy("http://proxy:80", Some(auth)).unwrap();
    cfg.save(&root).unwrap();
    let mut cfg = Settings::load(&root).unwrap();
    assert_eq!(cfg.password, "p@:%40");
    assert!(!cfg.view().dump().contains("p@:%40") && !cfg.status().contains("p@:%40"));
    cfg.set_proxy("http://proxy:80", Some(keep)).unwrap();
    assert!(cfg.set_proxy("http://other:80", Some(keep)).is_err());
    assert!(cfg
        .set_proxy(
            "http://proxy:80",
            Some(r#"{"user":"other","password":null}"#)
        )
        .is_err());
    cfg.set_proxy("http://proxy:80", Some(r#"{"user":"","password":null}"#))
        .unwrap();
    cfg.save(&root).unwrap();
    assert!(Settings::load(&root).unwrap().password.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_network_forms_never_replace_saved_credentials() {
    let root = std::env::temp_dir().join(format!("network-draft-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let mut cfg = Settings::load(&root).unwrap();
    let initial = cfg.rev.clone();
    // Set up a second tab's save without resetting the process-global
    // Workshop generation while other tests have active plans.
    cfg.set_proxy(
        "http://proxy:80",
        Some(r#"{"user":"test","password":"mock-password"}"#),
    )
    .unwrap();
    cfg.save(&root).unwrap();
    let current = Settings::load(&root).unwrap();
    let updated = request(&root, "network").unwrap();
    assert!(!updated.contains("mock-password"));
    assert_ne!(current.rev, initial);
    assert!(updated.contains(&current.rev));
    for verb in ["save", "configure"] {
        for stale in [
            format!("{verb}\n{initial}\n\nkeep\n1\nsmart\n60\n1"),
            format!("{verb}\n\nkeep\n1\nsmart\n60\n1"),
        ] {
            assert!(request(&root, &stale).is_err());
            let cfg = Settings::load(&root).unwrap();
            assert_eq!(cfg.rev, current.rev);
            assert_eq!(cfg.password, "mock-password");
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn workshop_proxy_handshakes() {
    use std::net::TcpListener;
    for scheme in ["http", "socks5", "socks5h"] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("{scheme}://{}", server.local_addr().unwrap());
        let mock = thread::spawn(move || {
            let (mut sock, _) = server.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            if scheme == "http" {
                let mut buf = Vec::new();
                while !buf.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    sock.read_exact(&mut byte).unwrap();
                    buf.push(byte[0]);
                    assert!(buf.len() < 4096);
                }
                assert!(String::from_utf8(buf)
                    .unwrap()
                    .to_ascii_lowercase()
                    .contains(&"proxy-authorization: Basic dXNlcjpwQDolNDA=".to_ascii_lowercase()));
                sock.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                    .unwrap();
            } else {
                let mut hello = [0; 3];
                sock.read_exact(&mut hello).unwrap();
                assert_eq!(hello, [5, 1, 2]);
                sock.write_all(&[5, 2]).unwrap();
                let mut auth = [0; 13];
                sock.read_exact(&mut auth).unwrap();
                assert_eq!(&auth, b"\x01\x04user\x06p@:%40");
                sock.write_all(&[1, 1]).unwrap();
            }
        });
        let client = network::client(API, None, &addr, Some(("user", "p@:%40")), 5).unwrap();
        let err = client.get("https://127.0.0.1/").send().unwrap_err();
        mock.join().unwrap();
        assert!(network::classify(err).contains("代理认证"), "{scheme}");
    }
}

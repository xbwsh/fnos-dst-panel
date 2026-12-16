//! Bounded DNS and HTTPS routing for fixed service hosts. No global resolver changes.
use hickory_proto::{
    op::{Message, MessageType, Query, ResponseCode},
    rr::{Name, RData, RecordType},
};
use json::{object, JsonValue as J};
use reqwest::blocking::Client;
use std::{
    io::Read,
    net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket},
    sync::{mpsc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Policy {
    pub enabled: bool,
    pub dns: String,
    pub interval: u64,
    pub failover: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: true,
            dns: "smart".into(),
            interval: 30,
            failover: true,
        }
    }
}
impl Policy {
    pub fn parse(input: &str) -> Result<Self, &'static str> {
        let fields: Vec<_> = input.split('\n').collect();
        let [on, dns, interval, retry] = fields.as_slice() else {
            return Err("缺少网络选项");
        };
        if !matches!(*dns, "smart" | "system" | "ali" | "tencent" | "cloudflare")
            && dns.parse::<IpAddr>().is_err()
        {
            return Err("自定义 DNS 需要 IPv4 或 IPv6 地址");
        }
        let flag = |s: &str| match s {
            "1" => Ok(true),
            "0" => Ok(false),
            _ => Err("开关状态无效"),
        };
        let interval = interval
            .parse::<u64>()
            .ok()
            .filter(|n| matches!(n, 0 | 15 | 30 | 60 | 120))
            .ok_or("检测间隔无效")?;
        Ok(Self {
            enabled: flag(on)?,
            dns: dns.to_string(),
            interval,
            failover: flag(retry)?,
        })
    }
    pub fn encode(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}",
            self.enabled as u8, self.dns, self.interval, self.failover as u8
        )
    }
}
fn usable(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    match ip {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_link_local()
                && !v.is_documentation()
                && v.octets()[0] != 0
                && v.octets()[0] < 224
                && !(v.octets()[0] == 100 && (64..128).contains(&v.octets()[1]))
        }
        IpAddr::V6(v) => !v.is_unique_local() && !v.is_unicast_link_local(),
    }
}
fn answers(q: &Message, raw: &[u8]) -> Option<Vec<IpAddr>> {
    let reply = Message::from_vec(raw).ok()?;
    if reply.id() != q.id()
        || reply.message_type() != MessageType::Response
        || reply.queries() != q.queries()
        || reply.truncated()
        || reply.response_code() != ResponseCode::NoError
    {
        return None;
    }
    let mut owner = q.query()?.name();
    for _ in 0..8 {
        let next = reply.answers().iter().find_map(|rr| match rr.data() {
            Some(RData::CNAME(v)) if rr.name() == owner => Some(&v.0),
            _ => None,
        });
        match next {
            Some(alias) => owner = alias,
            None => break,
        }
    }
    Some(
        reply
            .answers()
            .iter()
            .filter(|rr| rr.name() == owner && rr.record_type() == q.query().unwrap().query_type())
            .filter_map(|rr| match rr.data() {
                Some(RData::A(v)) => Some(IpAddr::V4(v.0)),
                Some(RData::AAAA(v)) => Some(IpAddr::V6(v.0)),
                _ => None,
            })
            .filter(|ip| usable(*ip))
            .take(8)
            .collect(),
    )
}
fn dns(host: &str, server: IpAddr, ty: RecordType) -> Option<Vec<IpAddr>> {
    let socket = UdpSocket::bind(if server.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .ok()?;
    socket.connect((server, 53)).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_millis(1800)))
        .ok()?;
    let mut id = [0; 2];
    std::fs::File::open("/dev/urandom")
        .ok()?
        .read_exact(&mut id)
        .ok()?;
    let mut q = Message::new();
    q.set_id(u16::from_be_bytes(id))
        .set_recursion_desired(true)
        .add_query(Query::query(Name::from_ascii(host).ok()?, ty));
    socket.send(&q.to_vec().ok()?).ok()?;
    let mut buf = [0; 4096];
    let n = socket.recv(&mut buf).ok()?;
    answers(&q, &buf[..n])
}
fn candidates(host: &'static str, mode: &str) -> Vec<(IpAddr, &'static str)> {
    let (tx, rx) = mpsc::channel();
    if matches!(mode, "smart" | "system") {
        let t = tx.clone();
        let _ = thread::Builder::new().spawn(move || {
            if let Ok(list) = (host, 443).to_socket_addrs() {
                let _ = t.send((
                    "系统 DNS",
                    list.map(|a| a.ip())
                        .filter(|ip| usable(*ip))
                        .take(8)
                        .collect::<Vec<_>>(),
                ));
            }
        });
    }
    for (key, name, address) in [
        ("ali", "阿里 DNS", "223.5.5.5"),
        ("tencent", "腾讯 DNSPod", "119.29.29.29"),
        ("cloudflare", "Cloudflare", "1.1.1.1"),
        ("custom", "自定义 DNS", mode),
    ] {
        if key != "custom" && mode != "smart" && mode != key {
            continue;
        }
        let Ok(ip) = address.parse::<IpAddr>() else {
            continue;
        };
        for ty in [RecordType::A, RecordType::AAAA] {
            let t = tx.clone();
            let _ = thread::Builder::new().spawn(move || {
                if let Some(ips) = dns(host, ip, ty) {
                    let _ = t.send((name, ips));
                }
            });
        }
    }
    drop(tx);
    let start = Instant::now();
    let mut batches = vec![];
    while let Ok(item) =
        rx.recv_timeout(Duration::from_millis(2200).saturating_sub(start.elapsed()))
    {
        batches.push(item)
    }
    let mut nodes = vec![];
    batches.sort_by_key(|(name, _)| *name != "系统 DNS");
    for i in 0..8 {
        for (source, ips) in &batches {
            if let Some(ip) = ips.get(i) {
                if !nodes.iter().any(|(v, _)| v == ip) {
                    nodes.push((*ip, *source))
                }
                if nodes.len() >= 6 {
                    return nodes;
                }
            }
        }
    }
    nodes
}

#[derive(Clone)]
pub struct Node {
    pub ip: IpAddr,
    source: &'static str,
    ms: u64,
    bad: Option<Instant>,
}
impl Node {
    fn failed(&self) -> bool {
        self.bad
            .is_some_and(|t| t.elapsed() < Duration::from_secs(120))
    }
}
#[derive(Default)]
struct Routes {
    nodes: Vec<Node>,
    at: Option<Instant>,
    generation: u64,
}
pub struct Pool {
    host: &'static str,
    scan: Mutex<()>,
    routes: Mutex<Routes>,
}
impl Pool {
    pub const fn new(host: &'static str) -> Self {
        Self {
            host,
            scan: Mutex::new(()),
            routes: Mutex::new(Routes {
                nodes: Vec::new(),
                at: None,
                generation: 0,
            }),
        }
    }
    pub fn reset(&self, generation: u64) {
        *self.routes.lock().unwrap() = Routes {
            generation,
            ..Default::default()
        }
    }
    pub fn status(&self) -> J {
        let mut out = J::new_array();
        for n in &self.routes.lock().unwrap().nodes {
            let _ = out.push(object! {ip:n.ip.to_string(),ms:n.ms,dns:n.source,failed:n.failed()});
        }
        out
    }
    pub fn report(&self, generation: u64, ip: IpAddr, ms: Option<u64>) {
        let mut routes = self.routes.lock().unwrap();
        if routes.generation != generation {
            return;
        }
        if let Some(n) = routes.nodes.iter_mut().find(|n| n.ip == ip) {
            if let Some(ms) = ms {
                n.ms = (n.ms * 3 + ms) / 4;
                n.bad = None
            } else {
                n.bad = Some(Instant::now())
            }
            routes.nodes.sort_by_key(|n| (n.failed(), n.ms));
        }
    }
    pub fn ranked(&self, mode: &str, generation: u64, force: bool) -> Result<Vec<IpAddr>, String> {
        let _guard = self.scan.lock().unwrap();
        {
            let r = self.routes.lock().unwrap();
            if r.generation != generation {
                return Err("网络设置已变化，请重试".into());
            }
            if !force && r.at.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
                let ips = r
                    .nodes
                    .iter()
                    .filter(|n| !n.failed())
                    .map(|n| n.ip)
                    .collect::<Vec<_>>();
                if !ips.is_empty() {
                    return Ok(ips);
                }
                if !r.nodes.is_empty() && r.nodes.iter().all(|n| n.failed()) {
                    return Err("所有候选地址暂不可用，请重新检测".into());
                }
            }
        }
        let host = self.host;
        let ips = candidates(host, mode);
        let (tx, rx) = mpsc::channel();
        for (ip, source) in ips.iter().copied() {
            let t = tx.clone();
            let _ = thread::Builder::new().spawn(move || {
                let start = Instant::now();
                let result = client(host, Some(ip), "", None, 5)
                    .and_then(|c| c.head(format!("https://{host}/")).send().map_err(classify));
                let _ = t.send((
                    Node {
                        ip,
                        source,
                        ms: start.elapsed().as_millis() as u64,
                        bad: result.is_err().then(Instant::now),
                    },
                    result.err(),
                ));
            });
        }
        drop(tx);
        let mut nodes = vec![];
        let mut reason = if ips.is_empty() {
            "DNS 未返回可用公网地址"
        } else {
            "HTTPS 探测超时"
        };
        for (node, err) in rx {
            if let Some(e) = err {
                reason = e
            }
            nodes.push(node)
        }
        nodes.sort_by_key(|n| (n.failed(), n.ms));
        let ranked: Vec<_> = nodes.iter().filter(|n| !n.failed()).map(|n| n.ip).collect();
        let mut routes = self.routes.lock().unwrap();
        if routes.generation != generation {
            return Err("网络设置已变化，请重试".into());
        }
        routes.nodes = nodes;
        routes.at = Some(Instant::now());
        if ranked.is_empty() {
            return Err(reason.into());
        }
        Ok(ranked)
    }
}

pub fn client(
    host: &str,
    ip: Option<IpAddr>,
    proxy: &str,
    auth: Option<(&str, &str)>,
    secs: u64,
) -> Result<Client, &'static str> {
    let mut b = Client::builder()
        .no_proxy()
        .https_only(true)
        .user_agent("dstpanel/0.8")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(secs.min(8)))
        .timeout(Duration::from_secs(secs));
    if !proxy.is_empty() {
        let mut route = reqwest::Proxy::all(proxy).map_err(|_| "代理地址无效")?;
        if let Some((user, pass)) = auth {
            // reqwest stores credentials via Url setters and hyper decodes escapes once.
            route = route.basic_auth(&user.replace('%', "%25"), &pass.replace('%', "%25"));
        }
        b = b.proxy(route)
    } else if let Some(ip) = ip {
        b = b.resolve(host, SocketAddr::new(ip, 443))
    }
    b.build().map_err(|_| "无法初始化 HTTPS 客户端")
}
pub fn classify(e: reqwest::Error) -> &'static str {
    if e.is_timeout() {
        return "连接或响应超时";
    }
    let mut proxy = false;
    let mut cause = std::error::Error::source(&e);
    while let Some(err) = cause {
        let text = err.to_string().to_lowercase();
        if text.contains("proxy authorization required")
            || text.contains("credentials not accepted")
            || text.contains("user/pass authentication")
            || text.contains("authentication incorrectly")
        {
            return "代理认证失败，请检查认证方式、用户名和密码";
        }
        if text.contains("certificate") || text.contains("certvalid") {
            return "HTTPS 证书校验失败，请检查 NAS 时间和证书";
        }
        if text.contains("dns") || text.contains("lookup address") {
            return "DNS 域名解析失败";
        }
        if text.contains("proxy") || text.contains("socks") {
            proxy = true;
        }
        if text.contains("tls") {
            return "TLS 握手失败";
        }
        cause = err.source()
    }
    if proxy {
        return "代理连接失败";
    }
    if e.is_connect() {
        "无法建立连接，请检查出口或代理端口"
    } else {
        "未收到有效响应"
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routing() {
        assert!(!usable("127.0.0.1".parse().unwrap()));
        assert!(!usable("::ffff:192.168.1.1".parse().unwrap()));
        assert!(Policy::parse("1\n192.168.31.1\n30\n1").is_ok());
        assert!(Policy::parse("1\nunknown\n30\n1").is_err());
        let p = Pool::new("example.org");
        let node = |ip: &str| Node {
            ip: ip.parse().unwrap(),
            source: "test",
            ms: 12,
            bad: None,
        };
        let a = node("1.1.1.1");
        let b = node("8.8.8.8");
        p.routes.lock().unwrap().nodes = vec![a.clone(), b.clone()];
        p.routes.lock().unwrap().at = Some(Instant::now());
        p.report(0, a.ip, None);
        assert_eq!(p.ranked("system", 0, false).unwrap(), vec![b.ip]);
        p.reset(1);
        assert!(p.ranked("system", 0, false).is_err());
    }
    #[test]
    fn dns_packet() {
        use hickory_proto::rr::{rdata::A, Record};
        let name = Name::from_ascii("example.org").unwrap();
        let mut q = Message::new();
        q.set_id(123)
            .add_query(Query::query(name.clone(), RecordType::A));
        let mut r = q.clone();
        r.set_message_type(MessageType::Response)
            .add_answer(Record::from_rdata(name, 60, RData::A(A::new(1, 2, 3, 4))));
        assert_eq!(
            answers(&q, &r.to_vec().unwrap()).unwrap(),
            vec!["1.2.3.4".parse::<IpAddr>().unwrap()]
        );
        r.set_id(124);
        assert!(answers(&q, &r.to_vec().unwrap()).is_none())
    }
}

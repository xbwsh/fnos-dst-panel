use super::*;
use std::os::fd::AsRawFd;

#[derive(Default)]
pub(super) struct Monitor {
    shards: BTreeMap<&'static str, Shard>,
    pub kick: Option<String>,
    pub rewind: Option<(u8, Instant, std::sync::mpsc::Sender<bool>)>,
    started: Option<Instant>,
    cave_started: Option<Instant>,
    last_probe: Option<Instant>,
    lua_test: Option<Instant>,
    pending_test: bool,
}
struct Point {
    at: Instant,
    cpu: Option<f64>,
    rss: Option<u64>,
    speed: Option<f64>,
    entities: Option<u64>,
    online: Option<u64>,
}
#[derive(Default)]
struct Shard {
    world_info: Option<(Instant, u64, String, String)>,
    entity_at: Option<Instant>,
    timing_error: bool,
    timed: bool,
    paused: bool,
    status: &'static str,
    console: Option<Instant>,
    last_valid: Option<Instant>,
    clock: Option<(Instant, f64, u64)>,
    entities: Option<u64>,
    speed: Option<f64>,
    slow: u32,
    samples: u32,
    lua_us: Option<u64>,
    history: VecDeque<Point>,
    mapped: bool,
    star: Option<&'static str>,
    loader: Option<&'static str>,
    current_vm: Option<(Instant, &'static str)>,
    vm: String,
    vm_at: Option<Instant>,
    sample: Option<(Instant, u64)>,
    cpu: Option<f64>,
    rss: Option<u64>,
    commands: VecDeque<String>,
    check_log: Option<Instant>,
    request: String,
    pending: Option<BTreeMap<String, (String, String)>>,
    logged: bool,
    ready: Option<Instant>,
    received: Option<Instant>,
    players: BTreeMap<String, (String, String)>,
}
// Separate console lines: DST strict.lua rejects undeclared globals, and a
// hidden or failing JIT API must never suppress player or world reports.
fn commands(key: &str, test: bool) -> VecDeque<String> {
    let benchmark="local k='@KEY@' local o=rawget(_G,'os') if o and o.clock then local t=o.clock() local x=7 for i=1,50000 do x=(x*17+i)%65521 end print(k..'L|'..math.floor((o.clock()-t)*1e6+0.5)..'|'..x) end";
    let mut lines: VecDeque<_> = include_str!("probe.lua")
        .lines()
        .map(|line| line.replace("@KEY@", key) + "\n")
        .collect();
    if test {
        lines.insert(1, benchmark.replace("@KEY@", key) + "\n");
    }
    lines
}

fn ticks(stat: &str) -> Option<u64> {
    let mut parts = stat.rsplit_once(") ")?.1.split_whitespace().skip(11);
    let user: u64 = parts.next()?.parse().ok()?;
    user.checked_add(parts.next()?.parse().ok()?)
}
// A loader, a mapped library, and the VM actually selected by the game
// are separate signals. None of them proves the compiler is enabled.
fn mapped_stage(maps: &str) -> (&'static str, bool) {
    let has = |file: &str| {
        maps.lines()
            .any(|line| line.trim_end_matches(" (deleted)").ends_with(file))
    };
    if has("/libstarvejit_dst.so") {
        ("StarveJIT 库已加载，运行待确认", false)
    } else if has("/liblua51DS.so") || has("/liblua51DS_gengc.so") {
        ("LuaJIT 库已加载", true)
    } else if has("/plugin_core_vm.so") {
        ("核心插件已加载，未发现 LuaJIT 库", false)
    } else if has("/luajit/libInjector.so") {
        ("主加载器已加载，未发现核心插件", false)
    } else if has("/libInjector.so") {
        ("仅发现引导库，主加载器未加载", false)
    } else {
        ("未加载 LuaJIT 主库", false)
    }
}
fn sample(pid: u32, shard: &mut Shard) {
    let now = Instant::now();
    if shard
        .sample
        .is_some_and(|(then, _)| now.duration_since(then) < Duration::from_secs(2))
    {
        return;
    }
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    if !shard.mapped {
        match fs::read_to_string(format!("/proc/{pid}/maps")) {
            Ok(maps) => {
                let (stage, mapped) = mapped_stage(&maps);
                shard.loader = Some(stage);
                shard.mapped = mapped;
            }
            Err(_) => shard.loader = Some("无法读取进程库映射"),
        }
    }
    let info = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    shard.rss = info.lines().find_map(|l| {
        l.strip_prefix("VmRSS:")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    });
    let next = ticks(&stat);
    unsafe extern "C" {
        fn getauxval(key: usize) -> usize;
    }
    // Linux AT_CLKTCK gives USER_HZ for /proc/pid/stat, not kernel scheduling frequency.
    let hz = unsafe { getauxval(17) };
    shard.cpu = match (shard.sample, next) {
        (Some((then, old)), Some(new)) if hz > 0 => Some(
            new.saturating_sub(old) as f64 * 100.0
                / hz as f64
                / now.duration_since(then).as_secs_f64(),
        ),
        _ => None,
    };
    shard.sample = next.map(|t| (now, t));
}
fn valid_id(id: &str) -> bool {
    id.starts_with("KU_")
        && (4..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn decode(s: &str) -> Option<String> {
    if s.len() > 512 || s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    let raw = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(raw).ok()
}
impl Shard {
    // Start each row from /proc even if the game console never answers.
    fn begin_point(&mut self, now: Instant) {
        if self.history.len() >= 600 {
            self.history.pop_front();
        }
        self.history.push_back(Point {
            at: now,
            cpu: self.cpu,
            rss: self.rss,
            speed: None,
            entities: None,
            online: None,
        });
        self.paused = false;
        self.timed = false;
    }
    fn metrics(&self, uptime: u64) -> String {
        let age = |t: Option<Instant>| t.map(|v| v.elapsed().as_secs());
        let fresh = |t: Option<Instant>| age(t).is_some_and(|a| a < 16);
        let at = self.clock.map(|c| c.0);
        let current = fresh(at) && !self.timing_error;
        let state = if !fresh(self.console) && uptime >= 16 {
            "console"
        } else if self.timing_error {
            "timer"
        } else if !current && (at.is_some() || uptime >= 16) {
            "timeout"
        } else if !current {
            "initial"
        } else {
            self.status
        };
        let info = self.world_info.as_ref().filter(|x| fresh(Some(x.0)));
        format!(
            r#""cpu":{},"rss":{},"entities":{},"speed":{},"slow":{},"samples":{},"luaUs":{},"sampleState":"{state}","online":{},"consoleAge":{},"clockAge":{},"validAge":{},"rosterAge":{},"day":{},"season":{},"period":{}"#,
            number(self.cpu),
            memory(self.rss),
            memory(self.entities.filter(|_| fresh(self.entity_at))),
            number(self.speed.filter(|_| current)),
            if current { self.slow } else { 0 },
            if current { self.samples } else { 0 },
            memory(self.lua_us),
            memory(self.fresh().then_some(self.players.len() as u64)),
            memory(age(self.console)),
            memory(age(at)),
            memory(age(self.last_valid)),
            memory(age(self.received)),
            memory(info.map(|i| i.1)),
            quote(info.map_or("", |i| &i.2)),
            quote(info.map_or("", |i| &i.3))
        )
    }
    fn entity(&mut self, value: Option<&str>, now: Instant) {
        self.entities = value.and_then(|v| v.parse().ok());
        self.entity_at = Some(now);
        if let Some(p) = self.history.back_mut() {
            p.entities = self.entities;
        }
    }
    fn bad_timer(&mut self) {
        self.timing_error = true;
        self.speed = None;
        self.samples = 0;
        self.slow = 0;
    }
    fn timing(&mut self, input: &str, now: Instant) {
        let mut fields = input.split('|');
        let game = fields
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.);
        let real = fields.next().and_then(|v| v.parse::<u64>().ok());
        let entities = fields.next();
        let online = fields.next().and_then(|v| v.parse::<u32>().ok());
        let (Some(game), Some(real), Some(online)) = (game, real, online) else {
            self.bad_timer();
            return;
        };
        // Current probes send entities independently. Accept older combined frames too.
        if entities.is_some_and(|v| !v.is_empty()) {
            self.entity(entities, now);
        }
        let previous = self.clock.replace((now, game, real));
        self.speed = None;
        self.status = if online == 0 {
            "empty"
        } else if self.paused {
            "paused"
        } else if self.timing_error {
            "initial"
        } else if let Some((t, g, r)) = previous {
            let elapsed = real.saturating_sub(r);
            if now.duration_since(t) >= Duration::from_secs(16)
                || !(3000..=16000).contains(&elapsed)
                || game < g
            {
                "interval"
            } else if game == g {
                "stalled"
            } else {
                let speed = (game - g) * 100000. / elapsed as f64;
                if speed > 200. {
                    "interval"
                } else {
                    self.speed = Some(speed);
                    self.last_valid = Some(now);
                    "ok"
                }
            }
        } else {
            "initial"
        };
        self.timing_error = false;
        self.samples = if self.speed.is_some() {
            self.samples.saturating_add(1)
        } else {
            0
        };
        self.slow = if self.speed.is_some_and(|v| v < 90.) {
            self.slow.saturating_add(1)
        } else {
            0
        };
        if let Some(p) = self.history.back_mut() {
            p.speed = self.speed;
            p.online = Some(online.into());
        }
    }
    fn fresh(&self) -> bool {
        self.received
            .is_some_and(|t| t.elapsed() < Duration::from_secs(16))
    }
    // stdout can stay buffered on a pipe. Read only the current request's
    // complete lines from the tail of this shard's own game log, once per probe.
    fn recover(&mut self, path: &Path) -> io::Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        use std::os::unix::fs::OpenOptionsExt;
        if self.request.is_empty() {
            return Ok(());
        }
        let mut f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x20000 | 0x800)
            .open(path)?; // Linux O_NOFOLLOW | O_NONBLOCK
        let info = f.metadata()?;
        if !info.is_file() {
            return Ok(());
        }
        const LIMIT: u64 = 32768;
        f.seek(SeekFrom::Start(info.len().saturating_sub(LIMIT)))?;
        let mut buf = Vec::new();
        f.take(LIMIT).read_to_end(&mut buf)?;
        let data = String::from_utf8_lossy(&buf);
        for line in data.split_inclusive('\n') {
            if line.ends_with('\n') {
                self.parse(line)
            }
        }
        Ok(())
    }
    fn parse(&mut self, line: &str) {
        if self.request.is_empty() {
            return;
        }
        let Some((prefix, payload)) = line.split_once(&self.request) else {
            return;
        };
        if prefix.contains("local k=") {
            return;
        }
        self.console = Some(Instant::now());
        match payload.trim_end() {
            "P" => self.paused = true,
            "X" if !self.timed => {
                self.timed = true;
                self.bad_timer();
            }
            v if v.starts_with("W|") => {
                let mut f = v[2..].split('|');
                let day = f
                    .next()
                    .and_then(|x| x.parse::<u64>().ok())
                    .and_then(|d| d.checked_add(1));
                let season = f.next().unwrap_or("");
                let phase = f.next().unwrap_or("");
                let now = Instant::now();
                self.entity(f.next(), now);
                if let Some(day) = day {
                    if season.len() <= 32 && phase.len() <= 32 {
                        self.world_info = Some((now, day, season.into(), phase.into()));
                    }
                }
            }
            v if v.starts_with("T|") && !self.timed => {
                self.timed = true;
                self.timing(&v[2..], Instant::now())
            }
            v if v.starts_with("T|") || v == "X" => {}
            v if v.starts_with("L|") => {
                self.lua_us = v[2..].split('|').next().and_then(|s| s.parse().ok())
            }
            "VM|jit" | "VM|jit_gen" => {
                self.current_vm = Some((Instant::now(), "LuaJIT · 编译状态未知"))
            }
            "VM|game" | "VM|lua51" => {
                self.current_vm = Some((Instant::now(), "当前虚拟机为原版 Lua"))
            }
            "R" => self.ready = Some(Instant::now()),
            v if v.starts_with("V|") => {
                let mut f = v.split('|').skip(1);
                let ver = f.next().unwrap_or("");
                if ver.starts_with("LuaJIT ")
                    && ver.len() < 45
                    && ver
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b" .-+".contains(&b))
                {
                    self.vm_at = Some(Instant::now());
                    self.vm = format!(
                        "{} · {}",
                        ver,
                        match f.next() {
                            Some("true") => "JIT 已开启",
                            Some("false") => "JIT 已关闭",
                            _ => "编译状态未知",
                        }
                    );
                }
            }
            "B" => self.pending = Some(BTreeMap::new()),
            "E" => {
                if let Some(records) = self.pending.take() {
                    if let Some(p) = self.history.back_mut() {
                        p.online = Some(records.len() as u64);
                    }
                    self.players = records;
                    self.received = Some(Instant::now());
                    self.request.clear();
                }
            }
            row => {
                let Some(records) = self.pending.as_mut() else {
                    return;
                };
                let mut fields = row.split('|');
                let Some((id, name, role)) = fields
                    .next()
                    .filter(|s| valid_id(s))
                    .zip(fields.next().and_then(decode))
                    .zip(fields.next().and_then(decode))
                    .map(|((i, n), r)| (i, n, r))
                else {
                    self.pending = None;
                    return;
                };
                if records.len() < 32 {
                    records.insert(id.into(), (name, role));
                }
            }
        }
    }
}
fn number(n: Option<f64>) -> String {
    n.map(|v| format!("{v:.1}"))
        .unwrap_or_else(|| "null".into())
}
fn memory(n: Option<u64>) -> String {
    n.map(|v| v.to_string()).unwrap_or_else(|| "null".into())
}

#[test]
fn star_shards_are_independent() {
    let mut m = Monitor::default();
    for name in ["Master", "Caves"] {
        m.shards.entry(name).or_default();
    }
    m.consume("Master","[StarveJIT] Injected into DST Dedicated Server (build 765779): 80 Lua 5.1 C API entrypoints redirected -> StarveJIT (JIT=ON)");
    assert_eq!(m.shards["Master"].engine(), "StarveJIT · JIT 已开启");
    assert_eq!(m.shards["Caves"].engine(), "等待检测");
    assert!(!mapped_stage("/x/libstarvejit_dst.so").1);
}
#[test]
fn all_shards_must_report_world_state() {
    let mut m = Monitor::default();
    for name in ["Master", "Caves"] {
        m.shards.entry(name).or_default().request = "DSTP_nonce:".into();
    }
    m.consume("Master", "DSTP_nonce:R");
    assert_eq!(m.ready_phase(), "starting");
    m.consume("Caves", "DSTP_nonce:R");
    assert_eq!(m.ready_phase(), "running");
    m.shards.get_mut("Master").unwrap().ready = Some(Instant::now() - Duration::from_secs(60));
    assert_eq!(m.ready_phase(), "unconfirmed");
}
#[test]
fn startup_logs_do_not_require_a_console_reply() {
    let mut m = Monitor::new(true);
    m.consume("Master", "[00:00:28]: Sim paused");
    m.consume("Caves", "[00:00:29]: World 1(Master) is now connected");
    m.consume(
        "Caves",
        "[00:00:29]: [Say] test: [Shard] secondary shard LUA is now ready!",
    );
    assert!(!m.ready("Master") && !m.ready("Caves"));
    assert!(!m.consume(
        "Master",
        "[00:00:28]: Server registered via geo DNS in ap-east-1"
    ));
    assert!(m.ready("Master"));
    assert_eq!(m.ready_phase(), "starting");
    m.started = Some(Instant::now() - Duration::from_secs(121));
    assert_eq!(m.ready_phase(), "unconfirmed");
    m.consume(
        "Caves",
        "[00:00:30]: [Shard] secondary shard LUA is now ready!\r",
    );
    assert_eq!(m.ready_phase(), "running");
    assert!(m.log_only("Caves") && !m.complete());
    let master = m.shards.get_mut("Master").unwrap();
    master.ready = Some(Instant::now() - Duration::from_secs(46));
    assert_eq!(m.ready_phase(), "unconfirmed");
    let mut single = Monitor::new(false);
    single.consume(
        "Master",
        "[00:00:28]: Server registered via geo DNS in ap-east-1",
    );
    assert_eq!(single.ready_phase(), "running");
}

impl Monitor {
    pub(super) fn new(caves: bool) -> Self {
        let mut m = Self {
            started: Some(Instant::now()),
            ..Self::default()
        };
        m.shards.entry("Master").or_default();
        if caves {
            m.shards.entry("Caves").or_default();
        }
        m
    }
    pub(super) fn log_only(&self, name: &str) -> bool {
        self.shards
            .get(name)
            .is_some_and(|s| s.logged && s.ready.is_none())
    }
    pub(super) fn ready(&self, name: &str) -> bool {
        self.log_only(name)
            || self
                .shards
                .get(name)
                .and_then(|s| s.ready)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(45))
    }
    // A new cave process cannot inherit a previous PID's roster, probe nonce,
    // JIT detection, counters or the master's startup deadline.
    pub(super) fn attach_caves(&mut self) {
        self.shards.insert("Caves", Shard::default());
        self.cave_started = Some(Instant::now());
        self.last_probe = None;
    }
    pub(super) fn detach_caves(&mut self) {
        self.shards.remove("Caves");
        self.cave_started = None;
        self.kick = None;
        self.rewind = None;
    }
    pub(super) fn no_console(&self, name: &str) -> bool {
        let started = if name == "Caves" {
            self.cave_started.or(self.started)
        } else {
            self.started
        };
        self.log_only(name) && started.is_some_and(|t| t.elapsed() >= Duration::from_secs(120))
    }
    pub(super) fn shard_phase(&self, name: &str) -> &'static str {
        let Some(shard) = self.shards.get(name) else {
            return "";
        };
        if self.ready(name) {
            return "running";
        }
        let started = if name == "Caves" {
            self.cave_started.or(self.started)
        } else {
            self.started
        };
        if shard.ready.is_some() || started.is_some_and(|t| t.elapsed() >= Duration::from_secs(120))
        {
            "unconfirmed"
        } else {
            "starting"
        }
    }
    pub(super) fn ready_phase(&self) -> &'static str {
        if self.shards.is_empty()
            || self
                .shards
                .keys()
                .any(|n| self.shard_phase(n) == "starting")
        {
            "starting"
        } else if self.shards.keys().all(|name| self.ready(name)) {
            "running"
        } else {
            "unconfirmed"
        }
    }
    pub fn engine(&self) -> &str {
        if self.shards.is_empty() {
            return "等待检测";
        }
        let first = self.shards.values().next().unwrap().engine();
        if self.shards.values().all(|x| x.engine() == first) {
            first
        } else {
            "分片状态不同，查看玩家与资源"
        }
    }
    pub fn consume(&mut self, name: &str, line: &str) -> bool {
        if line
            .trim()
            .starts_with("[StarveJIT] Injected into DST Dedicated Server (build ")
            && line.contains("entrypoints redirected -> StarveJIT (JIT=")
        {
            if let Some(s) = self.shards.get_mut(name) {
                s.star = Some(match line.trim().rsplit_once("JIT=").map(|(_, val)| val) {
                    Some("ON)" | "on)" | "1)" | "enabled)") => "StarveJIT · JIT 已开启",
                    Some("OFF)" | "off)" | "0)" | "disabled)") => "StarveJIT · JIT 已关闭",
                    _ => "StarveJIT · 已接入",
                });
            }
        }
        if !line.contains("DSTP_") {
            // Only accept the engine's timestamped events, never chat or a bare pause.
            if let Some((time, msg)) = line
                .trim()
                .strip_prefix('[')
                .and_then(|s| s.split_once("]: "))
            {
                let stamp = time.len() == 8
                    && time.bytes().enumerate().all(|(i, b)| {
                        if i == 2 || i == 5 {
                            b == b':'
                        } else {
                            b.is_ascii_digit()
                        }
                    });
                if stamp {
                    if let Some(s) = self.shards.get_mut(name) {
                        s.logged |= match name {
                            "Master" => {
                                msg.starts_with("Server registered via geo DNS in ")
                                    || msg == "World 2(Caves) is now connected"
                            }
                            "Caves" => msg == "[Shard] secondary shard LUA is now ready!",
                            _ => false,
                        };
                    }
                }
            }
            return false;
        }
        if let Some(shard) = self.shards.get_mut(name) {
            shard.parse(line)
        }
        true
    }
    fn roster(&self) -> BTreeMap<&str, (&str, &str, &str)> {
        let mut found = BTreeMap::new();
        for (&world, shard) in &self.shards {
            if shard.fresh() {
                for (id, (name, role)) in &shard.players {
                    found.insert(id.as_str(), (world, name.as_str(), role.as_str()));
                }
            }
        }
        found
    }
    fn complete(&self) -> bool {
        !self.shards.is_empty() && self.shards.values().all(Shard::fresh)
    }
    pub fn history(&self) -> String {
        let shards = self
            .shards
            .iter()
            .map(|(name, s)| {
                let points = s
                    .history
                    .iter()
                    .filter_map(|p| {
                        let age = p.at.elapsed().as_secs();
                        (age < 3600).then(|| {
                            format!(
                                "[{age},{},{},{},{},{}]",
                                number(p.cpu),
                                memory(p.rss),
                                number(p.speed),
                                memory(p.entities),
                                memory(p.online)
                            )
                        })
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                format!(r#""{name}":[{points}]"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"protocol":1,"history":{{{shards}}}}}"#)
    }
    pub fn test_lua(&mut self) -> Result<()> {
        if self
            .lua_test
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return Err("每个房间每分钟只能测试一次");
        }
        self.lua_test = Some(Instant::now());
        self.pending_test = true;
        for shard in self.shards.values_mut() {
            shard.lua_us = None
        }
        Ok(())
    }
    pub fn overview(&self) -> String {
        let uptime = self.started.map_or(0, |t| t.elapsed().as_secs());
        let cpu: Option<f64> = self.shards.values().map(|x| x.cpu).sum();
        let rss: Option<u64> = self.shards.values().map(|x| x.rss).sum();
        let online = if self.complete() {
            self.roster().len().to_string()
        } else {
            "null".into()
        };
        format!(
            r#""uptime":{uptime},"metrics":[{}],"masterVm":{},"cavesVm":{},"cpu":{},"rss":{},"online":{online}"#,
            self.shards
                .iter()
                .map(|(name, s)| format!(r#"{{"world":"{name}",{}}}"#, s.metrics(uptime)))
                .collect::<Vec<_>>()
                .join(","),
            quote(self.shards.get("Master").map_or("等待检测", Shard::engine)),
            quote(self.shards.get("Caves").map_or("等待检测", Shard::engine)),
            number(cpu),
            memory(rss)
        )
    }
    pub fn details(&self) -> String {
        let players = self
            .roster()
            .into_iter()
            .map(|(id, (world, name, role))| {
                format!(
                    r#"{{"id":{},"name":{},"role":{},"world":"{world}"}}"#,
                    quote(id),
                    quote(name),
                    quote(role)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let shards = self
            .shards
            .iter()
            .map(|(name, x)| {
                format!(
                    r#"{{"world":"{name}","cpu":{},"rss":{},"fresh":{},"vm":{}}}"#,
                    number(x.cpu),
                    memory(x.rss),
                    x.fresh(),
                    quote(x.engine())
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"protocol":1,"roster":[{players}],"shards":[{shards}],"complete":{}}}"#,
            self.complete()
        )
    }
    pub fn queue(&mut self, id: &str) -> Result<()> {
        if !valid_id(id) || !self.complete() || !self.roster().contains_key(id) {
            return Err("玩家已离开或列表尚未同步");
        }
        if self.kick.is_some() {
            return Err("请稍后再试");
        }
        self.kick = Some(id.to_owned());
        Ok(())
    }
    pub fn tick(&mut self, children: &mut [(&'static str, Child)], dir: &Path) -> Option<String> {
        let probe = self
            .last_probe
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(6));
        let test = probe && std::mem::take(&mut self.pending_test);
        let kick = self.kick.take();
        let mut notice = kick
            .as_ref()
            .map(|_| "玩家不在当前列表中，未发送踢出指令".to_string());
        let target = kick
            .as_deref()
            .and_then(|id| self.roster().get(id).map(|v| v.0.to_owned()));
        for (name, child) in children {
            let shard = self.shards.entry(*name).or_default();
            sample(child.id(), shard);
            if *name == "Master" {
                if let Some((n, started, tx)) = self.rewind.take() {
                    let sent = started.elapsed() < Duration::from_secs(5)
                        && child.stdin.as_mut().is_some_and(|input| {
                            input
                                .write_all(format!("c_rollback({n})\n").as_bytes())
                                .is_ok()
                        });
                    let _ = tx.send(sent);
                    notice = Some(if sent {
                        format!("已向地面提交回档请求，回退 {n} 次保存")
                    } else {
                        "未能发送回档指令".into()
                    });
                }
            }

            if let (Some(stdin), Some(id)) = (
                child.stdin.as_mut(),
                kick.as_deref().filter(|_| target.as_deref() == Some(*name)),
            ) {
                // Only validated IDs from a fresh roster enter this fixed command.
                let cmd=format!("for _,p in ipairs(AllPlayers) do if p.userid=='{id}' then TheNet:Kick(p.userid) end end\n");
                notice = Some(if stdin.write_all(cmd.as_bytes()).is_ok() {
                    format!("{name} 已发送踢出请求，请核对玩家列表")
                } else {
                    "踢出请求发送失败".into()
                });
            }
            if shard
                .check_log
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(3))
            {
                shard.check_log = None;
                if !shard.request.is_empty() {
                    let _ = shard.recover(&dir.join(*name).join("server_log.txt"));
                }
            }
            if probe {
                shard.request.clear();
                shard.commands.clear();
                shard.begin_point(Instant::now());
                let Ok(nonce) = generation() else { continue };
                shard.request = format!("DSTP_{nonce}:");
                shard.pending = None;
                shard.commands = commands(&shard.request, test);
                shard.check_log = Some(Instant::now());
            }
            // Feed one short command per worker tick, including when the VM is paused.
            if let (Some(stdin), Some(cmd)) = (child.stdin.as_mut(), shard.commands.front()) {
                match stdin.write_all(cmd.as_bytes()) {
                    Ok(()) => {
                        shard.commands.pop_front();
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => {
                        shard.commands.clear();
                        notice.get_or_insert_with(|| format!("{name} 控制台写入失败，{e}"));
                    }
                }
            }
        }
        if probe {
            self.last_probe = Some(Instant::now())
        }
        notice
    }
}
impl Shard {
    fn engine(&self) -> &str {
        let fresh = |t: Instant| t.elapsed() < Duration::from_secs(16);
        let current = self
            .current_vm
            .filter(|(t, _)| fresh(*t))
            .map(|(_, name)| name);
        if current == Some("当前虚拟机为原版 Lua") {
            "当前虚拟机为原版 Lua"
        } else if let Some(status) = self.star {
            status
        } else if self.vm_at.is_some_and(fresh) {
            &self.vm
        } else if let Some(name) = current {
            name
        } else if self.vm_at.is_some() || self.current_vm.is_some() {
            "引擎状态待确认"
        } else if self.mapped {
            "LuaJIT 库已加载 · 编译状态未知"
        } else if self.received.is_some() {
            self.loader.unwrap_or("未检测到 LuaJIT")
        } else {
            "等待检测"
        }
    }
}
// Avoid blocking the room worker when a hung game stops consuming stdin.
pub(super) fn nonblocking(input: &std::process::ChildStdin) -> io::Result<()> {
    unsafe extern "C" {
        fn fcntl(fd: i32, op: i32, ...) -> i32;
    }
    let fd = input.as_raw_fd();
    unsafe {
        let flags = fcntl(fd, 3);
        if flags < 0 || fcntl(fd, 4, flags | 0x800) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_vm_does_not_imply_compilation() {
        let mut s = Shard {
            request: "DSTP_test:".into(),
            ..Shard::default()
        };
        s.parse("DSTP_old:VM|jit");
        assert_eq!(s.engine(), "等待检测");
        s.parse("DSTP_test:VM|jit");
        assert_eq!(s.engine(), "LuaJIT · 编译状态未知");
        s.parse("DSTP_test:V|LuaJIT 2.1|true");
        assert_eq!(s.engine(), "LuaJIT 2.1 · JIT 已开启");
        s.parse("DSTP_test:VM|game");
        assert_eq!(s.engine(), "当前虚拟机为原版 Lua");
        assert!(!mapped_stage("/lib64/liblua51.so").1);
        assert_eq!(
            mapped_stage("/engine/mods/luajit/libInjector.so").0,
            "主加载器已加载，未发现核心插件"
        );
        assert_eq!(
            mapped_stage("/bin64/lib64/libInjector.so").0,
            "仅发现引导库，主加载器未加载"
        );
        assert!(mapped_stage("/deps/liblua51DS.so (deleted)").1);
    }
    #[test]
    fn short_independent_probes() {
        let key = format!("DSTP_{}:", "a".repeat(32));
        for test in [false, true] {
            let cmd = commands(&key, test);
            assert_eq!(cmd.len(), if test { 9 } else { 8 });
            assert!(cmd
                .iter()
                .all(|c| c.contains(&key) && c.ends_with('\n') && c.len() <= 255));
            assert!(cmd.front().unwrap().contains("TheWorld"));
            assert!(cmd.back().unwrap().contains("print(k..'E')"));
        }
    }
    #[test]
    fn buffered_stdout_recovery_requires_matching_complete_frame() {
        let file = std::env::temp_dir().join(generation().unwrap());
        let mut s = Shard {
            request: "DSTP_current:".into(),
            ..Shard::default()
        };
        let log="[00:00:40]: DSTP_old:B\n[00:00:40]: DSTP_old:E\n[00:00:46]: DSTP_current:R\t\n[00:00:46]: DSTP_current:B\n[00:00:46]: DSTP_current:KU_Test|e69dbe|77696c736f6e\t\n[00:00:46]: DSTP_current:E";
        fs::write(&file, log).unwrap();
        s.recover(&file).unwrap();
        assert!(s.ready.is_some() && !s.fresh());
        fs::write(&file, format!("{log}\n")).unwrap();
        s.recover(&file).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(s.players["KU_Test"].0, "松");
        assert!(s.request.is_empty() && s.fresh());
    }
    #[test]
    fn fresh_complete_frames_only() {
        let mut m = Monitor::default();
        let x = m.shards.entry("Master").or_default();
        x.request = "DSTP_nonce:".into();
        x.parse("DSTP_old:V|LuaJIT 2.1|true");
        assert_eq!(x.engine(), "等待检测");
        x.parse("DSTP_nonce:V|LuaJIT 2.1|true");
        assert_eq!(x.engine(), "LuaJIT 2.1 · JIT 已开启");
        x.parse("[00:00:01] DSTP_nonce:B");
        x.parse("DSTP_nonce:KU_ab-CD|e69dbe|77696c736f6e");
        assert!(!x.fresh());
        x.parse("DSTP_nonce:E");
        assert!(m.details().contains("松"));
        assert!(!m.queue("KU_ab-CD')").is_ok());
        assert!(m.queue("KU_ab-CD").is_ok());
        m.shards.get_mut("Master").unwrap().received = None;
        assert!(!m.details().contains("KU_ab-CD"));
    }
    #[test]
    fn separate_engine_status_and_expiry() {
        let mut m = Monitor::default();
        for (name, status) in [("Master", "true"), ("Caves", "false")] {
            let s = m.shards.entry(name).or_default();
            s.request = "DSTP_test:".into();
            s.parse(&format!("DSTP_test:V|LuaJIT 2.1|{status}"));
        }
        assert!(m.overview().contains(
            r#""masterVm":"LuaJIT 2.1 · JIT 已开启","cavesVm":"LuaJIT 2.1 · JIT 已关闭""#
        ));
        m.shards.get_mut("Master").unwrap().vm_at = Some(Instant::now() - Duration::from_secs(17));
        assert!(m.overview().contains(r#""masterVm":"引擎状态待确认""#));
    }
    #[test]
    fn sim_time_excludes_pauses_and_stale_samples() {
        let mut s = Shard::default();
        let t = Instant::now() - Duration::from_secs(30);
        for i in 0..4 {
            s.begin_point(t + Duration::from_secs(i * 6));
            s.timing(
                &format!("{}|{}|123|1", 5 * i, 6000 * i),
                t + Duration::from_secs(i * 6),
            );
        }
        assert_eq!(s.slow, 3);
        assert_eq!(s.entities, Some(123));
        s.begin_point(t + Duration::from_secs(24));
        s.timing("15|24000|15|0", t + Duration::from_secs(24));
        assert_eq!(s.speed, None);
        assert_eq!(s.slow, 0);
        s.begin_point(Instant::now());
        s.timing("21|30000|50|1", Instant::now());
        assert_eq!(s.speed, Some(100.));
        assert_eq!(s.history.len(), 6);
        s.request = "DSTP_01:".into();
        s.parse("DSTP_01:L|456|10");
        assert_eq!(s.lua_us, Some(456));
    }
    #[test]
    fn independent_history_and_probe_diagnostics() {
        let mut m = Monitor::new(false);
        let s = m.shards.get_mut("Master").unwrap();
        s.cpu = Some(23.0);
        s.rss = Some(4096);
        let now = Instant::now();
        s.begin_point(now);
        assert!(s.metrics(25).contains(r#""sampleState":"console""#));
        assert!(m.history().contains(",23.0,4096,null,null,null]"));
        let s = m.shards.get_mut("Master").unwrap();
        s.request = "DSTP_n:".into();
        s.parse("DSTP_n:W|5|summer|night|111");
        s.parse("DSTP_n:X");
        let info = s.metrics(25);
        assert!(info.contains(r#""sampleState":"timer""#) && info.contains(r#""day":6"#));
        s.begin_point(now);
        s.parse("DSTP_n:T|10|5000||0");
        assert_eq!(s.entities, Some(111));
        assert_eq!(s.status, "empty");
        s.begin_point(now);
        s.parse("DSTP_n:P");
        s.parse("DSTP_n:T|10|11000|112|1");
        assert_eq!(s.status, "paused");
        s.begin_point(now);
        s.parse("DSTP_n:T|10|17000|112|1");
        assert_eq!(s.status, "stalled");
        s.begin_point(now);
        s.parse("DSTP_n:T|16|23000|112|1");
        s.parse("DSTP_n:T|16|23000|112|1");
        assert_eq!(s.speed, Some(100.));
        assert_eq!(s.samples, 1);
        s.clock = Some((now - Duration::from_secs(17), 16., 23000));
        let stale = s.metrics(25);
        assert!(stale.contains(r#""sampleState":"timeout""#) && stale.contains(r#""speed":null"#));
        s.begin_point(now);
        s.parse("DSTP_n:T|22|29000||1");
        assert_eq!(s.status, "interval");
        for _ in 0..610 {
            s.begin_point(now)
        }
        assert_eq!(s.history.len(), 600);
    }
    #[test]
    fn process_stats() {
        assert_eq!(
            ticks("2 (game) name) S 1 2 3 4 5 6 7 8 9 10 12 34 56"),
            Some(46)
        );
        let mut s = Shard::default();
        sample(std::process::id(), &mut s);
        assert!(s.sample.is_some() && s.rss.is_some());
    }
}

#[test]
fn rewind_targets_master_once() {
    let mut m = Monitor::new(true);
    m.last_probe = Some(Instant::now());
    let (tx, rx) = std::sync::mpsc::channel();
    m.rewind = Some((3, Instant::now(), tx));
    let shell = || {
        Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let mut children = [("Caves", shell()), ("Master", shell())];
    m.tick(&mut children, Path::new("/tmp"));
    assert_eq!(rx.try_recv(), Ok(true));
    m.tick(&mut children, Path::new("/tmp"));
    for (name, child) in children {
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            if name == "Master" {
                "c_rollback(3)\n"
            } else {
                ""
            }
        );
    }
}

#[test]
fn a_new_cave_has_its_own_clock_and_no_old_status() {
    let mut m = Monitor::new(true);
    m.started = Some(Instant::now() - Duration::from_secs(500));
    m.consume(
        "Master",
        "[00:00:11]: Server registered via geo DNS in test",
    );
    m.consume(
        "Caves",
        "[00:00:12]: [Shard] secondary shard LUA is now ready!",
    );
    assert!(m.no_console("Master"));
    m.detach_caves();
    assert_eq!(m.shard_phase("Caves"), "");
    assert_eq!(m.ready_phase(), "running");
    m.attach_caves();
    assert_eq!(m.shard_phase("Caves"), "starting");
    assert_eq!(m.shard_phase("Master"), "running");
    m.consume(
        "Caves",
        "[00:00:12]: [Shard] secondary shard LUA is now ready!",
    );
    assert!(!m.no_console("Caves"));
    assert_eq!(m.ready_phase(), "running");
}

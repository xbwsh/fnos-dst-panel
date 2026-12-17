//! Public Steam lobby listings only. No login, room token or detail endpoint.
use flate2::read::MultiGzDecoder;
use json::{object, JsonValue};
use serde::de::{Deserialize, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::{
    fmt,
    io::{BufReader, Read},
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const REGIONS: [&str; 4] = ["ap-east-1", "ap-southeast-1", "us-east-1", "eu-central-1"];
const PAGE: usize = 20;
const FRESH: Duration = Duration::from_secs(60);
const RETAIN: Duration = Duration::from_secs(300);
const RATE: Duration = Duration::from_secs(15);
const MAX_ROWS: usize = 32_768;
const PLAIN: u64 = 32 * 1024 * 1024;
const GZIP: u64 = 8 * 1024 * 1024;

// Index only display fields. Never keep raw server objects (addresses, IDs,
// player information and script fragments) in the shared cache.
#[derive(Default)]
struct Room {
    name: String,
    folded: String,
    mode: Option<String>,
    season: Option<String>,
    connected: Option<u16>,
    capacity: Option<u16>,
    port: Option<u16>,
    version: Option<u32>,
    password: Option<bool>,
    mods: Option<bool>,
    pvp: Option<bool>,
    dedicated: Option<bool>,
    paused: Option<bool>,
    allow: Option<bool>,
}

impl Room {
    fn view(&self, region: &str) -> JsonValue {
        object! {
            name: self.name.as_str(), region: region,
            connected: self.connected, maxConnections: self.capacity,
            password: self.password, mods: self.mods, pvp: self.pvp,
            dedicated: self.dedicated, mode: self.mode.as_deref(), season: self.season.as_deref(),
            version: self.version, port: self.port, paused: self.paused, allowNewPlayers: self.allow
        }
    }
}

// A single server with a negative player count or malformed flag must not
// invalidate the whole region. Unsupported values are unknown, never 0/false.
#[derive(Default)]
struct Field {
    text: Option<String>,
    flag: Option<bool>,
    number: Option<u32>,
}
impl Field {
    fn small(self) -> Option<u16> {
        self.number?.try_into().ok()
    }
    fn label(self, bytes: usize) -> Option<String> {
        self.text.filter(|s| s.len() <= bytes)
    }
}
impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Scalar;
        impl<'de> Visitor<'de> for Scalar {
            type Value = Field;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a lobby property")
            }
            fn visit_str<E>(self, raw: &str) -> Result<Field, E> {
                let s = raw.trim();
                let text = (!s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
                    .then(|| s.to_owned());
                Ok(Field {
                    text,
                    ..Field::default()
                })
            }
            fn visit_u64<E>(self, n: u64) -> Result<Field, E> {
                Ok(Field {
                    number: n.try_into().ok(),
                    ..Field::default()
                })
            }
            fn visit_bool<E>(self, value: bool) -> Result<Field, E> {
                Ok(Field {
                    flag: Some(value),
                    ..Field::default()
                })
            }
            fn visit_unit<E>(self) -> Result<Field, E> {
                Ok(Field::default())
            }
            fn visit_i64<E>(self, _: i64) -> Result<Field, E> {
                Ok(Field::default())
            }
            fn visit_f64<E>(self, _: f64) -> Result<Field, E> {
                Ok(Field::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Field, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Field::default())
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Field, M::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Field::default())
            }
        }
        d.deserialize_any(Scalar)
    }
}

impl<'de> Deserialize<'de> for Room {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Listing;
        impl<'de> Visitor<'de> for Listing {
            type Value = Room;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a lobby room")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut fields: M) -> Result<Room, M::Error> {
                let mut room = Room::default();
                let mut local: Option<bool> = None;
                while let Some(key) = fields.next_key::<String>()? {
                    match key.as_str() {
                        "name" => {
                            room.name = fields.next_value::<Field>()?.text.unwrap_or_default()
                        }
                        "mode" => room.mode = fields.next_value::<Field>()?.label(64),
                        "season" => room.season = fields.next_value::<Field>()?.label(64),
                        "connected" => room.connected = fields.next_value::<Field>()?.small(),
                        "maxconnections" => {
                            room.capacity = fields.next_value::<Field>()?.small().filter(|v| *v > 0)
                        }
                        "password" => room.password = fields.next_value::<Field>()?.flag,
                        "mods" => room.mods = fields.next_value::<Field>()?.flag,
                        "pvp" => room.pvp = fields.next_value::<Field>()?.flag,
                        "dedicated" => room.dedicated = fields.next_value::<Field>()?.flag,
                        "v" => room.version = fields.next_value::<Field>()?.number,
                        "port" => {
                            room.port = fields.next_value::<Field>()?.small().filter(|v| *v > 0)
                        }
                        "serverpaused" => room.paused = fields.next_value::<Field>()?.flag,
                        "allownewplayers" => room.allow = fields.next_value::<Field>()?.flag,
                        "lanonly" => local = fields.next_value::<Field>()?.flag,
                        _ => {
                            fields.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                if local == Some(true) {
                    return Ok(Room::default());
                }
                room.folded = room.name.to_lowercase();
                Ok(room)
            }
        }
        d.deserialize_map(Listing)
    }
}

struct Index(Vec<Room>);
impl<'de> Deserialize<'de> for Index {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Rows;
        impl<'de> Visitor<'de> for Rows {
            type Value = Index;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of lobby rooms")
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Index, S::Error> {
                let mut rooms = Vec::new();
                let mut count = 0;
                let mut bytes = 0;
                while let Some(room) = seq.next_element::<Room>()? {
                    count += 1;
                    bytes += room.name.len()
                        + room.folded.len()
                        + room.mode.as_ref().map_or(0, String::len)
                        + room.season.as_ref().map_or(0, String::len);
                    if count > MAX_ROWS || bytes > 8 * 1024 * 1024 {
                        return Err(S::Error::custom("lobby too large"));
                    }
                    if !room.name.is_empty() {
                        rooms.push(room);
                    }
                }
                if count != 0 && rooms.is_empty() {
                    return Err(S::Error::custom("unrecognizable lobby data"));
                }
                rooms.sort_unstable_by(|a, b| a.folded.cmp(&b.folded).then(a.port.cmp(&b.port)));
                Ok(Index(rooms))
            }
        }
        d.deserialize_seq(Rows)
    }
}

struct Envelope(Index);
impl<'de> Deserialize<'de> for Envelope {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Response;
        impl<'de> Visitor<'de> for Response {
            type Value = Envelope;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a lobby GET response")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Envelope, M::Error> {
                let mut rows = None;
                while let Some(field) = map.next_key::<String>()? {
                    match field.as_str() {
                        "GET" if rows.is_none() => rows = Some(map.next_value()?),
                        "GET" => return Err(M::Error::duplicate_field("GET")),
                        "Error" => return Err(M::Error::custom("lobby error")),
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                rows.map(Envelope)
                    .ok_or_else(|| M::Error::missing_field("GET"))
            }
        }
        d.deserialize_map(Response)
    }
}

// Reject truncation even if the JSON happened to end exactly at the cap.
// Reading to EOF also validates the gzip footer before replacing any snapshot.
fn parse(reader: impl Read, limit: u64) -> Option<Index> {
    let mut input = BufReader::new(reader.take(limit + 1));
    let data: Envelope = serde_json::from_reader(&mut input).ok()?;
    (input.get_ref().limit() != 0).then_some(data.0)
}
fn decode(mut input: impl Read) -> Option<Index> {
    let mut signature = [0; 2];
    input.read_exact(&mut signature).ok()?;
    let stream = signature.as_slice().chain(input);
    if signature == [0x1f, 0x8b] {
        let mut wire = stream.take(GZIP + 1);
        let rows = parse(MultiGzDecoder::new(&mut wire), PLAIN)?;
        (wire.limit() != 0).then_some(rows)
    } else {
        parse(stream, PLAIN)
    }
}

fn fetch(region: &'static str) -> Option<Index> {
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(45))
        .build()
        .ok()?;
    let response = client
        .get(format!(
            "https://lobby-v2-cdn.klei.com/{region}-Steam.json.gz"
        ))
        .send()
        .ok()?;
    if response.status() != reqwest::StatusCode::OK
        || response.content_length().is_some_and(|n| n > PLAIN)
    {
        return None;
    }
    decode(response)
}

struct Snapshot {
    at: Instant,
    timestamp: u64,
    index: Index,
}
#[derive(Default)]
struct State {
    cached: Option<Arc<Snapshot>>,
    refreshing: bool,
    last_attempt: Option<Instant>,
    failed: bool,
}
impl State {
    fn begin(&mut self, refresh: bool) -> bool {
        if self.refreshing
            || self.last_attempt.is_some_and(|at| at.elapsed() < RATE)
            || (!refresh
                && !self.failed
                && self.cached.as_ref().is_some_and(|s| s.at.elapsed() < FRESH))
        {
            return false;
        }
        self.refreshing = true;
        true
    }
    fn result(&self, region: &'static str) -> Region {
        let data = self.cached.as_ref().filter(|s| s.at.elapsed() < RETAIN);
        let state = match data {
            None => "error",
            Some(s) if self.failed || s.at.elapsed() >= FRESH => "stale",
            _ => "ok",
        };
        Region {
            region,
            state,
            refreshing: self.refreshing,
            data: data.cloned(),
        }
    }
}

#[derive(Default)]
struct Slot {
    state: Mutex<State>,
    ready: Condvar,
}
impl Slot {
    fn prepare(&'static self, region: &'static str, refresh: bool) {
        if !self.state.lock().unwrap().begin(refresh) {
            return;
        }
        if std::thread::Builder::new()
            .name("lobby-fetch".into())
            .spawn(move || self.finish(fetch(region)))
            .is_err()
        {
            self.finish(None);
        }
    }
    fn finish(&self, rows: Option<Index>) {
        let mut state = self.state.lock().unwrap();
        state.refreshing = false;
        state.last_attempt = Some(Instant::now());
        state.failed = rows.is_none();
        if let Some(index) = rows {
            state.cached = Some(Arc::new(Snapshot {
                at: Instant::now(),
                timestamp: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
                index,
            }));
        }
        self.ready.notify_all();
    }
    fn wait(&self, refresh: bool, until: Instant) {
        let state = self.state.lock().unwrap();
        let _result = self
            .ready
            .wait_timeout_while(
                state,
                until.saturating_duration_since(Instant::now()),
                |s| {
                    s.refreshing
                        && (refresh || !s.cached.as_ref().is_some_and(|v| v.at.elapsed() < RETAIN))
                },
            )
            .unwrap();
    }
}

struct Region {
    region: &'static str,
    state: &'static str,
    refreshing: bool,
    data: Option<Arc<Snapshot>>,
}
fn results(keyword: &str, page: u32, snapshots: &[Region]) -> String {
    let key = keyword.to_lowercase();
    let offset = (page as usize - 1) * PAGE;
    let mut total = 0;
    let mut rows = Vec::with_capacity(PAGE);
    // Count and page in two passes so even one-letter queries never allocate
    // a second list of all matches. Exact names precede partial hits.
    for exact in [true, false] {
        for region in snapshots {
            let Some(data) = &region.data else { continue };
            for room in &data.index.0 {
                if (room.folded == key) != exact || (!exact && !room.folded.contains(&key)) {
                    continue;
                }
                if total >= offset && rows.len() < PAGE {
                    rows.push(room.view(region.region));
                }
                total += 1;
            }
        }
    }
    let regions = snapshots
        .iter()
        .map(|r| {
            object! {
                region: r.region, state: r.state, refreshing: r.refreshing,
                checkedAt: r.data.as_ref().map_or(0, |data| data.timestamp)
            }
        })
        .collect::<Vec<_>>();
    object! {protocol:1, results:rows, total:total, page:page, pageSize:PAGE, regions:regions}
        .dump()
}

pub(super) fn query(
    keyword: &str,
    region: &str,
    page: u32,
    refresh: bool,
) -> Result<String, &'static str> {
    static SLOTS: OnceLock<[Slot; 4]> = OnceLock::new();
    let keyword = keyword.trim();
    if keyword.is_empty() || keyword.chars().count() > 64 || keyword.chars().any(char::is_control) {
        return Err("请输入 1 至 64 个字符的房间名");
    }
    if !(1..=10_000).contains(&page) || (region != "all" && !REGIONS.contains(&region)) {
        return Err("大厅区域或页码无效");
    }
    let slots = SLOTS.get_or_init(Default::default);
    let selected = || {
        REGIONS
            .into_iter()
            .zip(slots)
            .filter(move |(name, _)| region == "all" || region == *name)
    };
    // One worker per region, shared by every caller. A single waiting budget
    // lets slow CDN downloads finish in the background without blocking IPC.
    let deadline = Instant::now() + Duration::from_secs(8);
    for (name, slot) in selected() {
        slot.prepare(name, refresh);
    }
    for (_, slot) in selected() {
        slot.wait(refresh, deadline);
    }
    let snapshots = selected()
        .map(|(name, slot)| slot.state.lock().unwrap().result(name))
        .collect::<Vec<_>>();
    Ok(results(keyword, page, &snapshots))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    const LIST: &str = r#"{"meta":"other","GET":[
        {"name":"测试房间","connected":0,"maxconnections":6,"password":true,"mods":true,
         "pvp":false,"dedicated":true,"mode":"survival","season":"autumn","v":765779,
         "port":10999,"serverpaused":true,"allownewplayers":false,
         "__addr":"fake-ip","__rowId":"fake-id","host":"fake-id","secondaries":{"2":{"port":11000}}},
        {"name":"本地测试房间","lanonly":true},
        {"name":"测试房间 2","port":11001}
    ]}"#;

    #[test]
    fn steam_gzip_and_plain_use_the_same_public_fields() {
        let mut zipped = GzEncoder::new(Vec::new(), Compression::fast());
        zipped.write_all(LIST.as_bytes()).unwrap();
        let gzip = zipped.finish().unwrap();
        for body in [LIST.as_bytes(), gzip.as_slice()] {
            let index = decode(body).unwrap();
            assert_eq!(index.0.len(), 2);
            let room = index.0[0].view(REGIONS[0]);
            assert_eq!(room["connected"], 0);
            assert_eq!(room["maxConnections"], 6);
            assert_eq!(room["allowNewPlayers"], false);
            assert_eq!(room["paused"], true);
            assert_eq!(room["password"], true);
            assert_eq!(room["port"], 10999);
            assert!(!room.dump().contains("fake-"));
            assert!(index.0[1].view(REGIONS[0])["connected"].is_null());
        }
        assert!(decode(&gzip[..gzip.len() - 1]).is_none());
    }

    #[test]
    fn reject_invalid_or_incomplete_lists_instead_of_silent_empty_success() {
        for text in [
            "{}",
            r#"{"GET":null}"#,
            r#"{"GET":[{}]}"#,
            r#"{"GET":[],"Error":{"Code":"error"}}"#,
            r#"{"GET":[],"GET":[]}"#,
            r#"{"GET":[]}!"#,
        ] {
            assert!(decode(text.as_bytes()).is_none());
        }
        let ok = r#"{"GET":[]}"#;
        assert!(parse(ok.as_bytes(), ok.len() as u64).unwrap().0.is_empty());
        assert!(parse(format!("{ok} ").as_bytes(), ok.len() as u64).is_none());
        for (name, region, page) in [
            ("   ", "all", 1),
            ("test", "arbitrary.example", 1),
            ("test", "all", 0),
            ("test", "all", u32::MAX),
        ] {
            assert!(query(name, region, page, false).is_err());
        }
        assert!(query(&"界".repeat(65), "all", 1, false).is_err());
    }

    #[test]
    fn invalid_fields_do_not_hide_healthy_neighbors() {
        let raw = br#"{"GET":[{"name":null},{"name":"A","port":-1,"password":{"oops":true},"connected":70000,"pvp":[],"mods":1.5},{"name":"B","port":10999}]}"#;
        let rows = decode(raw.as_slice()).unwrap().0;
        assert_eq!(rows.len(), 2);
        let bad = rows[0].view(REGIONS[0]);
        for key in ["port", "password", "connected", "pvp", "mods"] {
            assert!(bad[key].is_null());
        }
        assert_eq!(rows[1].port, Some(10999));
    }

    #[test]
    fn exact_names_first_then_case_insensitive_pagination_across_regions() {
        let names = (0..21)
            .map(|i| object! {name:format!("ABC-{i:02}")})
            .collect::<Vec<_>>();
        let slot = Slot::default();
        slot.finish(decode(object! {GET:names}.dump().as_bytes()));
        let exact = Slot::default();
        exact.finish(decode(br#"{"GET":[{"name":"aBc"}]}"#.as_slice()));
        let regions = [
            slot.state.lock().unwrap().result(REGIONS[0]),
            exact.state.lock().unwrap().result(REGIONS[1]),
            State::default().result(REGIONS[2]),
        ];
        let data = results("abc", 1, &regions);
        assert!(data.starts_with(r#"{"protocol":1,"#) && data.ends_with('}'));
        let first = json::parse(&data).unwrap();
        assert_eq!(first["regions"][2]["state"], "error");
        assert_eq!(first["regions"][2]["checkedAt"], 0);
        assert_eq!(first["results"][0]["name"], "aBc");
        assert_eq!(first["results"].len(), 20);
        let second = json::parse(&results("abc", 2, &regions)).unwrap();
        assert_eq!(second["results"][0]["name"], "ABC-19");
        assert_eq!(second["total"], 22);
        assert_eq!(second["results"].len(), 2);
    }

    #[test]
    fn one_download_per_region_rate_limits_both_success_and_failure() {
        let slot = Slot::default();
        assert!(slot.state.lock().unwrap().begin(false));
        assert!(!slot.state.lock().unwrap().begin(true));
        slot.finish(decode(LIST.as_bytes()));
        {
            let mut state = slot.state.lock().unwrap();
            assert_eq!(state.result(REGIONS[0]).state, "ok");
            assert!(!state.begin(true));
            state.last_attempt = None;
            assert!(!state.begin(false));
            assert!(state.begin(true));
        }
        slot.finish(None);
        let mut state = slot.state.lock().unwrap();
        assert!(!state.begin(true));
        assert_eq!(state.result(REGIONS[0]).state, "stale");
        Arc::get_mut(state.cached.as_mut().unwrap()).unwrap().at = Instant::now() - RETAIN;
        let expired = state.result(REGIONS[0]);
        assert_eq!(expired.state, "error");
        assert!(expired.data.is_none());
    }
}

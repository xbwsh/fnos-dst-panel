//! Public Steam data. Only fixed HTTPS hosts are contacted by the NAS.
use super::*;
use json::{object, JsonValue as J};
use std::sync::Mutex;
type R<T> = Result<T, &'static str>;
const NET: &str = "访问 Steam 失败，请检查 NAS 网络，或直接输入 ID 下载";
const INVALID: &str = "Steam 暂未返回可识别的工坊数据，请稍后重试";
const BROWSE: &str = "https://steamcommunity.com/workshop/browse/";
const DETAILS: &str =
    "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
struct Query {
    id: u64,
    result: Option<R<String>>,
    at: Instant,
}
static QUERIES: Mutex<Vec<Query>> = Mutex::new(Vec::new());
pub fn request(root: &Path, input: &str) -> R<String> {
    let mut all = QUERIES.lock().unwrap();
    all.retain(|q| q.at.elapsed().as_secs() < 90);
    if let Some(id) = input.strip_prefix("poll\n") {
        let pos = all
            .iter()
            .position(|q| q.id.to_string() == id)
            .ok_or("查询已过期，请重试")?;
        if all[pos].result.is_some() {
            return all.swap_remove(pos).result.unwrap();
        }
        return Ok(r#"{"protocol":1,"pending":true}"#.into());
    }
    if all.iter().filter(|q| q.result.is_none()).count() >= 3 {
        return Err("查询繁忙，请稍后重试");
    }
    if all.len() >= 24 {
        if let Some(i) = all.iter().position(|q| q.result.is_some()) {
            all.swap_remove(i);
        }
    }
    let mut cmd = command("curl", root);
    cmd.args([
        "--disable",
        "-fsS",
        "--proto",
        "=https",
        "--max-filesize",
        "4194304",
        "--connect-timeout",
        "6",
        "--max-time",
        "18",
        "--user-agent",
        "dstpanel/0.7",
    ]);
    let check = input.starts_with("check\n");
    if check {
        let ids: Vec<_> = input[6..].split(',').collect();
        if ids.len() > 40 || ids.iter().any(|id| !workshop::valid(id)) {
            return Err("无效查询编号");
        }
        cmd.args(["-d", &format!("itemcount={}", ids.len())]);
        for (n, id) in ids.iter().enumerate() {
            cmd.args(["-d", &format!("publishedfileids%5B{n}%5D={id}")]);
        }
        cmd.arg(DETAILS);
    } else {
        let parts: Vec<_> = input.split('\n').collect();
        let [sort, page, term] = parts.as_slice() else {
            return Err(INVALID);
        };
        if !matches!(*sort, "trend" | "mostrecent" | "lastupdated")
            || !page.parse::<u16>().is_ok_and(|p| p > 0)
            || term.len() > 240
        {
            return Err("搜索条件无效");
        }
        cmd.args([
            "-G",
            "--data-urlencode",
            &format!("searchtext={term}"),
            &format!("{BROWSE}?appid=322330&l=schinese&browsesort={sort}&p={page}"),
        ]);
    }
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    thread::Builder::new()
        .spawn(move || {
            let result = (|| {
                let out = cmd.output().map_err(|_| NET)?;
                if !out.status.success() || out.stdout.len() > 4194304 {
                    return Err(NET);
                }
                parse(
                    std::str::from_utf8(&out.stdout).map_err(|_| INVALID)?,
                    check,
                )
            })();
            if let Some(q) = QUERIES.lock().unwrap().iter_mut().find(|q| q.id == id) {
                q.result = Some(result)
            }
        })
        .map_err(|_| NET)?;
    all.push(Query {
        id,
        result: None,
        at: Instant::now(),
    });
    Ok(object! {protocol:1,ticket:id.to_string()}.dump())
}
fn parse(text: &str, check: bool) -> R<String> {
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
            || item[if check {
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
            description: field(if check{"description"}else{"short_description"},320),
            image: if safe{image}else{String::new()},
            bytes: item["file_size"].as_str().and_then(|s|s.parse::<u64>().ok()).unwrap_or(0),
            updated: item["time_updated"].as_u64().unwrap_or(0),
            manifest: field("hcontent_file",22),
            legacy: !field("file_url",1).is_empty(),
            client: item["tags"].members().any(|v|v["tag"]=="client_only_mod")
        });
    }
    Ok(object! {protocol:1,rows:rows,pages:data["total_pages"].as_u32().unwrap_or(1)}.dump())
}
#[test]
fn read_public_catalog() {
    for (name, check) in [("/browse-fixture", false), ("/details-fixture", true)] {
        if let Ok(text) = fs::read_to_string(name) {
            let data = json::parse(&parse(&text, check).unwrap()).unwrap();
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
    let reply = json::parse(&parse(&html, false).unwrap()).unwrap();
    assert_eq!(reply["rows"][0]["name"], "测试");
    assert_eq!(reply["rows"][0]["image"], "");
    assert!(parse("blocked", false).is_err());
}

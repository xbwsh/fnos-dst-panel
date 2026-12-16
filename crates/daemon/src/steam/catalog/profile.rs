use super::*;

pub(super) fn load(id: &str, cfg: &Settings, generation: u64) -> Result<String, String> {
    if !workshop::valid(id) {
        return Err("无效模组编号".into());
    }
    let fallback = if cfg.key.is_empty() {
        "配置 Steam Web API Key 可查询评分和前置关系。"
    } else {
        match fetch(Kind::Profile, id, cfg, false, generation) {
            Ok(data) => return project(id, &data, true).map(|p| p.dump()),
            Err(_) => "详细接口不可用，当前显示公开资料。",
        }
    };
    let data = fetch(
        Kind::PublicProfile,
        &format!("check\n{id}"),
        cfg,
        false,
        generation,
    )?;
    let mut result = project(id, &data, false)?;
    result["notice"] = fallback.into();
    Ok(result.dump())
}

fn project(id: &str, data: &J, rich: bool) -> Result<J, String> {
    let f = data["publishedfiledetails"]
        .members()
        .find(|m| m["publishedfileid"] == id)
        .filter(|m| {
            m["result"].as_u32().unwrap_or(1) == 1
                && m[if rich {
                    "consumer_appid"
                } else {
                    "consumer_app_id"
                }]
                .as_u32()
                    == Some(322330)
        })
        .ok_or("无法获取该模组，可能已下架、不可见或不属于饥荒联机版")?;
    if f["file_type"].as_u32() == Some(2) {
        return Err("暂不支持工坊合集".into());
    }
    let text = |v: &J, limit: usize| {
        v.as_str()
            .unwrap_or("")
            .chars()
            .take(limit)
            .collect::<String>()
    };
    let description = &f[if rich {
        "file_description"
    } else {
        "description"
    }];
    let image = text(&f["preview_url"], 1024);
    let author = data["creator_player_link_details"]
        .members()
        .map(|m| &m["public_data"])
        .find(|m| m["steamid"] == f["creator"])
        .map(|m| text(&m["persona_name"], 80))
        .unwrap_or_default();
    let mut requires = Vec::new();
    for child in f["children"].members() {
        if let Some(dep) = child["publishedfileid"]
            .as_str()
            .filter(|s| workshop::valid(s))
        {
            if !requires.contains(&dep) {
                requires.push(dep)
            }
            if requires.len() >= 40 {
                break;
            }
        }
    }
    let complete = rich
        && (f["children"].is_array() || f["children"].is_null())
        && f["num_children"].as_usize().unwrap_or(f["children"].len()) == requires.len();
    let votes = &f["vote_data"];
    let mut tags = Vec::new();
    for tag in f["tags"].members().take(12) {
        let name = text(&tag["tag"], 48);
        if !name.is_empty() {
            tags.push(name)
        }
    }
    Ok(object! {protocol:1,detail:{
        id:id,name:text(&f["title"],160),author:author,creator:text(&f["creator"],22),
        image:if safe_image(&image){image}else{String::new()},
        description:text(description,65536),truncated:description.as_str().is_some_and(|s|s.chars().count()>65536),
        bytes:f["file_size"].as_str().and_then(|s|s.parse::<u64>().ok()).or_else(||f["file_size"].as_u64()),
        created:f["time_created"].as_u32(),updated:f["time_updated"].as_u32(),
        subscriptions:f["subscriptions"].as_u32(),score:votes["score"].as_f64().filter(|s|(0.0..=1.0).contains(s)),
        up:votes["votes_up"].as_u32(),down:votes["votes_down"].as_u32(),
        legacy:!text(&f["file_url"],1).is_empty(),client:client_tag(f),tags:tags,
        requires:requires,complete:complete
    }})
}

#[test]
fn details_are_scoped_and_keep_missing_stats_unknown() {
    let body = "完整介绍".repeat(100);
    let mut data = object! {publishedfiledetails:[{publishedfileid:"123",consumer_appid:322330,file_description:body.as_str(),file_size:"2048",vote_data:{score:0.75,votes_up:3,votes_down:1},children:[{publishedfileid:"456"}],preview_url:"https://example.org/no.png",private_field:"omit"}]};
    let result = project("123", &data, true).unwrap();
    let d = &result["detail"];
    assert_eq!(d["description"], body.as_str());
    assert_eq!(d["requires"][0], "456");
    assert_eq!(d["bytes"], 2048);
    assert_eq!(d["up"], 3);
    assert!(d["subscriptions"].is_null());
    assert_eq!(d["image"], "");
    assert!(d["private_field"].is_null());
    assert!(project("456", &data, true).is_err());
    data["publishedfiledetails"][0]["consumer_appid"] = 42.into();
    assert!(project("123", &data, true).is_err());
    let public = object! {publishedfiledetails:[{publishedfileid:"123",consumer_app_id:322330,description:"公开介绍",subscriptions:0}]};
    let result = project("123", &public, false).unwrap();
    assert_eq!(result["detail"]["description"], "公开介绍");
    assert_eq!(result["detail"]["subscriptions"], 0);
    assert_eq!(result["detail"]["complete"], false);
}

//! Resolve only explicit Steam Required Items. A collection is not a mod.
use super::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const LIMIT_ITEMS: usize = 40;
const MAX_DEPTH: usize = 10;

#[derive(Clone)]
pub(crate) struct Item {
    pub id: String,
    pub name: String,
    pub manifest: String,
    pub requires: Vec<String>,
    pub installed: bool,
}

pub(crate) struct Plan {
    ticket: u64,
    generation: u64,
    created: Instant,
    items: Vec<Item>,
}
static PLANS: Mutex<VecDeque<Plan>> = Mutex::new(VecDeque::new());

impl Plan {
    pub(crate) fn fresh(&self) -> bool {
        self.generation == GENERATION.load(Ordering::SeqCst)
            && self.created.elapsed() < Duration::from_secs(300)
    }
    pub(crate) fn into_items(self) -> Vec<Item> {
        self.items
    }
    #[cfg(test)]
    pub(crate) fn fixture(age: u64) -> Self {
        Self {
            ticket: 0,
            generation: GENERATION.load(Ordering::SeqCst),
            created: Instant::now() - Duration::from_secs(age),
            items: vec![],
        }
    }
}

// Claim a preview when its query completes. Pending confirmations then own
// their plans independently of the short-lived public preview cache.
pub(crate) fn claim(ticket: &str) -> R<Plan> {
    let mut plans = PLANS.lock().unwrap();
    let index = plans
        .iter()
        .position(|p| p.ticket.to_string() == ticket && p.fresh())
        .ok_or("前置清单已失效，请重新检查")?;
    Ok(plans.remove(index).unwrap())
}
pub(crate) fn take(ticket: &str) -> R<Vec<Item>> {
    Ok(claim(ticket)?.into_items())
}

fn visit(
    id: &str,
    graph: &BTreeMap<String, Item>,
    visiting: &mut BTreeSet<String>,
    ordered: &mut Vec<Item>,
) -> Result<(), String> {
    if ordered.iter().any(|v| v.id == id) {
        return Ok(());
    }
    if !visiting.insert(id.into()) {
        return Err(format!("前置关系循环，涉及模组 {id}，已停止下载"));
    }
    let item = graph
        .get(id)
        .ok_or_else(|| format!("缺少模组 {id} 的详情"))?;
    for dep in &item.requires {
        visit(dep, graph, visiting, ordered)?
    }
    visiting.remove(id);
    ordered.push(item.clone());
    Ok(())
}

fn resolve(
    root: &str,
    mut load: impl FnMut(&[String]) -> Result<J, String>,
) -> Result<Vec<Item>, String> {
    let mut graph = BTreeMap::new();
    let mut batch = vec![root.to_string()];
    let mut seen = BTreeSet::from([root.to_string()]);
    for _ in 0..MAX_DEPTH {
        let response = load(&batch)?;
        let files = &response["files"];
        let mut next = Vec::new();
        for id in batch {
            let file = files
                .members()
                .find(|v| v["publishedfileid"] == id.as_str())
                .ok_or_else(|| format!("未找到模组 {id}，可能已下架或不可见"))?;
            if file["result"].as_u32().unwrap_or(1) != 1
                || file["consumer_appid"].as_u32() != Some(322330)
            {
                return Err(format!("模组 {id} 不可用或不属于饥荒联机版"));
            }
            if file["file_type"].as_u32() == Some(2) {
                return Err(format!("{id} 是合集，不能作为单个模组下载"));
            }
            if client_tag(file) {
                return Err(format!("模组 {id} 仅供客户端使用，请在游戏客户端订阅"));
            }
            if !file["file_url"].as_str().unwrap_or("").is_empty() {
                return Err(format!("模组 {id} 使用旧版文件格式，暂不支持自动下载"));
            }
            let children = &file["children"];
            if (!children.is_null() && !children.is_array())
                || file["num_children"]
                    .as_u32()
                    .is_some_and(|n| n as usize != children.len())
            {
                return Err(format!("模组 {id} 的前置清单不完整"));
            }
            let mut requires = Vec::new();
            for child in children.members() {
                let dep = child["publishedfileid"]
                    .as_str()
                    .filter(|v| workshop::valid(v))
                    .ok_or_else(|| format!("模组 {id} 的前置编号无效"))?;
                if !requires.iter().any(|v| v == dep) {
                    requires.push(dep.to_owned())
                }
                if seen.insert(dep.to_owned()) {
                    next.push(dep.to_owned())
                }
                if seen.len() > LIMIT_ITEMS {
                    return Err("本次涉及超过 40 个模组，请核对前置关系".into());
                }
            }
            let name = file["title"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect();
            graph.insert(
                id.clone(),
                Item {
                    id,
                    name,
                    manifest: file["hcontent_file"]
                        .as_str()
                        .filter(|v| workshop::valid(v))
                        .unwrap_or_default()
                        .to_owned(),
                    requires,
                    installed: false,
                },
            );
        }
        if next.is_empty() {
            let mut ordered = Vec::new();
            visit(root, &graph, &mut BTreeSet::new(), &mut ordered)?;
            return Ok(ordered);
        }
        batch = next;
    }
    Err("前置关系超过 10 层，请检查模组说明".into())
}

pub(super) fn preview(
    base: &Path,
    id: &str,
    cfg: &Settings,
    generation: u64,
    ticket: u64,
) -> Result<String, String> {
    if !workshop::valid(id) {
        return Err("无效模组编号".into());
    }
    if cfg.key.is_empty() {
        return Ok(object! {protocol:1,unavailable:"未配置 Steam Web API Key"}.dump());
    }
    let started = Instant::now();
    let mut unavailable = None;
    let result = resolve(id, |ids| {
        if started.elapsed().as_secs() > 62 {
            return Err("前置查询超时，请稍后重试".into());
        }
        fetch(Kind::Dependencies, &ids.join(","), cfg, false, generation).map_err(|e| {
            unavailable = Some(e.clone());
            e
        })
    });
    if let Some(reason) = unavailable {
        return Ok(object! {protocol:1,unavailable:reason}.dump());
    }
    let mut items = result?;
    let mut rows = J::new_array();
    for item in &mut items {
        if base.join("workshop").join(&item.id).exists() {
            if item.id != id {
                workshop::ensure_server(base, &item.id)
                    .map_err(|e| format!("前置模组 {} · {e}", item.id))?;
            }
            item.installed = true;
        }
        let _ = rows
            .push(object! {id:item.id.as_str(),name:item.name.as_str(),installed:item.installed});
    }
    let mut plans = PLANS.lock().unwrap();
    if plans.len() >= 24 {
        plans.pop_front();
    }
    plans.push_back(Plan {
        ticket,
        generation,
        created: Instant::now(),
        items,
    });
    Ok(object! {protocol:1,plan:ticket.to_string(),items:rows}.dump())
}

#[test]
fn resolves_shared_dependencies_and_blocks_bad_graphs() {
    let mut data = object! {files:[
        {publishedfileid:"1",consumer_appid:322330,children:[{publishedfileid:"2"},{publishedfileid:"3"}]},
        {publishedfileid:"2",consumer_appid:322330,children:[{publishedfileid:"4"}]},
        {publishedfileid:"3",consumer_appid:322330,children:[{publishedfileid:"4"}]},
        {publishedfileid:"4",consumer_appid:322330}
    ]};
    let mut batches = vec![];
    let result = resolve("1", |ids| {
        batches.push(ids.join(","));
        Ok(data.clone())
    })
    .unwrap();
    assert_eq!(batches, ["1", "2,3", "4"]);
    assert_eq!(
        result.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["4", "2", "3", "1"]
    );
    assert!(resolve("5", |_| Ok(data.clone())).is_err());
    data["files"][3]["children"] = json::array![{publishedfileid:"1"}];
    assert!(resolve("1", |_| Ok(data.clone()))
        .err()
        .unwrap()
        .contains("循环"));
    data["files"][3]["tags"] = json::array![{tag:"client_only_mod"}];
    assert!(resolve("1", |_| Ok(data.clone()))
        .err()
        .unwrap()
        .contains("客户端"));
    data["files"][0]["file_type"] = 2.into();
    assert!(resolve("1", |_| Ok(data.clone()))
        .err()
        .unwrap()
        .contains("合集"));
}

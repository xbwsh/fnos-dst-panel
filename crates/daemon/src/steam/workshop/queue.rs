//! All queue transitions run on the daemon dispatcher. SteamCMD still has a single owner.
use super::*;
use json::{object, JsonValue as J};
use std::os::unix::fs::OpenOptionsExt;
const FILE: &str = "workshop-tasks-v1.json";
const HISTORY: usize = 60;
static LIST: Mutex<Vec<J>> = Mutex::new(Vec::new());
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn active(v: &J) -> bool {
    matches!(
        v["state"].as_str(),
        Some("queued" | "checking" | "waiting" | "ready" | "running")
    )
}
fn status(v: &mut J, state: &str, message: &str) {
    v["state"] = state.into();
    v["message"] = message.chars().take(240).collect::<String>().into();
    v["changed"] = now().into();
    if !active(v) {
        for key in ["ticket", "plan", "dependencies", "direct", "approval"] {
            v.remove(key);
        }
    }
}
fn trim(rows: &mut Vec<J>) {
    let mut remaining = rows
        .iter()
        .filter(|v| !active(v))
        .count()
        .saturating_sub(HISTORY);
    rows.retain(|v| {
        if !active(v) && remaining > 0 {
            remaining -= 1;
            false
        } else {
            true
        }
    });
}
fn save(root: &Path, rows: &[J]) -> R<()> {
    let temp = root.join(".workshop-tasks.tmp");
    if temp.is_file() {
        fs::remove_file(&temp).map_err(|_| IO)?
    }
    let mut out = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|_| IO)?;
    out.write_all(json::stringify(rows.to_vec()).as_bytes())
        .and_then(|_| out.sync_all())
        .and_then(|_| fs::rename(temp, root.join(FILE)))
        .map_err(|_| IO)
}
fn read_queue(root: &Path) -> R<Vec<J>> {
    let path = root.join(FILE);
    if !path.exists() {
        return Ok(Vec::new());
    }
    if path.is_symlink() || path.metadata().map_err(|_| IO)?.len() > 8 * 1024 * 1024 {
        return Err(IO);
    }
    let data = json::parse(&fs::read_to_string(path).map_err(|_| IO)?).map_err(|_| IO)?;
    if !data.is_array() || data.len() > 256 + HISTORY {
        return Err(IO);
    }
    let mut rows = vec![];
    for mut row in data.members().cloned() {
        if !valid(row["id"].as_str().unwrap_or(""))
            || !matches!(row["mode"].as_str(), Some("add" | "repair" | "update"))
        {
            return Err(IO);
        }
        if row["state"] == "running" {
            status(&mut row, "failed", "服务上次中断，请核对模组库后重试")
        } else if active(&row) {
            for k in ["ticket", "plan", "dependencies", "approval", "direct"] {
                row.remove(k);
            }
            status(&mut row, "queued", "服务已恢复，将重新检查前置")
        }
        rows.push(row)
    }
    trim(&mut rows);
    Ok(rows)
}
pub fn initialize(root: &Path) {
    if let Ok(rows) = read_queue(root) {
        *LIST.lock().unwrap() = rows
    }
    thread::spawn(|| loop {
        thread::sleep(Duration::from_millis(650));
        if dst_protocol::stopping() {
            break;
        }
        if LIST
            .lock()
            .unwrap()
            .iter()
            .any(|r| active(r) && r["state"] != "waiting")
        {
            let _ = dst_protocol::request(b"queue-pump\n");
        }
    });
}
pub fn reserved(id: &str) -> bool {
    LIST.lock()
        .unwrap()
        .iter()
        .any(|r| active(r) && (r["id"] == id || r["dependencies"].members().any(|d| d["id"] == id)))
}
pub fn inspect(key: &str) -> R<String> {
    let rows = LIST.lock().unwrap();
    let row = rows
        .iter()
        .find(|v| v["key"] == key && v["state"] == "waiting")
        .ok_or("确认已过期，请刷新任务列表")?;
    Ok(object! {protocol:1,row:row.clone()}.dump())
}
pub fn snapshot() -> String {
    let rows = LIST.lock().unwrap();
    json::stringify(
        rows.iter()
            .map(|v| {
                let mut copy = v.clone();
                copy.remove("ticket");
                copy.remove("plan");
                copy.remove("direct");
                copy.remove("dependencies");
                copy
            })
            .collect::<Vec<_>>(),
    )
}
fn settle(rows: &mut [J]) -> bool {
    let Some(v) = rows.iter_mut().find(|v| v["state"] == "running") else {
        return false;
    };
    let job = JOB.lock().unwrap();
    match job.as_ref().filter(|j| v["id"] == j.root_id.as_str()) {
        Some(j) if j.stage == "running" => return false,
        Some(j) => status(v, j.stage, j.message),
        None => status(v, "failed", "下载记录已变更，请检查模组库"),
    }
    true
}
fn parse(body: &str) -> R<J> {
    json::parse(body).map_err(|_| "无法读取工坊前置清单")
}
fn advance(root: &Path, v: &mut J) -> R<bool> {
    let id = v["id"].as_str().ok_or(IO)?.to_owned();
    let mode = v["mode"].as_str().ok_or(IO)?.to_owned();
    let update = mode == "update";
    if v["state"] == "queued" {
        let data = match catalog::request(root, &format!("plan\n{id}")) {
            Err("查询繁忙，请稍后重试") => return Ok(false),
            other => parse(&other?)?,
        };
        v["ticket"] = data["ticket"].clone();
        status(v, "checking", "正在检查前置模组");
        return Ok(true);
    }
    if v["state"] == "checking" {
        let ticket = v["ticket"].as_str().ok_or(IO)?.to_owned();
        let mut data = parse(&catalog::request(root, &format!("poll\n{ticket}"))?)?;
        if data["pending"] == true {
            return Ok(false);
        }
        if let Some(e) = data["error"].as_str() {
            status(v, "failed", e);
            return Ok(true);
        }
        if let Some(reason) = data["unavailable"].as_str() {
            if mode == "repair" {
                status(v, "failed", reason)
            } else {
                v["direct"] = true.into();
                v["approval"] = ticket.to_owned().into();
                status(v, "waiting", reason)
            }
            return Ok(true);
        }
        let main = data["items"].pop();
        if main["id"] != id.as_str() || data["plan"].as_str().is_none() {
            return Err("工坊清单无效");
        }
        if !main["name"].is_empty() {
            v["name"] = main["name"].clone()
        }
        if main["installed"] != (mode != "add") {
            if mode == "add" && main["installed"] == true {
                status(v, "done", "已由其他任务安装");
                return Ok(true);
            }
            return Err("模组库已变化，请刷新后重试");
        }
        v["plan"] = data["plan"].clone();
        if data["items"].members().any(|d| d["installed"] == false) {
            v["approval"] = data["plan"].clone();
            v["dependencies"] = data["items"].clone();
            status(v, "waiting", "有缺少的前置模组，等待确认");
            return Ok(true);
        }
        status(v, "ready", "等待下载")
    }
    if v["state"] == "ready" {
        let mut plan = if v["direct"] == true {
            vec![Item {
                id: id.clone(),
                name: String::new(),
                installed: update,
                requires: if update {
                    requirements(root, &id)
                } else {
                    vec![]
                },
            }]
        } else {
            match dependencies::take(v["plan"].as_str().ok_or(IO)?) {
                Ok(p) => p,
                Err(_) => {
                    for k in ["ticket", "plan", "dependencies", "approval"] {
                        v.remove(k);
                    }
                    status(v, "queued", "前置清单已过期，重新检查");
                    return Ok(true);
                }
            }
        };
        for dep in plan.iter_mut().filter(|d| d.id != id && !d.installed) {
            if library(root).join(&dep.id).is_dir() {
                ensure_server(root, &dep.id)?;
                dep.installed = true;
            }
        }
        let needs_download = update || plan.iter().any(|p| !p.installed);
        start_plan(root, plan, update)?;
        if needs_download {
            status(v, "running", "正在下载")
        } else {
            status(v, "done", "前置检查完成，无缺失文件")
        }
        return Ok(true);
    }
    Ok(false)
}
pub fn pump(root: &Path) {
    let mut rows = LIST.lock().unwrap();
    let mut changed = settle(&mut rows);
    if !stopping() && task::info() == "null" && !rows.iter().any(|v| v["state"] == "running") {
        if let Some(v) = rows
            .iter_mut()
            .find(|v| matches!(v["state"].as_str(), Some("queued" | "ready" | "checking")))
        {
            match advance(root, v) {
                Ok(updated) => changed |= updated,
                Err(e) => {
                    status(v, "failed", e);
                    changed = true
                }
            }
        }
    }
    if changed {
        trim(&mut rows);
        let _ = save(root, &rows);
    }
}
fn submit(root: &Path, rows: &mut Vec<J>, mode: &str, ids: &str) -> R<()> {
    if !matches!(mode, "add" | "update" | "repair") {
        return Err("任务类型无效");
    }
    if !installed(&root.join(LIVE)) {
        return Err("请先安装 SteamCMD");
    }
    if mode == "update" {
        let lock = File::options()
            .create(true)
            .append(true)
            .open(root.join("steam.lock"))
            .map_err(|_| IO)?;
        if task::info() == "null" && lock.try_lock().is_err() {
            return Err("更新前请停止所有房间并等待维护结束");
        }
    }
    let mut batch = vec![];
    for id in ids.split(',') {
        if !valid(id) {
            return Err("模组编号无效");
        }
        if batch.contains(&id) || rows.iter().any(|v| active(v) && v["id"] == id) {
            continue;
        }
        if library(root).join(id).is_dir() != (mode != "add") {
            return Err("模组库已变化，请刷新后重试");
        }
        batch.push(id)
    }
    if batch.is_empty() {
        return Err("所选模组已在任务队列中");
    }
    if batch.len() + rows.iter().filter(|v| active(v)).count() > 256 {
        return Err("同时最多排队 256 个模组");
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for (i, id) in batch.iter().enumerate() {
        rows.push(object!{key:format!("{stamp:x}-{i}"),id:*id,mode:mode,state:"queued",message:"等待执行",changed:now(),created:now()})
    }
    Ok(())
}
pub fn action(root: &Path, body: &str) -> R<()> {
    let mut rows = LIST.lock().unwrap();
    settle(&mut rows);
    let mut next = rows.clone();
    let fields = body.split('\n').collect::<Vec<_>>();
    match fields.as_slice() {
        ["submit", mode, ids] => submit(root, &mut next, mode, ids)?,
        ["clear"] => next.retain(active),
        ["cancel", key] => {
            let v = next
                .iter_mut()
                .find(|v| v["key"] == *key && active(v))
                .ok_or("任务已结束")?;
            if v["state"] == "running" {
                let control = parse(&task::info())?;
                let id = control["id"]
                    .as_str()
                    .filter(|v| v.starts_with("workshop-"))
                    .ok_or("任务已结束")?;
                if !task::cancel(id).contains("\"accepted\":true") {
                    return Err("任务正在收尾，无法取消");
                }
                return Ok(());
            }
            status(v, "cancelled", "已从队列取消");
        }
        ["approve", key, token] => {
            let v = next
                .iter_mut()
                .find(|v| v["key"] == *key && v["state"] == "waiting" && v["approval"] == *token)
                .ok_or("确认已过期，请刷新任务列表")?;
            status(v, "ready", "已确认，等待执行");
        }
        ["retry", key] => {
            let old = next
                .iter()
                .find(|v| v["key"] == *key && (v["state"] == "failed" || v["state"] == "cancelled"))
                .ok_or("任务不可重试")?
                .clone();
            submit(
                root,
                &mut next,
                old["mode"].as_str().ok_or(IO)?,
                old["id"].as_str().ok_or(IO)?,
            )?;
        }
        _ => return Err("未知任务操作"),
    }
    trim(&mut next);
    save(root, &next)?;
    *rows = next;
    Ok(())
}

#[test]
fn queue_without_browser() {
    if std::env::var_os("DST_TEST_BACKGROUND").is_none() {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "steam::workshop::queue::queue_without_browser",
                "--nocapture",
            ])
            .env("TRIM_APPDEST", "/tmp/workshop-queue-runtime")
            .env("DST_TEST_BACKGROUND", "1")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("task-{}-{}", now(), std::process::id()));
    let client = root.join(LIVE);
    fs::create_dir_all(client.join("linux32")).unwrap();
    let script = client.join("steamcmd.sh");
    fs::write(&script,r#"#!/bin/sh
set -e
echo "$7" >> ids
test "$7" != 666 || exit 1
w="$2/steamapps/workshop"
mkdir -p "$w/content/322330/$7"
echo "name='test'" > "$w/content/322330/$7/modinfo.lua"
echo "\"AppWorkshop\" { \"appid\" \"322330\" \"WorkshopItemsInstalled\" { \"$7\" { \"manifest\" \"123\" \"size\" \"321\" } } }" > "$w/appworkshop_322330.acf"
echo "Success. Downloaded item $7 to mock"
"#).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    fs::copy(&script, client.join("linux32/steamcmd")).unwrap();
    let submit = |s: &str| action(&root, s).unwrap();
    let until = |expected: usize| {
        for _ in 0..600 {
            pump(&root);
            let rows = LIST.lock().unwrap();
            if rows
                .iter()
                .filter(|v| !active(v) || v["state"] == "waiting")
                .count()
                == expected
            {
                return;
            }
            drop(rows);
            thread::sleep(Duration::from_millis(25))
        }
        panic!("queue timed out: {}", snapshot())
    };
    submit("submit\nadd\n123,666,777,123,999");
    assert_eq!(read_queue(&root).unwrap().len(), 4);
    assert!(action(&root, "submit\nadd\n777").is_err());
    let key = LIST.lock().unwrap()[3]["key"].to_string();
    submit(&format!("cancel\n{key}"));
    until(4);
    let pending = LIST.lock().unwrap().clone();
    assert!(
        pending[..3].iter().all(|v| v["state"] == "waiting"),
        "{}",
        snapshot()
    );
    assert!(action(&root, &format!("approve\n{}\nwrong", pending[0]["key"])).is_err());
    for row in &pending[..3] {
        submit(&format!("approve\n{}\n{}", row["key"], row["approval"]))
    }
    pump(&root);
    let recovered = read_queue(&root).unwrap();
    assert_eq!(recovered[0]["state"], "failed");
    assert_eq!(recovered[1]["state"], "queued");
    until(4);
    assert_eq!(
        fs::read_to_string(client.join("ids")).unwrap(),
        "123\n666\n777\n"
    );
    let rows = read_queue(&root).unwrap();
    assert_eq!(rows[0]["state"], "done");
    assert_eq!(rows[1]["state"], "failed");
    assert_eq!(rows[2]["state"], "done");
    assert_eq!(rows[3]["state"], "cancelled");
    submit(&format!("retry\n{}", rows[1]["key"]));
    submit("clear");
    assert_eq!(read_queue(&root).unwrap().len(), 1);
    let key = LIST.lock().unwrap()[0]["key"].to_string();
    submit(&format!("cancel\n{key}"));
    submit("clear");
    submit("submit\nupdate\n123,777");
    until(2);
    let rows = LIST.lock().unwrap().clone();
    for row in &rows {
        submit(&format!("approve\n{}\n{}", row["key"], row["approval"]))
    }
    until(2);
    assert!(
        read_queue(&root)
            .unwrap()
            .iter()
            .all(|v| v["state"] == "done"),
        "{}",
        snapshot()
    );
    assert_eq!(
        fs::read_to_string(client.join("ids")).unwrap(),
        "123\n666\n777\n123\n777\n"
    );
    fs::remove_dir_all(root).unwrap()
}

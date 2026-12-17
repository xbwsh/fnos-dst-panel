//! All queue transitions run on the daemon dispatcher. SteamCMD still has a single owner.
use super::*;
mod removal;
use json::{object, JsonValue as J};
pub use removal::submit_removal;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::OpenOptionsExt;
type Plans = BTreeMap<String, dependencies::Plan>;
const FILE: &str = "workshop-tasks-v1.json";
const HISTORY: usize = 60;
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    Read,
    Write,
}
impl Fault {
    fn message(self) -> &'static str {
        match self {
            Self::Read => "模组队列文件损坏或无法读取。已暂停派发并保留原文件，请检查权限或恢复 workshop-tasks-v1.json，系统会自动重试。",
            Self::Write => "模组队列无法写入，已暂停派发。请检查磁盘空间和权限，系统会自动重试。",
        }
    }
}
#[derive(Default)]
struct Queue {
    rows: Vec<J>,
    // At most one per active task. Never trust previews loaded from disk.
    plans: Plans,
    fault: Option<Fault>,
}
static LIST: Mutex<Queue> = Mutex::new(Queue {
    rows: Vec::new(),
    plans: BTreeMap::new(),
    fault: None,
});
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn active(v: &J) -> bool {
    matches!(
        v["state"].as_str(),
        Some("queued" | "checking" | "waiting" | "ready" | "running" | "blocked")
    )
}
fn status(v: &mut J, state: &str, message: &str) {
    v["state"] = state.into();
    v["message"] = message.chars().take(240).collect::<String>().into();
    v["changed"] = now().into();
    if !active(v) {
        forget(v)
    }
}
fn forget(v: &mut J) {
    for key in [
        "ticket",
        "ticketRetry",
        "plan",
        "dependencies",
        "direct",
        "approval",
        "approved",
    ] {
        v.remove(key);
    }
}
fn recheck(v: &mut J, reason: &str) {
    // Keep the last list and explicit approval solely for comparison.
    for key in ["ticket", "plan", "approval"] {
        v.remove(key);
    }
    status(v, "queued", reason);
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
        .and_then(|_| File::open(root)?.sync_all())
        .map_err(|_| IO)
}
fn read_queue(root: &Path) -> R<Vec<J>> {
    let path = root.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(m) if m.is_file() && m.len() <= 8 * 1024 * 1024 => {}
        _ => return Err(IO),
    }
    let data = json::parse(&fs::read_to_string(path).map_err(|_| IO)?).map_err(|_| IO)?;
    if !data.is_array() || data.len() > 256 + HISTORY {
        return Err(IO);
    }
    let mut rows = vec![];
    let mut keys = std::collections::BTreeSet::new();
    for mut row in data.members().cloned() {
        let key = row["key"].as_str().ok_or(IO)?;
        if key.is_empty()
            || key.len() > 64
            || !keys.insert(key.to_owned())
            || !valid(row["id"].as_str().unwrap_or(""))
            || !matches!(
                row["mode"].as_str(),
                Some("add" | "repair" | "update" | "remove")
            )
            || !(active(&row)
                || matches!(row["state"].as_str(), Some("done" | "failed" | "cancelled")))
        {
            return Err(IO);
        }
        if row["mode"] == "remove" {
            removal::recover(&mut row)?;
        } else if row["state"] == "running" {
            status(&mut row, "failed", "服务上次中断，请核对模组库后重试")
        } else if active(&row) {
            forget(&mut row);
            status(&mut row, "queued", "服务已恢复，将重新检查前置")
        }
        rows.push(row)
    }
    trim(&mut rows);
    Ok(rows)
}
impl Queue {
    fn load(&mut self, root: &Path) -> R<()> {
        self.rows = read_queue(root).map_err(|_| {
            self.fault = Some(Fault::Read);
            Fault::Read.message()
        })?;
        self.plans.clear();
        self.fault = None;
        Ok(())
    }
    // Failed reads must never trigger a write of an empty replacement queue.
    // Failed writes leave internal transitions pending in memory. User actions
    // are staged separately and only accepted after their commit succeeds.
    fn persist(&mut self, root: &Path, candidate: Option<Vec<J>>) -> R<()> {
        if self.fault == Some(Fault::Read) {
            return Err(Fault::Read.message());
        }
        save(root, candidate.as_deref().unwrap_or(&self.rows)).map_err(|_| {
            self.fault = Some(Fault::Write);
            Fault::Write.message()
        })?;
        if let Some(next) = candidate {
            self.rows = next;
        }
        if !self.plans.is_empty() {
            let live: BTreeSet<_> = self
                .rows
                .iter()
                .filter_map(|r| r["plan"].as_str())
                .collect();
            self.plans
                .retain(|ticket, _| live.contains(ticket.as_str()));
        }
        self.fault = None;
        Ok(())
    }
    fn retry(&mut self, root: &Path) -> R<()> {
        match self.fault {
            Some(Fault::Read) => self.load(root),
            Some(Fault::Write) => self.persist(root, None),
            None => Ok(()),
        }
    }
    fn needs_pump(&self, paused: bool) -> bool {
        !paused
            && (self.fault.is_some()
                || self
                    .rows
                    .iter()
                    .any(|r| active(r) && r["state"] != "waiting"))
    }
}
pub fn initialize(root: &Path) {
    // On failure load records the fault and the timer retries the read.
    let _ = LIST.lock().unwrap().load(root);
    thread::spawn(|| loop {
        let fault = LIST.lock().unwrap().fault;
        thread::sleep(if fault.is_some() {
            Duration::from_secs(5)
        } else {
            Duration::from_millis(650)
        });
        // fnOS can abort a stop while the daemon stays alive.
        if LIST.lock().unwrap().needs_pump(dst_protocol::stopping()) {
            let _ = dst_protocol::request(b"queue-pump\n");
        }
    });
}
pub fn error() -> &'static str {
    LIST.lock().unwrap().fault.map_or("", Fault::message)
}
pub(super) fn before_direct(root: &Path) -> R<()> {
    let mut queue = LIST.lock().unwrap();
    if let Some(fault) = queue.fault {
        return Err(fault.message());
    }
    // A legacy command must not replace the last job before it is recorded.
    queue.reconcile(root)?;
    if queue.rows.iter().any(|row| row["state"] == "running") {
        return Err("请等待模组下载完成");
    }
    Ok(())
}
pub fn reserved(id: &str) -> bool {
    LIST.lock().unwrap().rows.iter().any(|r| reserves(r, id))
}
fn reserves(r: &J, id: &str) -> bool {
    active(r)
        && if r["mode"] == "remove" {
            removal::pending(r).any(|target| target == id)
        } else {
            r["id"] == id || r["dependencies"].members().any(|d| d["id"] == id)
        }
}
pub fn inspect(root: &Path, key: &str) -> R<String> {
    let mut queue = LIST.lock().unwrap();
    if let Some(fault) = queue.fault {
        return Err(fault.message());
    }
    let index = queue.confirmable(root, key, None)?;
    Ok(object! {protocol:1,row:queue.rows[index].clone()}.dump())
}
pub fn snapshot() -> String {
    let rows = LIST.lock().unwrap();
    json::stringify(rows.rows.iter().map(summary).collect::<Vec<_>>())
}
fn summary(row: &J) -> J {
    let mut copy = row.clone();
    for field in [
        "ticket",
        "ticketRetry",
        "plan",
        "direct",
        "approved",
        "dependencies",
    ] {
        copy.remove(field);
    }
    // Match reserved() without exposing plans or sending the full dependency metadata.
    if row["mode"] == "remove" {
        copy["reservedIds"] = removal::pending(row).collect::<Vec<_>>().into();
        for entry in copy["entries"].members_mut() {
            entry.remove("identity");
        }
    } else if active(row) && !row["dependencies"].is_empty() {
        copy["reservedIds"] = row["dependencies"]
            .members()
            .filter_map(|d| d["id"].as_str())
            .collect::<Vec<_>>()
            .into();
    }
    copy
}
fn settle(rows: &mut [J]) -> bool {
    let Some(v) = rows.iter_mut().find(|v| v["state"] == "running") else {
        return false;
    };
    let job = JOB.lock().unwrap();
    match job.as_ref().filter(|j| v["key"] == j.task_key.as_str()) {
        Some(j) if j.stage == "running" => return false,
        Some(j) => status(v, j.stage, j.message),
        None => status(v, "failed", "下载记录已变更，请检查模组库"),
    }
    true
}
fn parse(body: &str) -> R<J> {
    json::parse(body).map_err(|_| "无法读取工坊前置清单")
}
fn missing(items: &J) -> BTreeSet<&str> {
    items
        .members()
        .filter(|d| d["installed"] == false)
        .filter_map(|d| d["id"].as_str())
        .collect()
}
fn proposal(v: &mut J, plan: &J, items: J) {
    let before = missing(&v["dependencies"]);
    let after = missing(&items);
    let approved = v["approved"] == true && before == after;
    let changed = v["dependencies"].is_array() && before != after;
    let details = if changed {
        let added = after
            .difference(&before)
            .copied()
            .take(4)
            .collect::<Vec<_>>();
        let removed = before
            .difference(&after)
            .copied()
            .take(4)
            .collect::<Vec<_>>();
        let mut msg = String::from("前置清单已变化");
        if !added.is_empty() {
            msg.push_str(&format!(" · 新增待下载 {}", added.join("、")));
        }
        if !removed.is_empty() {
            msg.push_str(&format!(" · 不再需要下载 {}", removed.join("、")));
        }
        msg
    } else {
        "有缺少的前置模组，等待确认".to_owned()
    };
    let needs_confirmation = !after.is_empty() && !approved;
    v.remove("direct");
    v["plan"] = plan.clone();
    v["dependencies"] = items;
    if needs_confirmation {
        v.remove("approved");
        v["approval"] = plan.clone();
        status(v, "waiting", &details);
    } else {
        v.remove("approval");
        status(v, "ready", "等待下载");
    }
}
fn check(root: &Path, v: &mut J, plans: &mut Plans) -> R<bool> {
    let id = v["id"].as_str().ok_or(IO)?.to_owned();
    let mode = v["mode"].as_str().ok_or(IO)?.to_owned();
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
        let mut data = match catalog::request(root, &format!("poll\n{ticket}")) {
            // A stalled dispatcher or an evicted result can still expire a
            // ticket. Re-plan once with the original approval comparison.
            Err(catalog::QUERY_EXPIRED) if v["ticketRetry"] != true => {
                v["ticketRetry"] = true.into();
                recheck(v, "前置查询已过期，正在重新检查");
                return Ok(true);
            }
            other => parse(&other?)?,
        };
        if data["pending"] == true {
            return Ok(false);
        }
        v.remove("ticketRetry");
        if let Some(e) = data["error"].as_str() {
            status(v, "failed", e);
            return Ok(true);
        }
        if let Some(reason) = data["unavailable"].as_str() {
            if mode == "repair" {
                status(v, "failed", reason)
            } else if v["direct"] == true && v["approved"].as_str() == Some(reason) {
                status(v, "ready", "等待下载")
            } else {
                forget(v);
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
        let plan = data["plan"].as_str().ok_or(IO)?;
        match dependencies::claim(plan) {
            Ok(preview) => {
                plans.insert(plan.to_owned(), preview);
                proposal(v, &data["plan"], data["items"].clone());
            }
            Err(_) => recheck(v, "前置清单已过期，重新检查"),
        }
        return Ok(true);
    }
    Ok(false)
}
fn launch(root: &Path, v: &mut J, plans: &mut Plans, guard: File) -> R<()> {
    let id = v["id"].as_str().ok_or(IO)?.to_owned();
    let update = v["mode"] == "update";
    let mut plan = if v["direct"] == true {
        vec![Item {
            id: id.clone(),
            name: String::new(),
            manifest: String::new(),
            installed: update,
            requires: if update {
                requirements(root, &id)?.unwrap_or_default()
            } else {
                vec![]
            },
        }]
    } else {
        match plans.remove(v["plan"].as_str().ok_or(IO)?) {
            Some(p) if p.fresh() => p.into_items(),
            _ => {
                recheck(v, "前置清单已过期，重新检查");
                return Ok(());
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
    start_locked(root, plan, update, v["key"].as_str().ok_or(IO)?, guard)?;
    if !needs_download {
        status(
            v,
            "done",
            "工坊前置文件已齐全，仅当主模组版本匹配时同步本地依赖",
        )
    }
    Ok(())
}
impl Queue {
    fn confirmable(&mut self, root: &Path, key: &str, token: Option<&str>) -> R<usize> {
        let index = self
            .rows
            .iter()
            .position(|v| {
                v["key"] == key
                    && v["state"] == "waiting"
                    && token.is_none_or(|id| v["approval"] == id)
            })
            .ok_or("确认已过期，请刷新任务列表")?;
        let row = &mut self.rows[index];
        if row["direct"] != true
            && !row["plan"]
                .as_str()
                .and_then(|ticket| self.plans.get(ticket))
                .is_some_and(|p| p.fresh())
        {
            recheck(row, "前置清单已过期，重新检查");
            self.persist(root, None)?;
            return Err("前置清单已过期，已重新排队检查，请稍后查看任务中心");
        }
        Ok(index)
    }
    fn reconcile(&mut self, root: &Path) -> R<()> {
        self.retry(root)?;
        if settle(&mut self.rows) {
            trim(&mut self.rows);
            self.persist(root, None)?;
        }
        Ok(())
    }
    fn dispatch(&mut self, root: &Path, index: usize, guard: File) -> R<()> {
        // Record an in-flight intent before consuming a plan or launching
        // SteamCMD. An interrupted intent requires manual reconciliation.
        let mut next = self.rows.clone();
        status(&mut next[index], "running", "正在下载");
        self.persist(root, Some(next))?;
        let row = &mut self.rows[index];
        if let Err(reason) = launch(root, row, &mut self.plans, guard) {
            status(row, "failed", reason);
        }
        if row["state"] != "running" {
            trim(&mut self.rows);
            self.persist(root, None)?;
        }
        Ok(())
    }
    fn tick(&mut self, root: &Path) -> R<()> {
        self.reconcile(root)?;
        if stopping() {
            return Ok(());
        }
        // Collect a pending HTTP result even while SteamCMD is busy. No
        // downloads or new queries start until the maintenance task ends.
        let mut index =
            if let Some(i) = self.rows.iter().position(|v| v["state"] == "checking") {
                i
            } else {
                if task::info() != "null" || self.rows.iter().any(|v| v["state"] == "running") {
                    return Ok(());
                }
                let Some(i) = self.rows.iter().position(|v| {
                    matches!(v["state"].as_str(), Some("queued" | "ready" | "blocked"))
                }) else {
                    return Ok(());
                };
                i
            };
        if self.rows[index]["mode"] == "update" && self.rows[index]["state"] != "checking" {
            match steam_guard(root, true) {
                Ok(Some(guard)) if self.rows[index]["state"] == "ready" => {
                    return self.dispatch(root, index, guard)
                }
                Ok(Some(_)) if self.rows[index]["state"] == "blocked" => {
                    recheck(&mut self.rows[index], "已解除占用，重新检查前置");
                    return self.persist(root, None);
                }
                Ok(Some(_)) => (),
                Ok(None) => {
                    let mut changed = false;
                    for v in &mut self.rows {
                        if v["mode"] == "update"
                            && matches!(v["state"].as_str(), Some("queued" | "ready"))
                        {
                            status(
                                v,
                                "blocked",
                                "等待所有房间停止或维护结束，随后将重新检查前置",
                            );
                            changed = true;
                        }
                    }
                    if changed {
                        self.persist(root, None)?;
                    }
                    // New installs only require a shared lock. Do not starve
                    // them when a different task must wait for rooms to stop.
                    let Some(other) = self.rows.iter().position(|v| {
                        v["mode"] != "update"
                            && matches!(v["state"].as_str(), Some("queued" | "ready"))
                    }) else {
                        return Ok(());
                    };
                    index = other;
                }
                Err(e) => {
                    status(&mut self.rows[index], "failed", e);
                    trim(&mut self.rows);
                    return self.persist(root, None);
                }
            }
        }
        if self.rows[index]["mode"] == "remove" {
            return removal::step(self, root, index);
        }
        let v = &mut self.rows[index];
        if v["state"] == "ready" {
            match steam_guard(root, false) {
                Ok(Some(guard)) => return self.dispatch(root, index, guard),
                Ok(None) => return Ok(()),
                Err(e) => status(v, "failed", e),
            }
        } else {
            match check(root, v, &mut self.plans) {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(e) => status(v, "failed", e),
            }
        }
        trim(&mut self.rows);
        self.persist(root, None)
    }
}
pub fn pump(root: &Path) {
    // Errors are exposed by error() until a subsequent tick can recover.
    let _ = LIST.lock().unwrap().tick(root);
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
        if rows
            .iter()
            .any(|v| v["mode"] == "remove" && reserves(v, id))
        {
            return Err("模组正在等待移除，请先在任务中心取消移除");
        }
        if batch.contains(&id)
            || rows
                .iter()
                .any(|v| active(v) && v["mode"] != "remove" && v["id"] == id)
        {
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
    if batch.len() + removal::workload(rows) > 256 {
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
    let mut queue = LIST.lock().unwrap();
    let fields = body.split('\n').collect::<Vec<_>>();
    // A running download has already been journaled. Do not prevent its
    // cancellation if a later, unrelated queue edit hit a disk error.
    if let ["cancel", key] = fields.as_slice() {
        if let Some(row) = queue
            .rows
            .iter()
            .find(|v| v["key"] == *key && v["state"] == "running")
        {
            let job = JOB.lock().unwrap();
            if !job
                .as_ref()
                .is_some_and(|j| j.stage == "running" && row["key"] == j.task_key.as_str())
            {
                return Err("下载已结束，请刷新任务列表");
            }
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
    }
    queue.reconcile(root)?;
    let mut next = queue.rows.clone();
    match fields.as_slice() {
        ["submit", mode, ids] => submit(root, &mut next, mode, ids)?,
        ["clear"] => next.retain(active),
        ["clear", keys] => {
            // The history view lists newest first. A job may finish between
            // opening the confirmation and acquiring the queue lock.
            let history = next
                .iter()
                .rev()
                .filter(|v| !active(v))
                .map(|v| v["key"].as_str().unwrap_or_default());
            if keys.is_empty() || !history.eq(keys.split(',')) {
                return Err("已结束的任务记录有变化，请刷新后重新确认");
            }
            next.retain(active);
        }
        ["cancel", key] => {
            let v = next
                .iter_mut()
                .find(|v| v["key"] == *key && active(v))
                .ok_or("任务已结束")?;
            if v["mode"] == "remove" {
                removal::cancel(v);
            } else {
                status(v, "cancelled", "已从队列取消");
            }
        }
        ["approve", key, token] => {
            let v = &mut next[queue.confirmable(root, key, Some(token))?];
            v["approved"] = if v["direct"] == true {
                v["message"].clone()
            } else {
                true.into()
            };
            v.remove("approval");
            status(v, "ready", "已确认，等待执行");
        }
        ["retry", key] => {
            let old = next
                .iter()
                .find(|v| v["key"] == *key && (v["state"] == "failed" || v["state"] == "cancelled"))
                .ok_or("任务不可重试")?
                .clone();
            if old["mode"] == "remove" {
                return Err("移除前需要重新核对模组和版本，请重新确认");
            }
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
    queue.persist(root, Some(next))?;
    if fields[0] == "clear" {
        let mut job = JOB.lock().unwrap();
        if job.as_ref().is_some_and(|j| {
            j.stage != "running" && !queue.rows.iter().any(|v| v["key"] == j.task_key.as_str())
        }) {
            *job = None;
        }
    }
    Ok(())
}

#[test]
fn expire_ticket_rechecks_once_without_forgetting_prior_approval() {
    let mut v = object! {id:"123",mode:"add",state:"checking",ticket:"expired",approved:true,
    dependencies:[{id:"71",installed:false}]};
    let mut plans = Plans::new();
    let root = Path::new(".");
    assert_eq!(check(root, &mut v, &mut plans), Ok(true));
    assert_eq!(v["state"], "queued");
    assert_eq!(v["approved"], true);
    assert_eq!(v["dependencies"][0]["id"], "71");
    let public = summary(&v);
    assert_eq!(public["reservedIds"][0], "71");
    assert!(public["dependencies"].is_null());
    assert!(public["approved"].is_null());
    v["state"] = "done".into();
    assert!(summary(&v)["reservedIds"].is_null());
    v["state"] = "checking".into();
    v["ticket"] = "expired-again".into();
    assert_eq!(check(root, &mut v, &mut plans), Err(catalog::QUERY_EXPIRED));
}

#[test]
fn pending_plans_survive_capacity_and_revalidate_before_approval() {
    let root = std::env::temp_dir().join(format!("preview-{}-{}", now(), std::process::id()));
    fs::create_dir(&root).unwrap();
    let mut q = Queue::default();
    let old = json::array![{id:"41",name:"previous",installed:false}];
    for n in 1..=25 {
        let ticket = n.to_string();
        let mut row = object! {key:ticket.clone(),id:ticket.clone(),mode:"add"};
        proposal(&mut row, &ticket.clone().into(), old.clone());
        q.rows.push(row);
        q.plans.insert(ticket, dependencies::Plan::fixture(0));
    }
    q.persist(&root, None).unwrap();
    for n in 1..=25 {
        let token = n.to_string();
        assert_eq!(q.confirmable(&root, &token, Some(&token)), Ok(n - 1));
    }
    // Both opening a dialog and submitting one that sat open must recheck.
    for (index, token) in [(0, None), (1, Some("2"))] {
        let ticket = (index + 1).to_string();
        q.plans
            .insert(ticket.clone(), dependencies::Plan::fixture(301));
        assert!(q.confirmable(&root, &ticket, token).is_err());
        assert_eq!(q.rows[index]["state"], "queued");
        assert!(q.rows[index]["approval"].is_null());
        assert!(!q.plans.contains_key(&ticket));
    }
    let changed = json::array![{id:"42",name:"updated",installed:false}];
    proposal(&mut q.rows[0], &"26".into(), changed.clone());
    assert_eq!(q.rows[0]["state"], "waiting");
    assert!(q.rows[0]["message"].to_string().contains("新增待下载 42"));
    assert!(q.rows[0]["message"].to_string().contains("不再需要下载 41"));
    assert!(q.confirmable(&root, "1", Some("1")).is_err());
    // A previously approved task can outlive its preview in a long queue.
    // Reuse approval only for exactly the same set of downloads.
    q.rows[1]["approved"] = true.into();
    proposal(&mut q.rows[1], &"27".into(), old);
    assert_eq!(q.rows[1]["state"], "ready");
    recheck(&mut q.rows[1], "test");
    proposal(&mut q.rows[1], &"28".into(), changed);
    assert_eq!(q.rows[1]["state"], "waiting");
    assert_eq!(q.rows[1]["approval"], "28");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn queue_storage_recovery() {
    let root = std::env::temp_dir().join(format!("queue-io-{}-{}", now(), std::process::id()));
    fs::create_dir(&root).unwrap();
    let journal = root.join(FILE);
    let mut queue = Queue::default();
    for bad in ["[", r#"[{"mode":"add","id":"123","state":"queued"}]"#] {
        fs::write(&journal, bad).unwrap();
        assert_eq!(queue.load(&root), Err(Fault::Read.message()));
        assert!(queue.needs_pump(false));
        assert!(queue.retry(&root).is_err());
        assert!(queue.persist(&root, Some(vec![])).is_err());
        assert_eq!(fs::read_to_string(&journal).unwrap(), bad);
    }
    let row = object! {key:"test",id:"123",mode:"add",state:"queued"};
    save(&root, &[row]).unwrap();
    queue.retry(&root).unwrap();
    assert_eq!(queue.fault, None);
    assert_eq!(queue.rows[0]["state"], "queued");
    let blocker = root.join(".workshop-tasks.tmp");
    fs::create_dir(&blocker).unwrap();
    status(&mut queue.rows[0], "waiting", "确认");
    assert_eq!(queue.persist(&root, None), Err(Fault::Write.message()));
    assert!(queue.needs_pump(false)); // Even when no dispatchable item remains.
    assert_eq!(read_queue(&root).unwrap()[0]["state"], "queued");
    fs::remove_dir(blocker).unwrap();
    queue.retry(&root).unwrap();
    assert!(!queue.needs_pump(false));
    let saved = parse(&fs::read_to_string(journal).unwrap()).unwrap();
    assert_eq!(saved[0]["state"], "waiting");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn scheduler_resumes_after_aborted_stop() {
    // Isolate the daemon globals and its timer from the other tests.
    if std::env::var_os("DST_TEST_QUEUE_STOP").is_none() {
        let tmp = std::env::temp_dir().join(format!("queue-stop-{}-{}", now(), std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "steam::workshop::queue::scheduler_resumes_after_aborted_stop",
            ])
            .env("TRIM_APPDEST", &tmp)
            .env("DST_TEST_QUEUE_STOP", "1")
            .status()
            .unwrap();
        fs::remove_dir_all(tmp).unwrap();
        assert!(result.success());
        return;
    }
    let root = dst_protocol::runtime();
    let flag = root.join(".stopping");
    let listener = std::os::unix::net::UnixListener::bind(dst_protocol::socket()).unwrap();
    listener.set_nonblocking(true).unwrap();
    save(
        &root,
        &[object! {key:"test",id:"123",mode:"add",state:"queued"}],
    )
    .unwrap();
    fs::write(&flag, "").unwrap();
    initialize(&root);
    thread::sleep(Duration::from_millis(1000));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    fs::remove_file(flag).unwrap();
    for _ in 0..100 {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut data = [0; 11];
            stream.read_exact(&mut data).unwrap();
            assert_eq!(&data, b"queue-pump\n");
            stream.write_all(br#"{"protocol":1,"ok":true}"#).unwrap();
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("queue timer did not resume");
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
                .rows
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
    let key = LIST.lock().unwrap().rows[3]["key"].to_string();
    submit(&format!("cancel\n{key}"));
    pump(&root);
    assert_eq!(LIST.lock().unwrap().rows[0]["state"], "checking");
    task::begin("game");
    for _ in 0..100 {
        pump(&root);
        if LIST.lock().unwrap().rows[0]["state"] == "waiting" {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    pump(&root);
    let maintenance = LIST.lock().unwrap().rows.clone();
    assert_eq!(maintenance[0]["state"], "waiting");
    assert_eq!(maintenance[1]["state"], "queued");
    assert!(!client.join("ids").exists());
    task::clear();
    until(4);
    let pending = LIST.lock().unwrap().rows.clone();
    assert!(
        pending[..3].iter().all(|v| v["state"] == "waiting"),
        "{}",
        snapshot()
    );
    assert!(action(&root, &format!("approve\n{}\nwrong", pending[0]["key"])).is_err());
    for row in &pending[..3] {
        submit(&format!("approve\n{}\n{}", row["key"], row["approval"]))
    }
    let blocker = root.join(".workshop-tasks.tmp");
    fs::create_dir(&blocker).unwrap();
    pump(&root);
    assert_eq!(error(), Fault::Write.message());
    assert!(super::info(&root).contains(Fault::Write.message()));
    assert_eq!(LIST.lock().unwrap().rows[0]["state"], "ready");
    assert!(action(&root, "clear").is_err());
    assert!(!client.join("ids").exists());
    fs::remove_dir(&blocker).unwrap();
    pump(&root);
    assert_eq!(error(), "");
    let recovered = read_queue(&root).unwrap();
    assert_eq!(recovered[0]["state"], "failed");
    assert_eq!(recovered[1]["state"], "queued");
    fs::create_dir(&blocker).unwrap();
    for _ in 0..200 {
        pump(&root);
        if !error().is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(error(), Fault::Write.message());
    assert_eq!(LIST.lock().unwrap().rows[0]["state"], "done");
    // On restart this intent is reported as interrupted, never auto-replayed.
    assert_eq!(read_queue(&root).unwrap()[0]["state"], "failed");
    assert_eq!(fs::read_to_string(client.join("ids")).unwrap(), "123\n");
    fs::remove_dir(&blocker).unwrap();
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
    until(1);
    let retry = LIST.lock().unwrap().rows[0].clone();
    submit(&format!("approve\n{}\n{}", retry["key"], retry["approval"]));
    until(1);
    let failed = parse(&super::info(&root)).unwrap();
    assert_eq!(failed["job"]["stage"], "failed");
    assert_eq!(failed["job"]["taskKey"], retry["key"]);
    assert!(action(&root, "clear\nold-key").is_err());
    assert_eq!(read_queue(&root).unwrap().len(), 1);
    submit(&format!("clear\n{}", retry["key"]));
    let cleared = parse(&super::info(&root)).unwrap();
    assert!(cleared["job"].is_null() && cleared["tasks"].is_empty());
    submit("submit\nupdate\n123,777");
    until(2);
    let rows = LIST.lock().unwrap().rows.clone();
    for row in &rows {
        submit(&format!("approve\n{}\n{}", row["key"], row["approval"]))
    }
    // A room starts between submission and launch. Hold its real lock
    // through more than one pump, then let both updates continue.
    let room_guard = steam_guard(&root, false).unwrap().unwrap();
    pump(&root);
    pump(&root);
    assert!(LIST
        .lock()
        .unwrap()
        .rows
        .iter()
        .all(|r| r["state"] == "blocked"));
    assert_eq!(
        fs::read_to_string(client.join("ids")).unwrap(),
        "123\n666\n777\n666\n"
    );
    drop(room_guard);
    pump(&root);
    assert_eq!(LIST.lock().unwrap().rows[0]["state"], "queued");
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
        "123\n666\n777\n666\n123\n777\n"
    );
    fs::remove_dir_all(root).unwrap()
}

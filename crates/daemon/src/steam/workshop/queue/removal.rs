//! One durable task per confirmed selection. The dispatcher processes one
//! item per tick, leaving room for cancellation and room edits between items.
use super::*;
use std::os::unix::fs::MetadataExt;

const LIMIT: usize = 256;
const STALE: &str = "模组库或本地版本已变化，请刷新后重新确认";
const IN_USE: &str = "已有房间引用该模组";
const RESERVED: &str = "模组已被其他任务占用";

pub(super) fn pending(row: &J) -> impl Iterator<Item = &str> {
    row["entries"]
        .members()
        .filter(|e| e["state"] == "pending")
        .filter_map(|e| e["id"].as_str())
}

// Charge a batch by the number of targets, not just its single queue row.
pub(super) fn workload(rows: &[J]) -> usize {
    rows.iter()
        .filter(|r| active(r))
        .map(|r| {
            if r["mode"] == "remove" {
                r["entries"].len()
            } else {
                1
            }
        })
        .sum()
}

fn valid_manifest(value: &str) -> bool {
    value.is_empty() || (value.len() <= 20 && digits_only(value))
}

// Bind the confirmation to this local publication, including old or broken
// items with no manifest. Reinstalling the same version replaces the directory.
fn identity(root: &Path, id: &str, manifest: &str) -> R<String> {
    let dir = library(root);
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(IO);
    }
    let path = dir.join(id);
    let meta = fs::symlink_metadata(&path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            STALE
        } else {
            IO
        }
    })?;
    if !meta.is_dir() || installed_manifest(&path, id) != manifest {
        return Err(STALE);
    }
    Ok(format!(
        "{}:{}:{}:{}",
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec()
    ))
}

fn prepare(root: &Path, rows: &[J], targets: &str, used: &BTreeSet<String>) -> R<J> {
    let mut ids = BTreeSet::new();
    let mut entries = Vec::new();
    let count = targets.split(',').count();
    if count + workload(rows) > LIMIT {
        return Err("同时最多排队 256 个模组");
    }
    for pair in targets.split(',') {
        let (id, manifest) = pair.split_once(':').ok_or("移除请求缺少模组版本")?;
        if !valid(id) || !valid_manifest(manifest) || !ids.insert(id) {
            return Err("模组编号或版本无效，或含重复项");
        }
        if used.contains(id) {
            return Err(IN_USE);
        }
        if rows.iter().any(|r| reserves(r, id)) {
            return Err(RESERVED);
        }
        let stamp = identity(root, id, manifest)?;
        let text = summary_text(&library(root).join(id));
        let name = text
            .split('\t')
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect::<String>();
        entries.push(object!{id:id,manifest:manifest,name:name,identity:stamp,state:"pending",message:"等待移除"});
    }
    let key = format!(
        "{:x}-remove",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    if rows.iter().any(|r| r["key"] == key.as_str()) {
        return Err("任务编号冲突，请重新提交");
    }
    let id = entries.first().ok_or("请选择模组")?["id"].clone();
    Ok(
        object! {key:key,id:id,mode:"remove",state:"queued",entries:entries,
        message:format!("等待移除 {count} 个模组"),created:now(),changed:now()},
    )
}

pub fn submit_removal(root: &Path, targets: &str, used: &BTreeSet<String>) -> R<String> {
    let mut queue = LIST.lock().unwrap();
    queue.reconcile(root)?;
    let row = prepare(root, &queue.rows, targets, used)?;
    let key = row["key"].clone();
    let mut next = queue.rows.clone();
    next.push(row);
    // Acknowledge only after the entire batch is durable. Do not depend on
    // another full inventory read to report whether this write succeeded.
    queue.persist(root, Some(next))?;
    Ok(object! {protocol:1,accepted:true,key:key}.dump())
}

fn finish_item(entry: &mut J, state: &str, message: &str) {
    entry["state"] = state.into();
    entry["message"] = message.into();
    entry.remove("identity");
}

fn summarize(row: &mut J, end: Option<&str>) {
    let count = |state: &str| {
        row["entries"]
            .members()
            .filter(|e| e["state"] == state)
            .count()
    };
    let (done, skipped, failed, left) = (
        count("done"),
        count("skipped"),
        count("failed"),
        count("pending"),
    );
    let n = row["entries"].len();
    let state = end.unwrap_or(if left > 0 {
        "queued"
    } else if failed > 0 {
        "failed"
    } else {
        "done"
    });
    let mut msg = format!("已移除 {done} / {n}");
    for (label, amount) in [
        ("待处理", left),
        ("跳过", skipped),
        ("失败", failed),
        ("取消", count("cancelled")),
    ] {
        if amount > 0 {
            msg.push_str(&format!(" · {label} {amount}"))
        }
    }
    status(row, state, &msg);
}

fn stop_remaining(row: &mut J, state: &str, message: &str) {
    for item in row["entries"]
        .members_mut()
        .filter(|e| e["state"] == "pending")
    {
        finish_item(item, state, message)
    }
    summarize(row, Some(state))
}

pub(super) fn cancel(row: &mut J) {
    stop_remaining(row, "cancelled", "已取消，未移除")
}

pub(super) fn recover(row: &mut J) -> R<()> {
    let entries = &row["entries"];
    if !entries.is_array()
        || entries.is_empty()
        || entries.len() > LIMIT
        || entries[0]["id"] != row["id"]
    {
        return Err(IO);
    }
    let mut ids = BTreeSet::new();
    for item in entries.members() {
        let id = item["id"].as_str().ok_or(IO)?;
        if !valid(id)
            || !ids.insert(id)
            || !valid_manifest(item["manifest"].as_str().ok_or(IO)?)
            || !matches!(
                item["state"].as_str(),
                Some("pending" | "done" | "skipped" | "failed" | "cancelled")
            )
        {
            return Err(IO);
        }
    }
    // Closing a browser does not restart the daemon. After an actual crash
    // the last rename may have committed before its receipt. Never replay it.
    if active(row) {
        stop_remaining(row, "failed", "服务曾中断，请核对模组库后再决定是否重试")
    } else if pending(row).next().is_some() {
        return Err(IO);
    }
    Ok(())
}

fn execute(root: &Path, rows: &[J], index: usize, target: &J) -> R<()> {
    let id = target["id"].as_str().ok_or(IO)?;
    let manifest = target["manifest"].as_str().ok_or(IO)?;
    if !valid(id) || !valid_manifest(manifest) {
        return Err(IO);
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, r)| i != index && reserves(r, id))
    {
        return Err(RESERVED);
    }
    if crate::rooms::workshop_references(root)?.contains(id) {
        return Err(IN_USE);
    }
    if identity(root, id, manifest)? != target["identity"].as_str().ok_or(IO)? {
        return Err(STALE);
    }
    if stopping() {
        return Err("应用正在停用，未移除");
    }
    remove_from_library(root, id)
}

pub(super) fn step(queue: &mut Queue, root: &Path, index: usize) -> R<()> {
    let Some(pos) = queue.rows[index]["entries"]
        .members()
        .position(|e| e["state"] == "pending")
    else {
        return Err(IO);
    };
    // Steam maintenance requires the exclusive lock. Do not consume a work
    // item or fail a batch merely because a maintenance task won this race.
    let result = match steam_guard(root, false) {
        Ok(None) => return Ok(()),
        Ok(Some(_guard)) => execute(root, &queue.rows, index, &queue.rows[index]["entries"][pos]),
        Err(reason) => Err(reason),
    };
    let row = &mut queue.rows[index];
    let entry = &mut row["entries"][pos];
    match result {
        Ok(()) => finish_item(entry, "done", "已从模组库移除"),
        Err(reason @ (STALE | IN_USE | RESERVED)) => finish_item(entry, "skipped", reason),
        Err(reason) => finish_item(entry, "failed", reason),
    }
    summarize(row, None);
    trim(&mut queue.rows);
    queue.persist(root, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(case: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("remove-{case}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for id in ["1", "2", "3", "4", "5"] {
            let item = library(&root).join(id);
            fs::create_dir_all(item.join("steamapps/workshop")).unwrap();
            fs::write(item.join("summary.tsv"), format!("Name {id}\tmore")).unwrap();
            if id != "5" {
                fs::write(
                    item.join(ACF),
                    format!(r#""WorkshopItemsInstalled" {{ "{id}" {{ "manifest" "42" }} }}"#),
                )
                .unwrap();
            }
        }
        root
    }

    #[test]
    fn validates_entire_selection_and_reserves_only_pending_items() {
        let root = fixture("validation");
        let used = BTreeSet::from([String::from("3")]);
        let waiting = object! {mode:"add",state:"waiting",id:"8",dependencies:[{id:"4"}]};
        for input in [
            "",
            "1",
            "1:42,1:42",
            "1:42,2:11",
            "1:42,3:42",
            "1:42,4:42",
            "../:",
            "2:x",
            "5:42",
            "2:42,",
        ] {
            assert!(
                prepare(&root, std::slice::from_ref(&waiting), input, &used).is_err(),
                "{input}"
            );
        }
        std::os::unix::fs::symlink(library(&root).join("1"), library(&root).join("7")).unwrap();
        assert!(prepare(&root, &[], "7:", &used).is_err());
        let mut job = prepare(&root, &[], "1:42,2:42,5:", &used).unwrap();
        assert_eq!(workload(std::slice::from_ref(&job)), 3);
        assert_eq!(summary(&job)["entries"][0]["name"], "Name 1");
        assert!(!summary(&job).dump().contains("identity"));
        assert!(prepare(&root, std::slice::from_ref(&job), "2:42", &used).is_err());
        finish_item(&mut job["entries"][0], "done", "ok");
        assert!(!reserves(&job, "1"));
        assert!(reserves(&job, "2"));
        assert_eq!(summary(&job)["reservedIds"].len(), 2);
        cancel(&mut job);
        assert_eq!(job["entries"][0]["state"], "done");
        assert_eq!(job["entries"][1]["state"], "cancelled");
        assert!(!reserves(&job, "2"));
        assert!(library(&root).join("1").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rechecks_each_item_and_never_replays_a_partial_batch() {
        // Isolate the runtime marker and global Steam job from other tests.
        if std::env::var_os("DST_TEST_REMOVAL").is_none() {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact","steam::workshop::queue::removal::tests::rechecks_each_item_and_never_replays_a_partial_batch","--nocapture"])
                .env("TRIM_APPDEST","/tmp/workshop-removal-runtime")
                .env("DST_TEST_REMOVAL","1").status().unwrap();
            assert!(status.success());
            return;
        }
        let root = fixture("tick");
        let items = library(&root);
        let mut queue = Queue::default();
        let job = prepare(&root, &[], "1:42,2:42,3:42,4:42,5:", &BTreeSet::new()).unwrap();
        queue.persist(&root, Some(vec![job])).unwrap();
        let guard = steam_guard(&root, true).unwrap().unwrap();
        queue.tick(&root).unwrap();
        assert_eq!(pending(&queue.rows[0]).count(), 5);
        drop(guard);
        queue.tick(&root).unwrap();
        assert!(!items.join("1").exists());
        let recovered = read_queue(&root).unwrap();
        assert_eq!(recovered[0]["state"], "failed");
        assert_eq!(recovered[0]["entries"][0]["state"], "done");
        assert_eq!(recovered[0]["entries"][1]["state"], "failed");
        assert_eq!(pending(&recovered[0]).count(), 0);
        // The original live dispatcher must preserve a newly referenced mod,
        // a replacement of the same version, and a manifest changed in place.
        let config = root.join("rooms/room-001/config");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join(".mods-Caves"), "2").unwrap();
        fs::rename(items.join("3"), items.join("old")).unwrap();
        fs::create_dir_all(items.join("3/steamapps/workshop")).unwrap();
        fs::copy(items.join("old").join(ACF), items.join("3").join(ACF)).unwrap();
        fs::write(
            items.join("4").join(ACF),
            r#""WorkshopItemsInstalled" { "4" { "manifest" "43" } }"#,
        )
        .unwrap();
        for _ in 0..4 {
            queue.tick(&root).unwrap();
        }
        let completed = read_queue(&root).unwrap();
        let entries = &completed[0]["entries"];
        assert_eq!(completed[0]["state"], "done");
        assert_eq!(entries[1]["message"], IN_USE);
        for i in 1..=3 {
            assert_eq!(entries[i]["state"], "skipped");
            assert!(items.join((i + 1).to_string()).exists());
        }
        assert_eq!(entries[4]["state"], "done");
        assert!(!items.join("5").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

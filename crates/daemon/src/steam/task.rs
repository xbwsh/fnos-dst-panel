//! The shared filesystem lock permits exactly one worker. Match cancellation
//! against the displayed run, including across tabs and daemon restarts.
use super::*;
use std::sync::Mutex;

#[derive(PartialEq, Clone, Copy)]
enum Stage {
    Active,
    Cancelling,
    Finishing,
}
struct Run {
    id: String,
    stage: Stage,
}
static CURRENT: Mutex<Option<Run>> = Mutex::new(None);

pub(super) fn begin(kind: &str) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let id = format!("{kind}-{stamp:x}-{:x}", std::process::id());
    *CURRENT.lock().unwrap() = Some(Run {
        id,
        stage: Stage::Active,
    });
}
pub(super) fn clear() {
    *CURRENT.lock().unwrap() = None;
}
pub(super) fn cancelled() -> bool {
    CURRENT
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|r| r.stage == Stage::Cancelling)
}
// A cancel and the transition into publication must be mutually exclusive.
pub(super) fn seal() -> bool {
    if let Some(run) = CURRENT.lock().unwrap().as_mut() {
        if run.stage == Stage::Cancelling {
            return false;
        }
        run.stage = Stage::Finishing;
    }
    true
}
pub fn cancel(id: &str) -> String {
    let mut cur = CURRENT.lock().unwrap();
    let Some(run) = cur.as_mut().filter(|r| r.id == id) else {
        return reject("任务已结束或更换，未取消其他任务");
    };
    if run.stage == Stage::Finishing {
        return reject("正在完成版本切换或收尾，已无法取消");
    }
    run.stage = Stage::Cancelling;
    r#"{"protocol":1,"accepted":true}"#.into()
}
pub(super) fn info() -> String {
    let cur = CURRENT.lock().unwrap();
    let Some(r) = cur.as_ref() else {
        return "null".into();
    };
    format!(
        r#"{{"id":{},"cancelling":{},"canCancel":{}}}"#,
        quote(&r.id),
        r.stage == Stage::Cancelling,
        r.stage == Stage::Active
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_boundary() {
        begin("game");
        let id = CURRENT.lock().unwrap().as_ref().unwrap().id.clone();
        assert!(cancel("stale").contains("false"));
        assert!(!cancelled());
        assert!(cancel(&id).contains("true"));
        assert!(cancel(&id).contains("true"));
        assert!(!seal());
        clear();
        begin("steam");
        let id = CURRENT.lock().unwrap().as_ref().unwrap().id.clone();
        assert!(seal());
        assert!(cancel(&id).contains("false"));
        assert!(!cancelled());
        clear();
    }
}

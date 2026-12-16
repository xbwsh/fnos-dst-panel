//! Match cancellation against the displayed run, including across tabs and
//! daemon restarts. Each owner guards its run and publication with one mutex.
use super::*;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

#[derive(PartialEq, Clone, Copy)]
enum Stage {
    Active,
    Cancelling,
    Finishing,
}
pub(super) struct Run {
    id: String,
    stage: Stage,
}
static CURRENT: Mutex<Option<Run>> = Mutex::new(None);

impl Run {
    pub(super) fn new(kind: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        Self {
            id: format!("{kind}-{stamp:x}-{:x}-{serial:x}", std::process::id()),
            stage: Stage::Active,
        }
    }
    pub(super) fn cancelled(&self) -> bool {
        self.stage == Stage::Cancelling
    }
    pub(super) fn seal(&mut self) -> bool {
        if self.cancelled() {
            return false;
        }
        self.stage = Stage::Finishing;
        true
    }
    pub(super) fn cancel(&mut self, id: &str) -> Result<(), &'static str> {
        if self.id != id {
            return Err("任务已结束或更换，未取消其他任务");
        }
        if self.stage == Stage::Finishing {
            return Err("正在完成版本切换或收尾，已无法取消");
        }
        self.stage = Stage::Cancelling;
        Ok(())
    }
    pub(super) fn info(&self) -> String {
        format!(
            r#"{{"id":{},"cancelling":{},"canCancel":{}}}"#,
            quote(&self.id),
            self.cancelled(),
            self.stage == Stage::Active
        )
    }
}

pub(super) fn begin(kind: &str) {
    *CURRENT.lock().unwrap() = Some(Run::new(kind));
}
pub(super) fn clear() {
    *CURRENT.lock().unwrap() = None;
}
pub(super) fn cancelled() -> bool {
    CURRENT.lock().unwrap().as_ref().is_some_and(Run::cancelled)
}
// A cancel and the transition into publication must be mutually exclusive.
pub(super) fn seal() -> bool {
    CURRENT.lock().unwrap().as_mut().is_none_or(Run::seal)
}
pub fn cancel(id: &str) -> String {
    let mut cur = CURRENT.lock().unwrap();
    let Some(run) = cur.as_mut() else {
        return reject("任务已结束或更换，未取消其他任务");
    };
    if let Err(reason) = run.cancel(id) {
        return reject(reason);
    }
    r#"{"protocol":1,"accepted":true}"#.into()
}
pub(super) fn info() -> String {
    CURRENT
        .lock()
        .unwrap()
        .as_ref()
        .map_or_else(|| "null".into(), Run::info)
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

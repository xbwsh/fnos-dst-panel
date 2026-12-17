//! The master owns the cluster. A cave is a removable child of the same
//! worker; no second worker may rebuild the shared JIT tree or release its lock.
use super::*;

#[derive(Default)]
pub(super) struct Cave {
    pub phase: &'static str,
    pub wanted: bool,
    pub retries: usize,
    pub retry_at: Option<Instant>,
    pub error: String,
    pub fallback: String,
    started: Option<Instant>,
    force: bool,
}
impl Cave {
    pub fn new(wanted: bool) -> Self {
        Self {
            phase: if wanted { "starting" } else { "" },
            wanted,
            ..Self::default()
        }
    }
    pub fn changing(&self) -> bool {
        !matches!(self.phase, "" | "failed" | "running")
    }
}
pub(super) fn command(state: &mut State, op: &str) -> Result<()> {
    if state.phase != "running" || !state.command.is_empty() || !state.has_caves {
        return Err("请先启动地面并启用洞穴配置");
    }
    let master_ready = state.monitor.ready("Master");
    let cave = &mut state.cave;
    match op {
        "start-caves" if master_ready && matches!(cave.phase, "" | "failed") => {
            *cave = Cave::new(true);
        }
        "restart-caves" if master_ready && cave.phase == "running" => {
            cave.phase = "restarting";
            cave.wanted = true;
            cave.retries = 0;
            cave.error.clear();
            cave.fallback.clear();
        }
        "stop-caves"
            if matches!(
                cave.phase,
                "running" | "starting" | "restarting" | "backoff"
            ) =>
        {
            cave.wanted = false;
            cave.phase = "stopping";
            cave.retry_at = None;
        }
        "force-caves" if cave.phase == "timeout" => {
            cave.wanted = false;
            cave.force = true;
            cave.phase = "stopping";
        }
        _ => return Err("请核对地面和洞穴当前状态后重试"),
    }
    state.changed();
    Ok(())
}

fn prepare_caves(plan: &Plan, vanilla: bool) -> ActionResult<Plan> {
    let base = &plan.root;
    let cfg = room(&base.join("rooms"), plan.id).join("config");
    let ids = mods::list(&cfg, "Caves")?;
    mods::check(&cfg, "Caves", &ids)?;
    let jit2 = !vanilla && plan.module.is_some() && !plan.star;
    mods::validate(base, "Caves", &ids, jit2)?;
    stage_shard(base, plan.id, "Caves", &ids)?;
    let mut launch = plan.clone();
    if vanilla {
        launch.bin = base.join("installs/vanilla/bin64");
        launch.compat = None;
        launch.module = None;
    } else if jit2 {
        stage_jit_shard(
            &cfg,
            &room(&base.join("worlds"), plan.id),
            &runtime_dir(base, plan.id),
            "Caves",
        )?;
    }
    Ok(launch)
}

// An intentionally stopped cave must never be resurrected by a pending timer.
fn fail(plan: &Plan, s: &Session, reason: String, early: bool) {
    let mut state = s.lock().unwrap();
    if !state.command.is_empty() || !state.cave.wanted {
        return;
    }
    state.changed();
    let cave = &mut state.cave;
    cave.error = reason.clone();
    if cave
        .started
        .take()
        .is_some_and(|t| t.elapsed() >= Duration::from_secs(600))
    {
        cave.retries = 0;
    }
    let outcome =
        if early && plan.module.is_some() && plan.allow_fallback && cave.fallback.is_empty() {
            cave.fallback = reason.clone();
            cave.phase = "starting";
            "仅洞穴尝试一次原版 Lua".into()
        } else if let Some(wait) = delay(cave.retries).filter(|_| plan.auto) {
            cave.retries += 1;
            cave.retry_at = Some(Instant::now() + wait);
            cave.phase = "backoff";
            format!(
                "{} 秒后重试洞穴（第 {}/3 次）",
                wait.as_secs(),
                cave.retries
            )
        } else {
            cave.phase = "failed";
            cave.wanted = false;
            if plan.auto {
                "已达到洞穴重试上限".into()
            } else {
                "洞穴自动恢复未开启".into()
            }
        };
    drop(state);
    alert(
        s,
        "Caves",
        "error",
        &format!("{reason}，{outcome}。地面继续运行"),
    );
}

pub(super) fn exited(plan: &Plan, s: &Session, code: std::process::ExitStatus) {
    let mut state = s.lock().unwrap();
    state.monitor.detach_caves();
    state.changed();
    let cave = &mut state.cave;
    let elapsed = cave.started.map(|t| t.elapsed()).unwrap_or_default();
    if matches!(cave.phase, "stopping" | "restarting" | "timeout") {
        let restart = cave.wanted && code.success();
        if !code.success() && !cave.force {
            *cave = Cave::default();
            cave.phase = "failed";
            cave.error = format!("洞穴停止异常，{code}，请检查存档");
            let reason = cave.error.clone();
            drop(state);
            alert(s, "Caves", "error", &reason);
        } else {
            *cave = Cave::new(restart);
        }
        return;
    }
    drop(state);
    fail(
        plan,
        s,
        format!("洞穴运行 {} 秒后意外退出，{code}", elapsed.as_secs()),
        elapsed < Duration::from_secs(90),
    );
}

// Called by the one process owner only, after reaping the previous child.
pub(super) fn tick(
    plan: &Plan,
    s: &Session,
    children: &mut Vec<(&'static str, Child)>,
    closing: &mut Shutdown,
    cave_since: &mut Option<Instant>,
    initial: bool,
) {
    if let Some((_, child)) = children.iter_mut().find(|(name, _)| *name == "Caves") {
        let mut state = s.lock().unwrap();
        if !matches!(state.cave.phase, "restarting" | "stopping" | "timeout") {
            return;
        }
        if state.cave.force {
            drop(state);
            let _ = child.kill();
            return;
        }
        let since = cave_since.get_or_insert_with(Instant::now);
        let timeout = since.elapsed() >= Duration::from_secs(30) && state.cave.phase != "timeout";
        if timeout {
            state.cave.phase = "timeout";
            state.changed();
        }
        drop(state);
        if timeout {
            alert(
                s,
                "Caves",
                "warning",
                "洞穴保存退出已超过 30 秒，请检查日志。强制停止可能丢失进度",
            );
        }
        // Share the request with a concurrent whole-room stop. Never send a
        // second shutdown to a process whose first one was accepted.
        closing
            .requests
            .entry("Caves")
            .or_default()
            .send(s, "Caves", child.stdin.as_mut());
        return;
    }
    *cave_since = None;
    closing.requests.remove("Caves");
    let mut state = s.lock().unwrap();
    if state.cave.phase == "stopping" {
        state.cave = Cave::default();
        state.changed();
        drop(state);
        log(s, "Caves 已取消启动或自动重试".into());
        return;
    }
    if state.cave.phase == "backoff" && state.cave.retry_at.is_some_and(|t| Instant::now() >= t) {
        state.cave.retry_at = None;
        state.cave.phase = "starting";
        state.changed();
    }
    if state.cave.phase != "starting" || !state.cave.wanted || !state.command.is_empty() {
        return;
    }
    let vanilla = !state.cave.fallback.is_empty();
    drop(state);
    // Never wait for the archive lock holding State (backup locks in reverse order).
    if !initial && super::super::archive::busy(plan.id) {
        return;
    }
    let prepared = if initial {
        Ok(plan.clone())
    } else {
        prepare_caves(plan, vanilla)
    };
    let job = match prepared {
        Ok(p) => p,
        Err(e) => {
            fail(plan, s, format!("洞穴启动检查失败，{e}"), false);
            return;
        }
    };
    let mut state = s.lock().unwrap();
    if !state.cave.wanted || !state.command.is_empty() || stopping() {
        return;
    }
    state.monitor.attach_caves();
    state.cave.started = Some(Instant::now());
    state.changed();
    drop(state);
    match launch(&job, s, "Caves") {
        Ok(child) => {
            let mut state = s.lock().unwrap();
            if state.cave.phase == "starting" {
                state.cave.phase = "running";
            }
            drop(state);
            log(s, format!("Caves 进程已启动，PID {}", child.id()));
            children.push(("Caves", child));
        }
        Err(e) => {
            s.lock().unwrap().monitor.detach_caves();
            fail(plan, s, format!("洞穴启动失败，{e}"), true);
        }
    }
}

#[derive(Default)]
pub(super) struct Health {
    warned: [bool; 2],
}
impl Health {
    pub fn check(&mut self, s: &Session) {
        for (i, name) in ["Master", "Caves"].into_iter().enumerate() {
            let mut state = s.lock().unwrap();
            let phase = if i == 0 {
                state.master_phase()
            } else {
                state.cave_phase()
            };
            let missing_console = phase == "running" && state.monitor.no_console(name);
            if phase == "unconfirmed" || missing_console {
                if self.warned[i] {
                    continue;
                }
                self.warned[i] = true;
                drop(state);
                alert(
                    s,
                    name,
                    "warning",
                    if missing_console {
                        "已从日志确认启动，但两分钟内未收到控制台就绪回报，请检查采样诊断"
                    } else {
                        "启动长时间未确认或控制台响应中断，请检查日志和采样诊断。进程仍在，不自动停服"
                    },
                );
            } else if phase == "running" {
                let recovered = i == 1 && !state.cave.error.is_empty();
                if recovered {
                    state.cave.error.clear();
                }
                drop(state);
                if recovered || self.warned[i] {
                    log(s, format!("{name} 已恢复就绪"));
                }
                self.warned[i] = false;
            } else {
                self.warned[i] = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xuaner_works_with_starvejit_on_both_worlds_and_late_cave_start() {
        let base = std::env::temp_dir().join(generation().unwrap());
        let root = base.join("rooms");
        let bin = base.join("installs/vanilla/bin64");
        let item = base.join("workshop/3014076942/steamapps/workshop");
        let content = item.join("content/322330/3014076942");
        private_dir(&bin).unwrap();
        private_dir(&content).unwrap();
        write(
            bin.join("dontstarve_dedicated_server_nullrenderer_x64"),
            "fixture",
        )
        .unwrap();
        write(content.join("modinfo.lua"), "name='Test'").unwrap();
        write(
            item.join("appworkshop_322330.acf"),
            r#""WorkshopItemsInstalled" { "3014076942" { "manifest" "77" } }"#,
        )
        .unwrap();
        let cfg = room(&root, 1).join("config");
        let save = |engine: &str| {
            let target = if cfg.exists() {
                format!("1\n{}", read(cfg.join(".revision")).unwrap())
            } else {
                "0\n".into()
            };
            handle(&root,Some(&format!(
                "modset\n3014076942\n3014076942\n{engine}{target}\nTest\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nset\ntoken"
            )))
        };
        for engine in ["", "starvejit\n", "starvejit-strict\n"] {
            save(engine).unwrap();
            let plan = prepare(&root, 1).unwrap();
            assert_eq!(plan.star, !engine.is_empty());
            assert_eq!(plan.allow_fallback, engine != "starvejit-strict\n");
            for shard in ["Master", "Caves"] {
                let path = base
                    .join("worlds/room-001")
                    .join(shard)
                    .join("modoverrides.lua");
                assert!(fs::read_to_string(path)
                    .unwrap()
                    .contains("workshop-3014076942"));
            }
        }
        for engine in ["jit\n", "strict\n"] {
            assert!(save(engine).unwrap_err().contains("JIT2"));
            assert!(starvejit(&cfg));
        }
        let mut plan = prepare_for(&root, 1, false).unwrap();
        plan.module = Some(base.join("starvejit/engine"));
        assert!(prepare_caves(&plan, false).unwrap().star);
        assert!(prepare_caves(&plan, true).unwrap().module.is_none());
        // Reject an old or externally modified JIT2 config at launch, too.
        fs::write(cfg.join(".jit"), "1").unwrap();
        plan.star = false;
        assert!(prepare_caves(&plan, false).err().unwrap().contains("JIT2"));
        assert!(prepare(&root, 1).err().unwrap().contains("JIT2"));
        fs::remove_dir_all(base).unwrap();
    }

    fn fixture() -> (Session, Plan) {
        let s = Session::default();
        let mut state = s.lock().unwrap();
        state.phase = "running";
        state.has_caves = true;
        state.monitor = monitor::Monitor::new(false);
        state.monitor.consume(
            "Master",
            "[00:00:01]: Server registered via geo DNS in test",
        );
        state.cave = Cave::new(true);
        drop(state);
        let plan = Plan {
            root: "unused".into(),
            bin: "unused".into(),
            id: 1,
            caves: true,
            configured: true,
            auto: true,
            star: false,
            module: None,
            compat: None,
            allow_fallback: true,
            secrets: vec![],
        };
        (s, plan)
    }

    #[test]
    fn fallback_and_cave_retry_budget_never_replace_master() {
        let (s, mut plan) = fixture();
        plan.module = Some("test".into());
        fail(&plan, &s, "JIT".into(), true);
        {
            let state = s.lock().unwrap();
            assert_eq!(state.cave.fallback, "JIT");
            assert!(state.fallback_reason.is_none());
            assert_eq!(state.cave.retries, 0);
        }
        for i in 1..=3 {
            fail(&plan, &s, "bad".into(), true);
            let state = s.lock().unwrap();
            assert_eq!(state.cave.retries, i);
            assert_eq!(state.cave.phase, "backoff");
            assert!(state.cave.retry_at.is_some());
            assert_eq!(state.retries, 0);
        }
        fail(&plan, &s, "limit".into(), false);
        let mut state = s.lock().unwrap();
        assert_eq!(state.cave.phase, "failed");
        assert_eq!(state.master_phase(), "running");
        assert_eq!(state.reported(), "running");
        assert!(!state.cave.wanted);
        command(&mut state, "start-caves").unwrap();
        assert!(state.cave.fallback.is_empty());
        assert_eq!(state.cave.retries, 0);
    }

    #[test]
    fn transitions_require_a_healthy_master_and_force_requires_timeout() {
        let (s, plan) = fixture();
        let mut state = s.lock().unwrap();
        assert!(command(&mut state, "force-caves").is_err());
        state.cave.phase = "timeout";
        command(&mut state, "force-caves").unwrap();
        assert!(state.cave.force && !state.cave.wanted);
        state.cave = Cave::default();
        state.monitor = monitor::Monitor::new(false);
        assert!(command(&mut state, "start-caves").is_err());
        state.monitor.consume(
            "Master",
            "[00:00:01]: Server registered via geo DNS in test",
        );
        command(&mut state, "start-caves").unwrap();
        let epoch = state.run_id;
        command(&mut state, "stop-caves").unwrap();
        assert_ne!(state.run_id, epoch);
        assert!(state.cave.changing());
        assert!(!state.can_rewind());
        drop(state);
        fail(&plan, &s, "delayed crash".into(), false);
        assert!(!s.lock().unwrap().cave.wanted);
    }

    #[test]
    fn manual_recovery_mode_and_retry_reset_after_stable_run() {
        let (s, mut plan) = fixture();
        plan.auto = false;
        fail(&plan, &s, "failed".into(), false);
        let mut state = s.lock().unwrap();
        assert_eq!(state.cave.phase, "failed");
        assert!(state.cave.retry_at.is_none());
        assert_eq!(state.reported(), "running");
        command(&mut state, "start-caves").unwrap();
        state.cave.started = Some(Instant::now() - Duration::from_secs(605));
        state.cave.retries = 3;
        drop(state);
        plan.auto = true;
        fail(&plan, &s, "crash".into(), false);
        let state = s.lock().unwrap();
        assert_eq!(state.cave.retries, 1);
        assert_eq!(state.cave.phase, "backoff");
    }
}

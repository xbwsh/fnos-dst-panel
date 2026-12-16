use super::*;
use json::JsonValue as J;

fn setup() -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(generation().unwrap());
    let world = root.join("world");
    let base = root.join("backups");
    private_dir(&base).unwrap();
    private_dir(&world.join("Master/save")).unwrap();
    write(world.join("Master/save/shardindex"), "data").unwrap();
    (root, base, world)
}
fn schedule(base: &Path, key: &str) {
    let cfg = plan::load(base);
    plan::configure(base, &format!("{key}:{}", cfg["rev"]), false).unwrap();
}
fn entries(base: &Path, kind: &str) -> Vec<J> {
    fs::read_dir(base)
        .unwrap()
        .filter_map(|e| info(base, &e.unwrap().file_name().to_string_lossy()).ok())
        .filter(|v| v["kind"] == kind)
        .collect()
}
#[test]
fn schedules_have_independent_revisions_and_repair_is_explicit() {
    let (root, base, world) = setup();
    assert_eq!(plan::load(&base)["hours"], 0);
    private_dir(&root.join("config")).unwrap();
    write(root.join("config/.default-backup"), "1200").unwrap();
    let first = plan::load(&base);
    assert_eq!(first["hours"], 3);
    assert_eq!(first["keep"], 24);
    assert_eq!(first["next"], 12000);
    let update = format!("6:30:{}", first["rev"]);
    // Background timer updates cannot invalidate user edits.
    plan::run(&base, &world, || Ok(())).unwrap();
    plan::configure(&base, &update, false).unwrap();
    assert!(plan::configure(&base, &update, false).is_err());
    assert!(plan::configure(&base, "1:7", false).is_err());
    assert_eq!(plan::load(&base)["keep"], 30);
    let file = base.join("schedule.json");
    for bad in [
        r#"{"hours":1,"keep":0,"next":0}"#,
        r#"{"hours":8,"keep":2,"next":0}"#,
        "{",
    ] {
        fs::write(&file, bad).unwrap();
        let cfg = plan::load(&base);
        assert_eq!(cfg["repairable"], true);
        assert!(cfg.has_key("error") && !plan::due(&cfg));
        assert!(plan::run(&base, &world, || Ok(())).is_err());
        let msg = format!("1:7:{}", cfg["rev"]);
        assert!(plan::configure(&base, &msg, false).is_err());
        assert_eq!(read(file.clone()).unwrap(), bad);
        plan::configure(&base, &msg, true).unwrap();
        assert!(!plan::load(&base).has_key("error"));
        assert!(fs::read_dir(&base).unwrap().flatten().any(|e| e
            .path()
            .extension()
            .is_some_and(|x| x == "damaged")
            && read(e.path()).unwrap() == bad));
    }
    clear(&root).unwrap()
}

#[test]
fn scheduled_verifies_previous_and_never_prunes_on_invalid_shard() {
    let (root, base, world) = setup();
    schedule(&base, "1:1");
    let cave = world.join("Caves/save");
    private_dir(&cave).unwrap();
    write(cave.join("shardindex"), "cave").unwrap();
    let run = || plan::run(&base, &world, || Ok(()));
    run().unwrap();
    let previous = || base.join(plan::load(&base)["previous"].as_str().unwrap());
    let first = previous();
    assert!(run().unwrap().contains("跳过"));
    assert!(first.is_dir());
    let data = first.join("world.tar.gz");
    fs::write(&data, b"truncated").unwrap();
    assert!(check_old(&base, first.file_name().unwrap().to_str().unwrap()).is_err());
    assert!(run().unwrap().contains("完成"));
    let valid = previous();
    assert_ne!(valid, first);
    assert!(!first.is_dir());
    for shard in SHARDS {
        let index = world.join(shard).join("save/shardindex");
        fs::write(&index, "").unwrap();
        for _ in 0..2 {
            assert!(run().unwrap_err().contains("缺少有效索引"));
            assert_eq!(entries(&base, "scheduled").len(), 1);
            let cfg = plan::load(&base);
            assert_eq!(cfg["failed"], true);
            assert_eq!(
                cfg["next"].as_u64().unwrap() - cfg["last"].as_u64().unwrap(),
                300
            );
            assert!(valid.is_dir());
        }
        fs::write(&index, "fixed").unwrap();
    }
    fs::rename(&cave, root.join("hold")).unwrap();
    assert!(run().is_err());
    assert!(valid.is_dir());
    fs::rename(root.join("hold"), &cave).unwrap();
    run().unwrap();
    assert!(!valid.exists());
    clear(&root).unwrap()
}

#[test]
fn locks_and_per_kind_rotation() {
    let (root, base, world) = setup();
    schedule(&base, "1:1");
    let manual = publish(&base, &world, "manual", None, || Ok(())).unwrap();
    let old = publish(&base, &world, "scheduled", None, || Ok(())).unwrap();
    let dir = base.join(&old);
    retention::set_lock(&dir, true).unwrap();
    assert!(ensure_deletable(&base).is_err());
    assert!(retention::ensure_unlocked(&dir).is_err());
    for kind in ["protect", "rollback", "scheduled"] {
        for _ in 0..7 {
            create_kind(&base, &world, kind).unwrap();
        }
    }
    assert_eq!(entries(&base, "scheduled").len(), 2);
    assert_eq!(entries(&base, "protect").len(), 5);
    assert_eq!(entries(&base, "rollback").len(), 5);
    assert!(base.join(manual).is_dir());
    assert!(dir.is_dir());
    retention::set_lock(&dir, false).unwrap();
    ensure_deletable(&base).unwrap();
    create_kind(&base, &world, "scheduled").unwrap();
    assert_eq!(entries(&base, "scheduled").len(), 1);
    clear(&root).unwrap()
}

#[test]
fn resume_checks_replacement_and_lock_before_pruning() {
    let (root, base, world) = setup();
    schedule(&base, "1:7");
    let create = || publish(&base, &world, "scheduled", None, || Ok(())).unwrap();
    let first = create();
    let second = create();
    let fresh = create();
    let record = info(&base, &fresh).unwrap();
    retention::stage(&base, &record, &[first.clone(), second.clone()]).unwrap();
    let path = base.join(&fresh).join("world.tar.gz");
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, b"short").unwrap();
    assert!(retention::resume(&base).is_err());
    assert!(base.join(&first).is_dir());
    fs::write(&path, bytes).unwrap();
    retention::set_lock(&base.join(&second), true).unwrap();
    retention::resume(&base).unwrap();
    assert!(!base.join(first).exists());
    assert!(base.join(second).is_dir());
    assert!(base.join(fresh).is_dir());
    assert!(!retention::pending(&base));
    clear(&root).unwrap()
}

#[test]
fn recover_legacy_501_only_with_fresh_verified_replacement() {
    let (root, base, world) = setup();
    schedule(&base, "1:1");
    for i in 0..=MAX_BACKUPS {
        let key = format!("{i:032x}");
        let dir = base.join(&key);
        private_dir(&dir).unwrap();
        fs::write(dir.join("world.tar.gz"), "old").unwrap();
        let kind = if i <= 2 { "scheduled" } else { "manual" };
        fs::write(dir.join("info"), object! {id:key,kind:kind,at:i}.dump()).unwrap();
    }
    let locked = base.join(format!("{:032x}", 0));
    retention::set_lock(&locked, true).unwrap();
    assert!(plan::run(&base, &world, || Err("中断")).is_err());
    assert_eq!(entries(&base, "scheduled").len(), 3);
    plan::run(&base, &world, || Ok(())).unwrap();
    assert_eq!(entries(&base, "manual").len(), 498);
    assert_eq!(entries(&base, "scheduled").len(), 2);
    assert!(locked.is_dir());
    clear(&root).unwrap()
}

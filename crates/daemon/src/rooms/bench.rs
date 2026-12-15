//! Small opt-in NAS probes. Never run disk work on the daemon's request thread.
use super::*;
use std::{
    os::unix::fs::FileExt,
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
static BENCH: Mutex<(Option<Instant>, bool, Option<String>)> = Mutex::new((None, false, None));

fn cpu() -> u64 {
    let start = Instant::now();
    let mut n = 0u64;
    let mut x = std::hint::black_box(73u64);
    loop {
        for _ in 0..4096 {
            x = x.rotate_left(13).wrapping_mul(0x9e3779b97f4a7c15) ^ n;
        }
        std::hint::black_box(x);
        n += 4096;
        if start.elapsed() >= Duration::from_millis(250) {
            break;
        }
    }
    (n as f64 / start.elapsed().as_secs_f64() / 1e6) as u64
}
fn disk_test(base: &Path) -> io::Result<(u128, u128)> {
    let path = base.join(format!(".dst-bench-{}", std::process::id()));
    let f = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    fs::remove_file(path)?;
    let mut buf = [0u8; 4096];
    let mut rand = fs::File::open("/dev/urandom")?;
    let mut blocks = Vec::with_capacity(64);
    for _ in 0..64 {
        rand.read_exact(&mut buf)?;
        blocks.push(buf)
    }
    let t = Instant::now();
    for i in 0..64 {
        f.write_all_at(&blocks[i], ((37 * i) % 64 * 4096) as u64)?
    }
    f.sync_data()?;
    let write = t.elapsed().as_micros();
    let t = Instant::now();
    for i in 0..64 {
        f.read_exact_at(&mut buf, ((29 * i) % 64 * 4096) as u64)?
    }
    Ok((write, t.elapsed().as_micros()))
}
fn measure(base: &Path) -> String {
    let single = cpu();
    let count = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let threads: Vec<_> = (0..count)
        .filter_map(|_| thread::Builder::new().spawn(cpu).ok())
        .collect();
    let workers = threads.len();
    let multi: u64 = threads.into_iter().filter_map(|t| t.join().ok()).sum();
    let (write, read) = disk_test(base)
        .map(|(w, r)| (w.to_string(), r.to_string()))
        .unwrap_or(("null".into(), "null".into()));
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!(
        r#"{{"single":{single},"multi":{multi},"workers":{workers},"writeUs":{write},"readUs":{read},"at":{at}}}"#
    )
}
pub(super) fn start(base: &Path) -> Result<()> {
    let mut state = BENCH.lock().unwrap();
    if state.1 {
        return Err("正在测试，请稍候");
    }
    if state
        .0
        .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
    {
        return Err("一分钟内只能运行一次硬件测试");
    }
    let dir = base.to_owned();
    thread::Builder::new()
        .spawn(move || {
            let result = std::panic::catch_unwind(|| measure(&dir)).ok();
            let mut state = BENCH.lock().unwrap();
            state.1 = false;
            state.2 = result;
        })
        .map_err(|_| "无法创建测试线程")?;
    *state = (Some(Instant::now()), true, None);
    Ok(())
}
pub(super) fn status() -> String {
    let state = BENCH.lock().unwrap();
    let wait = state
        .0
        .map_or(0, |t| 60u64.saturating_sub(t.elapsed().as_secs()));
    format!(
        r#"{{"busy":{},"wait":{wait},"result":{}}}"#,
        state.1,
        state.2.as_deref().unwrap_or("null")
    )
}
#[test]
fn disk_probe_has_no_residue() {
    let base = std::env::temp_dir().join(generation().unwrap());
    private_dir(&base).unwrap();
    disk_test(&base).unwrap();
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    fs::remove_dir(base).unwrap();
}

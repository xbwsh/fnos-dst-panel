use super::*;
use std::{collections::BTreeMap, sync::OnceLock};

pub(super) mod presets;

const INVALID: &str = "世界选项或取值无效，请刷新页面后重试";
struct Spec {
    gen: bool,
    mask: &'static str,
    values: Vec<&'static str>,
}
fn specs() -> &'static BTreeMap<&'static str, Spec> {
    static TABLE: OnceLock<BTreeMap<&str, Spec>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../../../web/world.tsv")
            .lines()
            .map(|row| {
                let f: Vec<_> = row.split('\t').collect();
                (
                    f[3],
                    Spec {
                        gen: f[0] == "gen",
                        mask: f[2],
                        values: f[6..]
                            .iter()
                            .map(|v| v.split_once(':').unwrap().0)
                            .collect(),
                    },
                )
            })
            .collect()
    })
}
type Options = BTreeMap<&'static str, &'static str>;
fn parse(s: &str, cave: bool) -> Result<Options> {
    let mut map = Options::new();
    if s.is_empty() {
        return Ok(map);
    }
    for pair in s.split(',') {
        let (k, v) = pair.split_once('=').ok_or(INVALID)?;
        let (&key, spec) = specs().get_key_value(k).ok_or(INVALID)?;
        let &value = spec.values.iter().find(|&&x| x == v).ok_or(INVALID)?;
        if !(if cave {
            spec.mask.contains('C')
        } else {
            spec.mask != "C"
        }) || map.insert(key, value).is_some()
        {
            return Err(INVALID);
        }
    }
    if ["spring", "summer", "winter", "autumn"]
        .iter()
        .all(|k| map.get(k) == Some(&"noseason"))
    {
        return Err("请至少保留一个季节");
    }
    Ok(map)
}
fn load(cfg: &Path) -> Result<[Options; 2]> {
    let p = cfg.join(".world");
    if !disk(p.try_exists())? {
        return Ok(Default::default());
    }
    let s = read(p)?;
    let (m, c) = s.split_once('\n').ok_or(IO)?;
    Ok([parse(m, false)?, parse(c, true)?])
}
fn encode(map: &Options) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",")
}
fn locked(root: &Path, id: u16) -> Result<[bool; 2]> {
    let dir = room(&root.parent().ok_or(IO)?.join("worlds"), id);
    Ok([
        disk(dir.join("Master/save").try_exists())?,
        disk(dir.join("Caves/save").try_exists())?,
    ])
}
pub(super) fn summary(root: &Path, id: u16, cfg: &Path) -> Result<String> {
    let [m, c] = load(cfg)?;
    let [lm, lc] = locked(root, id)?;
    // Only literal tokens from the bundled catalog reach JSON and Lua.
    Ok(format!(
        r#""worldM":"{}","worldC":"{}","lockM":{lm},"lockC":{lc}"#,
        encode(&m),
        encode(&c)
    ))
}
pub(super) fn save(
    root: &Path,
    id: u16,
    current: &Path,
    pending: &Path,
    caves: bool,
    input: Option<(&str, &str)>,
) -> Result<()> {
    let old = load(current)?;
    let [m, mut c] = if let Some((m, c)) = input {
        let next = [parse(m, false)?, parse(c, true)?];
        for (i, lock) in locked(root, id)?.into_iter().enumerate() {
            if lock
                && specs()
                    .iter()
                    .any(|(k, s)| s.gen && old[i].get(k) != next[i].get(k))
            {
                return Err("已有存档，不能修改地图生成选项。请新建房间生成新地图");
            }
        }
        next
    } else {
        old
    };
    write(
        pending.join(".world"),
        &format!("{}\n{}", encode(&m), encode(&c)),
    )?;
    for (&k, &v) in &m {
        if specs()[k].mask == "S" {
            c.insert(k, v);
        }
    }
    for (name, map, preset) in [("Master", m, ""), ("Caves", c, "preset = \"DST_CAVE\", ")] {
        if name == "Caves" && !caves {
            continue;
        }
        let mut lua = format!("return {{ override_enabled = true, {preset}overrides = {{\n");
        for (key, value) in map {
            lua.push_str(&format!("    [\"{key}\"] = \"{value}\",\n"));
        }
        lua.push_str("} }\n");
        write(pending.join(name).join("worldgenoverride.lua"), &lua)?;
    }
    Ok(())
}
#[test]
fn validates_catalog_and_preserves_generated_maps() {
    for (&k, s) in specs() {
        assert!(k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        for v in &s.values {
            assert!(v
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_ |".contains(&b)));
        }
    }
    for bad in [
        "world_size=huge\"",
        "day=x",
        "earthquakes=never",
        "winter=default,winter=default",
        "summer=noseason,winter=noseason,spring=noseason,autumn=noseason",
    ] {
        assert!(parse(bad, false).is_err())
    }
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    let new="world\nworld_size=huge,hunger=default\nearthquakes=never\n0\n\n测试\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nkeep\n";
    handle(&root, Some(new)).unwrap();
    let cfg = room(&root, 1).join("config");
    let cave = read(cfg.join("Caves/worldgenoverride.lua")).unwrap();
    assert!(
        cave.contains("hunger") && cave.contains("earthquakes") && !cave.contains("world_size")
    );
    private_dir(&base.join("worlds/room-001/Master/save")).unwrap();
    let edit = new.replace(
        "\n0\n\n",
        &format!("\n1\n{}\n", read(cfg.join(".revision")).unwrap()),
    );
    assert!(handle(&root, Some(&edit.replace("huge", "small"))).is_err());
    handle(
        &root,
        Some(&edit.replace("hunger=default", "wildfires=never")),
    )
    .unwrap();
    assert!(read(cfg.join("Master/worldgenoverride.lua"))
        .unwrap()
        .contains("wildfires"));
    fs::remove_dir_all(base).unwrap();
}

use super::*;
use crate::steam::workshop;
use std::collections::BTreeSet;
const CONFLICT: &str = "「璇儿」模组不能与 LuaJIT 同时启用，请关闭 LuaJIT 或停用该模组";
const CUSTOM: &str =
    "发现手动修改的 modoverrides.lua，已保留原文件。请先备份并移出自定义配置，再使用面板管理模组";
fn parse(input: &str) -> Result<Vec<String>> {
    let mut ids = BTreeSet::new();
    if !input.is_empty() {
        for id in input.split(',') {
            if !workshop::valid(id) || !ids.insert(id.to_string()) {
                return Err("模组 ID 无效或重复");
            }
            if ids.len() > 128 {
                return Err("每个世界最多选择 128 个模组");
            }
        }
    }
    Ok(ids.into_iter().collect())
}
pub(super) fn list(cfg: &Path, name: &str) -> Result<Vec<String>> {
    let path = cfg.join(format!(".mods-{name}"));
    if !disk(path.try_exists())? {
        return Ok(Vec::new());
    }
    parse(&read(path)?)
}
use json::JsonValue as J;
const BAD: &str = "模组参数不合法或过长，请恢复默认后重试";
fn decode(raw: &str) -> Result<J> {
    if raw.len() > 12000 {
        return Err(BAD);
    }
    let data = json::parse(raw).map_err(|_| BAD)?;
    if !data.is_object() {
        return Err(BAD);
    }
    for (side, mods) in data.entries() {
        if !matches!(side, "M" | "C") || !mods.is_object() {
            return Err(BAD);
        }
        for (id, values) in mods.entries() {
            if !workshop::valid(id) || !values.is_object() {
                return Err(BAD);
            }
            for (k, v) in values.entries() {
                if k.is_empty()
                    || k.len() > 512
                    || matches!(k, "__proto__" | "constructor" | "prototype")
                    || !(v.is_boolean()
                        || v.as_f64()
                            .is_some_and(|x| x.is_finite() && x.abs() <= 9007199254740991.)
                        || v.as_str().is_some_and(|s| s.len() <= 512))
                {
                    return Err(BAD);
                }
            }
        }
    }
    Ok(data)
}
fn settings(cfg: &Path) -> Result<J> {
    let path = cfg.join(".modopts");
    if disk(path.try_exists())? {
        decode(&read(path)?)
    } else {
        Ok(J::new_object())
    }
}
fn literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c)
            }
            c if c.is_ascii_control() => out.push_str(&format!("\\{:03}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
fn side(name: &str) -> &'static str {
    if name == "Master" {
        "M"
    } else {
        "C"
    }
}
pub(super) fn summary(cfg: &Path) -> Result<String> {
    let json = |name| -> Result<String> {
        Ok(list(cfg, name)?
            .iter()
            .map(|s| quote(s))
            .collect::<Vec<_>>()
            .join(","))
    };
    Ok(format!(
        r#""modOptions":{},"modsM":[{}],"modsC":[{}]"#,
        settings(cfg)?.dump(),
        json("Master")?,
        json("Caves")?
    ))
}
pub(super) fn configured(
    cfg: &Path,
    name: &str,
    ids: &[String],
    engine: Option<&str>,
) -> Result<String> {
    Ok(lua(ids, engine, &settings(cfg)?[side(name)]))
}
fn lua(ids: &[String], engine: Option<&str>, options: &J) -> String {
    let mut out = String::from("return {");
    for id in ids {
        let mut fields = String::new();
        for (key, value) in options[id.as_str()].entries() {
            let v = value.as_str().map(literal).unwrap_or_else(|| value.dump());
            fields.push_str(&format!("[{}]={v},", literal(key)));
        }
        out.push_str(&format!(
            "[\"workshop-{id}\"]={{enabled=true,configuration_options={{{fields}}}}},"
        ));
    }
    if let Some(jit) = engine {
        out.push_str(jit);
    }
    out.push_str("}\n");
    out
}
pub(super) fn check(cfg: &Path, name: &str, ids: &[String]) -> Result<()> {
    let path = cfg.join(name).join("modoverrides.lua");
    if path.is_symlink() || cfg.join(name).is_symlink() {
        return Err(CUSTOM);
    }
    if path.exists() && read(path)?.trim() != configured(cfg, name, ids, None)?.trim() {
        return Err(CUSTOM);
    }
    Ok(())
}
// The library is shared. An update may change a mod's requirements long
// after the room was saved. Check every selected node, including transitive
// dependencies, against this shard's own enabled set before staging it.
pub(super) fn validate(base: &Path, name: &str, ids: &[String], jit: bool) -> ActionResult<()> {
    let label = if name == "Master" { "地面" } else { "洞穴" };
    let mut missing = BTreeSet::new();
    for id in ids {
        workshop::ensure_server(base, id)
            .map_err(|reason| format!("{label}模组 {id} · {reason}"))?;
        if jit && id == "3014076942" {
            return Err(CONFLICT.into());
        }
        missing.extend(
            workshop::requirements(base, id)
                .into_iter()
                .filter(|dep| !ids.contains(dep)),
        );
    }
    if !missing.is_empty() {
        let more = if missing.len() > 4 { "等" } else { "" };
        let listed = missing.into_iter().take(4).collect::<Vec<_>>().join("、");
        return Err(format!(
            "{label}缺少前置模组 {listed}{more}，请在房间配置中为{label}补齐并启用"
        ));
    }
    Ok(())
}
pub(super) fn save(
    root: &Path,
    current: &Path,
    pending: &Path,
    selected: Option<(&str, &str)>,
    raw: Option<&str>,
    caves: bool,
    jit: bool,
) -> ActionResult<()> {
    let base = root.parent().ok_or(IO)?;
    let opts = match raw {
        Some(s) => decode(s)?,
        None => settings(current)?,
    };
    write(pending.join(".modopts"), &opts.dump())?;
    for name in ["Master", "Caves"] {
        let old = list(current, name)?;
        check(current, name, &old)?;
        let ids = match selected {
            Some((m, c)) => parse(if name == "Master" { m } else { c })?,
            None => old,
        };
        write(pending.join(format!(".mods-{name}")), &ids.join(","))?;
        if name == "Master" || caves {
            validate(base, name, &ids, jit)?;
            let text = lua(&ids, None, &opts[side(name)]);
            if text.len() > 16384 {
                return Err(BAD.into());
            }
            write(pending.join(name).join("modoverrides.lua"), &text)?
        }
    }
    Ok(())
}
pub(super) fn action(root: &Path, op: &str) -> Result<()> {
    let base = root.parent().ok_or(IO)?;
    let (kind, id) = op.split_once('\n').ok_or("缺少模组编号")?;
    if !workshop::valid(id) {
        return Err("请输入正确的创意工坊模组 ID");
    }
    match kind {
        "bundle" | "upgrade" => workshop::bundle(base, id, kind == "upgrade"),
        "add" => workshop::start(base, id, false),
        "update" => workshop::start(base, id, true),
        "remove" => {
            for i in 1..=LIMIT {
                let cfg = room(root, i).join("config");
                if cfg.is_symlink() {
                    return Err(IO);
                }
                for shard in ["Master", "Caves"] {
                    if list(&cfg, shard)?.iter().any(|v| v == id) {
                        return Err("仍有房间引用该模组，请先在房间设置中停用并保存");
                    }
                }
            }
            workshop::remove(base, id)
        }
        _ => Err("未知模组操作"),
    }
}

#[test]
fn selections_survive_edits_and_are_private_to_each_room() {
    let base = std::env::temp_dir().join(generation().unwrap());
    let root = base.join("rooms");
    for id in ["123", "3014076942", "789"] {
        let item = base.join("workshop").join(id).join("steamapps/workshop");
        let dir = item.join("content/322330").join(id);
        private_dir(&dir).unwrap();
        write(
            dir.join("modinfo.lua"),
            if id == "789" {
                "client_only_mod=true;"
            } else {
                "name='Test'"
            },
        )
        .unwrap();
        write(item.join("appworkshop_322330.acf"), "fixture").unwrap();
    }
    let new = "0\n\nRoom\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nkeep\n";
    let send = |body: &str| handle(&root, Some(body));
    for mods in ["789\n", "\n789"] {
        assert!(send(&format!("modset\n{mods}\n{new}"))
            .unwrap_err()
            .contains("仅供客户端"));
    }
    assert!(
        workshop::stage(&base, &base.join("test-stage"), &["789".into()])
            .unwrap_err()
            .contains("仅供客户端")
    );
    for bad in ["123,123", "../123", "999", "0", "123\""] {
        assert!(send(&format!("modset\n{bad}\n\n{new}")).is_err());
    }
    assert_eq!(
        send(&format!("modset\n\n3014076942\njit\n{new}")).unwrap_err(),
        CONFLICT
    );
    let required = base.join("workshop/123/requires");
    write(required.clone(), "3014076942").unwrap();
    assert!(send(&format!("modset\n123\n3014076942\n{new}"))
        .unwrap_err()
        .contains("前置"));
    std::fs::remove_file(required).unwrap();
    let opts = r#"{"M":{"123":{"a":false,"b":1,"c":"quote\""}},"C":{"123":{"a":true}}}"#;
    let response = send(&format!("modopts\n{opts}\nmodset\n123\n123\n{new}")).unwrap();
    assert!(response.contains(r#""modsM":["123"],"modsC":["123"]"#));
    send(new).unwrap();
    let cfg = room(&root, 1).join("config");
    let edit = || {
        new.replacen(
            "0\n\n",
            &format!("1\n{}\n", read(cfg.join(".revision")).unwrap()),
            1,
        )
    };
    send(&edit()).unwrap();
    assert!(read(cfg.join("Master/modoverrides.lua"))
        .unwrap()
        .contains(r#"["a"]=false,["b"]=1,["c"]="quote\"","#));
    assert!(read(cfg.join("Caves/modoverrides.lua"))
        .unwrap()
        .contains(r#"["a"]=true,"#));
    for name in ["Master", "Caves"] {
        assert_eq!(list(&cfg, name).unwrap(), ["123"]);
        assert!(list(&room(&root, 2).join("config"), name)
            .unwrap()
            .is_empty());
    }
    send(&format!("modset\n\n\n{}", edit())).unwrap();
    let file = cfg.join("Master/modoverrides.lua");
    fs::write(&file, "return { custom = true }").unwrap();
    assert_eq!(send(&edit()).unwrap_err(), CUSTOM);
    assert_eq!(read(file).unwrap(), "return { custom = true }");
    fs::remove_dir_all(base).unwrap();
}

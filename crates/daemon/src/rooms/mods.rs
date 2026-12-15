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
pub(super) fn summary(cfg: &Path) -> Result<String> {
    let json = |name| -> Result<String> {
        Ok(list(cfg, name)?
            .iter()
            .map(|s| quote(s))
            .collect::<Vec<_>>()
            .join(","))
    };
    Ok(format!(
        r#""modsM":[{}],"modsC":[{}]"#,
        json("Master")?,
        json("Caves")?
    ))
}
pub(super) fn lua(ids: &[String], engine: Option<&str>) -> String {
    let mut out = String::from("return {");
    for id in ids {
        out.push_str(&format!(
            "[\"workshop-{id}\"]={{enabled=true,configuration_options={{}}}},"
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
    if path.exists() && read(path)?.trim() != lua(ids, None).trim() {
        return Err(CUSTOM);
    }
    Ok(())
}
pub(super) fn save(
    root: &Path,
    current: &Path,
    pending: &Path,
    selected: Option<(&str, &str)>,
    caves: bool,
    jit: bool,
) -> Result<()> {
    let base = root.parent().ok_or(IO)?;
    for name in ["Master", "Caves"] {
        let old = list(current, name)?;
        check(current, name, &old)?;
        let ids = match selected {
            Some((m, c)) => parse(if name == "Master" { m } else { c })?,
            None => old,
        };
        for id in &ids {
            if !workshop::available(base, id) {
                return Err("已选模组缺失或不完整，请重新下载或取消勾选");
            }
            if jit && id == "3014076942" && (name == "Master" || caves) {
                return Err(CONFLICT);
            }
        }
        write(pending.join(format!(".mods-{name}")), &ids.join(","))?;
        if name == "Master" || caves {
            write(
                pending.join(name).join("modoverrides.lua"),
                &lua(&ids, None),
            )?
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
        "add" => workshop::start(base, id),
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
    for id in ["123", "3014076942"] {
        let item = base.join("workshop").join(id).join("steamapps/workshop");
        let dir = item.join("content/322330").join(id);
        private_dir(&dir).unwrap();
        write(dir.join("modinfo.lua"), "name='Test'").unwrap();
        write(item.join("appworkshop_322330.acf"), "fixture").unwrap();
    }
    let new = "0\n\nRoom\n\nsurvival\n6\nfalse\ntrue\ntrue\nkeep\n\nkeep\n";
    let send = |body: &str| handle(&root, Some(body));
    for bad in ["123,123", "../123", "999", "0", "123\""] {
        assert!(send(&format!("modset\n{bad}\n\n{new}")).is_err());
    }
    assert_eq!(
        send(&format!("modset\n\n3014076942\njit\n{new}")).unwrap_err(),
        CONFLICT
    );
    let response = send(&format!("modset\n123\n123\n{new}")).unwrap();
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

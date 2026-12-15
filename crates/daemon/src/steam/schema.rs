use super::*;
use json::{object, JsonValue as J};
use mlua::{ChunkMode, HookTriggers, Lua, LuaOptions, StdLib, Table, Value};
const ERROR: &str = "无法读取此模组的配置，可能依赖游戏环境或超出解析限制。仍可使用默认参数";
const MAX: usize = 262144;
pub fn read(root: &Path, id: &str) -> Result<String, &'static str> {
    if !workshop::valid(id) {
        return Err(ERROR);
    }
    let path = workshop::checked_content(&root.join("workshop").join(id), id)?.join("modinfo.lua");
    let input = File::open(path).map_err(|_| ERROR)?;
    if input.metadata().map_err(|_| ERROR)?.len() > 1048576 {
        return Err(ERROR);
    }
    let mut p = command("/proc/self/exe", root)
        .arg("mod-schema")
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ERROR)?;
    let stdout = p.stdout.take().unwrap();
    let t = thread::spawn(move || {
        let mut buf = String::new();
        stdout
            .take(MAX as u64 + 1)
            .read_to_string(&mut buf)
            .map(|_| buf)
    });
    let start = Instant::now();
    loop {
        if let Ok(Some(s)) = p.try_wait() {
            let data = t.join().map_err(|_| ERROR)?.map_err(|_| ERROR)?;
            return if s.success() && data.len() <= MAX && data.starts_with("{\"protocol\":1,") {
                Ok(data)
            } else {
                Err(ERROR)
            };
        }
        if start.elapsed() > Duration::from_millis(850) {
            let _ = p.kill();
            let _ = p.wait();
            return Err(ERROR);
        }
        thread::sleep(Duration::from_millis(8));
    }
}
pub fn worker() -> io::Result<()> {
    let mut buf = Vec::new();
    io::stdin().take(1048577).read_to_end(&mut buf)?;
    let data = parse(&buf).map_err(|_| io::Error::other(ERROR))?;
    print!("{data}");
    Ok(())
}
fn scalar(v: Value) -> Option<J> {
    match v {
        Value::Boolean(b) => Some(b.into()),
        Value::Integer(n) if n.unsigned_abs() <= 9007199254740991 => Some(n.into()),
        Value::Number(n) if n.is_finite() && n.abs() <= 9007199254740991. => Some(n.into()),
        Value::String(s) if s.as_bytes().len() <= 512 => Some(s.to_str().ok()?.to_string().into()),
        _ => None,
    }
}
fn parse(buf: &[u8]) -> mlua::Result<String> {
    let lua = Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(12 * 1024 * 1024)?;
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(1000000),
        |_, _| Err(mlua::Error::runtime(ERROR)),
    )?;
    let env = lua.create_table()?;
    for k in [
        "math", "string", "table", "pairs", "ipairs", "next", "tostring", "tonumber", "type",
        "select", "unpack", "assert", "error",
    ] {
        env.set(k, lua.globals().get::<Value>(k)?)?;
    }
    env.set("locale", "zh")?;
    env.set("folder_name", "workshop-local")?;
    env.set(
        "print",
        lua.create_function(|_, _: mlua::MultiValue| Ok(()))?,
    )?;
    lua.load(buf.strip_prefix(&[239, 187, 191]).unwrap_or(buf))
        .set_mode(ChunkMode::Text)
        .set_environment(env.clone())
        .exec()?;
    let mut fields = J::new_array();
    let mut skipped = 0;
    let mut budget = MAX;
    if let Some(rows) = env.raw_get::<Option<Table>>("configuration_options")? {
        for row in rows.sequence_values::<Table>().take(512) {
            let row = row?;
            let text = |t: &Table, k: &str| {
                t.raw_get::<String>(k)
                    .unwrap_or_default()
                    .chars()
                    .take(160)
                    .collect::<String>()
            };
            let key = text(&row, "name");
            if key.is_empty() || matches!(key.as_str(), "__proto__" | "constructor" | "prototype") {
                continue;
            }
            let mut options = J::new_array();
            if let Ok(items) = row.raw_get::<Table>("options") {
                for item in items.sequence_values::<Table>().take(512) {
                    let item = item?;
                    if let Some(value) = scalar(item.raw_get("data")?) {
                        let option = object! {label:text(&item,"description"),value:value};
                        budget = budget
                            .checked_sub(option.dump().len())
                            .ok_or_else(|| mlua::Error::runtime(ERROR))?;
                        let _ = options.push(option);
                    }
                }
            }
            if options.is_empty() {
                skipped += 1;
                continue;
            }
            let _ = fields.push(object! {
                key: key,
                label: text(&row,"label"),
                hint: text(&row,"hover"),
                default: scalar(row.raw_get("default")?).unwrap_or(J::Null),
                options: options
            });
        }
    }
    let result = object! {protocol:1,fields:fields,skipped:skipped}.dump();
    if result.len() > MAX {
        return Err(mlua::Error::runtime(ERROR));
    }
    Ok(result)
}
#[test]
fn limited_lua() {
    let data = parse(
        br#"local opts={{description="Off",data=false}}
    for i=1,3 do table.insert(opts,{description=tostring(i),data=i}) end
    configuration_options={{name="level",options=opts,default=false}}"#,
    )
    .unwrap();
    let fields = json::parse(&data).unwrap();
    assert_eq!(fields["fields"][0]["options"][3]["value"], 3);
    assert_eq!(fields["fields"][0]["default"], false);
    for src in [
        "while true do end",
        "os.exit()",
        "require('io')",
        "loadstring('')",
        "string.rep('x',15000000)",
    ] {
        assert!(parse(src.as_bytes()).is_err())
    }
}

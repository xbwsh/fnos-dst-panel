use super::*;
use std::collections::BTreeSet;
const INVALID: &str =
    "需要一个世界的 Master/save 或 Caves/save，包含 session 快照或 shardindex；请检查压缩包结构";
const LIMIT_ERR: &str = "存档超出限制（解压 2 GiB、单文件 512 MiB、5 万项）";
const UNSAFE: &str = "压缩包有不安全路径、链接、重复文件或多个房间";
const MAX: u64 = 2 * 1024 * 1024 * 1024;
const FILE: u64 = 512 * 1024 * 1024;
const UPLOAD: &str = "压缩包超过 512 MiB 上传上限";
#[derive(Default)]
struct Extract {
    prefix: Option<String>,
    count: usize,
    bytes: u64,
    found: BTreeSet<String>,
    identified: BTreeSet<String>,
}
impl Extract {
    fn entry(
        &mut self,
        dir: Option<&Path>,
        name: &str,
        len: u64,
        reader: &mut dyn Read,
    ) -> Result<()> {
        self.count += 1;
        if self.count > 50000 || len > FILE || len > MAX - self.bytes {
            return Err(LIMIT_ERR);
        }
        self.bytes += len;
        // A literal backslash in a Linux filename would become another path
        // on import. Do not mark such a local package as round-trippable.
        if dir.is_none() && name.contains('\\') {
            return Err(UNSAFE);
        }
        let clean = name.replace('\\', "/");
        let clean = clean.strip_prefix("./").unwrap_or(&clean);
        let parts: Vec<_> = clean.split('/').collect();
        if clean.len() > 1024
            || parts.len() > 48
            || parts.iter().any(|s| {
                s.is_empty()
                    || *s == ".."
                    || *s == "."
                    || s.contains(':')
                    || s.chars().any(char::is_control)
            })
        {
            return Err(UNSAFE);
        }
        let Some(i) = parts
            .windows(2)
            .position(|p| SHARDS.contains(&p[0]) && p[1] == "save")
        else {
            return Ok(());
        };
        if i + 2 >= parts.len() {
            return Err(INVALID);
        }
        let prefix = parts[..i].join("/");
        if self.prefix.get_or_insert(prefix.clone()) != &prefix {
            return Err(UNSAFE);
        }
        let shard = parts[i].to_string();
        self.found.insert(shard.clone());
        let rest = &parts[i + 2..];
        if len > 0
            && (rest == ["shardindex"]
                || (rest.len() == 3
                    && rest[0] == "session"
                    && rest[2].bytes().all(|b| b.is_ascii_digit())))
        {
            self.identified.insert(shard);
        }
        let Some(dir) = dir else {
            if io::copy(&mut reader.take(len + 1), &mut io::sink()).map_err(|_| BAD)? != len {
                return Err(BAD);
            }
            return Ok(());
        };
        let path = dir.join(parts[i..].join("/"));
        private_dir(path.parent().ok_or(IO)?)?;
        let mut out = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| UNSAFE)?;
        if io::copy(&mut reader.take(len + 1), &mut out).map_err(|_| BAD)? != len {
            return Err(BAD);
        }
        Ok(())
    }
}
// A dry run walks the actual tar stream, including headers, directory count,
// paths and size limits. No second copy of the save is required on disk.
pub(super) fn check_export(path: &Path) -> Result<()> {
    unpack(disk(fs::File::open(path))?, None, true)
}
// A compressed package beyond the upload limit is still useful locally.
// Never let the size check mask a structural error on automatic rotation.
pub(super) fn check_replacement(path: &Path) -> Result<&'static str> {
    match check_export(path) {
        Ok(()) => Ok(""),
        Err(UPLOAD) => {
            unpack(disk(fs::File::open(path))?, None, false)?;
            Ok(UPLOAD)
        }
        Err(e) => Err(e),
    }
}
fn unpack(input: fs::File, dir: Option<&Path>, external: bool) -> Result<()> {
    use std::io::{BufReader, Seek};
    if external && disk(input.metadata())?.len() > FILE {
        return Err(UPLOAD);
    }
    let mut file = BufReader::new(input);
    let mut header = [0u8; 2];
    file.read_exact(&mut header).map_err(|_| BAD)?;
    disk(file.rewind())?;
    let mut state = Extract::default();
    if header == *b"PK" {
        let mut z = zip::ZipArchive::new(file).map_err(|_| BAD)?;
        if z.len() > 50000 {
            return Err(LIMIT_ERR);
        }
        for i in 0..z.len() {
            let mut member = z.by_index(i).map_err(|_| BAD)?;
            if member.is_symlink() {
                return Err(UNSAFE);
            }
            if member.is_dir() {
                continue;
            }
            state.entry(dir, &member.name().to_owned(), member.size(), &mut member)?;
        }
    } else if header == [0x1f, 0x8b] {
        let gz = flate2::read::MultiGzDecoder::new(file);
        let mut archive = tar::Archive::new(gz.take(MAX + 64 * 1024 * 1024));
        for (idx, entry) in archive.entries().map_err(|_| BAD)?.enumerate() {
            if idx >= 50000 {
                return Err(LIMIT_ERR);
            }
            let mut e = entry.map_err(|_| BAD)?;
            let kind = e.header().entry_type();
            if kind.is_dir() {
                continue;
            }
            if !kind.is_file() {
                return Err(UNSAFE);
            }
            let name = e
                .path()
                .map_err(|_| UNSAFE)?
                .to_str()
                .ok_or(UNSAFE)?
                .to_owned();
            state.entry(dir, &name, e.size(), &mut e)?;
        }
        let mut rest = archive.into_inner();
        io::copy(&mut rest, &mut io::sink()).map_err(|_| BAD)?;
        if rest.limit() == 0 {
            return Err(LIMIT_ERR);
        }
    } else {
        return Err("仅支持 ZIP 或 tar.gz 格式");
    }
    if state.found.is_empty() {
        return Err(INVALID);
    }
    if (external || dir.is_none()) && state.found != state.identified {
        return Err(if state.identified.is_empty() && state.found.len() == 2 {
            "地面和洞穴均缺少有效索引或数字快照"
        } else if state.found.contains("Master") && !state.identified.contains("Master") {
            "地面缺少有效索引或数字快照"
        } else {
            "洞穴缺少有效索引或数字快照"
        });
    }
    Ok(())
}

pub(super) fn import(base: &Path, path: &Path) -> Result<()> {
    let stage = base.join(".unpack");
    private_dir(&stage)?;
    let file = disk(fs::File::open(path))?;
    unpack(file, Some(&stage), true)?;
    create_kind(base, &stage, "import")
}

pub(super) fn migrate(base: &Path, src: &Path, key: &str) -> Result<()> {
    let data = info(src, key)?;
    let dir = src.join(key);
    let file = disk(fs::File::open(dir.join("world.tar.gz")))?;
    if digest(&dir)? != data["sha256"].as_str().ok_or(BAD)? {
        return Err(BAD);
    }
    let stage = base.join(".unpack");
    private_dir(&stage)?;
    unpack(file, Some(&stage), false)?;
    create_kind(base, &stage, "migration")
}

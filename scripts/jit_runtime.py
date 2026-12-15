"""Stage verified Debian amd64 runtime files. Never execute package scripts."""
import hashlib
import io
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = [
  ["gcc-14-base","https://deb.debian.org/debian/pool/main/g/gcc-14/gcc-14-base_14.2.0-19_amd64.deb","5b6825de4263824b78c4c51f6476414f3b4e89c2ab63e81dc8b9b5501e867cf6"],
  [
    "libc6",
    "https://deb.debian.org/debian-security/pool/updates/main/g/glibc/libc6_2.41-12+deb13u6_amd64.deb",
    "e9bb3497fa0def62266ef6300d07ce830ef52d52922352723417d3719ef87f0e"
  ],
  [
    "libstd",
    "https://deb.debian.org/debian/pool/main/g/gcc-14/libstdc++6_14.2.0-19_amd64.deb",
    "ab1fa05837aa7a92aae748fd07a18a35f7d18bb4a71c4724fe2bbf0e32089de0"
  ],
  [
    "patchelf",
    "https://deb.debian.org/debian/pool/main/p/patchelf/patchelf_0.14.3-1+b1_amd64.deb",
    "0364b90e81faabbb9569076063952c7bcbf07f83d954a2f2602a163d65be60e6"
  ],
  [
    "libgcc",
    "https://deb.debian.org/debian/pool/main/g/gcc-14/libgcc-s1_14.2.0-19_amd64.deb",
    "3c71917b490d1a17aed43196a2787a256ecf060526cdb20216a74bedc061b150"
  ]
]
OUT = ROOT / "packaging/fnos/app/bin/jit-libs"

def archive(name, url, sha):
    path = ROOT / ".tools" / (name + ".deb")
    path.parent.mkdir(exist_ok=True)
    if not path.is_file():
        with urllib.request.urlopen(url, timeout=90) as response:
            data = response.read()
    else:
        data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != sha:
        raise ValueError("Invalid Debian package digest: " + name)
    if not path.exists():
        path.write_bytes(data)
    if data[:8] != b"!<arch>\n":
        raise ValueError("Invalid ar archive")
    pos = 8
    while pos + 60 <= len(data):
        header = data[pos:pos+60]
        size = int(header[48:58])
        pos += 60
        if header.startswith(b"data.tar."):
            return tarfile.open(fileobj=io.BytesIO(data[pos:pos+size]),mode="r:*")
        pos += size + size % 2
    raise ValueError("Missing data.tar")

def stage():
    OUT.mkdir(parents=True,exist_ok=True)
    names = {"ld-linux-x86-64.so.2","libc.so.6","libm.so.6","libdl.so.2",
             "libpthread.so.0","librt.so.1","libresolv.so.2","libmvec.so.1",
             "libstdc++.so.6.0.33","libgcc_s.so.1","patchelf"}
    pending = names.copy()
    for name,url,sha in PACKAGES:
        with archive(name,url,sha) as tf:
            for member in tf:
                if not member.isfile():
                    continue
                leaf = Path(member.name).name
                if leaf in names:
                    pending.discard(leaf)
                    output = OUT / ("libstdc++.so.6" if leaf.startswith("libstdc++") else leaf)
                elif leaf == "copyright":
                    output = OUT / (name + ".copyright")
                else:
                    continue
                output.write_bytes(tf.extractfile(member).read())
                output.chmod(0o755 if leaf in names else 0o644)
    if pending:
        raise ValueError("Missing files: " + repr(pending))
    (OUT/"sources.txt").write_text("\n".join(url+" "+sha for _,url,sha in PACKAGES)+"\n",encoding="utf8")

if __name__ == "__main__":
    stage()

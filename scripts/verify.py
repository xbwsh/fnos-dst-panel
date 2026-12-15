"""Check FPK payload and Linux executable permissions (no extraction)."""
import hashlib
import io
import json
from pathlib import Path
import sys
import struct
import tarfile

path = Path(sys.argv[1] if len(sys.argv) > 1 else "dist/dstpanel.fpk")
with tarfile.open(path) as outer:
    manifest = dict(line.split("=", 1) for line in outer.extractfile("manifest").read().decode().splitlines() if "=" in line)
    meta = {k.strip(): v.strip() for k, v in manifest.items()}
    assert meta["maintainer"] == meta["distributor"] == "关东"
    assert meta["appname"] == "dstpanel" and meta["platform"] == "x86"
    assert json.load(outer.extractfile("config/privilege"))["defaults"]["run-as"] == "package"
    assert "wizard/install" not in outer.getnames()
    for item in outer:
        if item.name.startswith("cmd/") and item.isfile():
            assert item.mode & 0o111, item.name
            assert outer.extractfile(item).read().startswith(b"#!/bin/bash\n")
    assert outer.getmember("cmd/main").mode & 0o111
    with tarfile.open(fileobj=io.BytesIO(outer.extractfile("app.tgz").read())) as inner:
        entry = json.load(inner.extractfile("ui/config"))[".url"][meta["desktop_applaunchname"]]
        assert "port" not in entry and "service_port" not in meta
        assert entry["title"] == meta["display_name"] == "饥荒联机版开服管理"
        assert entry["type"] == "iframe" and entry["allUsers"] is False
        assert entry["gatewayPrefix"] == entry["url"] == "/app/dstpanel"
        assert entry["gatewaySocket"] == "app.sock"
        for size, filename in [(64, "ICON.PNG"),(256, "ICON_256.PNG")]:
            icon=outer.extractfile(filename).read()
            assert icon==inner.extractfile(f"ui/images/icon_{size}.png").read()
            assert struct.unpack_from(">II",icon,16)==(size,size)
        for lib in ["ld-linux-x86-64.so.2","libc.so.6","libm.so.6","libstdc++.so.6","libgcc_s.so.1","patchelf"]:
            item = inner.getmember("bin/jit-libs/" + lib)
            assert item.mode & 0o111 and inner.extractfile(item).read(4)==b"\x7fELF",lib
        for name in ["bin/dst-panel", "bin/dst-daemon"]:
            assert inner.getmember(name).mode & 0o111, name
            binary = inner.extractfile(name).read()
            assert binary[:6] == b"\x7fELF\x02\x01" and binary[18:20] == b"\x3e\x00"
            offset = struct.unpack_from("<Q", binary, 32)[0]
            stride, count = struct.unpack_from("<HH", binary, 54)
            for i in range(count):
                assert struct.unpack_from("<I", binary, offset+i*stride)[0] != 3, "unexpected PT_INTERP"
print("FPK OK", meta["version"], path.name, hashlib.sha256(path.read_bytes()).hexdigest())

#!/bin/sh
set -eu
libs="$1/bin/jit-libs"
loader="$libs/ld-linux-x86-64.so.2"
tool="$libs/patchelf"
copy=$(mktemp)
trap 'rm -f "$copy"' EXIT
cp "$tool" "$copy"
chmod 700 "$copy"
"$loader" --library-path "$libs" "$tool" --set-interpreter "$loader" "$copy"
test "$(LD_LIBRARY_PATH="$libs" "$copy" --print-interpreter "$copy")" = "$loader"
echo JIT_PRIVATE_RUNTIME_OK

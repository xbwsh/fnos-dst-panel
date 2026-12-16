#!/bin/bash
set -euo pipefail
: "${TRIM_APPDEST:?}" "${TRIM_PKGVAR:?}"
./cmd/install_init
./cmd/install_callback
main=./cmd/main
trap 'cat "$TRIM_APPDEST"/*.log "$TRIM_PKGVAR"/*.log || true; "$main" stop || true' EXIT
if [ -x /old-daemon ]; then
    # Fresh failure must roll back the daemon created by this invocation.
    mkdir "$TRIM_APPDEST/app.sock"
    if TRIM_TEMP_LOGFILE="$TRIM_PKGVAR/start-failure.log" "$main" start; then exit 1; fi
    test ! -e "$TRIM_APPDEST/dst-daemon.pid"
    test ! -e "$TRIM_APPDEST/.stopping"
    rmdir "$TRIM_APPDEST/app.sock"
    /old-daemon &
    legacy=$!
    for i in {1..40}; do [ -S "$TRIM_PKGVAR/daemon.sock" ] && break; sleep .1; done
    /old-daemon check
    if /old-daemon; then exit 1; fi
    echo LEGACY_CONFLICT_REPRODUCED
    echo "$legacy" > "$TRIM_PKGVAR/dst-daemon.pid"
    exec 7>> "$TRIM_PKGVAR/steam.lock"
    flock -n 7
    "$main" start 7>&-
    "$main" status
    kill -0 "$legacy"
    flock -u 7
    exec 7>&-
    kill "$legacy"
    wait "$legacy" || true
    echo REINSTALL_OK
fi
"$main" start
"$main" status
old=$(cat "$TRIM_APPDEST/dst-daemon.pid")
"$main" start
test "$old" = "$(cat "$TRIM_APPDEST/dst-daemon.pid")"
test -S "$TRIM_APPDEST/app.sock"
test ! -e "$TRIM_PKGVAR/auth.bin"
if [ -x /old-daemon ]; then
    # Repeated start with a temporarily unhealthy panel must preserve
    # the already-running daemon, even with a shared archive lock.
    exec 6>> "$TRIM_PKGVAR/archive.lock"
    flock -s 6
    mv "$TRIM_APPDEST/app.sock" "$TRIM_APPDEST/smoke.sock"
    if TRIM_TEMP_LOGFILE="$TRIM_PKGVAR/start-failure.log" "$main" start 6>&-; then exit 1; fi
    mv "$TRIM_APPDEST/smoke.sock" "$TRIM_APPDEST/app.sock"
    kill -0 "$old"
    test "$old" = "$(cat "$TRIM_APPDEST/dst-daemon.pid")"
    test ! -e "$TRIM_APPDEST/.stopping"
    "$main" status
    flock -u 6
    exec 6>&-
    echo REUSED_DAEMON_OK
    for phase in slow-curl slow-bootstrap; do
        touch "/tmp/$phase"
        BEGIN_INSTALL=1 /gateway-test
        for i in {1..120}; do [ -s /tmp/slow.pid ] && break; sleep .1; done
        worker=$(cat /tmp/slow.pid)
        "$main" stop
        ! kill -0 "$worker" 2>/dev/null || exit 1
        test "$(cat "$TRIM_PKGVAR/steam-task.status")" = interrupted
        rm -f "/tmp/$phase" /tmp/slow.pid
        "$main" start
        "$main" status
        echo "$phase STOP_OK"
    done
    # Preserve interrupted state separately for the cold-cache routing test.
    test -s "$TRIM_PKGVAR/.steam-stage/retry"
    mv "$TRIM_PKGVAR/.steam-stage" "$TRIM_PKGVAR/interrupted-stage"
    mv "$TRIM_PKGVAR/steam-cache" "$TRIM_PKGVAR/interrupted-cache"
fi
if [ -x /old-daemon ]; then
    # The dispatcher and each ongoing archive worker hold this shared lock.
    # An app stop must keep both services alive until the worker releases it.
    exec 6>> "$TRIM_PKGVAR/archive.lock"
    flock -s 6
    "$main" stop 6>&- &
    waiting=$!
    for i in {1..40}; do [ -e "$TRIM_APPDEST/.stopping" ] && break; sleep .1; done
    test -e "$TRIM_APPDEST/.stopping"
    sleep 1
    "$main" status
    kill -0 "$waiting"
    flock -u 6
    wait "$waiting"
    "$main" start 6>&-
    "$main" status
    echo ARCHIVE_DRAIN_OK

    # Exercise the real timeout. Leave the same daemon running afterwards:
    # the following gateway tests must still advance the background queue.
    flock -s 6
    old=$(cat "$TRIM_APPDEST/dst-daemon.pid")
    if TRIM_TEMP_LOGFILE="$TRIM_PKGVAR/stop-test.log" "$main" stop 6>&-; then exit 1; fi
    flock -u 6
    exec 6>&-
    grep -q '存档任务尚未完成' "$TRIM_PKGVAR/stop-test.log"
    test ! -e "$TRIM_APPDEST/.stopping"
    test "$old" = "$(cat "$TRIM_APPDEST/dst-daemon.pid")"
    "$main" status
    echo ABORTED_STOP_OK
fi
/gateway-test
"$main" stop
if [ -f "$TRIM_PKGVAR/worlds/room-002/Master/pid" ]; then
    for shard in Master Caves; do
        dir="$TRIM_PKGVAR/worlds/room-002/$shard"
        test "$(wc -l < "$dir/saves")" -eq 3
        if kill -0 "$(cat "$dir/pid")" 2>/dev/null; then exit 1; fi
    done
fi
rc=0
"$main" status || rc=$?
test "$rc" = 3
"$main" start
"$main" status
/gateway-test
"$main" stop
"$main" stop
trap - EXIT
echo SMOKE_OK

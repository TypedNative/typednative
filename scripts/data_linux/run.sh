#!/bin/sh
set -eu
cd "$(dirname "$0")"
export LC_ALL=C TN_GC_THRESHOLD=1 TN_PARALLEL_WORKERS=4
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

: > "$tmp/empty"
printf balanced > "$tmp/balanced"
printf 'WARN "diagnostic"\n' > "$tmp/warn"
printf 'previous\nINFO "first"\nERROR "last"\n' > "$tmp/prefix"
printf 'INFO "task" {"id":%s}\n' $(seq 0 63) | sort > "$tmp/tasks"

run() {
    name=$1
    shift
    echo "running $name"
    timeout 120 "./$name" "$@" > "$tmp/out" 2> "$tmp/err" || {
        status=$?
        cat "$tmp/out" "$tmp/err" >&2
        echo "$name failed ($status)" >&2
        exit "$status"
    }
    case "$name" in
        log_cases-*)
            cmp "$tmp/warn" "$tmp/err"
            head -n 3 "$tmp/events.log" > "$tmp/first"
            cmp "$tmp/prefix" "$tmp/first"
            # Worker order is unspecified. Reject torn, missing or duplicate records.
            test "$(wc -l < "$tmp/events.log")" -eq 67
            tail -n +4 "$tmp/events.log" | sort > "$tmp/actual"
            cmp "$tmp/tasks" "$tmp/actual"
            ;;
        *) cmp "$tmp/empty" "$tmp/err" ;;
    esac
    case "$name" in
        optional_ctor_ownership-*)
            # Require all five values and balanced ownership without GC.
            line=$(cat "$tmp/out")
            case "$line" in '555-5|'*/*) ;; *) exit 1 ;; esac
            counts=${line#*|}
            alloc=${counts%/*}
            freed=${counts#*/}
            test "$alloc" -gt 0
            case "$name" in
                *-no-gc) test "$alloc" = "$freed" ;;
                *) test "$freed" = 0 ;;
            esac ;;
        yaml_cases-*-no-gc|csv_incremental-*-no-gc|csv_options-*-no-gc|csv_typed-*-no-gc|log_p0-*-no-gc|log_p1-*-no-gc|tracing-*-no-gc|metrics-*-no-gc) cmp "$tmp/balanced" "$tmp/out" ;;
        yaml_cases-*|csv_incremental-*|csv_options-*|csv_typed-*|log_p0-*|log_p1-*|tracing-*|metrics-*) test ! -s "$tmp/out" || cmp "$tmp/balanced" "$tmp/out" ;;
        *) cmp "$tmp/empty" "$tmp/out" ;;
    esac
}

# QEMU-only suite. Never fill the parent filesystem, even if the mount
# fails. A subshell confines both the mount cleanup and the runner state.
disk_full() (
    volume="$tmp/full-$mode"
    mkdir "$volume"
    mount -t tmpfs -o size=64k,nr_inodes=64 tmpfs "$volume"
    trap 'umount "$volume"' EXIT
    test "$(stat -f -c %T "$volume")" = tmpfs
    test "$(stat -f -c %S "$volume")" -eq 4096
    test "$(stat -f -c %b "$volume")" -eq 16
    # One almost-full page, one foreign archive, fourteen filler pages.
    dd if=/dev/zero of="$volume/partial.log" bs=4093 count=1 status=none
    printf 'foreign\n' > "$volume/queue.log.1"
    dd if=/dev/zero of="$volume/filler" bs=4096 count=14 status=none
    test "$(stat -f -c %f "$volume")" -eq 0
    run "log_disk_full-$mode" "$volume"
    test "$(stat -f -c %f "$volume")" -gt 0
    test ! -e "$volume/filler"
    printf 'INFO "ok"\n' | cmp - "$volume/direct.log"
    printf 'INFO "pending"\n' | cmp - "$volume/buffer.log"
    { head -c 4093 /dev/zero; printf INF; } | cmp - "$volume/partial.log.1"
    printf 'INFO "ok"\n' | cmp - "$volume/partial.log"
    printf 'foreign\n' | cmp - "$volume/queue.log.1"
    test ! -e "$volume/queue.log.2"
    printf 'two!\n' | cmp - "$volume/queue.log.3"
    printf 'last\n' | cmp - "$volume/queue.log"
    test "$(ls -A "$volume" | wc -l)" -eq 7
    umount "$volume"
    trap - EXIT
)

case ${1:-all} in
    log-full) cases="log_p0" ;;
    log-csv) cases="csv_typed optional_ctor_ownership log_p0 tracing metrics" ;;
    all) cases="yaml_cases yaml_writer csv_cases csv_incremental csv_options csv_typed optional_ctor_ownership rand_seeded rand_system rand_failure log_p0 tracing metrics" ;;
    *) echo "unknown suite: $1" >&2; exit 2 ;;
esac
case ${2:-both} in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) echo "unknown optimization: $2" >&2; exit 2 ;;
esac
for opt in $opts; do
    if [ "${1:-all}" = all ]; then
        run "scan-native-$opt"
        run "scan-scalar-$opt"
    fi
    for gc in gc no-gc; do
        mode="$opt-$gc"
        for case_name in $cases; do
            run "$case_name-$mode"
        done
        printf 'previous\n' > "$tmp/events.log"
        run "log_cases-$mode" "$tmp"
        mkdir "$tmp/$mode"
        run "log_p1-$mode" "$tmp/$mode"
        printf 'INFO "c"\n' | cmp - "$tmp/$mode/service.log"
        printf 'INFO "a long line"\n' | cmp - "$tmp/$mode/service.log.4"
        # Normalize the shell's file-size unit (512 or 1024 bytes) by
        # measuring the limit in a disposable file, never on the host volume.
        (
            trap '' XFSZ
            ulimit -f 1
            dd if=/dev/zero of="$tmp/probe" bs=2048 count=1 2>/dev/null || :
            cap=$(wc -c < "$tmp/probe")
            test "$cap" -ge 512 && test "$cap" -le 1024
            dd if=/dev/zero of="$tmp/$mode/partial.log" bs=1 count=$((cap - 3)) 2>/dev/null
            run "log_write_failure-$mode" "$tmp/$mode"
            test "$(wc -c < "$tmp/$mode/partial.log.1")" -eq "$cap"
            tail -c 3 "$tmp/$mode/partial.log.1" | grep -qx INF
            printf 'INFO "ok"\n' | cmp - "$tmp/$mode/partial.log"
        )
        if [ "${1:-all}" = log-full ]; then disk_full; fi
        echo "passed $mode"
    done
done

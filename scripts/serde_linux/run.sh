#!/bin/sh
set -eu
cd "$(dirname "$0")"
export LC_ALL=C TN_GC_THRESHOLD=1
ulimit -c 0
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
: > "$tmp/empty"
printf balanced > "$tmp/balanced"

# qemu_linux.py supplies the suite and optional optimization filter.
case "${1:-all}" in
    all) ;;
    *) echo "unexpected suite: $1" >&2; exit 2 ;;
esac
case "${2:-both}" in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) echo "unexpected optimization: $2" >&2; exit 2 ;;
esac

# Only the allocation probes emit a marker, and only in no-GC mode.
plain="typed_serde_cases derived_serde_cases extended_serde_cases generic_serde_cases
       serde_fixed_pair const_interface_abi json_cases json_scanner_cases
       json_arena_cases json_document_cases toml_cases"
probes="date_serde_explicit date_serde_derived composed_serde_cases owned_fixed_serde
        serde_directions serde_nested serde_precision serde_flatten serde_flatten_more
        serde_flatten_complete serde_matrix serde_hooks serde_options serde_representations"

run() {
    name="$1-$mode"
    echo "running $name"
    timeout -k 5 120 "./$name" > "$tmp/out" 2> "$tmp/err" || {
        status=$?
        cat "$tmp/out" "$tmp/err" >&2
        echo "$name exited with $status" >&2
        exit "$status"
    }
    if test -s "$tmp/err" || ! cmp "$tmp/$2" "$tmp/out"; then
        cat "$tmp/out" "$tmp/err" >&2
        echo "$name expected $2 stdout and empty stderr" >&2
        exit 1
    fi
    count=$((count + 1))
}

for opt in $opts; do
    for gc in gc no-gc; do
        mode="$opt-$gc"
        count=0
        for program in $plain; do run "$program" empty; done
        expected=empty
        if [ "$gc" = no-gc ]; then expected=balanced; fi
        for program in $probes; do run "$program" "$expected"; done
        # Fail if a newly built fixture was left out of both groups.
        set -- ./*-"$mode"
        test "$count" -eq "$#" || { echo "incomplete suite for $mode" >&2; exit 1; }
        echo "passed $mode"
    done
done

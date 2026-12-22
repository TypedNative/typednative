#!/bin/sh
# Generated with the test expectations from the same checkout as the ELFs.
set -eu
cd "$(dirname "$0")"
export LC_ALL=C
ulimit -c 0
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
case "${2:-both}" in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) exit 2 ;;
esac

execute() {
    name="$1-$mode"
    status=0
    timeout -k 5 60 "./$name" > "$tmp/out" 2> "$tmp/err" || status=$?
}

fail() {
    echo "FAIL $name exit=$status expected: $1" >&2
    cat "$tmp/out" "$tmp/err" >&2
    exit 1
}

check_output() {
    execute "$1"
    # print() omits the terminal newline of the checked-in text file.
    printf '%s' "$2" > "$tmp/expected"
    if ! cmp -s "$tmp/expected" "$tmp/out"; then
        printf '\n' >> "$tmp/expected"
    fi
    if [ "$status" -ne 0 ] || [ -s "$tmp/err" ] || ! cmp -s "$tmp/expected" "$tmp/out"; then
        fail "$2"
    fi
    outputs=$((outputs + 1))
}

check_trap() {
    execute "$1"
    # Require the actual arithmetic abort. Timeout, crashes and loader errors fail.
    if [ "$status" -ne 134 ] || [ -s "$tmp/out" ] || ! grep -Fxq "typednative: $2" "$tmp/err"; then
        fail "$2"
    fi
    traps=$((traps + 1))
}

run_cases() {
@CASES@
}

for opt in $opts; do
    for gc in gc no-gc; do
        mode="$opt-$gc"
        outputs=0
        traps=0
        run_cases
        set -- ./*-"$mode"
        test "$((outputs + traps))" -eq "$#" || { echo "incomplete suite for $mode" >&2; exit 1; }
        echo "$mode outputs=$outputs traps=$traps"
        echo "passed $mode"
    done
done

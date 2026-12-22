#!/bin/sh
# Run the same ELF bundle in a fresh process for each case and ICU profile.
set -eu
case "${1:-}" in
    with-icu) collation=locale_collation ;;
    without-icu) collation=no_icu ;;
    *) echo "usage: sh run.sh with-icu|without-icu" >&2; exit 2 ;;
esac
export LC_ALL=C TN_GC_THRESHOLD=1
cd "$(dirname "$0")"
root=$PWD
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
echo "profile=$1 $(uname -sm) $(getconf GNU_LIBC_VERSION)"
(
    cd tzdb
    # Compile the same IANA release as the runtime, not the host zone database.
    read -r files < ../tzfiles
    zic -d "$tmp/db" $files
)
(
    cd "$tmp/db"
    for ref in reference reference-scalar; do
        TZDIR="$PWD" timeout 120 "$root/$ref" < "$root/unicode.bin"
    done
)
cases=$(cat cases)
test -n "$cases"
count=0
for mode in O0-gc O0-no-gc O2-gc O2-no-gc; do
    for name in "$collation" $cases; do
        program="$name-$mode"
        echo "RUN $1 $program"
        timeout 120 "./$program" > "$tmp/actual" || {
            status=$?
            echo "FAIL $program exit=$status" >&2
            exit "$status"
        }
        if ! cmp "$name.expected" "$tmp/actual"; then
            diff -u "$name.expected" "$tmp/actual" | head -n 30 >&2
            exit 1
        fi
        count=$((count + 1))
    done
done
echo "PASS $1 $count TypedNative executions"

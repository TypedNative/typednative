#!/bin/sh
set -eu
cd "$(dirname "$0")"
export LC_ALL=C TN_PARALLEL_WORKERS=4 TN_GC_THRESHOLD=1
unset TN_PARALLEL_SERIAL
case "${2:-both}" in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) exit 2 ;;
esac
run() {
    name=$1-$mode
    echo "running $name"
    value=$(timeout -k 5 120 "./$name")
    if [ "$2" = counts ]; then
        counts=${value#*|}
        alloc=${counts%/*}
        freed=${counts#*/}
        test "$value" = "$3|$alloc/$freed"
        test "$alloc" -gt 0
        if [ "$gc" = gc ]; then test "$freed" = 0; else test "$alloc" = "$freed"; fi
        echo "$name $counts"
    elif [ "$value" != "$3" ]; then
        printf 'expected <%s>, got <%s>\n' "$3" "$value" >&2
        exit 1
    fi
}
for opt in $opts; do
  for gc in gc no-gc; do
    mode="$opt-$gc"
@CASES@
    echo "passed $mode"
  done
done

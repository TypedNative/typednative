#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "${1:-all}" in all) ;; *) exit 2 ;; esac
case "${2:-both}" in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) exit 2 ;;
esac

for opt in $opts; do
    for gc in gc no-gc; do
        mode=$opt-$gc
        for name in phase63_binary phase63_archive phase63_crypto core_io_completion index_address_fixed_field binary_read_u32; do
            case "$name" in
                core_io_completion) expected=42423342231316 ;;
                *) expected=ok ;;
            esac
            echo "running $name-$mode"
            "./$name-$mode" > actual.txt
            case "$name" in
                index_address_fixed_field) printf 'truetrue4\n' | cmp - actual.txt; continue ;;
                binary_read_u32) printf '2147483649537354' | cmp - actual.txt; continue ;;
            esac
            if ! printf '%s' "$expected" | cmp -s - actual.txt &&
               ! printf '%s\n' "$expected" | cmp -s - actual.txt; then
                echo "unexpected stdout from $name-$mode" >&2
                exit 1
            fi
        done
        echo "passed $mode"
    done
done

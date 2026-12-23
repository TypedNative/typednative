#!/bin/sh
set -eu
cd /gate

matrix() {
    root=$1
    abi=$2
    version=$3
    mkdir -p "$root/tmp"
    ln "tn-$abi" "$root/tn-i5"
    ln string_to_owned.tn "$root/i5.tn"
    chroot "$root" /tn-i5 --version
    for mode in gc owned; do
        set --
        if [ "$mode" = owned ]; then set -- --no-gc; fi
        for opt in -O0 -O2; do
            chroot "$root" /tn-i5 check /i5.tn --emit-llvm "$opt" "$@" > /gate/module.ll
            grep -Fx "target triple = \"x86_64-unknown-linux-$abi\"" /gate/module.ll
        done
        for case in strings control pool; do
            expected=$(cat "$case-$mode.expected")
            for opt in O0 O2; do
                exe=$abi-$case-$mode-$opt
                ln "$exe" "$root/$exe"
                output=$(TN_GC_THRESHOLD=1 chroot "$root" "/$exe")
                if [ "$output" != "$expected" ]; then
                    echo "wrong output $version $exe: $output"
                    exit 1
                fi
                echo "I5 PASS $version $exe"
            done
        done
    done
}

for version in 2.28 2.31 2.36; do
    root=/libc-$version
    dpkg-deb -x ./libc6_"$version"-*.deb "$root"
    chroot "$root" /lib/x86_64-linux-gnu/libc.so.6 | head -1 | grep -F " $version"
    matrix "$root" gnu "$version"
done
test "$(getconf GNU_LIBC_VERSION)" = "glibc 2.39"
matrix / gnu 2.39
mkdir -p /alpine/lib
ln ld-musl-x86_64.so.1 /alpine/lib/
ln -s ld-musl-x86_64.so.1 /alpine/lib/libc.musl-x86_64.so.1
chroot /alpine /lib/ld-musl-x86_64.so.1 2>&1 | grep -Fx 'Version 1.2.5'
matrix /alpine musl alpine

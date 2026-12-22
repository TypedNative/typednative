#!/bin/sh
set -eu
export LC_ALL=C
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
for label in first second; do
    prefix=/opt/$label
    mkdir "$prefix" "/tmp/$label"
    tar xf /gate/candidate.tar -C "$prefix"
    cd "/tmp/$label"
    cp /gate/phase63_binary.tn probe.tn
    TN_RUNTIME_CACHE_DIR="$PWD/rt" "$prefix/bin/tn" build --backend llvm -O2 --no-gc probe.tn -o probe
    test "$(./probe)" = ok
    sha256sum probe
done
cmp /tmp/first/probe /tmp/second/probe
echo "passed independent builds"

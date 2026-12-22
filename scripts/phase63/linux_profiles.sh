#!/bin/sh
set -eu
export LC_ALL=C TN_RUNTIME_CACHE_DIR=/tmp/rt
unset TN_TLS_PREBUILT_DIR TN_TLS_PREBUILT_SHA256 TN_TLS_PROFILE
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
# Unpacking debs skips the distro's shell setup (same as phase 51).
test -x /bin/sh || ln -sf /usr/bin/dash /bin/sh
/bin/sh -c 'command -v perl && command -v make && command -v ar'
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
clang --version
mkdir /opt/tn63
tar xf install.tar -C /opt/tn63
cd /opt/tn63
sha256sum -c --quiet checksums
export PATH="/opt/tn63/bin:$PATH"
mkdir /tmp/work
cd /tmp/work
expected=$1
for feature in aes pclmulqdq avx2; do
    if [ "$feature" = aes ] && [ "$expected" = portable ]; then
        if grep -qw aes /proc/cpuinfo; then exit 1; fi
    else
        grep -qw "$feature" /proc/cpuinfo
    fi
done
for opt in 0 2; do
    for gc in gc no-gc; do
        mode=O$opt-$gc
        flags=
        if [ "$gc" = no-gc ]; then flags=--no-gc; fi
        echo "building $expected $mode"
        trace="$PWD/$mode.trace"
        CC_PRINT_OPTIONS=1 CC_PRINT_OPTIONS_FILE="$trace" tn build --backend llvm "-O$opt" $flags /gate/phase63_crypto.tn -o "$mode" > build.log 2>&1 &
        job=$!
        while kill -0 "$job" 2>/dev/null; do
            sleep 15
            if [ -d "$TN_RUNTIME_CACHE_DIR/tls-provider/tn_build" ]; then
                find "$TN_RUNTIME_CACHE_DIR/tls-provider/tn_build" -name '*.o' | wc -l > objects
                if [ "$(cat objects)" -gt 0 ]; then echo "objects $(cat objects)"; fi
            fi
        done
        wait "$job" || { tail -30 build.log; exit 1; }
        lib=$(grep -oE '/tmp/rt/tls-provider/[0-9a-f]+/libcrypto\.a' "$trace" | tail -1)
        test -f "$lib" || { tail -c 2000 "$trace"; exit 1; }
        header=$(dirname "$lib")/include/openssl/configuration.h
        test -s "$header"
        actual=asm
        if grep -q OPENSSL_NO_ASM "$header"; then actual=portable; fi
        test "$actual" = "$expected"
        ar t "$lib" > members
        if grep -q 'aesni-x86_64' members; then test "$expected" = asm; else test "$expected" = portable; fi
        test "$(./"$mode")" = ok
        echo "passed $expected $mode"
    done
done

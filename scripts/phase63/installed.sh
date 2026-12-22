#!/bin/sh
set -eu
export LC_ALL=C TN_RUNTIME_CACHE_DIR=/tmp/rt
cd /gate
for package in ./*.deb; do dpkg-deb -x "$package" /; done
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
clang --version
mkdir /opt/tn63
tar xf install.tar -C /opt/tn63
cd /opt/tn63
sha256sum -c --quiet checksums
export PATH="/opt/tn63/bin:$PATH"
mkdir /tmp/work
cd /tmp/work
cases="phase63_crypto phase63_archive phase63_binary core_io_completion index_address_fixed_field binary_read_u32 archive_crypto"
if test -f /gate/release.list; then
    cases=$(cat /gate/release.list)
    test -n "$cases"
fi
for opt in 0 2; do
    export TN_TLS_PREBUILT_DIR=/opt/tn63/linux$opt
    TN_TLS_PREBUILT_SHA256=$(cat "$TN_TLS_PREBUILT_DIR.pin")
    export TN_TLS_PREBUILT_SHA256
    for gc in gc no-gc; do
        mode=O$opt-$gc
        flags=
        if [ "$gc" = no-gc ]; then flags=--no-gc; fi
        for name in $cases; do
            echo "building $name-$mode"
            CC_PRINT_OPTIONS=1 CC_PRINT_OPTIONS_FILE="$PWD/$name-$mode.trace" TN_INCR_LOG=1 \
                tn build --backend llvm "-O$opt" $flags "/gate/$name.tn" -o "$name-$mode" 2>build.log || { tail -25 build.log; exit 1; }
            mkdir "$name-$mode.work"
            (cd "$name-$mode.work" && "../$name-$mode") > actual
            case "$name" in
                core_io_completion) expected=42423342231316 ;;
                index_address_fixed_field) expected=truetrue4 ;;
                binary_read_u32) expected=2147483649537354 ;;
                *) expected=ok ;;
            esac
            test "$(cat actual)" = "$expected"
            echo "ok $name-$mode"
        done
        # Inspect the link job, then replay in the same project.
        crypto_trace="phase63_crypto-$mode.trace"
        grep -q 'libcrypto\.a' "$crypto_trace"
        if grep -q 'libssl\.a' "$crypto_trace" || grep -Eq 'lib(crypto|ssl)\.a' "phase63_archive-$mode.trace"; then
            echo "unexpected provider dependency"; exit 1
        fi
        cp "archive_crypto-$mode" again
        if TN_TLS_PROVIDER_DIR=/missing tn build --backend llvm "-O$opt" $flags /gate/archive_crypto.tn -o "archive_crypto-$mode" 2>missing.log; then
            echo "warm cache hid missing provider"; exit 1
        fi
        grep -q 'E0803' missing.log
        TN_INCR_LOG=1 tn build --backend llvm "-O$opt" $flags /gate/archive_crypto.tn -o "archive_crypto-$mode" 2>replay.log
        grep -q 'incr: hit .*verified LLVM module' replay.log || { cat replay.log; exit 1; }
        test "$(./archive_crypto-$mode)" = ok
        cmp "archive_crypto-$mode" again
        echo "passed $mode"
    done
done

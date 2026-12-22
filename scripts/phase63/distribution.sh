#!/bin/sh
set -eu
export LC_ALL=C TN_RUNTIME_CACHE_DIR=/tmp/rt
unset TN_TLS_PREBUILT_DIR TN_TLS_PREBUILT_SHA256 TN_TLS_PROVIDER_DIR TN_CARES_PROVIDER_DIR TN_TLS_PROFILE
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /bin/sh || ln -sf /usr/bin/dash /bin/sh
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
mkdir /opt/tn64 /tmp/work
tar xf install.tar -C /opt/tn64
cd /opt/tn64
sha256sum -c --quiet checksums
export PATH="/opt/tn64/bin:$PATH"
cd /tmp/work
cp /gate/distribution.tn .
for opt in 0 2; do
    for gc in gc no-gc; do
        mode=O$opt-$gc
        flags=
        if [ "$gc" = no-gc ]; then flags=--no-gc; fi
        echo "building $mode"
        build() {
            tn build --backend llvm "-O$opt" $flags distribution.tn -o "$mode"
        }
        build >build.log 2>&1 || { tail -30 build.log; exit 1; }
        test "$(./"$mode")" = ok
        for provider in cares tls; do
            path=/opt/tn64/share/typednative/$provider
            mv "$path" "$path.off"
            if build >missing.log 2>&1; then echo "missing $provider accepted"; exit 1; fi
            mv "$path.off" "$path"
            grep -q 'E0803' missing.log && grep -q "installed $provider provider" missing.log || { cat missing.log; exit 1; }
        done
        build >replay.log 2>&1 || { tail -30 replay.log; exit 1; }
        test "$(./"$mode")" = ok
        echo "passed $mode"
    done
done

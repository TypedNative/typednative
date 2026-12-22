#!/bin/sh
set -eu
export LC_ALL=C PATH="/opt/rust/bin:$PATH" CARGO_HOME=/tmp/cargo HOME=/root
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
test -x /usr/bin/cc || ln -s clang-18 /usr/bin/cc
mkdir /opt/rust
for component in rustc rust-std cargo; do
    tar xf "$component.tar" -C /opt/rust
    rm "$component.tar"
done
rustc -V
cargo -V
clang --version
if test "$1" = tools; then echo "passed tools"; exit 0; fi
export TN_DISTRIBUTION=1 CARGO_INCREMENTAL=0
for name in first independent-second; do
    mkdir "/tmp/$name"
    cd "/tmp/$name"
    tar xf /gate/source.tar
    export RUSTFLAGS="--remap-path-prefix=$PWD=/typednative -Cstrip=debuginfo"
    cargo build --locked --offline --release -j 4 -p driver --bin tn --target x86_64-unknown-linux-gnu
    cp target/x86_64-unknown-linux-gnu/release/tn "/tmp/tn-$name"
    sha256sum "/tmp/tn-$name"
    "/tmp/tn-$name" check crates/driver/tests/phase63_binary.tn
done
cmp /tmp/tn-first /tmp/tn-independent-second
echo "passed build"

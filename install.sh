#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
manager=$root/tn-sdk
if [ ! -x "$manager" ]; then manager=$root/tools/target/release/tn-sdk; fi
if [ ! -x "$manager" ]; then
    echo 'Missing tn-sdk. From a trusted checkout run cargo build --locked --release --manifest-path tools/Cargo.toml -p tn-sdk --target-dir tools/target' >&2
    exit 2
fi
exec "$manager" "$@"

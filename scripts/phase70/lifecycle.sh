#!/bin/sh
# This script runs only inside the disposable, diskless Ubuntu guest.
set -eu
cd /gate
export HOME=/tmp TN_DAEMON=0 TN_RUNTIME_CACHE_DIR=/tmp/rt TN_INCR_DIR=/tmp/inc
current=/gate
prefix='/tmp/test profile'
tn="$prefix/sdk/bin/tn"
manager=/gate/test-manager
original=/gate/tn-sdk-0.0.2-linux-x64
reject() {
    reason=$1
    shift
    status=0
    "$@" >/tmp/rejection 2>&1 || status=$?
    cat /tmp/rejection
    test "$status" -eq 2
    grep -Fq "TypedNative SDK: $reason" /tmp/rejection
}
version() {
    test "$("$tn" --version)" = "tn $1"
    "$tn" sdk list --json
}
matrix() {
    phase=$1
    "$tn" doctor --json
    "$tn" init "$phase"
    (
        cd "$phase"
        "$tn" check
        "$tn" test
        for opt in -O0 -O2; do
            for memory in gc owned; do
                flags=''
                if test "$memory" = owned; then flags=--no-gc; fi
                export TN_INCR_DIR="/tmp/$phase-$opt-$memory"
                TN_NATIVE_LOG=1 "$tn" build "$opt" $flags -o /tmp/example 2>/tmp/native.log || {
                    cat /tmp/native.log
                    exit 1
                }
                grep "native-pack hit object-" /tmp/native.log >>/tmp/hits-"$phase"
                test "$(/tmp/example)" = "Hello, TypedNative"
                test "$("$tn" run "$opt" $flags)" = "Hello, TypedNative"
                echo "I3 $phase $opt $memory"
            done
        done
        test "$(sort -u /tmp/hits-"$phase" | wc -l)" -eq 4
    )
}
for tool in clang cc gcc ld zig cargo python3 rustc git minisign ssh-keygen code; do
    if command -v "$tool"; then exit 1; fi
done
test ! -e /usr/include/stdio.h
mkdir /tmp/old
for file in old-*; do mv "$file" "/tmp/old/${file#old-}"; done
cd /tmp
reject 'invalid Minisign signature' "$original" install --version 0.0.2 --prefix "$prefix" --offline "$current" --no-path
test ! -e "$prefix"
"$manager" install --version 0.0.2 --prefix "$prefix" --offline "$current"
. /tmp/.profile
test "$(command -v tn)" = "$tn"
version 0.0.2
matrix clean
reject 'Cannot find VS Code' "$tn" sdk vscode --offline "$current"
mkdir /tmp/cli
export PATH=/tmp/cli:$PATH
cat >/tmp/cli/code <<'EOF'
#!/bin/sh
set -eu
echo called >>/tmp/invocations
if test "$1" = --install-extension; then
    test "$2" = typednative-linux-x64-0.1.0.vsix
    test "$PWD" != /gate
    cmp "$2" "/gate/$2"
    echo "$PWD" >/tmp/stage
elif test "$1" = --list-extensions && test "$2" = --show-versions; then
    echo typednative.typednative@0.1.0
else
    exit 1
fi
EOF
chmod +x /tmp/cli/code
vsix=/gate/typednative-linux-x64-0.1.0.vsix
mv "$vsix.minisig" good
cp /gate/SHA256SUMS.minisig "$vsix.minisig"
reject 'Invalid VSIX signature' "$tn" sdk vscode --offline "$current"
mv good "$vsix.minisig"
mv "$vsix" original
echo corrupt >"$vsix"
reject 'VSIX checksum mismatch' "$tn" sdk vscode --offline "$current"
mv original "$vsix"
test ! -e /tmp/invocations
"$tn" sdk vscode --offline "$current"
test "$(wc -l </tmp/invocations)" -eq 2
test ! -e "$(cat /tmp/stage)"
"$manager" uninstall --prefix "$prefix"
test ! -e "$prefix"
if grep -q TypedNative /tmp/.profile; then exit 1; fi
echo "I3 clean uninstall and signed editor handoff"
# The original, non-standalone SDK needs Clang for doctor and the rollback build.
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /bin/sh || ln -s /usr/bin/dash /bin/sh
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
cd /tmp
"$original" install --version 0.0.1 --offline /tmp/old --prefix "$prefix" --no-path
version 0.0.1
# Recreate the single-version installer layout from the authenticated payload.
mv "$prefix" /tmp/legacy
mkdir "$prefix"
mv /tmp/legacy/versions/0.0.1/sdk "$prefix/"
cp /gate/single.json "$prefix/receipt.json"
mv /gate/v0.0.2.tag /tmp/good-tag
cp /tmp/old/v0.0.1.tag /gate/v0.0.2.tag
reject 'invalid SSH signature or tag binding' "$manager" update --version 0.0.2 --offline /gate --prefix "$prefix"
test "$("$tn" --version)" = "tn 0.0.1"
cmp /gate/single.json "$prefix/receipt.json"
mv /tmp/good-tag /gate/v0.0.2.tag
"$manager" update --version 0.0.2 --offline /gate --prefix "$prefix"
version 0.0.2
matrix upgraded
reject 'cannot remove active SDK' "$tn" sdk uninstall 0.0.2
reject 'refusing downgrade' "$tn" sdk update 0.0.1 --offline /tmp/old
version 0.0.2
"$tn" sdk use 0.0.1
version 0.0.1
test "$("$tn" +0.0.2 --version)" = "tn 0.0.2"
"$tn" doctor --json
for opt in -O0 -O2; do
    for memory in gc owned; do
        flags=''
        if test "$memory" = owned; then flags=--no-gc; fi
        "$tn" build /gate/runtime.tn "$opt" $flags -o /tmp/rollback
        test "$(/tmp/rollback)" = ok
        echo "I3 rollback $opt $memory"
    done
done
"$tn" sdk update 0.0.2 --offline /gate
version 0.0.2
"$tn" sdk uninstall 0.0.1
test ! -e "$prefix/versions/0.0.1"
"$manager" uninstall --prefix "$prefix"
test ! -e "$prefix"
echo TN_I3_PASS

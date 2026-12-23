set -eu
cd /gate
export HOME=/tmp TN_DAEMON=0 TN_RUNTIME_CACHE_DIR=/tmp/rt TN_INCR_DIR=/tmp/inc
for tool in clang cc gcc ld zig python3 rustc cargo git minisign ssh-keygen; do
    if command -v "$tool"; then exit 1; fi
done
test ! -e /usr/include/stdio.h
manager=/gate/tn-sdk-0.0.2-linux-x64
"$manager" install --offline /gate --version v0.0.2
. "$HOME/.profile"
cd /tmp
test "$(tn --version)" = "tn 0.0.2"
tn doctor --json
tn init hello
cd hello
tn check
test "$(tn run)" = "Hello, TypedNative"
tn test
tn build -O2
for opt in -O0 -O2; do
    for memory in gc owned; do
        flags=''
        if test "$memory" = owned; then flags=--no-gc; fi
        TN_NATIVE_LOG=1 TN_INCR_DIR="/tmp/check-$opt-$memory" tn build "$opt" $flags -o /tmp/example 2>/tmp/native.log || {
            cat /tmp/native.log
            exit 1
        }
        grep "native-pack hit object-" /tmp/native.log >>/tmp/runtime-hits
        test "$(/tmp/example)" = "Hello, TypedNative"
        test "$(tn run "$opt" $flags)" = "Hello, TypedNative"
        echo "passed $opt $memory"
    done
done
test "$(sort -u /tmp/runtime-hits | wc -l)" -eq 4
cat /tmp/runtime-hits
cd /tmp
# The packaged Zig driver must not rebuild either runtime during the first project.
if test -d "$HOME/.local/share/typednative/managed/versions/0.0.2/sdk/bin/native/linux-gnu/tn-rt"; then
    test -d "$HOME/.cache/zig"
    test -z "$(find "$HOME/.cache/zig" -name 'lib*rt.a' -print)"
fi
"$manager" uninstall
test ! -e "$HOME/.local/share/typednative/managed"
if grep -q TypedNative "$HOME/.profile"; then exit 1; fi
echo TN_68_OK

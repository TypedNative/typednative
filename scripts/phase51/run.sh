#!/bin/sh
# Native Ubuntu guest. Only the Rust test drivers and tn are cross-built.
set -eu
cd /gate
export LC_ALL=C TN_TEST_SCRATCH=/tmp/phase51 TN_RUNTIME_CACHE_DIR=/tmp/runtime
export TN_TEST_TN=/gate/profile.sh TN_PHASE51_TN=/gate/tn
mkdir -p "$TN_TEST_SCRATCH" "$TN_RUNTIME_CACHE_DIR"
for package in ./*.deb; do
    dpkg-deb -x "$package" /
done
# The base image is unpacked without package maintainer scripts.
test -x /bin/sh || ln -sf /usr/bin/dash /bin/sh
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
if ! test -x /usr/bin/kill; then
    printf '%s\n' '#!/bin/sh' 'kill "$@"' > /usr/bin/kill
    chmod +x /usr/bin/kill
fi
clang --version
unset TN_STD_CLI_FIXTURE_UNSET
run_test() {
    label=$1
    shift
    echo "running $profile $label"
    log="$TN_TEST_SCRATCH/$label.log"
    if timeout -k 10 1200 "$@" --test-threads=1 --color never > "$log" 2>&1 &&
        grep -Eq '^test result: ok\. [1-9][0-9]* passed' "$log"; then
        echo "ok $profile $label"
    else
        echo "FAIL $profile $label"
        cat "$log"
        return 1
    fi
}

join_batch() {
    for pid in $batch; do
        wait "$pid" || failed=1
    done
    batch=""
    count=0
}

result=0
for profile in "$@"; do
    export TN_PHASE51_OPT="-${profile%%-*}" TN_PHASE51_MODE="${profile#*-}"
    failed=0
    echo "running $profile std_cli_parser"
    timeout 300 "$TN_TEST_TN" build std_cli_parser.tn -o /tmp/cli
    timeout 30 /tmp/cli > /tmp/actual
    cmp std_cli_parser.expected /tmp/actual
    echo "ok $profile std_cli_parser"

    # Keep suites with live deadlines out of the concurrent compiler batch.
    for suite in ./os_process-* ./os_signal-* ./os_pipe-* ./os_watch-*; do
        run_test "${suite%%-*}" "$suite" || failed=1
    done
    if test -f stress; then
        run_test stress ./os_process-* --ignored --exact process_stress || failed=1
    fi
    batch=""
    count=0
    for suite in ./os_*-*; do
        case "$suite" in
            ./os_process-*|./os_signal-*|./os_pipe-*|./os_watch-*) continue ;;
        esac
        run_test "${suite%%-*}" "$suite" &
        batch="$batch $!"
        count=$((count + 1))
        if test "$count" = 3; then join_batch; fi
    done
    join_batch
    if test "$failed" = 0; then echo "passed $profile"; else result=1; fi
done
exit "$result"

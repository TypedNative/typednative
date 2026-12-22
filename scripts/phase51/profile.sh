#!/bin/sh
set -eu
case "$TN_PHASE51_MODE" in
    gc) ;;
    no-gc) set -- "$@" --no-gc ;;
    *) exit 2 ;;
esac
exec "$TN_PHASE51_TN" "$@" --backend llvm "$TN_PHASE51_OPT"

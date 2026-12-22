#!/bin/sh
# Use an isolated Ubuntu userspace. No package changes on the host.
set -eu
bundle=$(realpath "${1:?expected the test bundle directory}")
test -f "$bundle/run.sh"
docker run --rm -v "$bundle:/suite:ro" ubuntu:24.04 sh -ec '
    apt-get update -qq
    apt-get install -y --no-install-recommends diffutils libc-bin
    sh /suite/run.sh without-icu
    apt-get install -y --no-install-recommends libicu74
    dpkg-query -W libicu74
    sh /suite/run.sh with-icu
'

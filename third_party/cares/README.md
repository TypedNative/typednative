# Offline c-ares 1.34.9

Unmodified library C sources and headers from the official security release.
The archive SHA-256 in manifest.json matches the official release announcement.
MIT terms and copyright notices are retained in c-ares-1.34.9/LICENSE.md and sources.
Tests, tools, docs and alternate build systems are omitted. sources.txt is the
upstream src/lib/Makefile.inc CSOURCES list, including platform-guarded files.

Builds use the existing clang and llvm-ar (Windows) or ar (Linux). No downloads,
CMake, make, configure, or incidental system c-ares installations are used.
Windows uses the upstream handcrafted config-win32.h. ares_config-linux.h was
generated offline on tn-linux (x86_64 glibc, Zig clang) with upstream configure
--disable-shared --enable-static --disable-tests; it is pinned, not regenerated
during user builds. The static library retains thread-safety; the runtime does
not enable c-ares event threads. Unsupported targets fail explicitly.

TN_CARES_PROVIDER_DIR overrides the bundle root for packaged installations.
Otherwise discovery checks the checkout and share/typenative/cares beside tn.
Every consumed input is SHA-256 checked against the compiler's embedded list.
Output archives and copied headers have SHA-256 completion records, published
under the source/config/toolchain/flags fingerprint.

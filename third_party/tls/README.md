# Offline native TLS provider

OpenSSL **3.5.9 LTS**, released 2026-09-29, maintained upstream through
2030-04-08. Release/security review: 2026-11-30.

* Official release: https://github.com/openssl/openssl/releases/tag/openssl-3.5.9
* Maintenance: https://www.openssl-library.org/source/
* Archive: https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz
* Official SHA256: https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz.sha256
* Archive SHA256: `603f5602e2eef00d77fbd429d34dcd5822bb301757a1bc9cdb24c670f1eb859a`.

The official archive and its checksum were obtained separately from the
publisher. All retained sources are byte-for-byte unchanged. `manifest.json`
and `SHA256SUMS` record every retained file. OpenSSL's Apache-2.0 license and
copyright notices remain in their original files; bundled Perl Text::Template
and other embedded third-party notices are retained too. No submodule or
dependency is fetched separately. Test/doc/demo/CI payloads are omitted, while
their build metadata and notices are retained for unmodified Configure.

## Offline updates and installation

Acquire the official archive separately; the updater itself has no networking:

```text
python scripts/update_tls_provider.py /path/to/openssl-3.5.9.tar.gz
python scripts/update_tls_provider.py --check
```

For a future release, review official security advisories and support lifetime,
transitive licenses, Configure compatibility and native contract tests, then
update the script's version/SHA256 and this record. Regenerate only from the
official release archive and run Windows/Linux native tests. Do not substitute
an installed OpenSSL or GitHub's automatic source snapshot.

Install this **entire directory** as `share/typednative/tls` beside the compiler,
or at the parent of the compiler's `bin` directory. Discovery order is explicit
`TN_TLS_PROVIDER_DIR`, the build-time checkout if present, then those installed
locations. For a cross-built Linux compiler, copy this directory to Linux
storage and set `TN_TLS_PROVIDER_DIR=/absolute/linux/path/to/tls`.

The selected canonical path participates in the cache key. Before cache use,
the compiler validates the manifest against its embedded release pin, every
retained source against embedded exact SHA256 checksums, and Configure options
against the compiled production profile. An invalid explicit override errors;
it never falls back to a different provider. Sources and installed bundles are
read-only inputs: generated files live exclusively in the native cache.

## Profile and integration duties

`configure-options.txt` is the production Configure profile: static libraries,
no tests/apps/docs, assembly, legacy provider, loadable modules/DSO/engines,
automatic config loading, console UI, TLS1.0/1.1/1.2/SSL3/DTLS, PSK, SRP,
compression, QUIC, HTTP or OCSP. The default crypto provider is built into
libcrypto. No dynamic OpenSSL installation, module search or OS roots is
required. OS CSPRNG and upstream threading remain enabled.

The native bridge must explicitly select TLS1.3, `TLS_AES_128_GCM_SHA256`,
P-256/P-384, RSA2048..4096 and SHA256/SHA384, reject unsupported keys/containers,
set the application's verification time with `X509_VERIFY_PARAM_set_time`,
supply only explicit trust, and enforce certificate/message/resource limits.
The build profile is not a claim that all public TLS contracts are implemented.
There is no compile-time clock replacement: OpenSSL verification parameters
carry the caller's time per context.

Mbed TLS 4.1.2 was rejected for this implementation because its unmodified
TLS1.3 certificate parser rejects a certificate-list length >=65536; its
handshake buffering has additional lower bounds. These are provider limitations,
not changes to TypedNative's frozen limits. The superseded feasibility/build
work is retained only under `target/tls-mbedtls-build-backup`, outside delivery.

## Lazy build API and tools

`link::tls_provider::build(cache_root, &Target, opt, shared)` returns
`Provider { compile_args, archives, libs }`: generated provider include flags,
then libssl/libcrypto in link order and the target's system libraries.
The driver selects it through discovered standard-library `std.net.tls` module
identity, including aliases/re-exports. TCP-only programs neither fingerprint
nor build/link this dependency. TLS remains its own fragment, separate from net.

```text
cargo run -q -p link --example tls_provider -- target/tls-provider-native
```

The example prints `compile_arg=`, `archive=` and `lib=` lines for native tests.
Cold builds run only unmodified `perl Configure` and `make build_libs`:

* Windows x64 MSVC: complete native Perl (for example Strawberry Perl), nmake,
  clang-cl, llvm-lib and the Windows SDK. nmake can be discovered through
  VCToolsInstallDir or Visual Studio's vswhere. Git's bundled Perl may be
  incomplete and is not a substitute for the required toolchain.
* Linux x64: Perl, GNU make, clang and ar/ranlib. Zig-backed clang/ar/ranlib
  wrappers are supported when exposed as ordinary executable paths.
* `TN_TLS_PERL`, `TN_TLS_MAKE`, `TN_TLS_CC`, `TN_TLS_AR` select explicit tools;
  otherwise the corresponding PERL/MAKE/CC/AR environment or platform defaults
  are used. These are executable paths, not shell commands.

Missing tools fail explicitly; the compiler does not install or download them.
Cross-OS or non-x64 targets fail as Unsupported before Configure. Tool versions,
source/configuration content, target/CPU/features, optimization/PIC and compiler/
SDK environment enter the native key. Executable keys also include provider
inputs and the embedded TLS bridge/header. Generated headers and archives are
published atomically as one size-validated bundle; incomplete/truncated bundles
are rebuilt. Concurrent cold builds use independent work directories.

Local Windows test-tool bootstrap only: portable Strawberry Perl 5.40.5.1 was
downloaded from the publisher's release listed in https://strawberryperl.com/releases.json,
SHA256 `6619fe7eeef921ccddb4aac3972fb602a0c690a3074205b863ade998d7bc79a6`.
It lives under `target/tls-build-tools/strawberry`; set `TN_TLS_PERL` to its
`perl/bin/perl.exe` for local reproduction. This tool is not a vendored runtime
dependency and no compiler build path downloads it.

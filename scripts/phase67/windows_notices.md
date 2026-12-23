# Windows GNU compiler components

Local evaluation package from [LLVM-MinGW 20261215 UCRT x86_64](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215).
All upstream files are unmodified. See manifest.json for paths, sizes and
SHA-256 digests. The manifest is an inventory, not a release signature.

- LLVM, Clang, LLD, compiler-rt, libc++ and libunwind are distributed under
  Apache-2.0 WITH LLVM-exception with additional notices for legacy and
  third-party code. See LICENSE.TXT and the notices in individual headers.
- MinGW-w64 C headers, CRT objects and import libraries use the project
  license (ZPL 2.1) and component-specific terms. Preserve all COPYING files
  in x86_64-w64-mingw32/share/mingw32. When distributing linked executables
  review and carry the applicable COPYING.MinGW-w64-runtime.txt notices.
- Windows system DLLs, including the Universal CRT, come from Windows.
  No Microsoft SDK, Visual Studio binaries or redistributable installer are
  included. This subset omits GCC, GNU binutils, profiling tools, the MinGW
  wrapper, Python and debugger tools.

THIRD_PARTY.txt includes project licenses and additional notices for
LLVM Support (BLAKE3, xxHash, OpenBSD regex and strlcpy, MD5, Unicode
conversion and SipHash), libc++ Ryu and the embedded libc++abi.
The source revision and paths appear alongside the notices.
Re-audit these components when updating the upstream compiler.

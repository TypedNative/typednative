"""Check multi-block frame interoperability and allocation limits using native providers."""
import ctypes as c
import random
from pathlib import Path
import os
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[3]
U = c.c_size_t


def exercise(name, lib):
    def fn(suffix, result, *params):
        call = getattr(lib, f"tn_{name}_{suffix}")
        call.argtypes, call.restype = params, result
        return call

    start = fn("open", U, c.c_int, c.c_uint64, c.c_uint64)
    step = fn("step", c.c_int, U, c.c_char_p, U, c.c_void_p, c.POINTER(U), c.POINTER(U))
    close = fn("close", None, U)

    def run(data, encode, chunk=4096, output=1 << 24, memory=1 << 24):
        state = start(encode, output, memory)
        if not state:
            return 6, b""
        try:
            scratch = c.create_string_buffer(4128)
            pos, result = 0, bytearray()
            while True:
                part = data[pos:pos+chunk]
                used, made = U(), U()
                rc = step(state, part, len(part), scratch, c.byref(used), c.byref(made))
                assert used.value <= len(part) and made.value <= len(scratch)
                assert used.value or made.value or rc
                pos += used.value
                result.extend(scratch.raw[:made.value])
                assert len(result) <= output
                if rc:
                    return rc, bytes(result)
        finally:
            close(state)

    if name == "zstd":
        from compression import zstd as reference
    else:
        from cramjam import lz4 as reference
    for raw in (b"", b"abc", b"a" * 550000, random.Random(63).randbytes(360011)):
        rc, packed = run(raw, True)
        assert rc == 1 and bytes(reference.decompress(packed)) == raw
        independent = bytes(reference.compress(raw))
        for wire in [packed, independent]:
            assert run(wire, False, output=len(raw)) == (1, raw)
            assert run(wire, False, chunk=37) == (1, raw)
            assert run(wire[:-1], False)[0] == 3
            assert run(wire + wire, False)[0] == 2
            if raw:
                assert run(wire, False, output=len(raw)-1)[0] == 5
        assert run(raw, True, output=len(packed)) == (1, packed)
        assert run(raw, True, output=len(packed)-1)[0] == 5
    for encode, data in [(True, raw), (False, packed)]:
        low, high = 0, 1 << 24
        while high-low > 1:
            budget = (low + high) // 2
            rc, _ = run(data, encode, memory=budget)
            assert rc in [1, 6], (name, encode, budget, rc)
            if rc == 6:
                low = budget
            else:
                high = budget
        assert run(data, encode, memory=low)[0] == 6
        assert run(data, encode, memory=high)[0] == 1
        print(name, "encode" if encode else "decode", high, flush=True)


def main():
    for name in ("zstd", "lz4"):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            prefix = b"#define TN_FRAME_ZSTD\n" if name == "zstd" else b""
            src = prefix + b"#include <stddef.h>\n" + (ROOT / f"third_party/{name}/{name}.inc").read_bytes()
            (path / "provider.c").write_bytes(src + b"\n" + (ROOT / "crates/runtime-c/src/archive_frame.c").read_bytes())
            flags = []
            if os.name == "nt":
                flags = [f"-Wl,/export:tn_{name}_{k}" for k in ("open", "close", "step")]
            else:
                flags = ["-fPIC"]
            subprocess.run(["clang", "-shared", "-O2", "provider.c", "-o", "provider.dll", *flags],
                           check=True, cwd=path)
            lib = c.CDLL(str(path / "provider.dll"))
            try:
                exercise(name, lib)
            finally:
                if os.name == "nt":
                    import _ctypes
                    _ctypes.FreeLibrary(lib._handle)


if __name__ == "__main__":
    main()

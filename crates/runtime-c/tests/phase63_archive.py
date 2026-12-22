"""Standalone interoperability tests. Run with a configured MSVC or cc."""
import ctypes as c
import gzip
import os
from pathlib import Path
import random
import subprocess
import shutil
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[3]
SRC = ROOT / "crates/runtime-c/src"
PARTS = [SRC / "archive_prefix.inc", ROOT / "third_party/zlib/inflate.inc", SRC / "archive.c"]


def exercise(lib):
    word = c.c_size_t
    lib.tn_archive_open.argtypes = [c.c_int32, c.c_uint64, c.c_uint64]
    lib.tn_archive_open.restype = word
    lib.tn_archive_step.argtypes = [word, c.c_char_p, word, c.c_char_p,
                                    c.POINTER(word), c.POINTER(word)]
    lib.tn_archive_close.argtypes = [word]
    lib.tn_archive_close.restype = None

    def run(data, mode=0, limit=2**64-1, memory=131072, chunk=4096):
        state = lib.tn_archive_open(mode, limit, memory)
        if not state:
            return 6, b""
        pos = 0
        result = bytearray()
        buf = c.create_string_buffer(4128)
        used, made = word(), word()
        try:
            while True:
                part = data[pos:pos+chunk]
                rc = lib.tn_archive_step(state, part, len(part), buf, c.byref(used), c.byref(made))
                assert used.value <= len(part) and made.value <= len(buf)
                pos += used.value
                result.extend(buf.raw[:made.value])
                assert len(result) <= limit
                if rc:
                    return rc, bytes(result)
                assert used.value or made.value
        finally:
            lib.tn_archive_close(state)

    for raw in (b"", b"abc", b"a"*200000, random.Random(63).randbytes(65537)):
        packed = gzip.compress(raw, mtime=0)
        for chunk in (1, 4096):
            assert run(packed, limit=len(raw), chunk=chunk) == (1, raw)
            assert run(packed[:-1], limit=len(raw), chunk=chunk)[0] == 3
            assert run(packed+packed, chunk=chunk)[0] == 2
            if raw:
                assert run(packed, limit=len(raw)-1, chunk=chunk)[0] == 5
        rc, encoded = run(raw, True)
        assert rc == 1 and gzip.decompress(encoded) == raw
        assert run(raw, True, len(encoded)) == (1, encoded)
        assert run(raw, True, len(encoded)-1)[0] == 5
        for at in (-8, -4):
            corrupt = bytearray(packed)
            corrupt[at] ^= 1
            assert run(bytes(corrupt))[0] == 4
    repeated = b"TypeNative gzip " * 4096
    rc, compressed = run(repeated, True)
    assert rc == 1 and gzip.decompress(compressed) == repeated
    assert len(compressed) * 10 < len(repeated)
    assert compressed[10] & 7 == 2  # non-final fixed Huffman block
    assert run(compressed, limit=len(repeated)) == (1, repeated)
    print(f"repetitive: {len(repeated)} -> {len(compressed)} bytes")

    # A short budget inside a fixed block must publish none of that step.
    first = repeated[:4096]
    rc, single = run(first, True)
    assert rc == 1
    block_end = len(single) - 13  # final empty stored block and trailer
    assert run(first, True, block_end - 1) == (5, b"")
    assert run(first, True, block_end) == (5, single[:block_end])
    assert run(first, True, len(single)) == (1, single)

    # Keep one-byte progress and exercise transitions between block types.
    assert len(run(b"abc", True, chunk=1)[1]) == 41
    rng = random.Random(63)
    mixed = repeated[:4096] + rng.randbytes(4096) + bytes(range(256))*20
    for chunk in (3, 127, 258, 4095, 4096):
        rc, wire = run(mixed, True, chunk=chunk)
        assert rc == 1 and gzip.decompress(wire) == mixed
        assert run(mixed, True, len(wire), chunk=chunk) == (1, wire)
        assert run(mixed, True, len(wire)-1, chunk=chunk)[0] == 5
    for distance in (1, 2, 3, 4, 5, 8, 13, 32, 65, 257, 513, 1025, 2049, 3073):
        pattern = rng.randbytes(distance)
        sample = (pattern * (4096//distance + 1))[:4096]
        rc, wire = run(sample, True)
        assert rc == 1 and gzip.decompress(wire) == sample
    # Exercise short matches and the length-code boundaries up to 258.
    for length in range(3, 260):
        pattern = rng.randbytes(length)
        sample = pattern + pattern + b"\x00"*512
        rc, wire = run(sample, True)
        assert rc == 1 and gzip.decompress(wire) == sample
    assert run(repeated, True, memory=16384)[0] == 6
    assert run(b"")[0] == 3
    assert run(b"bad")[0] == 2
    assert run(packed, memory=0)[0] == 6
    assert run(packed, memory=30000)[0] == 6
    # Independent ABI oracles. Do not derive these from the implementation
    # or from the successful run found by the binary search below.
    encoder, decoder, window = ((16512, 23664, 56432) if os.name == "nt"
                                else (16536, 23696, 56464))
    empty = gzip.compress(b"", mtime=0)
    abc = gzip.compress(b"abc", mtime=0)
    for threshold, encode, data, expected in (
        (encoder, True, b"", b""),
        (encoder, True, repeated, repeated),
        (decoder, False, empty, b""),
        (decoder, False, abc, b"abc"),
        (window, False, packed, raw),
    ):
        assert run(data, encode, memory=threshold - 1) == (6, b"")
        for budget in (threshold, threshold + 1, 2**64 - 1):
            rc, result = run(data, encode, memory=budget)
            assert rc == 1, (encode, threshold, budget, rc)
            assert (gzip.decompress(result) if encode else result) == expected

    # The same member can finish in one call without saving history.
    # One-byte reads force inflate to preserve output between calls.
    for budget in (decoder, window - 1):
        state = lib.tn_archive_open(0, 3, budget)
        assert state
        lib.tn_archive_close(state)
        assert run(abc, limit=3, memory=budget) == (1, b"abc")
        assert run(abc, limit=3, memory=budget, chunk=1) == (6, b"")
    for budget in (window, window + 1):
        assert run(abc, limit=3, memory=budget, chunk=1) == (1, b"abc")

    assert run(b"", True, limit=22) == (5, b"")
    for limit in (23, 24):
        rc, member = run(b"", True, limit=limit)
        assert rc == 1 and len(member) == 23 and gzip.decompress(member) == b""
    assert run(empty, limit=0, memory=decoder) == (1, b"")
    for size in (4127, 4128, 4129):
        payload = b"x" * size
        member = gzip.compress(payload, mtime=0)
        damaged = bytearray(member)
        damaged[-8] ^= 1
        for chunk in (1, 4096):
            assert run(member, limit=size - 1, chunk=chunk)[0] == 5
            for limit in (size, size + 1):
                assert run(member, limit=limit, chunk=chunk) == (1, payload)
            assert run(member[:-1], limit=size, chunk=chunk)[0] == 3
            assert run(bytes(damaged), limit=size, chunk=chunk)[0] == 4
            assert run(member + empty, limit=size, chunk=chunk)[0] == 2

    # Independent raw DEFLATE and RFC 1950 streams. Decode with an exact
    # cap, including cases where output fills the complete staging buffer.
    for mode, bits, empty_size in ((2, -15, 5), (4, 15, 11)):
        assert run(b"", mode)[0] == 3
        assert run(b"", mode + 1, empty_size - 1) == (5, b"")
        rc, wire = run(b"", mode + 1, empty_size)
        assert rc == 1 and len(wire) == empty_size
        assert zlib.decompress(wire, bits) == b""
        assert run(wire, mode, 0) == (1, b"")
        assert run(b"abc", mode + 1, memory=encoder - 1) == (6, b"")
        assert run(wire, mode, memory=decoder - 1) == (6, b"")
        for data in (b"", b"abc", b"x"*4127, b"x"*4128, b"x"*4129,
                     repeated, mixed, rng.randbytes(8193)):
            codec = zlib.compressobj(wbits=bits)
            reference = codec.compress(data) + codec.flush()
            for chunk in (1, 4096):
                assert run(reference, mode, len(data), chunk=chunk) == (1, data)
                assert run(reference[:-1], mode, len(data), chunk=chunk)[0] == 3
                assert run(reference + reference, mode, len(data), chunk=chunk)[0] == 2
                if data:
                    assert run(reference, mode, len(data)-1, chunk=chunk)[0] == 5
                if mode == 4:
                    damaged = reference[:-1] + bytes([reference[-1] ^ 1])
                    assert run(damaged, mode, len(data), chunk=chunk)[0] == 4
            for chunk in (127, 4096):
                rc, wire = run(data, mode + 1, memory=encoder, chunk=chunk)
                reader = zlib.decompressobj(bits)
                assert rc == 1 and reader.decompress(wire) == data
                assert reader.eof and not reader.unused_data
                assert run(wire, mode, len(data)) == (1, data)
                assert run(data, mode + 1, len(wire), chunk=chunk) == (1, wire)
                assert run(data, mode + 1, len(wire)-1, chunk=chunk)[0] == 5
                if data == repeated and chunk == 4096:
                    assert len(wire) * 10 < len(data)
        print(f"mode {mode}/{mode + 1} interoperability ok")

    # No wrapper fallback. Reserved DEFLATE BTYPE and preset dictionaries
    # must be rejected rather than decoded as another format.
    assert run(b"\x07", 2)[0] == 2
    assert run(abc, 2)[0] == 2
    assert run(abc, 4)[0] == 2
    assert run(zlib.compress(b"abc"), 0)[0] == 2
    assert run(b"\x03\x00", 4)[0] == 2
    dictionary = zlib.compressobj(zdict=b"preset")
    assert run(dictionary.compress(b"preset") + dictionary.flush(), 4)[0] == 2

    low, high = 0, 131072
    while high-low > 1:
        mid = (low+high)//2
        if run(packed, memory=mid)[0] == 6:
            low = mid
        else:
            high = mid
    assert high == window, (high, window)
    print(f"working bytes: encoder={encoder}, decoder={decoder}, with window={high}")
    assert run(packed, memory=low)[0] == 6
    assert run(packed, memory=high) == (1, raw)
    assert run(packed, memory=high+1) == (1, raw)


if __name__ == "__main__":
    for level in (0, 2):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "archive.c"
            source.write_bytes(b"\n".join(p.read_bytes() for p in PARTS))
            if os.name == "nt":
                flags = ["/Od" if not level else "/O2", "/LD", "/std:c11", "archive.c", "/link"]
                exports = ["/EXPORT:tn_archive_"+s for s in ("open", "step", "close")]
                subprocess.run([shutil.which("cl") or "clang-cl", "/nologo", *flags, *exports], cwd=tmp, check=True)
                dll = c.CDLL(str(Path(tmp) / "archive.dll"))
                try:
                    exercise(dll)
                finally:
                    import _ctypes
                    _ctypes.FreeLibrary(dll._handle)
            else:
                subprocess.run(["cc", "-std=c11", "-shared", "-fPIC", f"-O{level}",
                                "archive.c", "-o", "archive.so"], cwd=tmp, check=True)
                exercise(c.CDLL(str(Path(tmp) / "archive.so")))
            print(f"archive O{level} ok")

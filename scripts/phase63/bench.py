"""Compare trusted OpenSSL 3.5.9 x64 builds without changing the shipping provider."""
import argparse
from contextlib import redirect_stdout
import csv
import os
from pathlib import Path
import statistics
import subprocess
import sys

from provider import ROOT, pin

sys.path.insert(0, str(ROOT / "scripts"))
from qemu_linux import DEFAULT_HOME, boot_image, guest_command

SUITES = ("aes256gcm", "aes128gcm", "chacha20poly1305", "aes256gcmsiv", "xchacha20poly1305")
METRICS = [s + "_" + op for s in SUITES for op in ("encrypt", "decrypt")] + [
    "sha256", "sha384", "sha512", "ed25519_sign", "ed25519_verify",
    "tls13_handshake", "tls13_throughput", "tls13_handshake_p384"]


def build(args):
    linux = args.linux
    system = "linux" if linux else "windows"
    cc = ([os.environ["TN_VM_ZIG"], "cc", "-target", "x86_64-linux-gnu.2.39", "-g0"]
          if linux else ["clang", "-D_CRT_SECURE_NO_WARNINGS"])
    cc += ["-std=gnu11", "-O2"]
    libs = (["-lpthread", "-ldl", "-lm"] if linux else
            ["-l"+s for s in ("ws2_32", "crypt32", "advapi32", "user32", "bcrypt")])
    sodium = args.out / "sodium.o"
    subprocess.run([*cc, "-x", "c", "-c", ROOT / "third_party/sodium/sodium.inc",
                    "-o", sodium], check=True)
    binaries = {}
    for profile in args.profiles:
        bundle = getattr(args, profile) / (system + "2")
        digest = pin(bundle)
        config = (bundle / "include/openssl/configuration.h").read_text()
        identity = (bundle / "build-id").read_text().splitlines()
        if (digest != bundle.with_suffix(".pin").read_text().strip()
                or identity[1] != system + "-x86_64:[]:2:false"
                or ("OPENSSL_NO_ASM" in config) != (profile == "baseline")
                or ("OPENSSL_NO_EC_NISTP_64_GCC_128" in config) != (profile != "nist")):
            raise ValueError(f"mismatched profile or pin: {bundle}")
        ext = ".a" if linux else ".lib"
        crypto, ssl = [bundle / ("lib" + name + ext) for name in ("crypto", "ssl")]
        print(profile, digest, "crypto/ssl bytes", crypto.stat().st_size, ssl.stat().st_size,
              file=sys.stderr)
        for test, extra in (("crypto", sodium), ("tls", ssl)):
            exe = args.out / (profile + test + ("" if linux else ".exe"))
            subprocess.run([*cc, "-I", bundle / "include", Path(__file__).with_name(f"bench_{test}.c"),
                            extra, crypto, *libs, "-o", exe], check=True)
            print(exe.name, exe.stat().st_size, file=sys.stderr)
            binaries[profile, test] = exe
    return binaries


def measure(args, binaries):
    commands = []
    for i in range(args.samples):
        offset = i % len(args.profiles)
        for profile in args.profiles[offset:] + args.profiles[:offset]:
            for test in ("crypto", "tls"):
                commands.append((profile, binaries[profile, test]))
    scale = str(args.scale)
    if not args.linux:
        for profile, exe in commands:
            output = subprocess.check_output([exe, scale], text=True, timeout=300)
            for line in output.splitlines():
                yield profile + "," + line
        return

    # A single guest for all samples. The guest only receives fixed names and integers.
    script = args.out / "run.sh"
    lines = ["set -eu"]
    for profile, exe in commands:
        lines += [f"echo i9-{profile}", f"./{exe.name} {scale}"]
    script.write_bytes(("\n".join(lines) + "\n").encode())
    home = Path(os.environ.get("TN_VM_HOME", DEFAULT_HOME)).resolve()
    with redirect_stdout(sys.stderr), boot_image(home, [script, *binaries.values()]) as image:
        cmd = guest_command(home, image, "all both", cpu=args.cpu)
        output = subprocess.check_output(cmd, text=True, errors="replace", timeout=900)
    if "TN_VM_EXIT=0" not in output.splitlines():
        raise RuntimeError(output[-1200:])
    profile = None
    for line in output.splitlines():
        if line.startswith("i9-"):
            profile = line[3:]
        elif profile and "," in line:
            yield profile + "," + line


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nist", type=Path, help="optional third profile")
    for name in ("baseline", "asm", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--linux", action="store_true")
    parser.add_argument("--cpu", default="max")
    parser.add_argument("--samples", type=int, default=3)
    parser.add_argument("--scale", type=int, default=1)
    args = parser.parse_args()
    if args.samples <= 0 or not 0 < args.scale <= 2**32 - 1:
        parser.error("expected positive samples and a positive uint32 scale")
    args.profiles = ["baseline", "asm"] + (["nist"] if args.nist else [])
    args.out.mkdir(parents=True, exist_ok=False)
    binaries = build(args)
    values = {(p, m): [] for p in args.profiles for m in METRICS}
    workloads = {}
    with (args.out / "samples.csv").open("w", newline="") as raw:
        writer = csv.writer(raw)
        writer.writerow(["profile", "metric", "iterations", "bytes_per_op", "total_ns"])
        for row in csv.reader(measure(args, binaries)):
            p, m, count, size, elapsed = row
            n, b, ns = map(int, (count, size, elapsed))
            if n <= 0 or ns <= 0 or b < 0 or workloads.setdefault(m, (n, b)) != (n, b):
                raise ValueError(row)
            values[p, m].append(ns / n)
            writer.writerow(row)
    if any(len(v) != args.samples for v in values.values()):
        raise ValueError("incomplete benchmark")
    output = csv.writer(sys.stdout, lineterminator="\n")
    output.writerow(["metric", "unit", *args.profiles,
                     *(p + "_speedup" for p in args.profiles[1:])])
    for m in METRICS:
        times = [statistics.median(values[p, m]) for p in args.profiles]
        size = workloads[m][1]
        latency = m.startswith(("tls13_handshake", "ed25519_"))
        data = [t / 1000 if latency else size * 1000 / t for t in times]
        gains = [times[0] / t for t in times[1:]]
        output.writerow([m, "us/op" if latency else "MB/s",
                         *(round(x, 3) for x in data + gains)])


if __name__ == "__main__":
    main()

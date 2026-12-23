"""Run a pair of pinned Zig runtime packs against the I5 libc environments."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from linux_libc import ROOT, audit, boot_image, guest_command, libraries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vm", type=Path)
    parser.add_argument("tn", type=Path)
    for abi in ("gnu", "musl"):
        parser.add_argument("--" + abi, nargs=2, metavar=("DIRECTORY", "SHA256"), required=True)
    args = parser.parse_args()
    cache = ROOT / "target/phase67/libc"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        work = Path(tmp)
        files = list(libraries(args.vm, cache, work))
        for abi in ("gnu", "musl"):
            base, pin = getattr(args, abi)
            env = dict(os.environ, TN_NATIVE_DIR=str(Path(base).resolve()), TN_NATIVE_SHA256=pin,
                       TN_NATIVE_LOG="1", TN_DAEMON="0", TN_RUNTIME_CACHE="1",
                       TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_INCR_DIR=str(work / "incr"))
            for opt in ("-O0", "-O2"):
                for gc in (True, False):
                    out = work / f"app-{abi}-{opt}-{int(gc)}"
                    cmd = [args.tn.resolve(), "build", Path(__file__).resolve().with_name("runtime.tn"),
                           "--toolchain", "zig", "--target-triple", f"x86_64-unknown-linux-{abi}",
                           opt, "-o", out]
                    if not gc:
                        cmd.append("--no-gc")
                    p = subprocess.run(cmd, cwd=work, env=env, capture_output=True, timeout=300)
                    if p.returncode or b"native-pack hit object-" not in p.stderr:
                        raise RuntimeError(p.stderr.decode(errors="replace"))
                    audit(out, abi)
                    files.append(out)
        script = work / "run.sh"
        script.write_text("""set -eu
cd /gate
run() {
    for exe in app-"$2"-*; do
        ln "$exe" "$1/$exe"
        result=$(chroot "$1" "/$exe")
        test "$result" = ok
        echo "I6 PASS $1 $exe"
    done
}
for v in 2.28 2.31 2.36; do
    dpkg-deb -x ./libc6_"$v"-*.deb "/gnu$v"
    run "/gnu$v" gnu
done
run / gnu
mkdir -p /alpine/lib
ln ld-musl-x86_64.so.1 /alpine/lib/
ln -s ld-musl-x86_64.so.1 /alpine/lib/libc.musl-x86_64.so.1
run /alpine musl
""", newline="\n")
        with boot_image(args.vm, files + [script]) as image:
            proc = subprocess.run(guest_command(args.vm, image, "all"), stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, timeout=300)
        print(proc.stdout.decode(errors="replace")[-1500:])
        if proc.returncode or b"TN_VM_EXIT=0" not in proc.stdout or proc.stdout.count(b"I6 PASS") != 20:
            raise SystemExit("cross runtime check failed")


if __name__ == "__main__":
    main()

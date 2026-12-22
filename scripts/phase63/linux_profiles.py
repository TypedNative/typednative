"""Exercise unpinned source builds with the Linux tn running under Ubuntu."""
import argparse
import os
from pathlib import Path
import subprocess

from installed import DEFAULT_HOME, MODES, Payload, ROOT, boot_image, guest_command, package


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", type=Path, required=True)
    parser.add_argument("--home", type=Path, default=Path(os.getenv("TN_VM_HOME", DEFAULT_HOME)))
    args = parser.parse_args()
    home = args.home.resolve()
    files = sorted((home / "net-gate/ubuntu/packages").glob("*.deb"))
    files += [package(args.tn, None), ROOT / "crates/driver/tests/phase63_crypto.tn",
              Payload("run.sh", Path(__file__).with_suffix(".sh").read_bytes().replace(b"\r\n", b"\n"))]
    with boot_image(home, files) as image:
        for cpu, expected in (("max", "asm"), ("max,-aes", "portable")):
            command = guest_command(home, image, expected, cpu=cpu, memory=4096, cpus=8)
            markers = []
            with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  stdin=subprocess.DEVNULL, text=True, errors="replace") as guest:
                for line in guest.stdout:
                    print(line, end="", flush=True)
                    if line.startswith(("passed ", "TN_VM_EXIT=")):
                        markers.append(line.strip())
                if guest.wait() or markers != [*(f"passed {expected} {m}" for m in MODES), "TN_VM_EXIT=0"]:
                    raise SystemExit(f"Incomplete {cpu} run: {markers}")


if __name__ == "__main__":
    main()

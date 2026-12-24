"""Exercise the paired SDKs in a clean Ubuntu guest, then add the legacy prerequisites."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

from rehearsal import trial_report, OLD, check_files, verify_legacy
from rebuild import GNU, HERE

sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload, boot_image, guest_command


def markers(text):
    lines = text.splitlines()
    expected = [f"I3 {phase} -O{level} {mode}" for phase in ("clean", "upgraded", "rollback")
                for level in (0, 2) for mode in ("gc", "owned")]
    if any(lines.count(line) != 1 for line in [*expected, "TN_I3_PASS", "TN_VM_EXIT=0"]):
        raise ValueError("incomplete Linux lifecycle")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("vm", "trial", "legacy", "log"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    current = args.trial / "test-only"
    check_files(current, trial_report(current))
    verify_legacy(args.legacy.resolve())
    old = json.loads((args.legacy / "verified.json").read_bytes())
    receipt = dict(prefix="/tmp/test profile", path=False, tag="v0.0.1",
                   revision=OLD, manifest=old["targets"][GNU]["manifest"])
    common = ["SHA256SUMS", "SHA256SUMS.minisig", "verified.json"]
    files = [Payload("old-" + name, (args.legacy / name).read_bytes()) for name in
             [*common, "v0.0.1.tag", f"tn-0.0.1-{GNU}.tar"]]
    vsix = "typednative-linux-x64-0.1.0.vsix"
    files.extend(current / name for name in [*common, "v0.0.2.tag", f"tn-0.0.2-{GNU}.tar.zst",
                                              "tn-sdk-0.0.2-linux-x64", vsix, vsix + ".minisig"])
    files.extend([Payload("run.sh", (HERE / "lifecycle.sh").read_bytes().replace(b"\r\n", b"\n")),
                  Payload("single.json", json.dumps(receipt).encode()), args.trial / "test-manager",
                  HERE.parent / "phase67/runtime.tn"])
    files.extend((args.vm / "net-gate/ubuntu/packages").glob("*.deb"))
    with boot_image(args.vm, files) as image:
        cmd = guest_command(args.vm, image, "all", memory=6144)
        if args.whpx:
            cmd[cmd.index("-accel") + 1] = "whpx"
        with args.log.open("wb") as log:
            subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, check=True, timeout=1800)
    markers(args.log.read_text(errors="replace"))
    print("Linux lifecycle passed")


if __name__ == "__main__":
    main()

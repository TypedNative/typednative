"""Run the installed Linux VSIX in the actual Code extension host on Xvfb."""
import argparse
from pathlib import Path
import subprocess
import sys
import json
from rebuild import ROOT, HERE, digest
from rehearsal import check_files, trial_report

sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload, boot_image, guest_command

CODE_SHA = "c1deb877948ed2fc6245ed022871e965c75111387ca7a379006008d5386e8255"


def packages(vm, runtime):
    sources = [runtime / "desktop", vm / "phase64", vm / "net-gate/ubuntu/packages"]
    pins = json.loads((HERE / "desktop-packages.json").read_bytes())
    for relative, sha in pins.items():
        for source in sources:
            path = source / Path(relative).name
            if path.is_file() and digest(path) == sha:
                yield path
                break
        else:
            raise ValueError(f"missing or corrupt Ubuntu package: {relative}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("vm", "trial", "runtime", "log"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    bundle = args.trial / "test-only"
    check_files(bundle, trial_report(bundle))
    code = args.runtime / "code-linux.tar.gz"
    if digest(code) != CODE_SHA:
        raise ValueError("expected the pinned Linux x64 build of VS Code")
    editor = ROOT / "editors/vscode/out"
    vsix = "typednative-linux-x64-0.1.0.vsix"
    files = [code, args.trial / "test-manager", editor / "inlineLocals.js",
             Payload("run.sh", (HERE / "desktop.sh").read_bytes().replace(b"\r\n", b"\n"))]
    files.extend(editor / "host-test" / name for name in ("index.js", "native.js", "journey.js"))
    files.extend(bundle / name for name in (
        "verified.json", "SHA256SUMS", "SHA256SUMS.minisig", "v0.0.2.tag",
        "tn-0.0.2-x86_64-unknown-linux-gnu.tar.zst", vsix, vsix + ".minisig"))
    files.extend(packages(args.vm, args.runtime))
    with boot_image(args.vm, files) as image:
        cmd = guest_command(args.vm, image, "all", memory=6144)
        if args.whpx:
            cmd[cmd.index("-accel") + 1] = "whpx"
        with args.log.open("wb") as log:
            subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, check=True, timeout=450)
    text = args.log.read_text(errors="replace")
    if "TN_VM_EXIT=0" not in text or "TN_I3_EDITOR_PASS" not in text:
        raise ValueError("Linux Code host failed")


if __name__ == "__main__":
    main()

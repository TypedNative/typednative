"""Build test-only trust for the I2 bytes. Never sign the original directory."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from rebuild import ROOT, WIN, GNU, digest, run

SIGN = ROOT / "scripts/phase65/sign.py"
REPORT = ROOT / "docs/status/phase-70-i2.json"
OLD = "992b41215f3792dc236fd4638398c6645cca15c1"


def check_files(directory, report):
    for name, record in report["artifacts"].items():
        path = directory / name
        if path.is_symlink() or path.stat().st_size != record["bytes"] or digest(path) != record["sha256"]:
            raise ValueError(f"candidate mismatch: {name}")


def verify_legacy(legacy):
    run(sys.executable, "-B", SIGN, "verify", legacy, "v0.0.1", "--revision", OLD, cwd=ROOT)
    tag = subprocess.check_output(["git", "cat-file", "tag", "refs/tags/v0.0.1"], cwd=ROOT)
    if tag != (legacy / "v0.0.1.tag").read_bytes():
        raise ValueError("legacy tag mismatch")


# Diagnostic VSIX rebuilds have a separate inventory. They never replace the I2 report.
EDITOR_TRIAL = Path(__file__).with_name("editor-trial.json")


def trial_report(directory):
    report = json.loads(REPORT.read_bytes())
    if (directory.parent / "editor-trial").is_file():
        report["artifacts"].update(json.loads(EDITOR_TRIAL.read_bytes()))
    return report


def replace_editors(assets):
    info = assets / "verified.json"
    data = json.loads(info.read_bytes())
    for name in data["companions"]:
        if name.endswith(".vsix"):
            shutil.copyfile(ROOT / "editors/vscode" / name, assets / name)
            data["companions"][name] = digest(assets / name)
    info.write_text(json.dumps(data, sort_keys=True, indent=2) + "\n", newline="\n")
    sums = assets / "SHA256SUMS"
    sums.write_bytes(digest(info).encode() + sums.read_bytes()[64:])
    (assets.parent / "editor-trial").touch()


def prepare(candidate, legacy, out, editor_trial):
    report = json.loads(REPORT.read_bytes())
    check_files(candidate, report)
    verify_legacy(legacy)
    if not out.is_relative_to(ROOT / "target") or out.is_relative_to(candidate):
        raise ValueError("choose a fresh build directory under target, outside the candidate")
    out.mkdir(parents=True)
    assets = out / "test-only"
    assets.mkdir()
    for name in report["artifacts"]:
        shutil.copyfile(candidate / name, assets / name)
    if editor_trial:
        replace_editors(assets)
        report = trial_report(assets)
        check_files(assets, report)
    revision = report["revision"]
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        repo = Path(tmp) / "src"
        run("git", "clone", "-q", "--shared", "--no-checkout", "--no-tags",
            "-c", "core.autocrlf=false", ROOT, repo)
        run("git", "remote", "remove", "origin", cwd=repo)
        run("git", "checkout", "-q", "--detach", revision, cwd=repo)
        run("git", "config", "user.name", "Local SDK rehearsal", cwd=repo)
        run("git", "config", "user.email", "test@example.invalid", cwd=repo)
        keys = repo / "scripts/phase65"
        mini = Path(tmp) / "mini"
        ssh = Path(tmp) / "tagkey"
        run("minisign", "-G", "-E", "-W", "-p", mini.with_suffix(".pub"), "-s", mini)
        shutil.copyfile(mini.with_suffix(".pub"), keys / "release.pub")
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", ssh)
        (keys / "allowed_signers").write_text('typednative-release namespaces="git" ' +
                                              ssh.with_suffix(".pub").read_text(), newline="\n")
        script = keys / "sign.py"
        run(sys.executable, "-B", script, "sign", assets, "v0.0.2", "--revision", revision,
            "--minisign-key", mini, "--ssh-key", ssh, cwd=repo)
        (assets / "v0.0.2.tag").write_bytes(subprocess.check_output(
            ["git", "cat-file", "tag", "refs/tags/v0.0.2"], cwd=repo))
        mini.unlink()
        ssh.unlink()
        run(sys.executable, "-B", script, "verify", assets, "v0.0.2", "--revision", revision, cwd=repo)
        check_files(assets, report)
        build_managers(repo, out)
    print("Rehearsal ready. No release keys or external Git refs used.")


def build_managers(repo, out):
    target = repo.parent / "build"
    target.mkdir()
    cc = target / "gnu_link.exe"
    run("rustc", "--edition=2021", "-Cdebuginfo=0", "scripts/phase64/gnu_link.rs", "-o", cc, cwd=repo)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target),
               CARGO_INCREMENTAL="0", TN_DISTRIBUTION="1", CARGO_NET_OFFLINE="true",
               CARGO_PROFILE_RELEASE_OPT_LEVEL="1", CARGO_PROFILE_RELEASE_STRIP="symbols",
               CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=str(cc),
               CC_x86_64_unknown_linux_gnu=str(cc))
    for triple in (WIN, GNU):
        flags = [f"--remap-path-prefix={repo}=/typednative",
                 f"--remap-path-prefix={env['CARGO_HOME']}=/cargo", "-Cstrip=debuginfo"]
        if triple == WIN:
            flags += ["-Ctarget-feature=+crt-static", "-Clink-arg=/Brepro", "-Clink-arg=/INCREMENTAL:NO"]
        env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
        run("cargo", "build", "--release", "--locked", "--offline", "--target", triple,
            "--manifest-path", "tools/Cargo.toml", "-p", "tn-sdk", cwd=repo, env=env)
        suffix = ".exe" if triple == WIN else ""
        shutil.copyfile(target / triple / "release" / ("tn-sdk" + suffix), out / ("test-manager" + suffix))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("candidate", "legacy", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--editor-trial", action="store_true",
                        help="exercise the pinned local VSIX correction against the I2 SDK")
    args = parser.parse_args()
    prepare(args.candidate.resolve(), args.legacy.resolve(), args.out.resolve(), args.editor_trial)

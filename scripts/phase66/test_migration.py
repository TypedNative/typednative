"""Offline integration with an authenticated release and an isolated legacy prefix."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sdk
import bootstrap


def exercise(offline):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        prefix = root / "old SDK"
        args = argparse.Namespace(action="install", prefix=prefix, no_path=True,
                                  version="v0.0.1", offline=offline)
        if sdk.manage(args):
            raise RuntimeError("legacy installation failed")
        args.action = "migrate"
        if bootstrap.manage(args) or bootstrap.manage(args):
            raise RuntimeError("migration failed")
        tn = prefix / "sdk" / sdk.TN
        project = root / "sample"
        project.mkdir()

        def run(*argv, status=0):
            result = subprocess.run([tn, *argv], cwd=project, capture_output=True, text=True)
            if result.returncode != status:
                raise RuntimeError((argv, result.stdout, result.stderr))
            return result.stdout

        assert run("--version").strip() == "tn 0.0.1"
        assert json.loads(run("sdk", "list", "--json"))["installed"] == ["0.0.1"]
        run("sdk", "use", "0.0.1")
        assert json.loads(run("doctor", "--json"))["ok"]
        run("sdk", "uninstall", "0.0.1", status=2)
        manifest = project / "package.tn.json"
        manifest.write_text('{"name":"sample","version":"0.1.0","sdk":"1.2.3"}')
        run("--version", status=2)
        assert run("+0.0.1", "--version").strip() == "tn 0.0.1"
        manifest.write_text('{"name":"sample","version":"0.1.0","compiler":"=0.0.1"}')
        assert json.loads(run("sdk", "list", "--json"))["source"] == "project"
        (project / "src").mkdir()
        (project / "src/main.tn").write_text("function main(): void { println(42); }\n")
        run("check", "src/main.tn")
        args.action = "uninstall"
        bootstrap.manage(args)
        assert not prefix.exists() and manifest.exists()
        print("Verified signed SDK migration, version routing and removal")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve())

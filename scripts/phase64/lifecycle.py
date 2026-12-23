"""Manage a dedicated TypedNative prefix using trusted release digests (Python 3.12+)."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "phase63"))
from install import check_entry, native_component, verify


def checked(prefix, expected):
    record = verify(prefix)
    if hashlib.sha256(record).hexdigest() != expected:
        raise ValueError("installed manifest differs from trusted digest")
    # Verification covers every file. Also reject user-created empty directories.
    for path in prefix.rglob("*"):
        if path.is_dir() and not any(path.iterdir()):
            raise ValueError(f"unexpected empty directory: {path}")
    return record


def unpack(archive, expected, stage):
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError("archive digest mismatch")
        stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r:") as tar:
            seen = set()
            regular = {}
            for item in tar:
                parts = item.name.split("/")
                key = os.path.normcase(item.name)
                if (not (item.isfile() or item.islnk()) or key in seen or "\\" in item.name or ":" in item.name
                        or any(part in ("", ".", "..") for part in parts)):
                    raise ValueError(f"invalid package entry: {item.name}")
                seen.add(key)
                target = stage.joinpath(*parts)
                target.parent.mkdir(parents=True, exist_ok=True)
                slot = native_component(item.name)
                if item.islnk():
                    # No link chains, arbitrary paths, forward references or
                    # links outside this archive's native component group.
                    source = regular.get(item.linkname)
                    if (source is None or item.size or slot != native_component(item.linkname)
                            or item.mode != 0o644):
                        raise ValueError(f"invalid native link: {item.name}")
                    try:
                        os.link(source, target)
                    except OSError:
                        # Volumes without hard links still get a verified SDK.
                        with source.open("rb") as src, target.open("xb") as out:
                            shutil.copyfileobj(src, out)
                        target.chmod(0o644)
                    continue
                with target.open("xb") as out:
                    shutil.copyfileobj(tar.extractfile(item), out)
                target.chmod(item.mode & 0o755)
                if slot is not None and item.mode == 0o644:
                    regular[item.name] = target
    return verify(stage)


def change(prefix, archive=None, sha256=None, current=None):
    """Install, upgrade or remove. Require exclusive access to the prefix."""
    if not prefix.name or prefix.name == "..":
        raise ValueError("expected a dedicated prefix")
    prefix = prefix.absolute()
    for parent in reversed(prefix.parents):
        check_entry(parent)
    if current is not None:
        old = checked(prefix, current)
    elif archive is None or os.path.lexists(prefix):
        raise ValueError("install requires a new prefix")
    with tempfile.TemporaryDirectory(dir=prefix.parent, prefix=".tn-stage-") as tmp:
        stage = Path(tmp) / "new"
        if archive is not None:
            record = unpack(archive, sha256, stage)
            if current is not None and record == old:
                return current
        if current is None:
            stage.rename(prefix)
        else:
            # Keep the old tree outside automatic cleanup if restoration fails.
            backup = Path(tmp).with_suffix(".previous")
            if os.path.lexists(backup):
                raise FileExistsError(backup)
            prefix.rename(backup)
            if archive is not None:
                try:
                    stage.rename(prefix)
                except BaseException:
                    backup.rename(prefix)
                    raise
            shutil.rmtree(backup)
        return hashlib.sha256(record).hexdigest() if archive is not None else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="action")
    for name in ("install", "upgrade", "remove"):
        p = commands.add_parser(name)
        p.add_argument("prefix", type=Path)
        if name != "remove":
            p.add_argument("archive", type=Path)
            p.add_argument("--sha256", required=True)
        if name != "install":
            p.add_argument("--current", required=True)
    args = vars(parser.parse_args())
    args.pop("action")
    print(change(**args) or "removed")


if __name__ == "__main__":
    main()

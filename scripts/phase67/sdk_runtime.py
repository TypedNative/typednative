"""Record and pin the four SDK runtime variants alongside the ABI's providers."""
import shutil
from pathlib import Path

from standalone import digest, validate
from install import native_files
from native_pack import build, publish
from providers import check_paths


def record(args, work, env, abi, magic):
    providers, pin = args.providers
    providers = Path(providers).resolve()
    validate(providers, pin, abi)
    if any(line.startswith("object-") for line in (providers / "index").read_text().splitlines()):
        raise ValueError("expected the provider-only input")
    list(native_files(providers, pin))
    log = work / "record"
    log.touch()
    env = dict(env, TN_NATIVE_RECORD=str(log),
               TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_RUNTIME_CACHE="1", TN_DAEMON="0")
    for key in ("TN_NATIVE_DIR", "TN_NATIVE_SHA256", "TN_TOOLCHAIN"):
        env.pop(key, None)
    source = Path(__file__).with_name("runtime.tn").resolve()
    args.tn = args.tn.resolve(strict=True)
    for opt in (0, 2):
        for gc in (True, False):
            build(args, work, env, source, opt, gc, "record")
    stage = work / "combined"
    shutil.copytree(providers, stage)
    publish(log, stage)
    objects = (stage / "index").read_bytes()
    if len(objects.splitlines()) != 4:
        raise ValueError("expected all four runtime variants")
    check_paths(stage.glob("object-*"), work)
    for obj in stage.glob("object-*"):
        data = obj.read_bytes().replace(b"\\", b"/")
        if not data.startswith(magic) or Path.home().as_posix().encode() in data:
            raise ValueError(f"unexpected runtime object or local user path in {obj.name}")
    (stage / "index").write_bytes((providers / "index").read_bytes() + objects)
    result = digest(stage / "index")
    validate(stage, result, abi)
    list(native_files(stage, result))
    stage.rename(args.dest)
    return result

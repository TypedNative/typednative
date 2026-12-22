"""Read Git objects without checking out history or printing matched contents."""
import argparse
from collections import Counter
import hashlib
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[2]
PRIVATE = re.compile(rb"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----(?:\r?\n|\\n)(?!\" : )")
TOKEN = re.compile(rb"gh[pousr]_[a-zA-Z0-9]{30,}|github_pat_[\w]{50,}|(?:AKIA|ASIA)[A-Z0-9]{16}|"
                   rb"AIza[\w-]{35}|sk-(?:proj-|ant-)?[\w-]{30,}|xox[baprs]-[\w-]{16,}|"
                   rb"npm_\w{36}|glpat-[\w-]{20}|sk_live_\w{20}|eyJ[\w-]{12,}\.eyJ[\w-]{10,}\.[\w-]{12,}")
HOME = re.compile(rb"(?i)(?:[a-z]:[/\\]+users[/\\]+|/mnt/[a-z]/users/)[a-z0-9_-]+[/\\]")
NAME = re.compile(rb"(?i)(?:^|/)(?:\.env(?:\..*)?|\.npmrc|\.netrc|id_rsa|id_ed25519|"
                  rb"(?:credentials|secrets)\.json|\.pypirc|.*\.(?:key|pfx|p12|jks|kdbx))$")


def findings(path, data, known):
    if NAME.search(path) and path.split(b"/")[-1] != b".env.example":
        yield "sensitive filename"
    if PRIVATE.search(data) and (path, hashlib.sha256(data).hexdigest()) not in known:
        yield "unreviewed key"
    if TOKEN.search(data):
        yield "token"
    if HOME.search(data):
        yield "local path"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def objects(history):
    if history:
        if git("rev-parse", "--is-shallow-repository").strip() != b"false":
            raise RuntimeError("history requires a full checkout")
        for line in git("rev-list", "--objects", "HEAD").splitlines():
            oid, _, path = line.partition(b" ")
            yield oid, path
    else:
        for line in git("ls-files", "-s", "-z").split(b"\0"):
            if line:
                meta, path = line.split(b"\t", 1)
                yield meta.split()[1], path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--history", action="store_true", help="scan HEAD history instead of the index")
    args = parser.parse_args()
    known = set()
    for line in Path(__file__).with_name("fixtures.sha256").read_bytes().splitlines():
        digest, path = line.split(b"  ", 1)
        known.add((path, digest.decode()))
    counts = Counter()
    issues = Counter()
    with subprocess.Popen(["git", "cat-file", "--batch"], cwd=ROOT,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        for oid, path in objects(args.history):
            proc.stdin.write(oid + b"\n")
            proc.stdin.flush()
            _, kind, size = proc.stdout.readline().split()
            data = proc.stdout.read(int(size))
            if proc.stdout.read(1) != b"\n":
                raise RuntimeError("incomplete Git object")
            if kind == b"tree":
                continue
            counts[kind.decode()] += 1
            for reason in findings(path, data, known):
                issues[reason] += 1
                if not args.history or reason != "local path":
                    print(reason, oid[:12].decode())
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("git cat-file failed")
    print(dict(counts), dict(issues))
    # Historical workstation paths were reviewed and remain in old commits.
    if args.history:
        issues.pop("local path", None)
    return int(bool(issues))


if __name__ == "__main__":
    raise SystemExit(main())

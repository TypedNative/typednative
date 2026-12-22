"""Build isolated Linux process and HTTP/2 checks for native Linux or QEMU."""
import subprocess

from linux_matrix import DRIVER, ROOT, build_matrix, options


def native(out, triple):
    cc = ["clang", *(["--target=" + triple] if triple else [])]
    # Use the same child as os_process.rs, including simultaneous stdout/stderr.
    child = (DRIVER / "os_process.rs").read_text(encoding="utf-8")
    child = child.split('const CHILD: &str = r##"', 1)[1].split('"##;', 1)[0]
    subprocess.run([*cc, "-x", "c", "-", "-o", out / "child-O0-gc"],
                   input=child.encode(), check=True, timeout=120)

    runtime = ROOT / "crates/runtime-c"
    parts = [ROOT / "third_party/nghttp2/nghttp2.inc",
             runtime / "src/h2_event.h", runtime / "src/http2.c",
             runtime / "src/http2_server.c", runtime / "tests/http2.c"]
    source = b"\n".join(p.read_bytes() for p in parts)
    for opt in ("O0", "O2"):
        subprocess.run([*cc, "-std=c11", "-" + opt, "-DTN_H2_UNIT=1", "-UNDEBUG",
                        "-x", "c", "-", "-o", out / f"h2-{opt}-gc"],
                       input=source, check=True, timeout=180)


def configure(parser):
    parser.add_argument("--stress", action="store_true",
                        help="also run 1000 children and 32 simultaneous pipelines")


if __name__ == "__main__":
    args = options(__doc__, configure=configure)
    native(args.out, args.target_triple)
    sources = [DRIVER / "os_pipeline.tn"]
    if args.stress:
        sources.append(DRIVER / "os_stress.tn")
    # Reuse each instrumented binary with and without the pidfd fault.
    build_matrix(args, sources, ROOT / "scripts/process_linux/run.sh",
                 fault_sources=(DRIVER / "os_pipeline.tn",))

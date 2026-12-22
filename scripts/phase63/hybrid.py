"""Check OpenSSL X25519MLKEM768 against Node 24+ component APIs."""
from pathlib import Path
import subprocess
import sys
import tempfile

with tempfile.TemporaryDirectory() as tmp:
    bundle = Path(sys.argv[1]).resolve()
    exe = Path(tmp) / "interop.exe"
    args = ([bundle / "libcrypto.lib", "-lws2_32", "-lcrypt32", "-ladvapi32",
             "-luser32", "-lbcrypt"] if sys.platform == "win32" else
            [bundle / "libcrypto.a", "-lpthread", "-ldl", "-lm"])
    subprocess.run(["clang", "-I", bundle / "include", Path(__file__).with_suffix(".c"),
                    *args, "-o", exe], check=True)
    with subprocess.Popen([exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
        public = child.stdout.read(1216)
        response = subprocess.check_output(["node", Path(__file__).with_suffix(".cjs")],
                                           input=public, timeout=20)
        child.communicate(response, timeout=20)
        if child.returncode:
            sys.exit(f"hybrid interoperability failed ({child.returncode})")
print("X25519MLKEM768 interop passed")

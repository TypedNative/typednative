"""Regenerate pinned C amalgamations from unmodified upstream codeload tarballs."""
import hashlib
import os
from pathlib import Path as P
import shutil
import subprocess as sp
import sys
import tarfile
import tempfile

if len(sys.argv) != 3:
    sys.exit("usage: vendor_frames.py zstd.tar.gz lz4.tar.gz")
with tempfile.TemporaryDirectory() as tmp:
    f = P(tmp)
    for arg, digest in zip(sys.argv[1:], (
        "37d7284556b20954e56e1ca85b80226768902e2edabd3b649e9e72c0c9012ee3",
        "537512904744b35e232912055ccf8ec66d768639ff3abe5788d90d792ec5f48b",
    )):
        with open(arg, "rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                sys.exit(f"Unexpected upstream archive: {arg}")
            stream.seek(0)
            with tarfile.open(fileobj=stream) as tar:
                for entry in tar:
                    if entry.isfile() and ("/lib/" in entry.name or
                                           "/build/single_file_libs/" in entry.name or
                                           entry.name.endswith("/LICENSE")):
                        tar.extract(entry, f, filter="data")
    os.chdir(P(__file__).resolve().parents[2])
    z=f/'zstd-1.5.7'; l=f/'lz4-1.10.0/lib'; single=z/'build/single_file_libs'
    for name in ('zstd','lz4'):
        dest=P('third_party')/name
        dest.mkdir(exist_ok=True)
        shutil.copyfile((z if name=='zstd' else l)/'LICENSE',dest/'LICENSE')
        if name=='zstd':
            s=(single/'zstd-in.c').read_text().replace('#define ZSTD_MULTITHREAD','/* single threaded */').split('#include "dictBuilder/')[0]
            root=z/'lib'
        else:
            s='#define LZ4F_STATIC_LINKING_ONLY\n#define LZ4_STATIC_LINKING_ONLY\n#define LZ4_HC_STATIC_LINKING_ONLY\n#define XXH_NAMESPACE TN_LZ4_\n#include "lz4.c"\n#include "lz4hc.c"\n#include "xxhash.c"\n#include "lz4frame.c"\n'
            root=l
        (single/'tn.c').write_text(s)
        dest=(dest/(name+'.inc')).resolve()
        res=sp.run([sys.executable,'combine.py','-r',os.path.relpath(root,single).replace('\\','/'),'-x','legacy/zstd_legacy.h','-o','tn-out.c','tn.c'],cwd=single,stdout=sp.PIPE,stderr=sp.STDOUT)
        print(name,res.returncode,res.stdout[-160:])
        res.check_returncode()
        data=(single/'tn-out.c').read_bytes().replace(b'\r\n',b'\n')
        data=b'\n'.join(line.rstrip(b' \t') for line in data.split(b'\n')).rstrip()+b'\n'
        if not dest.exists() or dest.read_bytes()!=data:
            dest.write_bytes(data)
        print(len(data))

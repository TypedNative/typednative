"""Full-size counter validation, separate from every timing phase."""
import hashlib
import json
from run import HERE,execute,sources


def main():
    base=json.loads((HERE/'target/final/manifest.json').read_text())
    returns=json.loads((HERE/'target/returns/manifest.json').read_text())
    assert base['sources']==returns['sources']==sources()
    for manifest in [base,returns]:
        for path,digest in manifest['hashes'].items():
            from pathlib import Path
            assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==digest
    rows=[]
    for profile in ['generic','native']:
        for language in ['tn_gc','tn_no_gc']:
            for kind in [10,11]:
                value=execute(base['counter'][profile][language],kind,65536,4)
                assert value['allocs']==(262144 if kind==10 else 0)
                if language=='tn_no_gc':assert value['allocs']==value['frees']
                rows.append({'profile':profile,'language':language,'kind':kind,'shape':'factory' if kind==10 else 'inline','n':65536,'rounds':4,**value})
            exe=HERE/f'target/returns/{profile}_{language}_counted.exe'
            value=execute(exe,10,65536,4);assert value['allocs']==value['frees']==0
            rows.append({'profile':profile,'language':language,'kind':10,'shape':'destination','n':65536,'rounds':4,**value})
    (HERE/'target/returns/large_counted.json').write_text(json.dumps(rows,indent=2))
    print('PASS: 12 full-size counter checks; factory=262144, destination/inline=0; no-GC balanced')


if __name__=='__main__':main()

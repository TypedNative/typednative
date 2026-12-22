"""Generate TEST ONLY local TLS engine fixtures; committed outputs are the inputs.
All validity intervals are fixed 2020..2040; no wall clock/network is consulted.
"""
from pathlib import Path
from ipaddress import ip_address
from datetime import datetime, timezone
from cryptography import x509
from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID, ObjectIdentifier
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
out=Path(__file__).with_name('tls_engine_fixtures.h')
D=lambda y:datetime(y,1,1,tzinfo=timezone.utc)
N=lambda s:x509.Name([x509.NameAttribute(NameOID.COMMON_NAME,s)])
rk=ec.derive_private_key(143241,ec.SECP256R1())
lk=ec.derive_private_key(143242,ec.SECP256R1())
def issue(name,key,serial,ca=False,san='localhost',padding=0,client=False,ip_sans=(),issuer='TN ENGINE TEST ROOT',signer=rk,path_length=1):
    b=(x509.CertificateBuilder().subject_name(N(name)).issuer_name(N(issuer))
       .public_key(key.public_key()).serial_number(serial).not_valid_before(D(2020)).not_valid_after(D(2040))
       .add_extension(x509.BasicConstraints(ca=ca,path_length=path_length if ca else None),critical=True)
       .add_extension(x509.KeyUsage(not ca,False,False,False,False,ca,ca,False,False),critical=True))
    if not ca:
        b=b.add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.CLIENT_AUTH if client else ExtendedKeyUsageOID.SERVER_AUTH]),critical=False)
        names=[x509.DNSName(san)] if san else []
        names.extend(x509.IPAddress(ip_address(ip)) for ip in ip_sans)
        if names:b=b.add_extension(x509.SubjectAlternativeName(names),critical=False)
    if padding:b=b.add_extension(x509.UnrecognizedExtension(ObjectIdentifier('1.3.6.1.4.1.55555.1'),b'x'*padding),critical=False)
    return b.sign(signer,hashes.SHA256(),ecdsa_deterministic=True).public_bytes(serialization.Encoding.PEM)
items={'engine_ca_pem':issue('TN ENGINE TEST ROOT',rk,31,True),
       'engine_leaf_pem':issue('localhost',lk,32),
       'engine_cn_pem':issue('localhost',lk,33,san=False),
       'engine_big_pem':issue('localhost',lk,34,padding=100*1024),
       'engine_key_pem':lk.private_bytes(serialization.Encoding.PEM,serialization.PrivateFormat.PKCS8,serialization.NoEncryption())}
# Preserve existing alternative-parent clock fixtures verbatim.
spike=Path(__file__).with_name('tls_engine_fixtures')
for file in ['clock-ca.pem','clock-chain.pem','clock-key.pem']:
    items[file.replace('-','_').replace('.','_')]=(spike/file).read_bytes()
items['engine_client_pem']=issue('test client',lk,35,san=False,client=True)
items['engine_ip_pem']=issue('test IP server',lk,36,san=False,ip_sans=('127.0.0.1','::1'))
items['engine_ip_text_pem']=issue('127.0.0.1',lk,37,san='127.0.0.1')
rotated=ec.derive_private_key(143243,ec.SECP256R1())
route_rsa=serialization.load_pem_private_key(
    (out.parent/'tls_config_fixtures'/'rsa-pkcs8.pem').read_bytes(),None)
items['engine_route_pem']=issue('alt.test',route_rsa,38,san='alt.test')
items['engine_rotated_pem']=issue('localhost',rotated,39)
items['engine_rotated_key_pem']=rotated.private_bytes(serialization.Encoding.PEM,serialization.PrivateFormat.PKCS8,serialization.NoEncryption())
intermediate_name='TN CRL INTERMEDIATE'
intermediate=ec.derive_private_key(143244,ec.SECP256R1())
items['engine_crl_intermediate_pem']=issue(intermediate_name,intermediate,40,True,path_length=0)
items['engine_crl_leaf_pem']=issue('localhost',lk,41,issuer=intermediate_name,signer=intermediate)

def make_crl(issuer='TN ENGINE TEST ROOT', signer=rk, revoked=()):
    builder=(x509.CertificateRevocationListBuilder().issuer_name(N(issuer))
             .last_update(D(2024)).next_update(D(2030)))
    for serial in revoked:
        entry=x509.RevokedCertificateBuilder().serial_number(serial).revocation_date(D(2024)).build()
        builder=builder.add_revoked_certificate(entry)
    return builder.sign(signer,hashes.SHA256(),ecdsa_deterministic=True).public_bytes(serialization.Encoding.DER)

crls={
    'engine_crl_good_der':make_crl(),
    'engine_crl_revoked_der':make_crl(revoked=(32,35,36)),
    'engine_crl_unauthenticated_der':make_crl(signer=rotated,revoked=(32,)),
    'engine_crl_other_der':make_crl(issuer='OTHER CRL ISSUER'),
    'engine_crl_branch_der':make_crl(issuer=intermediate_name,signer=intermediate),
    'engine_crl_revoke_intermediate_der':make_crl(revoked=(40,)),
}
lines=['/* TEST ONLY certificates/private keys. Fixed 2020..2040; generator tls_engine_fixtures.py. */']
for name,data in items.items():
    lines.append('static const unsigned char '+name+'[] =\n'+''.join('    '+repr(row.decode()).replace("'",'"')+'\n' for row in data.splitlines(keepends=True))+';')
for name,data in crls.items():
    rows=(', '.join(f'0x{byte:02x}' for byte in data[i:i+12]) for i in range(0,len(data),12))
    lines.append('static const unsigned char '+name+'[] = {\n'+''.join('    '+row+',\n' for row in rows)+'};')
out.write_text('\n'.join(lines))

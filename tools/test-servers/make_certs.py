"""Make the certificates for the TLS gate with openssl: a private CA without OCSP or CRL, and three servers.

    ok         signed by the CA, valid for 10.0.2.2, 127.0.0.1 and localhost
    wronghost  signed by the CA, valid for another name only
    untrusted  self-signed, for the right names

The CA is created per machine, never committed, and only ever installed on an emulator.
"""
import subprocess

from common import ROOT

CERTS = ROOT / "certs"
NAMES = "IP:10.0.2.2,IP:127.0.0.1,DNS:localhost"


def openssl(*args):
    done = subprocess.run(["openssl", *map(str, args)], capture_output=True, text=True, cwd=CERTS)
    if done.returncode:
        raise SystemExit(done.stderr)


def main():
    CERTS.mkdir(parents=True, exist_ok=True)
    if (CERTS / "ca.pem").exists():
        return print("certificates already exist in", CERTS)
    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "365", "-keyout", "ca.key", "-out", "ca.pem",
            "-subj", "/CN=CrustyFin Sandbox CA", "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign")
    openssl("x509", "-in", "ca.pem", "-outform", "DER", "-out", "ca.crt")
    for name, san in (("ok", NAMES), ("wronghost", "DNS:other.invalid")):
        (CERTS / "ext.cnf").write_text(
            f"subjectAltName={san}\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n"
            "keyUsage=critical,digitalSignature,keyEncipherment\n", "utf-8")
        openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", f"{name}.key", "-out", f"{name}.csr", "-subj", f"/CN={name}")
        openssl("x509", "-req", "-in", f"{name}.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-days", "180",
                "-out", f"{name}.pem", "-extfile", "ext.cnf")
    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "180", "-keyout", "untrusted.key", "-out", "untrusted.pem",
            "-subj", "/CN=untrusted", "-addext", f"subjectAltName={NAMES}")
    print("certificates written to", CERTS)


if __name__ == "__main__":
    main()

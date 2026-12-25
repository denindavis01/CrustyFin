"""Start every helper the Phase 0 app gate needs, and stop them all together with Ctrl+C or after some seconds.

    python gate_servers.py [seconds] [--sockets]

    8443 / 8444 / 8445   HTTPS in front of sandbox A: trusted, wrong host name, untrusted
    18096                fake server      9999   connection counter

--sockets puts tunnel.py on the HTTPS ports instead of proxy.py, for the remote control link.
"""
import subprocess
import sys
import time
from pathlib import Path

from common import ROOT, url_of

HERE, CERTS = Path(__file__).parent, ROOT / "certs"


def main():
    sockets = "--sockets" in sys.argv
    seconds = next((float(a) for a in sys.argv[1:] if a != "--sockets"), None)
    front = ["tunnel.py"] if sockets else ["proxy.py", "--target", url_of("a")]
    tls = [[*front, "--listen", str(port), "--cert", str(CERTS / f"{name}.pem"), "--key", str(CERTS / f"{name}.key")]
           for port, name in ((8443, "ok"), (8444, "wronghost"), (8445, "untrusted"))]
    procs = [subprocess.Popen([sys.executable, "-u", str(HERE / args[0]), *args[1:]])
             for args in [*tls, ["fake_jellyfin.py"], ["tcp_counter.py"]]]
    try:
        end = time.time() + seconds if seconds else None
        while (not end or time.time() < end) and all(p.poll() is None for p in procs):
            time.sleep(0.5)
    except KeyboardInterrupt:
        pass
    finally:
        for proc in procs:
            proc.terminate()


if __name__ == "__main__":
    main()

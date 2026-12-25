"""Stands in for GitHub's releases, so a test build can update itself.

    python releases.py app.apk 0.9.9 [notes.md] [--damaged]     loopback only, port 8099

Offers app.apk as version 0.9.9, whatever it is. A device reaches it after `adb reverse tcp:8099 tcp:8099`.
--damaged publishes another file's checksum.
"""
import hashlib
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PORT = 8099
args = [a for a in sys.argv[1:] if not a.startswith("--")]
apk, version = Path(args[0]), args[1]
notes = Path(args[2]).read_text("utf-8") if len(args) > 2 else "### What's New\n\n#### Added\n- **A test**: nothing more.\n"
name = f"CrustyFin-{version}-android-universal.apk"
checksum = hashlib.sha256(b"" if "--damaged" in sys.argv else apk.read_bytes()).hexdigest()


def asset(file, size):
    return {"name": file, "size": size, "browser_download_url": f"http://127.0.0.1:{PORT}/files/{file}"}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/releases/latest":
            release = {"tag_name": f"v{version}", "html_url": "", "published_at": None, "body": notes,
                       "assets": [asset(name, apk.stat().st_size), asset("SHA256SUMS.txt", 100)]}
            self.answer(json.dumps(release).encode())
        elif self.path == "/files/SHA256SUMS.txt":
            self.answer(f"{checksum}  {name}\n".encode())
        elif self.path == f"/files/{name}":
            # Slow enough to see it count.
            self.answer(apk.read_bytes(), pause=0.02)
        else:
            self.send_error(404)

    def answer(self, body, pause=0.0):
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        for at in range(0, len(body), 1 << 18):
            self.wfile.write(body[at:at + (1 << 18)])
            time.sleep(pause)


if __name__ == "__main__":
    print(f"{name}, {checksum[:12]}…, on port {PORT}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()

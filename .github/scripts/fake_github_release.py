#!/usr/bin/env python3
"""Stands in for GitHub with one release, for test_appimage_update.sh.

Usage: fake_github_release.py <folder with the release's files> <certificate> <key> <log>

Answers as api.github.com, github.com and release-assets.githubusercontent.com on port 443, the way
GitHub does: downloads redirect to an address without the file's name, and several ranges in one
request get a 501. Writes how many bytes of which file it sent to the log.
"""

import http.server
import json
import pathlib
import re
import ssl
import sys

REPO = "denindavis01/CrustyFin"
DOWNLOADS = f"/{REPO}/releases/download/v99.0.0/"
folder, certificate, key, log = map(pathlib.Path, sys.argv[1:])
files = sorted(path for path in folder.iterdir() if path.is_file())


class GitHub(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self, status: int, body: bytes = b"", **headers: str) -> None:
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def do_GET(self) -> None:
        host = self.headers.get("Host", "")
        if host == "api.github.com" and self.path == f"/repos/{REPO}/releases/latest":
            release = {
                "tag_name": "v99.0.0",
                "name": "v99.0.0",
                "draft": False,
                "prerelease": False,
                "assets": [
                    {"name": file.name, "size": file.stat().st_size,
                     "browser_download_url": f"https://github.com{DOWNLOADS}{file.name}"}
                    for file in files
                ],
            }
            self.answer(200, json.dumps(release).encode(), Content_Type="application/json")
            return
        if host == "github.com" and self.path.startswith(DOWNLOADS):
            for number, file in enumerate(files):
                if file.name == self.path.removeprefix(DOWNLOADS):
                    self.answer(302, Location=f"https://release-assets.githubusercontent.com/asset/{number}?sig=x")
                    return
        asset = re.fullmatch(r"/asset/(\d+)\?sig=x", self.path)
        if host == "release-assets.githubusercontent.com" and asset and int(asset[1]) < len(files):
            self.send_file(files[int(asset[1])])
            return
        self.answer(404)

    do_HEAD = do_GET

    def send_file(self, file: pathlib.Path) -> None:
        data = file.read_bytes()
        wanted = self.headers.get("Range")
        if wanted is None:
            status, body, headers = 200, data, {}
        elif part := re.fullmatch(r"bytes=(\d+)-(\d*)", wanted):
            first = int(part[1])
            last = min(int(part[2] or len(data)), len(data) - 1)
            if first > last:
                self.answer(416)
                return
            status, body = 206, data[first:last + 1]
            headers = {"Content_Range": f"bytes {first}-{last}/{len(data)}"}
        else:
            self.answer(501)
            return
        if self.command == "GET":
            with log.open("a") as out:
                out.write(f"{file.name} {len(body)}\n")
        self.answer(status, body, Content_Type="application/octet-stream", Accept_Ranges="bytes", **headers)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), GitHub)
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(certificate, key)
server.socket = tls.wrap_socket(server.socket, server_side=True)
server.serve_forever()

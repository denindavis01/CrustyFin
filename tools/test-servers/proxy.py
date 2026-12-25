"""A small streaming proxy in front of a sandbox server. Loopback only.

    python proxy.py --listen 8443 --target http://127.0.0.1:8097 --cert ok.pem --key ok.key
    python proxy.py --listen 18096 --target http://127.0.0.1:8097 --segments

--cert/--key serve HTTPS, for the TLS gate (see make_certs.py).
--segments answers /MediaSegments/{id} with an intro, a recap and credits, which a plain server never has.
"""
import argparse
import http.client
import json
import re
import ssl
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

HOP = {"connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailer",
       "transfer-encoding", "upgrade", "host", "content-length"}
SEGMENTS = [("Recap", 2, 6), ("Intro", 8, 16), ("Outro", 32, 40)]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    target = None
    inject = False

    def log_message(self, *args):
        pass

    def reply(self, body, status=200, kind="application/json"):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def forward(self):
        path = urlsplit(self.path).path
        found = re.search(r"/MediaSegments/([^/]+)$", path)
        if self.inject and found:
            tick = 10_000_000
            return self.reply(json.dumps({"Items": [
                {"Id": f"{n:032x}", "ItemId": found.group(1), "Type": kind, "StartTicks": a * tick, "EndTicks": b * tick}
                for n, (kind, a, b) in enumerate(SEGMENTS, 1)], "TotalRecordCount": len(SEGMENTS), "StartIndex": 0}).encode())
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else None
        upstream = http.client.HTTPConnection(self.target.hostname, self.target.port, timeout=60)
        try:
            headers = {k: v for k, v in self.headers.items() if k.lower() not in HOP}
            if length:
                headers["Content-Length"] = str(length)
            upstream.request(self.command, self.path, body, headers)
            answer = upstream.getresponse()
            self.send_response(answer.status)
            for name, value in answer.getheaders():
                if name.lower() not in HOP and name.lower() not in ("date", "server"):
                    self.send_header(name, value)
            size = answer.getheader("Content-Length")
            bodyless = self.command == "HEAD" or answer.status in (204, 304)
            chunked = size is None and not bodyless
            if chunked:
                # Closing the connection to end a body looks like a truncation attack to a TLS client.
                self.send_header("Transfer-Encoding", "chunked")
            elif size is not None:
                self.send_header("Content-Length", size)
            self.end_headers()
            while not bodyless and (chunk := answer.read(65536)):
                self.wfile.write(b"%x\r\n%s\r\n" % (len(chunk), chunk) if chunked else chunk)
            if chunked:
                self.wfile.write(b"0\r\n\r\n")
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            self.close_connection = True
        finally:
            upstream.close()

    do_GET = do_HEAD = do_POST = do_DELETE = do_PUT = forward


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--listen", type=int, required=True)
    args.add_argument("--target", required=True)
    args.add_argument("--cert")
    args.add_argument("--key")
    args.add_argument("--segments", action="store_true")
    args = args.parse_args()
    target = urlsplit(args.target)
    if target.hostname != "127.0.0.1":
        raise SystemExit("The target must be a sandbox server on 127.0.0.1")
    Handler.target, Handler.inject = target, args.segments
    server = ThreadingHTTPServer(("127.0.0.1", args.listen), Handler)
    server.daemon_threads = True
    if args.cert:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(args.cert, args.key)
        server.socket = context.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)
    print(f"proxy on {args.listen} -> {args.target}{' TLS' if args.cert else ''}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()

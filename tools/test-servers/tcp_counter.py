"""Count TCP connections. The isolation gate proves a build never reaches a host outside its allowlist.

    python tcp_counter.py [port]     default 9999, loopback only; the emulator reaches it as 10.0.2.2

    GET /count returns the number of other connections so far, POST /reset sets it to zero.
    Both are recognised only from a request line, and neither is counted.
"""
import socketserver
import sys
import threading

count, lock = 0, threading.Lock()


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        global count
        self.request.settimeout(2)
        try:
            first = self.request.recv(2048)
        except OSError:
            first = b""
        with lock:
            if first.startswith(b"POST /reset "):
                count = 0
            elif not first.startswith(b"GET /count "):
                count += 1
                print(f"connection {count}: {first[:120]!r}", flush=True)
            body = str(count).encode()
        try:
            self.request.sendall(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/plain\r\n"
                                 b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body)
        except OSError:
            pass


class Server(socketserver.ThreadingTCPServer):
    daemon_threads = True


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 9999
    print(f"counting on 127.0.0.1:{port}", flush=True)
    Server(("127.0.0.1", port), Handler).serve_forever()

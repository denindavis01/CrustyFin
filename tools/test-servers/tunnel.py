"""HTTPS in front of a sandbox server that passes every byte on, so sockets get through too. Loopback only.

    python tunnel.py --listen 8443 --target http://127.0.0.1:8097 --cert ok.pem --key ok.key

It offers HTTP/2 like a real proxy, and prints which protocol each connection picked. The server behind
it speaks only HTTP/1.1, so a client that picks HTTP/2 gets nowhere.
"""
import argparse
import asyncio
import ssl
from urllib.parse import urlsplit


async def pass_on(reader, writer):
    try:
        while data := await reader.read(65536):
            writer.write(data)
            await writer.drain()
    except OSError:
        pass
    finally:
        writer.close()


async def main():
    args = argparse.ArgumentParser()
    args.add_argument("--listen", type=int, required=True)
    args.add_argument("--target", required=True)
    args.add_argument("--cert", required=True)
    args.add_argument("--key", required=True)
    args = args.parse_args()
    target = urlsplit(args.target)
    if target.hostname != "127.0.0.1":
        raise SystemExit("The target must be a sandbox server on 127.0.0.1")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.cert, args.key)
    context.set_alpn_protocols(["h2", "http/1.1"])

    async def connected(reader, writer):
        picked = writer.get_extra_info("ssl_object").selected_alpn_protocol()
        print(f"{args.listen} picked {picked}", flush=True)
        there = await asyncio.open_connection(target.hostname, target.port)
        await asyncio.gather(pass_on(reader, there[1]), pass_on(there[0], writer))

    server = await asyncio.start_server(connected, "127.0.0.1", args.listen, ssl=context)
    print(f"tunnel on {args.listen} -> {args.target}", flush=True)
    await server.serve_forever()


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except KeyboardInterrupt:
        pass

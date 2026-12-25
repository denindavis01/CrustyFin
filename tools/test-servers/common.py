"""Shared paths and HTTP helpers for the CrustyFin test servers. Standard library only."""
import json
import os
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(os.environ.get("CRUSTYFIN_SANDBOX") or Path(os.environ["LOCALAPPDATA"]) / "CrustyFinSandbox")
MEDIA = ROOT / "media"
STATE = ROOT / "state.json"

USER = "tester"
PASSWORD = "sandbox-only"

# Two real Jellyfin servers. B runs under a base path so server-relative URLs are tested there.
INSTANCES = {
    "a": {"port": 8097, "base": "", "name": "Sandbox A"},
    "b": {"port": 8098, "base": "/jf", "name": "Sandbox B"},
}


def url_of(key):
    inst = INSTANCES[key]
    return f"http://127.0.0.1:{inst['port']}{inst['base']}"


def load_state():
    return json.loads(STATE.read_text("utf-8")) if STATE.exists() else {}


def save_state(state):
    ROOT.mkdir(parents=True, exist_ok=True)
    STATE.write_text(json.dumps(state, indent=2), "utf-8")


def auth_header(token=None, device="sandbox-tools"):
    value = f'MediaBrowser Client="CrustyFin Sandbox", Device="{device}", DeviceId="{device}", Version="1.0"'
    return value + (f', Token="{token}"' if token else "")


def call(method, url, body=None, token=None, timeout=30, device="sandbox-tools"):
    """Send one request. Returns (status, parsed JSON or text). HTTP errors are returned, not raised."""
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("Authorization", auth_header(token, device))
    if data is not None:
        req.add_header("Content-Type", "application/json")
    elif method == "POST":
        req.data = b""
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw, status = resp.read(), resp.status
    except urllib.error.HTTPError as err:
        raw, status = err.read(), err.code
    try:
        return status, json.loads(raw) if raw else None
    except ValueError:
        return status, raw.decode("utf-8", "replace")


def must(result, what):
    status, body = result
    if not 200 <= status < 300:
        raise SystemExit(f"{what} failed: HTTP {status}: {str(body)[:400]}")
    return body

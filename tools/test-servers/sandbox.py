"""Run two throwaway Jellyfin servers for the Android gates.

    python sandbox.py fetch     download the pinned portable server
    python sandbox.py start     start both servers (loopback only)
    python sandbox.py setup     finish the wizard, add a user, Quick Connect and the media libraries
    python sandbox.py status
    python sandbox.py stop

Everything lives in %LOCALAPPDATA%\\CrustyFinSandbox. Nothing here talks to a real media server.
"""
import hashlib
import subprocess
import sys
import time
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor

from common import INSTANCES, MEDIA, PASSWORD, ROOT, USER, call, load_state, must, save_state, url_of

VERSION = "12.4"
SHA256 = "d62b5b30390213680fd1fae5484082ae27b2a778cfd40a473ad7b1e4147d75a6"
DOWNLOAD = f"https://repo.jellyfin.org/files/server/windows/stable/v{VERSION}/amd64/jellyfin_{VERSION}-amd64.zip"
SERVER = ROOT / "server" / "jellyfin"

NETWORK_XML = """<?xml version="1.0" encoding="utf-8"?>
<NetworkConfiguration xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <BaseUrl>{base}</BaseUrl>
  <EnableHttps>false</EnableHttps>
  <InternalHttpPort>{port}</InternalHttpPort>
  <PublicHttpPort>{port}</PublicHttpPort>
  <AutoDiscovery>false</AutoDiscovery>
  <EnableUPnP>false</EnableUPnP>
  <EnableIPv4>true</EnableIPv4>
  <EnableIPv6>false</EnableIPv6>
  <EnableRemoteAccess>true</EnableRemoteAccess>
  <LocalNetworkAddresses>
    <string>127.0.0.1</string>
  </LocalNetworkAddresses>
</NetworkConfiguration>
"""


def fetch():
    archive = ROOT / "dl" / "jellyfin.zip"
    archive.parent.mkdir(parents=True, exist_ok=True)
    if not archive.exists():
        urllib.request.urlretrieve(DOWNLOAD, archive)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    if digest != SHA256:
        raise SystemExit(f"Unexpected checksum for {archive}: {digest}")
    if not (SERVER / "jellyfin.exe").exists():
        with zipfile.ZipFile(archive) as z:
            z.extractall(ROOT / "server")
    print("server ready:", SERVER)


def running(pid):
    """Whether `pid` is still one of our own server processes, not a reused id."""
    if not pid:
        return False
    query = f"(Get-Process -Id {int(pid)} -ErrorAction SilentlyContinue).Path"
    out = subprocess.run(["powershell", "-NoProfile", "-Command", query], capture_output=True, text=True).stdout
    return out.strip().lower() == str(SERVER / "jellyfin.exe").lower()


def public_info(key):
    try:
        status, body = call("GET", url_of(key) + "/System/Info/Public", timeout=3)
        return body if status == 200 and isinstance(body, dict) else None
    except OSError:
        return None


def start():
    state = load_state()
    for key, inst in INSTANCES.items():
        entry = state.setdefault(key, {})
        if running(entry.get("pid")):
            continue
        if public_info(key):
            raise SystemExit(f"Port {inst['port']} already has a server this script did not start.")
        home = ROOT / f"data-{key}"
        config = home / "config"
        config.mkdir(parents=True, exist_ok=True)
        network = config / "network.xml"
        if not network.exists():
            network.write_text(NETWORK_XML.format(**inst), "utf-8")
        log = open(home / "console.log", "ab")
        proc = subprocess.Popen(
            [str(SERVER / "jellyfin.exe"), "--datadir", str(home / "data"), "--configdir", str(config),
             "--cachedir", str(home / "cache"), "--logdir", str(home / "log"), "--nowebclient",
             "--ffmpeg", str(SERVER / "ffmpeg.exe")],
            stdout=log, stderr=log, stdin=subprocess.DEVNULL, cwd=home,
            creationflags=subprocess.CREATE_NO_WINDOW | subprocess.CREATE_NEW_PROCESS_GROUP
            | subprocess.BELOW_NORMAL_PRIORITY_CLASS)
        entry["pid"] = proc.pid
        save_state(state)
    deadline = time.time() + 90
    waiting = set(INSTANCES)
    while waiting and time.time() < deadline:
        waiting = {k for k in waiting if not public_info(k)}
        if waiting:
            time.sleep(1)
    if waiting:
        raise SystemExit(f"Not answering: {sorted(waiting)}. See {ROOT}\\data-*\\console.log")
    status()


def stop():
    state = load_state()
    for key in INSTANCES:
        entry = state.get(key, {})
        if running(entry.get("pid")):
            subprocess.run(["taskkill", "/PID", str(entry["pid"]), "/T", "/F"], capture_output=True)
            print("stopped", key)
        entry.pop("pid", None)
    save_state(state)


def library_options(path, kinds):
    # No online metadata: the sandbox never looks anything up on the internet.
    return {"LibraryOptions": {
        "Enabled": True, "EnableRealtimeMonitor": False, "PathInfos": [{"Path": str(path)}],
        "EnableTrickplayImageExtraction": True, "ExtractTrickplayImagesDuringLibraryScan": True,
        "SaveLocalMetadata": False, "SaveTrickplayWithMedia": False, "MetadataSavers": [],
        "DisabledLocalMetadataReaders": [], "LocalMetadataReaderOrder": ["Nfo"],
        "TypeOptions": [{"Type": k, "MetadataFetchers": [], "MetadataFetcherOrder": [],
                         "ImageFetchers": ["Embedded Image Extractor", "Screen Grabber"],
                         "ImageFetcherOrder": ["Embedded Image Extractor", "Screen Grabber"]} for k in kinds]}}


def setup_one(key):
    base = url_of(key)
    info = public_info(key)
    if not info:
        raise SystemExit(f"{key} is not running")
    if not info.get("StartupWizardCompleted"):
        must(call("POST", base + "/Startup/Configuration", {
            "ServerName": INSTANCES[key]["name"], "UICulture": "en-US", "MetadataCountryCode": "US",
            "PreferredMetadataLanguage": "en"}), "wizard language")
        must(call("GET", base + "/Startup/User"), "wizard user read")
        must(call("POST", base + "/Startup/User", {"Name": USER, "Password": PASSWORD}), "wizard user")
        must(call("POST", base + "/Startup/Complete"), "wizard finish")
    login = must(call("POST", base + "/Users/AuthenticateByName", {"Username": USER, "Pw": PASSWORD}), "sign-in")
    token, user_id = login["AccessToken"], login["User"]["Id"]

    config = must(call("GET", base + "/System/Configuration", token=token), "read config")
    config.update(QuickConnectAvailable=True, ServerName=INSTANCES[key]["name"], EnableMetrics=False)
    config.setdefault("TrickplayOptions", {}).update(Interval=10000, ProcessThreads=2)
    must(call("POST", base + "/System/Configuration", config, token), "write config")

    have = {f["Name"] for f in must(call("GET", base + "/Library/VirtualFolders", token=token), "list libraries")}
    for name, kind, folder, kinds in (("Movies", "movies", "movies", ["Movie"]),
                                      ("Shows", "tvshows", "shows", ["Series", "Season", "Episode"])):
        if name not in have:
            must(call("POST", f"{base}/Library/VirtualFolders?name={name}&collectionType={kind}&refreshLibrary=false",
                      library_options(MEDIA / folder, kinds), token), f"add {name}")
    must(call("POST", base + "/Library/Refresh", token=token), "scan")

    want = {"Movie": sum(1 for _ in (MEDIA / "movies").iterdir()), "Episode": sum(1 for _ in (MEDIA / "shows").rglob("*.mkv"))}
    deadline = time.time() + 120
    trickplay_runs = 0
    while True:
        page = must(call("GET", f"{base}/Users/{user_id}/Items?Recursive=true&IncludeItemTypes=Movie,Episode"
                                "&Fields=Trickplay,MediaSources,Path", token=token), "list items")
        items = page["Items"]
        got = {k: sum(i["Type"] == k for i in items) for k in want}
        pictures = sum(bool(i.get("Trickplay")) for i in items)
        if got == want and pictures == len(items):
            break
        tasks = must(call("GET", base + "/ScheduledTasks", token=token), "list tasks")
        if got == want and trickplay_runs < 3 and all(t["State"] == "Idle" for t in tasks):
            # A first scan can skip an item it has not probed yet. Ask for the missing sets directly.
            task = next(t["Id"] for t in tasks if t["Key"] == "RefreshTrickplayImages")
            must(call("POST", f"{base}/ScheduledTasks/Running/{task}", token=token), "make trickplay")
            trickplay_runs += 1
        if time.time() > deadline:
            raise SystemExit(f"{key}: scan incomplete: {got} of {want}, {pictures} with trickplay")
        time.sleep(2)
    return key, {"url": base, "server_id": info["Id"], "user_id": user_id, "token": token,
                 "items": {(i["Name"] if i["Type"] == "Movie" else f"{i['SeriesName']} E{i['IndexNumber']}"): i["Id"]
                           for i in items}}


def setup():
    state = load_state()
    with ThreadPoolExecutor(2) as pool:
        for key, entry in pool.map(setup_one, INSTANCES):
            state.setdefault(key, {}).update(entry)
            print(f"{key}: {entry['url']} user {USER}, {len(entry['items'])} items with trickplay")
    save_state(state)
    a, b = state["a"]["items"], state["b"]["items"]
    print("same item ids on both servers:", all(a[k] == b.get(k) for k in a))


def status():
    state = load_state()
    for key in INSTANCES:
        info = public_info(key)
        print(key, url_of(key), f"up {info['Version']} {info['ServerName']}" if info else "down",
              "pid", state.get(key, {}).get("pid"))


if __name__ == "__main__":
    commands = {"fetch": fetch, "start": start, "stop": stop, "setup": setup, "status": status}
    if len(sys.argv) != 2 or sys.argv[1] not in commands:
        raise SystemExit(__doc__)
    commands[sys.argv[1]]()

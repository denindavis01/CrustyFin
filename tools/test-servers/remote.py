"""Plays the phone's part: control a CrustyFin that is signed in to a sandbox server.

    python remote.py devices
    python remote.py play DEVICE TITLE [--at SECONDS] [--audio N] [--sub N]
    python remote.py send DEVICE COMMAND [VALUE]
    python remote.py watch DEVICE [SECONDS]
    python remote.py channels [SECONDS]     add silent test channels, and count who watches
    python remote.py live-tv                how the server gives back a channel two apps watch

DEVICE is part of a device's name. --server b uses the second sandbox. Commands: pause resume toggle
stop next previous seek back forward volume volume-up volume-down mute unmute toggle-mute audio
subtitle fullscreen. Only for the sandbox servers: it signs in with the account sandbox.py made.
"""
import argparse
import json
import subprocess
import threading
import time
from collections import Counter
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from common import ROOT, call, load_state, must, url_of

PLAYSTATE = {"pause": "Pause", "resume": "Unpause", "toggle": "PlayPause", "stop": "Stop", "next": "NextTrack",
             "previous": "PreviousTrack", "seek": "Seek", "back": "Rewind", "forward": "FastForward"}
GENERAL = {"volume": ("SetVolume", "Volume"), "volume-up": ("VolumeUp", None), "volume-down": ("VolumeDown", None),
           "mute": ("Mute", None), "unmute": ("Unmute", None), "toggle-mute": ("ToggleMute", None),
           "audio": ("SetAudioStreamIndex", "Index"), "subtitle": ("SetSubtitleStreamIndex", "Index"),
           "fullscreen": ("ToggleFullscreen", None)}


class Remote:
    def __init__(self, key="a"):
        entry = load_state()[key]
        self.base, self.token, self.user, self.items = url_of(key), entry["token"], entry["user_id"], entry["items"]

    def call(self, method, path, body=None):
        return call(method, self.base + path, body, self.token)

    def devices(self):
        return must(self.call("GET", f"/Sessions?controllableByUserId={self.user}"), "sessions")

    def session(self, name):
        """The device's session, whether it can be controlled or not."""
        found = [s for s in must(self.call("GET", "/Sessions"), "sessions") if name.lower() in s["DeviceName"].lower()]
        return max(found, key=lambda s: s["LastActivityDate"], default=None)

    def item(self, title):
        return next((i for n, i in self.items.items() if title.lower() in n.lower()), title)

    def play(self, name, title, at=None, audio=None, sub=None, source=None):
        query = f"playCommand=PlayNow&itemIds={self.item(title)}"
        for key, value in (("startPositionTicks", at and int(at * 1e7)), ("audioStreamIndex", audio),
                           ("subtitleStreamIndex", sub), ("mediaSourceId", source)):
            query += f"&{key}={value}" if value is not None else ""
        return self.call("POST", f"/Sessions/{self.session(name)['Id']}/Playing?{query}")[0]

    def send(self, name, command, value=None):
        base = f"/Sessions/{self.session(name)['Id']}"
        if command in PLAYSTATE:
            seek = f"?seekPositionTicks={int(float(value) * 1e7)}" if command == "seek" else ""
            return self.call("POST", f"{base}/Playing/{PLAYSTATE[command]}{seek}")[0]
        kind, argument = GENERAL[command]
        arguments = {argument: str(value)} if argument else {}
        return self.call("POST", f"{base}/Command", {"Name": kind, "Arguments": arguments})[0]

    def answer(self, name, action, timeout=4.0):
        """Do `action`, then wait for the device's next report. Returns (seconds or None, state)."""
        before = (self.session(name) or {}).get("LastPlaybackCheckIn")
        start = time.time()
        action()
        while time.time() - start < timeout:
            now = self.session(name)
            if now and now.get("LastPlaybackCheckIn") != before:
                return round(time.time() - start, 2), state(now)
            time.sleep(0.05)
        return None, state(self.session(name))


def state(session):
    """What a session says it plays, short."""
    if not session:
        return None
    play, item = session.get("PlayState") or {}, session.get("NowPlayingItem")
    if not item:
        return {"title": None}
    return {"title": item["Name"], "at": round(play.get("PositionTicks", 0) / 1e7, 1), "paused": play.get("IsPaused"),
            "volume": play.get("VolumeLevel"), "muted": play.get("IsMuted"), "audio": play.get("AudioStreamIndex"),
            "sub": play.get("SubtitleStreamIndex"), "seek": play.get("CanSeek")}


class Channel(BaseHTTPRequestHandler):
    """An endless channel. `watching` counts the open connections to each."""
    watching, lock = Counter(), threading.Lock()

    def count(self, by):
        with Channel.lock:
            Channel.watching[self.path] += by

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "video/mp2t")
        self.end_headers()
        data = clip().read_bytes()
        self.count(1)
        try:
            while True:
                for i in range(0, len(data), 18800):
                    self.wfile.write(data[i:i + 18800])
                    time.sleep(20 * 18800 / len(data))
        except OSError:
            pass
        finally:
            self.count(-1)

    def log_message(self, *args):
        pass


def clip():
    path = ROOT / "channel.ts"
    if not path.exists():
        ffmpeg = str(ROOT / "server" / "jellyfin" / "ffmpeg.exe")
        subprocess.run([ffmpeg, "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=20", "-f", "lavfi",
                        "-i", "anullsrc=r=48000:cl=stereo", "-shortest", "-c:v", "libx264", "-preset", "ultrafast",
                        "-g", "25", "-c:a", "aac", str(path)], check=True)
    return path


@contextmanager
def channels(remote, count=4):
    """Channels "Test 0", "Test 1"… on the server, as long as the block runs."""
    clip()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Channel)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    listing = ROOT / "channels.m3u"
    listing.write_text("#EXTM3U\n" + "".join(
        f'#EXTINF:-1 tvg-id="t{i}" tvg-name="Test {i}",Test {i}\nhttp://127.0.0.1:{server.server_port}/{i}.ts\n'
        for i in range(count)))
    tuner = must(remote.call("POST", "/LiveTv/TunerHosts", {
        "Type": "m3u", "Url": str(listing), "AllowStreamSharing": True, "IgnoreDts": True}), "add tuner")
    try:
        task = next(t["Id"] for t in must(remote.call("GET", "/ScheduledTasks"), "tasks") if t["Key"] == "RefreshGuide")
        must(remote.call("POST", f"/ScheduledTasks/Running/{task}"), "read the channels")
        deadline = time.time() + 30
        while time.time() < deadline:
            page = must(remote.call("GET", f"/LiveTv/Channels?userId={remote.user}&sortBy=SortName"), "channels")["Items"]
            found = [c for c in page if c["Name"].startswith("Test ")]
            if len(found) == count:
                break
            time.sleep(1)
        else:
            raise SystemExit("The test channels didn't appear")
        yield found
    finally:
        must(remote.call("DELETE", f"/LiveTv/TunerHosts?id={tuner['Id']}"), "remove tuner")
        server.shutdown()


def live_tv(remote):
    def tune(viewer, channel):
        info = must(call("POST", f"{remote.base}/Items/{channel['Id']}/PlaybackInfo?userId={remote.user}&AutoOpenLiveStream=true",
                         {"DeviceProfile": {"MaxStreamingBitrate": 100000000, "DirectPlayProfiles": [{"Type": "Video"}]}},
                         remote.token, device=viewer), "tune")
        source = info["MediaSources"][0]
        body = {"ItemId": channel["Id"], "MediaSourceId": source["Id"], "PlaySessionId": info["PlaySessionId"]}
        must(call("POST", remote.base + "/Sessions/Playing", body, remote.token, device=viewer), "start")
        return body, source["LiveStreamId"]

    def leave(viewer, body, stream, order):
        def stop():
            must(call("POST", remote.base + "/Sessions/Playing/Stopped", body, remote.token, device=viewer), "stop")

        def close():
            must(call("POST", f"{remote.base}/LiveStreams/Close?liveStreamId={stream}", token=remote.token, device=viewer), "close")
        steps = {"stop first": (stop, close), "close first": (close, stop)}.get(order)
        if steps:
            [step() for step in steps]
        else:
            both = [threading.Thread(target=step) for step in (stop, close)]
            [t.start() for t in both]
            [t.join() for t in both]
        time.sleep(2)
        return Channel.watching.total()

    good = True
    with channels(remote, 3) as found:
        for channel, order in zip(found, ("stop first", "close first", "together")):
            one, two = tune("viewer-1", channel), tune("viewer-2", channel)
            time.sleep(1)
            counts = [Channel.watching.total(), leave("viewer-1", *one, order), leave("viewer-2", *two, order)]
            good &= counts == [1, 1, 0]
            print(f"{order}: watched by two {counts[0]}, one left {counts[1]}, both left {counts[2]}")
    print("as expected" if good else "NOT as expected: 1, 1, 0")
    return good


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["devices", "play", "send", "watch", "channels", "live-tv"])
    parser.add_argument("rest", nargs="*")
    parser.add_argument("--server", default="a", choices=["a", "b"])
    parser.add_argument("--at", type=float)
    parser.add_argument("--audio", type=int)
    parser.add_argument("--sub", type=int)
    args = parser.parse_args()
    remote, rest = Remote(args.server), args.rest
    if args.what == "devices":
        for s in remote.devices():
            print(s["DeviceName"], "|", s["Client"], "|", s["UserName"], "|", ",".join(s["PlayableMediaTypes"]) or "plays nothing",
                  "|", len(s["SupportedCommands"]), "commands |", state(s))
    elif args.what == "play":
        print(remote.answer(rest[0], lambda: print("HTTP", remote.play(*rest[:2], args.at, args.audio, args.sub)), 15))
    elif args.what == "send":
        print(remote.answer(rest[0], lambda: print("HTTP", remote.send(*rest[:3]))))
    elif args.what == "watch":
        last, end = None, time.time() + float(rest[1] if len(rest) > 1 else 60)
        while time.time() < end:
            now = state(remote.session(rest[0]))
            if now != last:
                print(time.strftime("%H:%M:%S"), json.dumps(now), flush=True)
                last = now
            time.sleep(0.5)
    elif args.what == "channels":
        with channels(remote) as found:
            print([c["Name"] for c in found], "until", rest[0] if rest else 600, "s have passed")
            last, end = None, time.time() + float(rest[0] if rest else 600)
            while time.time() < end:
                if (now := dict(+Channel.watching)) != last:
                    last = now
                    print(time.strftime("%H:%M:%S"), "connections:", now or "none", flush=True)
                time.sleep(0.2)
    elif not live_tv(remote):
        raise SystemExit(1)


if __name__ == "__main__":
    main()

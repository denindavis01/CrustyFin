"""Check that streams and subtitles play with the token removed from their URLs and sent as a header.

Walks a transcode the way a player does (master playlist, child playlist, segments) on both sandboxes.
"""
import json
import re
import urllib.error
import urllib.request
from urllib.parse import parse_qsl, urlencode, urljoin, urlsplit, urlunsplit

from capture_playbackinfo import CAPS, device_profile, first_tracks
from common import INSTANCES, auth_header, call, load_state, must

TOKEN_KEYS = {"api_key", "apikey", "access_token", "accesstoken", "token"}


def strip(url):
    p = urlsplit(url)
    query = [(k, v) for k, v in parse_qsl(p.query, keep_blank_values=True) if k.lower() not in TOKEN_KEYS]
    return urlunsplit(p._replace(query=urlencode(query)))


def get(url, token):
    req = urllib.request.Request(url, headers={"Authorization": auth_header(token)} if token else {})
    try:
        with urllib.request.urlopen(req, timeout=40) as r:
            return r.status, r.read(), r.headers.get("Content-Type")
    except urllib.error.HTTPError as err:
        return err.code, b"", None


def leaks(text):
    return sorted({m.group(1) for m in re.finditer(r"(?i)[?&](api_?key|access_?token|token)=", text)})


def main():
    state = load_state()
    for key in INSTANCES:
        e, name = state[key], "DTS Audio (2020)"
        tracks = first_tracks(e)
        ask = lambda n, **x: must(call("POST", f"{e['url']}/Items/{e['items'][n]}/PlaybackInfo", {
            "UserId": e["user_id"], "MediaSourceId": e["items"][n], "AudioStreamIndex": tracks[n]["Audio"],
            "DeviceProfile": device_profile(CAPS["phone"]), **x}, e["token"]), n)
        info = ask(name)
        raw = info["MediaSources"][0]["TranscodingUrl"]
        print(f"{key}: server path starts with {raw[:8]!r}, base {INSTANCES[key]['base']!r}")
        master = strip(e["url"] + raw)
        status, body, kind = get(master, e["token"])
        text = body.decode()
        print("  master  ", status, kind, "token params:", leaks(text))
        child = urljoin(master, next(l for l in text.splitlines() if l and not l.startswith("#")))
        status, body, kind = get(strip(child), e["token"])
        text = body.decode()
        lines = [l for l in text.splitlines() if l and not l.startswith("#")]
        print("  child   ", status, kind, f"{len(lines)} segments, token params:", leaks(text))
        first = urljoin(child, lines[0])
        print("  segment ", get(strip(first), e["token"])[0], "| without the header:", get(strip(first), None)[0],
              "| master without it:", get(master, None)[0])
        session = info["PlaySessionId"]
        active = [t["TranscodingInfo"] for t in must(call("GET", e["url"] + "/Sessions", token=e["token"]), "sessions")
                  if t.get("TranscodingInfo")]
        print("  transcode", [(t["IsVideoDirect"], t["IsAudioDirect"], t["VideoCodec"], t["AudioCodec"]) for t in active])
        print("  delete  ", call("DELETE", f"{e['url']}/Videos/ActiveEncodings?deviceId=sandbox-tools"
                                          f"&playSessionId={session}", token=e["token"])[0])
        srt = next(s for s in ask("Direct Play (2020)", SubtitleStreamIndex=0)["MediaSources"][0]["MediaStreams"]
                   if s["Type"] == "Subtitle")
        sub = strip(e["url"] + srt["DeliveryUrl"])
        status, body, kind = get(sub, e["token"])
        print("  subtitle", status, kind, body[:40], "| without the header:", get(sub, None)[0])
        item = e["items"]["Direct Play (2020)"]
        direct = f"{e['url']}/Videos/{item}/stream?Static=true&MediaSourceId={item}"
        req = urllib.request.Request(direct, headers={"Authorization": auth_header(e["token"]), "Range": "bytes=0-99"})
        with urllib.request.urlopen(req, timeout=20) as r:
            print("  direct  ", r.status, r.headers.get("Content-Range"), "| without the header:", get(direct, None)[0])


if __name__ == "__main__":
    main()

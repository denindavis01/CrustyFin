"""Record real PlaybackInfo answers from both sandboxes as sanitized fixtures.

    python capture_playbackinfo.py          capture, sanitize and check
    python capture_playbackinfo.py check    check the saved fixtures only

Fixtures keep the shape of every URL (including the name and case of its token parameter), but tokens,
ids, session ids, names and paths are replaced.

Every request names its audio track. Without `AudioStreamIndex`, Jellyfin 12.4 skips the audio codec check
and answers that a device can direct-play audio it cannot decode; the `no_audio_index` fixtures record that.
"""
import json
import re
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from common import INSTANCES, MEDIA, call, load_state, must

OUT = Path(__file__).parent / "fixtures" / "playbackinfo"
TOKEN = "REDACTED-TOKEN"
TOKEN_PARAM = re.compile(r"(?i)([?&](?:api_?key|access_?token|token)=)[^&\"]*")
HEX_ID = re.compile(r"(?i)\b(?:[0-9a-f]{32}|[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})\b")

# What three kinds of device can play, as the app describes them. `playback.rs` writes these.
PROFILES = Path(__file__).parents[2] / "crates" / "crustyfin-core" / "src" / "library" / "goldens"
DEVICES = ("phone", "tv_dolby", "old_tv")


def device_profile(device, burn_subtitles=False):
    profile = json.loads((PROFILES / f"device_profile_{device}.json").read_text("utf-8"))
    return profile | ({"SubtitleProfiles": []} if burn_subtitles else {})


def first_tracks(entry):
    """The first index of each stream type per item. External subtitles come first, so audio is not always 1."""
    ids = ",".join(entry["items"].values())
    page = must(call("GET", f"{entry['url']}/Items?ids={ids}&userId={entry['user_id']}&Fields=MediaSources",
                     token=entry["token"]), "read tracks")
    tracks = {}
    for item in page["Items"]:
        for stream in reversed(item["MediaSources"][0]["MediaStreams"]):
            tracks.setdefault(item["Id"], {})[stream["Type"]] = stream["Index"]
    return {name: tracks[item_id] for name, item_id in entry["items"].items()}


CONVERT = {k: False for k in ("EnableDirectPlay", "EnableDirectStream", "AllowVideoStreamCopy", "AllowAudioStreamCopy")}


def jobs(state):
    for key in INSTANCES:
        tracks = first_tracks(state[key])

        def job(name, caps, variant, audio=0, **extra):
            return key, name, caps, variant, {
                "AudioStreamIndex": tracks[name]["Audio"] + audio, "SubtitleStreamIndex": -1, **extra}

        for name in state[key]["items"]:
            for caps in DEVICES:
                yield job(name, caps, "default")
        ass, srt = "ASS Subtitles (2020)", "Direct Play (2020)"
        yield job(ass, "phone", "burn_in", SubtitleStreamIndex=tracks[ass]["Subtitle"])
        yield job(ass, "phone", "subtitle_embedded", SubtitleStreamIndex=tracks[ass]["Subtitle"])
        yield job(srt, "phone", "subtitle_external", SubtitleStreamIndex=tracks[srt]["Subtitle"])
        pgs = "PGS Subtitles (2020)"
        yield job(pgs, "phone", "subtitle_embedded", SubtitleStreamIndex=tracks[pgs]["Subtitle"])
        # What the app asks for after a file didn't play: everything converted.
        for name in (ass, pgs):
            yield job(name, "phone", "convert", SubtitleStreamIndex=tracks[name]["Subtitle"], **CONVERT)
        yield job("Multi Audio (2020)", "phone", "second_audio", audio=1)
        yield job("HEVC Main10 (2020)", "old_tv", "resume", StartTimeTicks=200_000_000)
        yield key, "DTS Audio (2020)", "phone", "no_audio_index", {}


def sanitizer(state):
    """Replace ids consistently across fixtures, so an id still matches wherever it appears."""
    known = {}
    for entry in state.values():
        for name, item in entry.get("items", {}).items():
            known.setdefault(item.lower(), f"{len(known) + 1:032x}")
    for number, key in enumerate(sorted(state)):
        known[state[key]["user_id"].lower()] = f"{0xaaaa00 + number:032x}"
        known[state[key]["server_id"].lower()] = f"{0xbbbb00 + number:032x}"
    secrets = [e["token"] for e in state.values()]

    def swap_id(match):
        raw = match.group(0)
        plain = raw.replace("-", "").lower()
        new = known.setdefault(plain, f"{0xabc000 + len(known):032x}")
        return "-".join((new[:8], new[8:12], new[12:16], new[16:20], new[20:])) if "-" in raw else new

    def text(value):
        for secret in secrets:
            value = value.replace(secret, TOKEN)
        value = TOKEN_PARAM.sub(rf"\g<1>{TOKEN}", value)
        value = re.sub(re.escape(str(MEDIA)) + r"[^\"&]*", r"X:\\media\\file", value, flags=re.I)
        return HEX_ID.sub(swap_id, value)

    def walk(value, name=""):
        if isinstance(value, dict):
            return {k: walk(v, k) for k, v in value.items()}
        if isinstance(value, list):
            return [walk(v, name) for v in value]
        if isinstance(value, str):
            if name.lower() in ("accesstoken", "apikey", "api_key", "token"):
                return TOKEN
            return "Sample" if name == "Name" else text(value)
        return value

    return walk


def check(state):
    files = sorted(OUT.rglob("*.json"))
    bad = []
    live = [v for e in state.values() for v in (e.get("token"), e.get("user_id"), e.get("server_id")) if v]
    for path in files:
        raw = path.read_text("utf-8")
        for value in TOKEN_PARAM.finditer(raw):
            if not value.group(0).endswith(TOKEN):
                bad.append(f"{path.name}: unredacted token parameter")
        if any(v.lower() in raw.lower() for v in live) or "Users\\" in raw or "Users/" in raw:
            bad.append(f"{path.name}: live token, id or a local path")
    if not files or bad:
        raise SystemExit("\n".join(bad) or "no fixtures")
    print(f"{len(files)} fixtures are clean")


def capture(state):
    clean = sanitizer(state)

    def run(job):
        key, name, caps, variant, extra = job
        entry = state[key]
        body = {"UserId": entry["user_id"], "MediaSourceId": entry["items"][name], "StartTimeTicks": 0,
                "EnableDirectPlay": True, "EnableDirectStream": True, "EnableTranscoding": True,
                "AllowVideoStreamCopy": True, "AllowAudioStreamCopy": True, "AutoOpenLiveStream": False,
                "DeviceProfile": device_profile(caps, variant == "burn_in"), **extra}
        answer = must(call("POST", f"{entry['url']}/Items/{entry['items'][name]}/PlaybackInfo", body, entry["token"]),
                      f"{key} {name} {caps}")
        return job, answer

    rows = []
    with ThreadPoolExecutor(6) as pool:
        for (key, name, caps, variant, extra), answer in pool.map(run, list(jobs(state))):
            slug = re.sub(r"[^a-z0-9]+", "_", re.sub(r" \(2020\)", "", name).lower())
            path = OUT / key / f"{slug}.{caps}.{variant}.json"
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(clean(answer), indent=1, sort_keys=True) + "\n", "utf-8", newline="\n")
            source = answer["MediaSources"][0]
            url = source.get("TranscodingUrl") or ""
            reasons = re.search(r"TranscodeReasons=([^&]*)", url)
            rows.append((key, slug, caps, variant, source["SupportsDirectPlay"], source["SupportsDirectStream"],
                         bool(url), answer.get("ErrorCode"), reasons.group(1) if reasons else ""))
    for row in sorted(rows, key=lambda r: (r[1], r[2], r[3], r[0])):
        print("{:2}{:16}{:10}{:18} play={!s:6}stream={!s:6}url={!s:6}err={} {}".format(*row))


if __name__ == "__main__":
    current = load_state()
    if sys.argv[1:] != ["check"]:
        capture(current)
    check(current)

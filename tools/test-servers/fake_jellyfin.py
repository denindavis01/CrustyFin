"""A fake Jellyfin with a large library and switchable faults. Standard library only, loopback only.

    python fake_jellyfin.py [--port 18096] [--twin 18097] [--movies 5000] [--shows 1000] [--log requests.jsonl]
                            [--video clip.mkv] [--hls folder] [--runtime 600]

--twin starts a second server that shares every second movie with the first (same provider ids, different
item ids), for the Unified Library. Sign in with any name and any password.
--video is the file every title plays; without it nothing plays.
--hls holds 0.ts, 1.ts and so on, 6 seconds each, which every title is "converted" to when a request sets a
limit under its 9 Mbit/s. --runtime is then how long they are together. To make them from a file:
    ffmpeg -i clip.mkv -map 0:v:0 -map 0:a:0 -c:v libx264 -force_key_frames "expr:gte(t,n_forced*6)" -c:a aac
           -f hls -hls_time 6 -hls_list_size 0 -hls_segment_filename "folder/%d.ts" folder/unused.m3u8

Test control, on each server:
    POST /__fault {"mode": "none" | "offline" | "slow" | "unauthorized" | "unauthorized_page2" |
                           "expires_on_page2",
                   "path": "regex", "delay": 2.0, "redirect_images": "http://10.0.2.2:9999/",
                   "redirect_socket": "http://10.0.2.2:9999/",
                   "convert": "not_allowed" | "no_url" | "segments_refused" | "segments_stop" | "slow"}
         "segments_stop" refuses every segment after the third; "slow" sends none for "delay" seconds
    GET  /__conversions   {"play session id": "running" | "ended"}
    GET  /__log      requests so far, with bodies and whether a token was in the URL
    POST /__reset    clear the log, the faults and all watched state
    GET  /__redirect?to=URL
    GET  /__hls/child.m3u8?to=URL and /__hls/segment.m3u8?to=URL
         playlists whose child playlist or segment is on another host
"""
import argparse
import json
import os
import re
import struct
import sys
import threading
import time
import zlib
from datetime import date, timedelta
from functools import lru_cache
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

TICK = 10_000_000
GENRES = ["Drama", "Adventure", "Comedy", "Thriller", "Animation", "Mystery", "Science Fiction"]
OVERVIEW = ("A synthetic title from the CrustyFin fake server. Its description is about as long as a real one, "
            "because the memory gate is only worth something with realistic payloads. Two strangers find a map, "
            "follow it across a country neither of them knows, and learn that the person who drew it is waiting. ")
USER = "0" * 31 + "7"
TOKEN = "fake-token"
KINDS = {"movie": 1, "series": 2, "season": 3, "episode": 4, "youtube": 5, "view": 6}


def make_id(server, kind, number):
    return f"{server:08x}{KINDS[kind]:08x}{number:016x}"


def parse_id(value):
    value = value.replace("-", "")
    if not re.fullmatch(r"[0-9a-f]{32}", value):
        return None
    kind = {v: k for k, v in KINDS.items()}.get(int(value[8:16], 16))
    return (kind, int(value[16:], 16)) if kind else None


def streams(number):
    return [
        {"Type": "Video", "Index": 0, "Codec": "h264", "Width": 1920, "Height": 1080, "IsDefault": True, "BitRate": 8_000_000,
         "Profile": "High", "Level": 40, "BitDepth": 8, "AverageFrameRate": 23.976, "DisplayTitle": "1080p H264 SDR"},
        {"Type": "Audio", "Index": 1, "Codec": "eac3", "Language": "eng", "Channels": 6, "IsDefault": True,
         "BitRate": 640_000, "SampleRate": 48000, "DisplayTitle": "English - Dolby Digital Plus - 5.1 - Default"},
        {"Type": "Audio", "Index": 2, "Codec": "aac", "Language": "jpn", "Channels": 2, "IsDefault": False,
         "BitRate": 192_000, "SampleRate": 48000, "DisplayTitle": "Japanese - AAC - Stereo"},
        {"Type": "Subtitle", "Index": 3, "Codec": "subrip", "Language": "eng", "IsExternal": False,
         "IsTextSubtitleStream": True, "IsDefault": number % 3 == 0, "DisplayTitle": "English - SUBRIP"},
        {"Type": "Subtitle", "Index": 4, "Codec": "ass", "Language": "spa", "IsExternal": False,
         "IsTextSubtitleStream": True, "IsDefault": False, "DisplayTitle": "Spanish - ASS"},
        {"Type": "Subtitle", "Index": 5, "Codec": "PGSSUB", "Language": "fre", "IsExternal": False,
         "IsTextSubtitleStream": False, "IsDefault": False, "DisplayTitle": "French - PGSSUB"},
    ]


class Library:
    """Items are built on demand from their number, so a large library costs no memory here."""

    def __init__(self, server, name, movies, shows, shared_every, runtime=None):
        self.server, self.name, self.movies, self.shows, self.shared_every = server, name, movies, shows, shared_every
        self.id = f"{server:032x}"
        self.user_data, self.runtime = {}, runtime

    def views(self):
        rows = [(1, "Movies", "movies"), (2, "Shows", "tvshows"), (3, "YouTube", "homevideos")]
        return [{"Id": make_id(self.server, "view", n), "Name": name, "CollectionType": kind, "Type": "CollectionFolder",
                 "ServerId": self.id, "ImageTags": {}} for n, name, kind in rows]

    def item(self, kind, number):
        item_id = make_id(self.server, kind, number)
        seconds = self.runtime or 60 * (24 if kind in ("episode", "youtube") else 90 + number % 60)
        item = {
            "Id": item_id, "ServerId": self.id, "ProductionYear": 1980 + number % 45, "CommunityRating": 5 + number % 50 / 10,
            "OfficialRating": "PG-13", "Overview": OVERVIEW * 2, "Genres": [GENRES[number % 7], GENRES[(number + 3) % 7]],
            "PrimaryImageAspectRatio": 0.6667, "ImageTags": {"Primary": f"p{number}"}, "BackdropImageTags": [f"b{number}"],
            "DateCreated": f"2026-{1 + number % 12:02d}-{1 + number % 28:02d}T08:00:00.0000000Z",
            "UserData": self.state(item_id)}
        if kind in ("movie", "youtube", "episode"):
            item.update(MediaType="Video", RunTimeTicks=seconds * TICK, MediaStreams=streams(number), MediaSources=[{
                "Id": item_id, "Container": "mkv", "Name": "1080p", "Size": 5_000_000_000 + number, "Bitrate": 9_000_000,
                "Path": f"/media/{kind}/{number}/file.mkv", "Protocol": "File", "Type": "Default", "SupportsDirectPlay": True,
                "SupportsDirectStream": True, "SupportsTranscoding": True, "RunTimeTicks": seconds * TICK,
                "DefaultAudioStreamIndex": 1, "MediaStreams": streams(number)}])
        if kind == "movie":
            shared = self.shared_every and number % self.shared_every == 0
            tmdb = number if shared else self.server * 1_000_000 + number
            title = f"Shared Movie {number:04d}" if shared else f"{self.name} Movie {number:04d}"
            item.update(Name=title, SortName=title.lower(), Type="Movie",
                        ProviderIds={"Tmdb": str(tmdb), "Imdb": f"tt{tmdb:08d}"})
        elif kind == "youtube":
            item.update(Name=f"YouTube Clip {number}", SortName=f"youtube clip {number:04d}", Type="Movie", ProviderIds={})
        elif kind == "series":
            title = f"Shared Show {number:04d}" if self.shared_every and number % self.shared_every == 0 \
                else f"{self.name} Show {number:04d}"
            item.update(Name=title, SortName=title.lower(), Type="Series", ProviderIds={"Tvdb": str(number)},
                        ChildCount=2, RecursiveItemCount=12)
        else:
            show = number // 10_000 if kind == "episode" else number // 100
            season = number // 100 % 100 if kind == "episode" else number % 100
            item.update(SeriesId=make_id(self.server, "series", show), SeriesName=self.item("series", show)["Name"],
                        SeriesPrimaryImageTag=f"p{show}")
            if kind == "season":
                item.update(Name=f"Season {season}", Type="Season", IndexNumber=season, ChildCount=6)
            else:
                item.update(Name=f"Episode {number % 100}", Type="Episode", IndexNumber=number % 100, ParentIndexNumber=season,
                            SeasonId=make_id(self.server, "season", show * 100 + season), SeasonName=f"Season {season}",
                            ProviderIds={"Tvdb": str(number)})
        return item

    def upcoming(self, show):
        """Every second show has made-up episodes without a file, as Jellyfin's TMDb and TheTVDB plugins add: two for
        its last season and two for one that hasn't begun. Of every fourth show they are all over."""
        if show % 2 == 0:
            return []
        rows = []
        for season, number, days in ((2, 7, 0), (2, 8, 7), (3, 1, 60), (3, 2, 67)):
            item = self.item("episode", show * 10_000 + season * 100 + number)
            for key in ("MediaSources", "MediaStreams", "MediaType", "RunTimeTicks"):
                del item[key]
            airs = date.today() + timedelta(days=days - (100 if show % 4 == 3 else 0))
            item.update(LocationType="Virtual", PremiereDate=f"{airs}T00:00:00.0000000Z", Name=f"Not out yet {number}")
            rows.append(item)
        return rows

    def state(self, item_id):
        return {"PlaybackPositionTicks": 0, "PlayCount": 0, "Played": False, "IsFavorite": False, "Key": item_id,
                **self.user_data.get(item_id, {})}

    def set_state(self, item_id, **changes):
        self.user_data.setdefault(item_id, {}).update(changes)
        return self.state(item_id)

    def exists(self, kind, number):
        if kind == "movie":
            return 1 <= number <= self.movies
        if kind == "youtube":
            return 1 <= number <= 20
        show = {"series": number, "season": number // 100, "episode": number // 10_000}.get(kind, 0)
        return 1 <= show <= self.shows

    def seasons(self, show):
        return [("season", show * 100 + n) for n in (1, 2)]

    def episodes(self, show, season=None):
        return [("episode", show * 10_000 + s * 100 + e) for s in ((season,) if season else (1, 2)) for e in range(1, 7)]

    def browse(self, parent, types):
        """The (kind, number) pairs under a view, show or season, or of the requested types."""
        kind, number = parent or (None, 0)
        if kind == "season":
            return self.episodes(number // 100, number % 100)
        if kind == "series":
            return self.seasons(number)
        clips = [("youtube", n) for n in range(1, 21)]
        if (kind, number) == ("view", 3):
            return clips
        if (kind, number) == ("view", 2) or "Series" in types:
            return [("series", n) for n in range(1, self.shows + 1)]
        if (kind, number) == ("view", 1):
            return [("movie", n) for n in range(1, self.movies + 1)]
        # Asked without a library, a real server returns the YouTube clips among the movies.
        return clips + [("movie", n) for n in range(1, self.movies + 1)] if "Movie" in types or not types else []


@lru_cache(maxsize=256)
def png(seed, width, height):
    """A plain gradient in a colour that depends on the item."""
    r, g, b = (60 + seed * 53 % 160, 60 + seed * 97 % 160, 60 + seed * 31 % 160)
    rows = b"".join(b"\0" + bytes((r * (height - y) // height, g * (height - y) // height, b * (height - y) // height)) * width
                    for y in range(height))
    chunk = lambda tag, data: struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def json(self, value, status=200):
        body = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def empty(self, status=204, **headers):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def handle_any(self):
        srv, lib = self.server, self.server.library
        url = urlsplit(self.path)
        path, query = url.path, {k.lower(): v[0] for k, v in parse_qs(url.query, keep_blank_values=True).items()}
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        try:
            body = json.loads(raw) if raw else None
        except ValueError:
            body = raw.decode("utf-8", "replace")

        if path.startswith("/__"):
            return self.control(path, query, body)
        auth = self.headers.get("Authorization") or self.headers.get("X-Emby-Authorization") or ""
        entry = {"t": round(time.time(), 3), "method": self.command, "path": path, "query": query, "body": body,
                 "authorization": auth, "user_agent": self.headers.get("User-Agent"),
                 "token_in_url": any(k in ("api_key", "apikey", "access_token", "token") for k in query)}
        with srv.lock:
            srv.log.append(entry)
            if srv.log_file:
                srv.log_file.write(json.dumps(entry) + "\n")
                srv.log_file.flush()
            fault = dict(srv.fault)

        mode, applies = fault.get("mode", "none"), re.search(fault.get("path") or "", path)
        if mode == "offline" and applies:
            self.close_connection = True
            return self.connection.close()
        if mode == "slow" and applies:
            time.sleep(float(fault.get("delay", 2)))
        public = path in ("/System/Info/Public", "/Users/Public", "/Branding/Configuration") or "/Images/" in path \
            or path.startswith(("/Users/AuthenticateByName", "/Users/AuthenticateWithQuickConnect", "/QuickConnect/"))
        page_two = int(query.get("startindex") or 0) > 0
        if mode == "expires_on_page2" and page_two:
            # From here on the token is worth nothing, as when someone removes the device on a real server.
            mode = "unauthorized"
            with srv.lock:
                srv.fault = {"mode": mode}
        if not public and (f'Token="{TOKEN}"' not in auth or (applies and (
                mode == "unauthorized" or (mode == "unauthorized_page2" and page_two)))):
            return self.empty(401)
        if fault.get("redirect_images") and "/Images/" in path:
            return self.empty(302, Location=fault["redirect_images"])
        if fault.get("redirect_socket") and path == "/socket":
            return self.empty(302, Location=fault["redirect_socket"])
        self.route(lib, path, query, body)

    do_GET = do_HEAD = do_POST = do_DELETE = handle_any

    def control(self, path, query, body):
        srv = self.server
        with srv.lock:
            if path == "/__fault":
                srv.fault = body or {}
                return self.json(srv.fault)
            if path == "/__log":
                return self.json(srv.log)
            if path == "/__conversions":
                return self.json(srv.conversions)
            if path == "/__reset":
                srv.log.clear()
                srv.conversions.clear()
                srv.fault = {}
                srv.library.user_data.clear()
                return self.empty()
        if path == "/__redirect":
            return self.empty(302, Location=query["to"])
        if path.startswith("/__hls/"):
            text = f"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000000\n{query['to']}\n" if "child" in path else (
                f"#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:4,\n{query['to']}\n#EXT-X-ENDLIST\n")
            self.send_response(200)
            self.send_header("Content-Type", "application/vnd.apple.mpegurl")
            self.send_header("Content-Length", str(len(text)))
            self.end_headers()
            return self.wfile.write(text.encode())
        self.empty(404)

    def page(self, lib, rows, query):
        start = int(query.get("startindex") or 0)
        limit = int(query["limit"]) if query.get("limit") else len(rows)
        return {"Items": [lib.item(*r) for r in rows[start:start + limit]], "TotalRecordCount": len(rows), "StartIndex": start}

    def route(self, lib, path, query, body):
        user = {"Id": USER, "Name": "tester", "ServerId": lib.id, "HasPassword": True, "Configuration": {},
                "Policy": {"IsAdministrator": False, "IsDisabled": False,
                           "EnableVideoPlaybackTranscoding": self.server.fault.get("convert") != "not_allowed"}}
        session = {"AccessToken": TOKEN, "ServerId": lib.id, "User": user, "SessionInfo": {"Id": "1" * 32}}
        info = {"Id": lib.id, "ServerName": lib.name, "Version": "12.4.0", "ProductName": "Jellyfin Server",
                "LocalAddress": f"http://127.0.0.1:{self.server.server_port}", "StartupWizardCompleted": True}
        fixed = {
            "/System/Info/Public": info, "/System/Info": info, "/Users/Me": user, f"/Users/{USER}": user, "/Users/Public": [user],
            "/Users/AuthenticateByName": session, "/Users/AuthenticateWithQuickConnect": session, "/QuickConnect/Enabled": True,
            "/QuickConnect/Initiate": {"Code": "123456", "Secret": "fake-secret", "Authenticated": False},
            "/QuickConnect/Connect": {"Code": "123456", "Secret": "fake-secret", "Authenticated": True},
        }
        if path in fixed:
            return self.json(fixed[path])
        path = re.sub(rf"^/Users/{USER}/", "/", path)
        if path in ("/Views", "/UserViews"):
            return self.json({"Items": lib.views(), "TotalRecordCount": 3})
        found = re.fullmatch(r"/Items/([^/]+)/Images/([A-Za-z]+)(?:/\d+)?", path)
        if found:
            parsed = parse_id(found.group(1)) or ("movie", 0)
            wide = found.group(2) in ("Backdrop", "Thumb") or parsed[0] == "episode"
            data = png(parsed[1] + KINDS[parsed[0]], *((960, 540) if wide else (400, 600)))
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "public, max-age=3600")
            self.end_headers()
            return None if self.command == "HEAD" else self.wfile.write(data)
        if path in ("/Items/Resume", "/UserItems/Resume"):
            rows = [("movie", n) for n in range(1, min(9, lib.movies + 1))] if lib.movies else []
            page = self.page(lib, rows, query)
            for item in page["Items"]:
                item["UserData"]["PlaybackPositionTicks"] = item["UserData"]["PlaybackPositionTicks"] or min(1200, (lib.runtime or 6000) // 5) * TICK
            return self.json(page)
        if path == "/Items/Latest":
            types = query.get("includeitemtypes", "")
            rows = lib.browse(parse_id(query.get("parentid", "")), types or "Movie")
            return self.json([lib.item(*r) for r in rows[:int(query.get("limit") or 16)]])
        if path == "/Shows/NextUp":
            return self.json(self.page(lib, [("episode", n * 10_000 + 103) for n in range(1, min(13, lib.shows + 1))], query))
        if path == "/Shows/Upcoming":
            kind, show = parse_id(query.get("parentid", "")) or (None, 0)
            rows = lib.upcoming(show) if kind == "series" and lib.exists(kind, show) else []
            return self.json({"Items": rows, "TotalRecordCount": len(rows)})
        found = re.fullmatch(r"/Shows/([^/]+)/(Seasons|Episodes)", path)
        if found:
            kind, show = parse_id(found.group(1)) or (None, 0)
            if kind != "series" or not lib.exists(kind, show):
                return self.empty(404)
            season = parse_id(query.get("seasonid", ""))
            rows = lib.seasons(show) if found.group(2) == "Seasons" else lib.episodes(show, season[1] % 100 if season else None)
            return self.json(self.page(lib, rows, query))
        if path == "/Items":
            if query.get("ids"):
                rows = [p for p in map(parse_id, query["ids"].split(",")) if p and lib.exists(*p)]
            else:
                rows = lib.browse(parse_id(query.get("parentid", "")), query.get("includeitemtypes", ""))
                if query.get("searchterm"):
                    term = query["searchterm"].lower()
                    rows = [r for r in rows if term in lib.item(*r)["Name"].lower()]
            return self.json(self.page(lib, rows, query))
        found = re.fullmatch(r"/Items/([^/]+)/PlaybackInfo", path)
        if found:
            item = lib.item(*parse_id(found.group(1)))
            return self.json(self.playback_info(item, body or {}))
        found = re.fullmatch(r"/videos/([^/]+)/(master\.m3u8|main\.m3u8|hls1/main/(\d+)\.ts)", path)
        if found and self.server.hls:
            return self.send_converted(found.group(2), found.group(3), query)
        if re.fullmatch(r"/Videos/[^/]+/[^/]+/Subtitles/\d+/\d+/Stream\.\w+", path):
            lines = [f"{n + 1}\n00:{n // 60:02d}:{n % 60:02d},000 --> 00:{n // 60:02d}:{n % 60:02d},900\nSubtitle at {n} s\n"
                     for n in range(1200)]
            return self.send_text("application/x-subrip", "\n".join(lines))
        if path in ("/Videos/ActiveEncodings", "/Sessions/Playing/Stopped"):
            ended = query.get("playsessionid") or (body or {}).get("PlaySessionId")
            with self.server.lock:
                if ended in self.server.conversions:
                    self.server.conversions[ended] = "ended"
            return self.empty()
        found = re.fullmatch(r"/(?:User)?(PlayedItems|FavoriteItems)/([^/]+)", path)
        if found:
            field = "Played" if found.group(1) == "PlayedItems" else "IsFavorite"
            on = self.command == "POST"
            changes = {field: on, **({"PlaybackPositionTicks": 0} if field == "Played" else {})}
            return self.json(lib.set_state(found.group(2), **changes))
        found = re.fullmatch(r"/UserItems/([^/]+)/UserData", path)
        if found:
            return self.json(lib.set_state(found.group(1), **(body or {})))
        found = re.fullmatch(r"/Items/([^/]+)", path)
        if found:
            parsed = parse_id(found.group(1))
            if parsed and parsed[0] == "episode":
                coming = [e for e in lib.upcoming(parsed[1] // 10_000) if e["Id"] == found.group(1)]
                if coming:
                    return self.json(coming[0])
            return self.json(lib.item(*parsed)) if parsed and lib.exists(*parsed) else self.empty(404)
        if re.fullmatch(r"/Videos/[^/]+/stream(\.\w+)?", path) and self.server.video:
            return self.send_video(self.server.video)
        if self.command in ("POST", "DELETE"):
            return self.empty()
        self.json({"Items": [], "TotalRecordCount": 0, "StartIndex": 0})

    def playback_info(self, item, body):
        """As Jellyfin answers: a file over the limit gets the address of a conversion, also for an account that may
        not have one."""
        srv, source = self.server, item["MediaSources"][0]
        limit = (body.get("DeviceProfile") or {}).get("MaxStreamingBitrate") or 1 << 40
        with srv.lock:
            srv.sessions += 1
            session = f"{srv.sessions:032x}"
        if srv.hls and (limit < source["Bitrate"] or body.get("EnableDirectPlay") is False):
            source["SupportsDirectPlay"] = source["SupportsDirectStream"] = False
            if srv.fault.get("convert") != "no_url":
                source["TranscodingUrl"] = (
                    f"/videos/{item['Id']}/master.m3u8?PlaySessionId={session}&MediaSourceId={source['Id']}"
                    f"&AudioStreamIndex={body.get('AudioStreamIndex')}&SubtitleStreamIndex={body.get('SubtitleStreamIndex')}"
                    f"&VideoBitrate={limit}&ApiKey={TOKEN}")
            for track in source["MediaStreams"]:
                if track["Type"] == "Subtitle":
                    drawn = not track["IsTextSubtitleStream"]
                    track["DeliveryMethod"] = "Encode" if drawn else "External"
                    if not drawn:
                        track["DeliveryUrl"] = (f"/Videos/{item['Id']}/{source['Id']}/Subtitles/{track['Index']}/0/"
                                                f"Stream.{'ass' if track['Codec'] == 'ass' else 'srt'}?ApiKey={TOKEN}")
        return {"MediaSources": [source], "PlaySessionId": session}

    def send_text(self, kind, text):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(text)))
        self.end_headers()
        self.wfile.write(text.encode())

    def send_converted(self, name, number, query):
        srv, args = self.server, urlsplit(self.path).query
        if number is None:
            if name == "master.m3u8":
                text = f"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH={query.get('videobitrate')}\nmain.m3u8?{args}\n"
            else:
                count = len([f for f in os.listdir(srv.hls) if f.endswith(".ts")])
                text = "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:6\n" + "".join(
                    f"#EXTINF:6.0,\nhls1/main/{n}.ts?{args}\n" for n in range(count)) + "#EXT-X-ENDLIST\n"
            return self.send_text("application/vnd.apple.mpegurl", text)
        fault = srv.fault.get("convert")
        with srv.lock:
            srv.conversions[query.get("playsessionid")] = "running"
        if fault == "slow":
            time.sleep(float(srv.fault.get("delay", 30)))
        if fault == "segments_refused" or (fault == "segments_stop" and int(number) > 2):
            return self.empty(500)
        self.send_video(os.path.join(srv.hls, f"{number}.ts"), "video/mp2t")

    def send_video(self, file, kind="video/x-matroska"):
        size = os.path.getsize(file)
        wanted = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range") or "")
        start, end = (int(wanted[1]), int(wanted[2] or size - 1)) if wanted else (0, size - 1)
        if start >= size:
            return self.empty(416, **{"Content-Range": f"bytes */{size}"})
        end = min(end, size - 1)
        self.send_response(206 if wanted else 200)
        self.send_header("Content-Type", kind)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(end - start + 1))
        if wanted:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        if self.command == "HEAD":
            return
        with open(file, "rb") as source:
            source.seek(start)
            left = end - start + 1
            while left and (chunk := source.read(min(left, 1 << 18))):
                self.wfile.write(chunk)
                left -= len(chunk)


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port, library, log_file, video=None, hls=None):
        super().__init__(("127.0.0.1", port), Handler)
        self.library, self.log_file, self.video = library, log_file, video
        self.lock, self.log, self.fault = threading.Lock(), [], {}
        self.hls, self.sessions, self.conversions = hls, 0, {}

    def handle_error(self, request, client_address):
        if not isinstance(sys.exc_info()[1], (ConnectionError, OSError)):
            super().handle_error(request, client_address)


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--port", type=int, default=18096)
    args.add_argument("--twin", type=int)
    args.add_argument("--movies", type=int, default=5000)
    args.add_argument("--shows", type=int, default=1000)
    args.add_argument("--log")
    args.add_argument("--video")
    args.add_argument("--hls")
    args.add_argument("--runtime", type=int)
    args = args.parse_args()
    log = open(args.log, "a", encoding="utf-8") if args.log else None
    servers = [Server(args.port, Library(1, "Fake A", args.movies, args.shows, 2 if args.twin else 0, args.runtime), log,
                      args.video, args.hls)]
    if args.twin:
        servers.append(Server(args.twin, Library(2, "Fake B", args.movies // 2, args.shows // 2, 2, args.runtime), log,
                              args.video, args.hls))
    for server in servers[1:]:
        threading.Thread(target=server.serve_forever, daemon=True).start()
    print("fake servers on", ", ".join(str(s.server_port) for s in servers), flush=True)
    servers[0].serve_forever()


if __name__ == "__main__":
    main()

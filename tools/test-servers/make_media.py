"""Generate the sandbox media library with ffmpeg. Finished files are kept, so reruns are quick."""
import struct
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

from common import MEDIA

MOVIES, SHOWS = MEDIA / "movies", MEDIA / "shows"
SECONDS, LONG = 40, 600


def srt(seconds, label):
    out = []
    for n, start in enumerate(range(0, seconds, 4), 1):
        t = lambda s: f"{s // 3600:02d}:{s // 60 % 60:02d}:{s % 60:02d},000"
        out.append(f"{n}\n{t(start)} --> {t(start + 3)}\n{label} line {n}\n")
    return "\n".join(out)


def ass(seconds):
    head = (
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 1280\nPlayResY: 720\n\n[V4+ Styles]\n"
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, "
        "Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, "
        "MarginR, MarginV, Encoding\n"
        "Style: Default,Arial,48,&H0000FFFF,&H000000FF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,3,1,2,20,20,40,1\n\n"
        "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    )
    t = lambda s: f"{s // 3600}:{s // 60 % 60:02d}:{s % 60:02d}.00"
    return head + "".join(
        f"Dialogue: 0,{t(s)},{t(s + 3)},Default,,0,0,0,,{{\\i1}}ASS line {s // 4 + 1}{{\\i0}}\n"
        for s in range(0, seconds, 4)
    )


def pgs(seconds, width=1280, height=720):
    """Blu-ray picture subtitles, which ffmpeg can copy but not make: a line of n blocks for cue n."""
    out = bytearray()

    def segment(at, kind, data=b""):
        out.extend(struct.pack(">2sIIBH", b"PG", at * 90_000, 0, kind, len(data)) + data)

    w, h, x, y = 640, 48, (width - 640) // 2, height - 100
    for n, start in enumerate(range(0, seconds, 4), 1):
        # A line: n blocks of 24 white pixels with 24 clear ones after each, then its end.
        line = b"\x00\x98\x01" b"\x00\x18" * n + b"\x00" + struct.pack(">H", 0x4000 | w - 48 * n) + b"\x00\x00"
        rows = line * h
        window = struct.pack(">BBHHHH", 1, 0, x, y, w, h)
        shown = struct.pack(">HHBHBBBB", width, height, 0x10, 2 * n, 0x80, 0, 0, 1) + struct.pack(">HBBHH", 0, 0, 0, x, y)
        segment(start, 0x16, shown)
        segment(start, 0x17, window)
        segment(start, 0x14, bytes([0, 0, 1, 235, 128, 128, 255]))
        segment(start, 0x15, struct.pack(">HBB", 0, 0, 0xC0) + (len(rows) + 4).to_bytes(3, "big") + struct.pack(">HH", w, h) + rows)
        segment(start, 0x80)
        segment(start + 3, 0x16, struct.pack(">HHBHBBBB", width, height, 0x10, 2 * n + 1, 0, 0, 0, 0))
        segment(start + 3, 0x17, window)
        segment(start + 3, 0x80)
    return bytes(out)


def nfo(about, cast, crew):
    """What a film is about and who made it, as Jellyfin reads it from the film's own folder."""
    people = "".join(f"  <actor><name>{name}</name><role>{role}</role></actor>\n" for name, role in cast)
    people += "".join(f"  <{job}>{name}</{job}>\n" for job, name in crew)
    return f'<?xml version="1.0" encoding="utf-8"?>\n<movie>\n  <plot>{about}</plot>\n{people}</movie>\n'


def video(size, seconds, rate=24):
    return ["-f", "lavfi", "-i", f"testsrc2=size={size}:rate={rate}:duration={seconds}"]


def tone(freq, seconds):
    return ["-f", "lavfi", "-i", f"sine=frequency={freq}:sample_rate=48000:duration={seconds}"]


def silence(seconds):
    return ["-f", "lavfi", "-t", str(seconds), "-i", "anullsrc=r=48000:cl=stereo"]


H264 = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "24", "-pix_fmt", "yuv420p", "-g", "48", "-threads", "4"]
HEVC10 = ["-c:v", "libx265", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p10le", "-profile:v", "main10",
          "-x265-params", "log-level=error:pools=4", "-tag:v", "hvc1"]
SURROUND = ["-ac", "6", "-ar", "48000"]


def jobs():
    movie = lambda name, ext: MOVIES / name / f"{name}.{ext}"
    yield movie("Direct Play (2020)", "mp4"), [
        *video("1280x720", SECONDS), *tone(440, SECONDS), *H264, "-c:a", "aac", "-ac", "2", "-movflags", "+faststart"]
    yield movie("AC3 Audio (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(500, SECONDS), *H264, "-c:a", "ac3", *SURROUND, "-b:a", "448k"]
    yield movie("DTS Audio (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(560, SECONDS), *H264, "-c:a", "dca", "-strict", "-2", *SURROUND]
    yield movie("EAC3 Audio (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(520, SECONDS), *H264, "-c:a", "eac3", *SURROUND, "-b:a", "640k"]
    yield movie("TrueHD Audio (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(540, SECONDS), *H264, "-c:a", "truehd", "-strict", "-2", *SURROUND]
    yield movie("HEVC Main10 (2020)", "mkv"), [
        *video("1920x1080", SECONDS), *tone(620, SECONDS), *HEVC10, "-c:a", "aac", "-ac", "2"]
    yield movie("Multi Audio (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(440, SECONDS), *tone(660, SECONDS), *tone(880, SECONDS),
        "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:a", *H264, "-c:a", "aac", "-ac", "2",
        "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=jpn", "-metadata:s:a:2", "language=fre",
        "-disposition:a:0", "default"]
    ass_file = MEDIA / "src" / "styled.ass"
    yield movie("ASS Subtitles (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(700, SECONDS), "-i", str(ass_file), "-map", "0:v", "-map", "1:a",
        "-map", "2:s", *H264, "-c:a", "aac", "-ac", "2", "-c:s", "ass", "-metadata:s:s:0", "language=eng"]
    yield movie("PGS Subtitles (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(740, SECONDS), "-i", str(MEDIA / "src" / "blocks.sup"), "-map", "0:v",
        "-map", "1:a", "-map", "2:s", *H264, "-c:a", "aac", "-ac", "2", "-c:s", "copy", "-metadata:s:s:0", "language=eng"]
    # As on many discs: the player can only take these from the file.
    yield movie("DVD Subtitles (2020)", "mkv"), [
        *video("720x480", SECONDS), *tone(760, SECONDS), "-i", str(MEDIA / "src" / "blocks.sup"), "-map", "0:v",
        "-map", "1:a", "-map", "2:s", *H264, "-c:a", "ac3", *SURROUND, "-c:s", "dvdsub", "-metadata:s:s:0", "language=eng"]
    # Several tracks of one language, as streaming services have them.
    tracks = [("eng", "forced", "Signs"), ("eng", "0", "Full"), ("eng", "hearing_impaired", "SDH"), ("fre", "0", "Canadian"),
              ("ger", "0", "German")]
    yield movie("Many Subtitles (2020)", "mkv"), [
        *video("1280x720", SECONDS), *tone(780, SECONDS), *(a for _, _, name in tracks for a in ("-i", str(MEDIA / "src" / f"{name}.srt"))),
        "-map", "0:v", "-map", "1:a", *(a for n in range(len(tracks)) for a in ("-map", f"{n + 2}:s")), *H264, "-c:a", "eac3", *SURROUND,
        "-c:s", "srt", *(a for n, (code, flag, name) in enumerate(tracks) for a in (
            f"-metadata:s:s:{n}", f"language={code}", f"-metadata:s:s:{n}", f"title={name}", f"-disposition:s:{n}", flag))]
    yield movie("HEVC DTS (2020)", "mkv"), [
        *video("1920x1080", SECONDS), *tone(600, SECONDS), *HEVC10, "-c:a", "dca", "-strict", "-2", *SURROUND]
    yield movie("Long Resume (2020)", "mkv"), [
        *video("640x360", LONG, 12), *tone(330, LONG), *H264, "-c:a", "aac", "-ac", "2", "-b:a", "64k"]
    # Takes a server a while to convert, so there is something to stop.
    yield movie("Long Transcode (2020)", "mkv"), [
        *video("1920x1080", LONG), *tone(360, LONG), "-i", str(MEDIA / "src" / "long.ass"), "-map", "0:v", "-map", "1:a",
        "-map", "2:s", *H264, "-c:a", "dca", "-strict", "-2", *SURROUND, "-c:s", "ass", "-metadata:s:s:0", "language=eng"]
    for ep in (1, 2):
        yield SHOWS / "Test Show (2020)" / "Season 01" / f"Test Show S01E{ep:02d}.mkv", [
            *video("1280x720", SECONDS), *tone(300 + ep * 100, SECONDS), *H264, "-c:a", "aac", "-ac", "2"]
    # Long enough for the next episode to be offered before the end.
    for ep in (1, 2):
        yield SHOWS / "Test Show (2020)" / "Season 02" / f"Test Show S02E{ep:02d}.mkv", [
            *video("1280x720", 150), *tone(350 + ep * 100, 150), *H264, "-c:a", "aac", "-ac", "2"]
    # Nothing to hear, for playing on a computer someone is using. Two sounds, and subtitles in the
    # file and next to it.
    yield movie("Quiet Film (2020)", "mkv"), [
        *video("640x360", 300), *silence(300), *silence(300), "-i", str(MEDIA / "src" / "Quiet.srt"), "-map", "0:v",
        "-map", "1:a", "-map", "2:a", "-map", "3:s", *H264, "-c:a", "aac", "-c:s", "srt", "-metadata:s:a:0", "language=eng",
        "-metadata:s:a:1", "language=jpn", "-metadata:s:s:0", "language=eng", "-disposition:a:0", "default"]
    yield movie("Quiet Long Film (2020)", "mkv"), [*video("640x360", LONG), *silence(LONG), *H264, "-c:a", "aac"]
    # In a format only computers play, so any server has to convert it for a phone or TV.
    yield movie("Quiet Old Film (2020)", "mkv"), [
        *video("640x360", LONG), *silence(LONG), "-c:v", "wmv2", "-b:v", "800k", "-c:a", "aac"]
    for ep in (1, 2, 3):
        yield SHOWS / "Quiet Show (2020)" / "Season 01" / f"Quiet Show S01E{ep:02d}.mkv", [
            *video("640x360", 120), *silence(120), *H264, "-c:a", "aac"]


def render(job):
    target, args = job
    if target.exists():
        return f"kept    {target.name}"
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name("part-" + target.name)
    done = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *args, "-shortest", str(part)],
                          capture_output=True, text=True)
    if done.returncode:
        part.unlink(missing_ok=True)
        raise RuntimeError(f"{target.name}: {done.stderr.strip()[-600:]}")
    part.replace(target)
    return f"created {target.name} ({target.stat().st_size // 1024} KiB)"


def main():
    (MEDIA / "src").mkdir(parents=True, exist_ok=True)
    (MEDIA / "src" / "styled.ass").write_text(ass(SECONDS), "utf-8")
    (MEDIA / "src" / "long.ass").write_text(ass(LONG), "utf-8")
    for name in ("Signs", "Full", "SDH", "Canadian", "German"):
        (MEDIA / "src" / f"{name}.srt").write_text(srt(SECONDS, name), "utf-8")
    (MEDIA / "src" / "Quiet.srt").write_text(srt(300, "Quiet"), "utf-8")
    (MEDIA / "src" / "blocks.sup").write_bytes(pgs(SECONDS))
    failed = 0
    with ThreadPoolExecutor(4) as pool:
        for future in [pool.submit(render, job) for job in jobs()]:
            try:
                print(future.result(), flush=True)
            except RuntimeError as err:
                failed += 1
                print("FAILED ", err, flush=True)
    movie = MOVIES / "Direct Play (2020)"
    (movie / "Direct Play (2020).en.srt").write_text(srt(SECONDS, "SRT"), "utf-8")
    (MOVIES / "Quiet Film (2020)" / "Quiet Film (2020).fr.srt").write_text(srt(300, "Beside"), "utf-8")
    ana = ("Ana Sample", "The Captain")
    (movie / "Direct Play (2020).nfo").write_text(nfo(
        "A test picture counts to forty.",
        [ana, ("Bo Placeholder", "A Very Patient Lighthouse Keeper"), *((f"Extra Number {n}", f"Guest {n}") for n in range(1, 11))],
        [("director", "Dee Example"), ("director", "Ana Sample"), ("credits", "Wren Sample")]), "utf-8")
    multi = MOVIES / "Multi Audio (2020)"
    (multi / "Multi Audio (2020).nfo").write_text(
        nfo("One picture, three sounds.", [ana], [("director", "Dee Example")]), "utf-8")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()

"""Makes the Android app's icons, launcher art and TV banner from the desktop's assets.

    python tools/android_res.py        (needs Pillow; run it after changing ICONS or the assets)
"""
import re
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
RES = ROOT / "android/app/src/main/res"
# ic_pause.xml is drawn by hand; the desktop has no such icon.
ICONS = """alert-circle arrow-left arrow-up-down check chevron-down chevron-right chevron-up film forward-10 heart
heart-filled home info layers log-out maximize2 monitor monitor-smartphone more-vertical play-filled plus refresh-cw rewind-10
rotate-ccw search server settings skip-forward smartphone square-filled star-filled subtitles trash2 tv user video
x""".split()
# The launcher icon's own background.
BACKGROUND = "#111214"


def number(value):
    return f"{float(value):g}"


def shape_path(el):
    """The path data that draws an SVG shape."""
    tag, a = el.tag.split("}")[-1], el.attrib
    if tag == "path":
        # SVG lets an arc's flags run into the next number; Android's parser doesn't.
        return re.sub(r"[aA][^a-zA-Z]*", split_arcs, a["d"])
    if tag == "circle":
        x, y, r = (float(a[k]) for k in ("cx", "cy", "r"))
        return f"M{number(x - r)} {number(y)}a{number(r)} {number(r)} 0 1 0 {number(2 * r)} 0a{number(r)} {number(r)} 0 1 0 {number(-2 * r)} 0z"
    if tag == "line":
        return f"M{a['x1']} {a['y1']}L{a['x2']} {a['y2']}"
    if tag in ("polyline", "polygon"):
        nums = re.findall(r"-?[\d.]+", a["points"])
        points = [f"{x} {y}" for x, y in zip(nums[::2], nums[1::2])]
        return "M" + "L".join(points) + ("z" if tag == "polygon" else "")
    if tag == "rect":
        x, y, w, h = (float(a.get(k, 0)) for k in ("x", "y", "width", "height"))
        r = float(a.get("rx", a.get("ry", 0)))
        arc = f"a{number(r)} {number(r)} 0 0 1 "
        return (f"M{number(x + r)} {number(y)}h{number(w - 2 * r)}{arc}{number(r)} {number(r)}v{number(h - 2 * r)}{arc}{number(-r)} {number(r)}"
                f"h{number(2 * r - w)}{arc}{number(-r)} {number(-r)}v{number(2 * r - h)}{arc}{number(r)} {number(-r)}z")
    raise SystemExit(f"Unknown shape {tag}")


def split_arcs(match):
    text, out, i = match.group(0), [], 0
    number_re = re.compile(r"[\s,]*(-?(?:\d+\.?\d*|\.\d+))")
    flag_re = re.compile(r"[\s,]*([01])")
    pos = 1
    while text[pos:].strip(" ,\n"):
        found = (flag_re if i % 7 in (3, 4) else number_re).match(text, pos)
        out.append(found.group(1))
        pos, i = found.end(), i + 1
    return text[0] + " ".join(out)


def icon(name):
    # The set has no arrow up, so that is the one down, turned over.
    svg = ASSETS / "icons" / f"{'chevron-down' if name == 'chevron-up' else name}.svg"
    if not svg.exists():
        raise SystemExit(f"No icon {svg}")
    root = ET.parse(svg).getroot()
    lines = ['<?xml version="1.0" encoding="utf-8"?>',
             '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
             '    android:width="24dp" android:height="24dp"',
             '    android:viewportWidth="24" android:viewportHeight="24">']
    for el in root.iter():
        if el is root or el.tag.split("}")[-1] in ("g", "title"):
            continue
        fill = el.get("fill", root.get("fill", "none"))
        width = el.get("stroke-width", root.get("stroke-width", "2"))
        filled = '\n        android:fillColor="#FFFFFFFF"' if fill != "none" else ""
        lines.append(f'    <path android:pathData="{shape_path(el)}"{filled}\n'
                     f'        android:strokeColor="#FFFFFFFF" android:strokeWidth="{width}"\n'
                     '        android:strokeLineCap="round" android:strokeLineJoin="round" />')
    lines.append("</vector>\n")
    text = "\n".join(lines)
    if name == "chevron-up":
        head, body = text.split('viewportHeight="24">\n')
        body = body.replace("</vector>", "    </group>\n</vector>")
        text = f'{head}viewportHeight="24">\n    <group android:pivotX="12" android:pivotY="12" android:rotation="180">\n{body}'
    save(name, text)


def save(name, text):
    (RES / "drawable" / f"ic_{name.replace('-', '_')}.xml").write_text(text, encoding="utf-8", newline="\n")


def art():
    big = Image.open(ROOT / "packaging/macos/icon.png").convert("RGBA")
    box = big.getbbox()
    big = big.crop(box)
    # The icon is dark around the mark, so it blends into the same background colour.
    front = Image.new("RGBA", (432, 432))
    size = 400
    front.alpha_composite(big.resize((size, size), Image.LANCZOS), ((432 - size) // 2,) * 2)
    front.save(RES / "mipmap-xxxhdpi/ic_launcher_foreground.png", optimize=True)
    # For themed icons: only the mark, which is all that is brighter than the background.
    red, green, blue, alpha = front.split()
    light = ImageChops.lighter(ImageChops.lighter(red, green), blue).point(lambda v: max(0, min(255, (v - 32) * 5)))
    mono = Image.new("RGBA", front.size, "white")
    mono.putalpha(ImageChops.darker(light, alpha))
    mono.save(RES / "mipmap-xxxhdpi/ic_launcher_monochrome.png", optimize=True)
    big.resize((192, 192), Image.LANCZOS).save(RES / "mipmap-xxxhdpi/ic_launcher.png", optimize=True)
    banner = Image.new("RGB", (640, 360), BACKGROUND)
    mark = big.resize((230, 230), Image.LANCZOS)
    banner.paste(mark, (30, 65), mark)
    font = ImageFont.truetype(str(ASSETS / "fonts/Outfit-700.ttf"), 78)
    ImageDraw.Draw(banner).text((245, 180), "CrustyFin", font=font, fill="white", anchor="lm")
    banner.save(RES / "drawable-xhdpi/banner.png", optimize=True)


for folder in ("drawable", "drawable-xhdpi", "mipmap-xxxhdpi", "font"):
    (RES / folder).mkdir(parents=True, exist_ok=True)
for name in ICONS:
    icon(name)
for weight in (400, 500, 600, 700, 800):
    shutil.copyfile(ASSETS / f"fonts/Outfit-{weight}.ttf", RES / f"font/outfit_{weight}.ttf")
art()
print(f"{len(ICONS)} icons, fonts and launcher art in {RES}")

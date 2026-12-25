"""Check an APK for 16 KB page support: every 64-bit library's LOAD alignment, then zipalign.

    python check_16kb.py app.apk
"""
import os
import struct
import subprocess
import sys
import zipfile
from pathlib import Path

NEEDED = 0x4000


def load_alignments(elf):
    """(is 64-bit, alignments of the LOAD segments) of a little-endian ELF file."""
    wide = elf[4] == 2
    if wide:
        offset, size, count = struct.unpack_from("<Q", elf, 32)[0], *struct.unpack_from("<HH", elf, 54)
    else:
        offset, size, count = struct.unpack_from("<I", elf, 28)[0], *struct.unpack_from("<HH", elf, 42)
    out = []
    for n in range(count):
        at = offset + n * size
        if struct.unpack_from("<I", elf, at)[0] == 1:
            out.append(struct.unpack_from("<Q" if wide else "<I", elf, at + (48 if wide else 28))[0])
    return wide, out


def main(apk):
    bad = 0
    with zipfile.ZipFile(apk) as z:
        for entry in z.infolist():
            if entry.filename.endswith(".so"):
                wide, aligns = load_alignments(z.read(entry))
                ok = not wide or min(aligns) >= NEEDED
                bad += not ok
                print(f"{'ok ' if ok else 'BAD'} {'64' if wide else '32'}-bit {entry.filename} "
                      f"{sorted({hex(a) for a in aligns})} {entry.file_size // 1024} KiB")
    sdk = os.environ.get("ANDROID_HOME") or Path(os.environ["LOCALAPPDATA"]) / "Android" / "Sdk"
    zipalign = Path(sdk) / "build-tools" / "36.0.0" / ("zipalign.exe" if os.name == "nt" else "zipalign")
    done = subprocess.run([str(zipalign), "-c", "-P", "16", "-v", "4", apk], capture_output=True, text=True)
    print("zipalign:", done.stdout.strip().splitlines()[-1] if done.stdout.strip() else done.stderr.strip())
    sys.exit(1 if bad or done.returncode else 0)


if __name__ == "__main__":
    main(sys.argv[1])

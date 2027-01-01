#!/usr/bin/env python3
"""Checks that AppImage tools (AppImageUpdate, Gear Lever, ...) can update a CrustyFin AppImage.

Usage: check_appimage_update.py <AppImage>

Fails unless the AppImage says where its updates are and the .zsync file beside it describes
exactly this AppImage.
"""

import hashlib
import pathlib
import re
import struct
import sys

NAME = "CrustyFin-x86_64.AppImage"
UPDATE_INFORMATION = f"gh-releases-zsync|denindavis01|CrustyFin|latest|{NAME}.zsync"


def elf_section(image: bytes, wanted: str) -> bytes:
    """A section of a 64-bit little-endian ELF file, or nothing if it has no such section."""
    if image[:6] != b"\x7fELF\x02\x01":
        return b""
    (table,) = struct.unpack_from("<Q", image, 0x28)
    entry_size, count, names_index = struct.unpack_from("<HHH", image, 0x3A)

    def header(index: int) -> tuple[int, int, int]:
        at = table + index * entry_size
        (name,) = struct.unpack_from("<I", image, at)
        offset, size = struct.unpack_from("<QQ", image, at + 0x18)
        return name, offset, size

    names = header(names_index)[1]
    for index in range(count):
        name, offset, size = header(index)
        start = names + name
        if image[start:image.index(b"\0", start)] == wanted.encode():
            return image[offset:offset + size]
    return b""


def problems(image_path: pathlib.Path) -> list[str]:
    image = image_path.read_bytes()
    found = []

    def expect(what: str, got: object, want: object) -> None:
        if got != want:
            found.append(f"{what} is {got!r}, not {want!r}")

    expect("The file name", image_path.name, NAME)
    information = elf_section(image, ".upd_info").rstrip(b"\0").decode(errors="replace")
    expect("The update information", information, UPDATE_INFORMATION)

    zsync_path = image_path.with_name(image_path.name + ".zsync")
    if not zsync_path.is_file():
        return found + [f"There is no {zsync_path.name}"]
    head, _, checksums = zsync_path.read_bytes().partition(b"\n\n")
    fields = dict(line.split(": ", 1) for line in head.decode(errors="replace").splitlines() if ": " in line)
    expect("Filename in the .zsync file", fields.get("Filename"), NAME)
    # Relative, so it is the AppImage of the release that the .zsync file came from.
    expect("URL in the .zsync file", fields.get("URL"), NAME)
    expect("Length in the .zsync file", fields.get("Length"), str(len(image)))
    expect("SHA-1 in the .zsync file", fields.get("SHA-1"), hashlib.sha1(image).hexdigest())

    # After the header: two checksums for each block, of the lengths given there.
    block_size = fields.get("Blocksize", "")
    lengths = re.fullmatch(r"\d+,(\d+),(\d+)", fields.get("Hash-Lengths", ""))
    if not lengths or not block_size.isdecimal() or int(block_size) == 0:
        return found + ["The .zsync file doesn't say how its blocks are laid out"]
    blocks = -(-len(image) // int(block_size))
    expect("The size of the block checksums", len(checksums), blocks * (int(lengths[1]) + int(lengths[2])))
    return found


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: check_appimage_update.py <AppImage>", file=sys.stderr)
        return 2
    found = problems(pathlib.Path(argv[1]))
    for problem in found:
        print(f"check_appimage_update.py: {problem}", file=sys.stderr)
    if not found:
        print(f"{NAME} can be updated through {UPDATE_INFORMATION}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

"""Tests for check_appimage_update.py: python3 -m unittest discover -s .github/scripts"""

import hashlib
import pathlib
import struct
import tempfile
import unittest

from check_appimage_update import NAME, UPDATE_INFORMATION, problems


def appimage(information: str) -> bytes:
    """An ELF file with nothing but an .upd_info section, and some data after it."""
    names = b"\0.upd_info\0.shstrtab\0"
    section = information.encode().ljust(1024, b"\0")
    names_at = 64
    section_at = names_at + len(names)
    table_at = section_at + len(section)
    header = bytearray(64)
    header[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<Q", header, 0x28, table_at)
    struct.pack_into("<HHH", header, 0x3A, 64, 3, 2)

    def entry(name: int, offset: int, size: int) -> bytes:
        return struct.pack("<IIQQQQIIQQ", name, 1, 0, 0, offset, size, 0, 0, 1, 0)

    table = entry(0, 0, 0) + entry(1, section_at, len(section)) + entry(11, names_at, len(names))
    return bytes(header) + names + section + table + b"the app" * 1000


def zsync(image: bytes, **changes: str) -> bytes:
    fields = {
        "zsync": "0.6.2",
        "Filename": NAME,
        "Blocksize": "2048",
        "Length": str(len(image)),
        "Hash-Lengths": "2,2,5",
        "URL": NAME,
        "SHA-1": hashlib.sha1(image).hexdigest(),
    } | {key.replace("_", "-"): value for key, value in changes.items()}
    head = "".join(f"{key}: {value}\n" for key, value in fields.items())
    return head.encode() + b"\n" + b"\n\n-----" * -(-len(image) // 2048)


class CheckAppImageUpdate(unittest.TestCase):
    def check(self, image: bytes, zsync_file: bytes | None, name: str = NAME) -> list[str]:
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder, name)
            path.write_bytes(image)
            if zsync_file is not None:
                pathlib.Path(folder, name + ".zsync").write_bytes(zsync_file)
            return problems(path)

    def assert_one_problem(self, found: list[str], about: str) -> None:
        self.assertEqual(len(found), 1, found)
        self.assertIn(about, found[0])

    def test_a_matching_pair_passes(self):
        image = appimage(UPDATE_INFORMATION)
        self.assertEqual(self.check(image, zsync(image)), [])

    def test_missing_or_wrong_update_information_fails(self):
        for information in ["", UPDATE_INFORMATION.replace("CrustyFin|", "Other|"), UPDATE_INFORMATION + "x"]:
            image = appimage(information)
            self.assert_one_problem(self.check(image, zsync(image)), "update information")

    def test_a_missing_zsync_file_fails(self):
        self.assert_one_problem(self.check(appimage(UPDATE_INFORMATION), None), "There is no")

    def test_an_image_changed_after_its_zsync_file_fails(self):
        image = appimage(UPDATE_INFORMATION)
        self.assert_one_problem(self.check(image[:-1] + b"!", zsync(image)), "SHA-1")

    def test_a_zsync_file_for_another_name_or_place_fails(self):
        image = appimage(UPDATE_INFORMATION)
        self.assert_one_problem(self.check(image, zsync(image, Filename="Other.AppImage")), "Filename")
        self.assert_one_problem(self.check(image, zsync(image, URL="dist/" + NAME)), "URL")
        self.assert_one_problem(self.check(image, zsync(image), "Renamed.AppImage")[:1], "file name")

    def test_a_damaged_zsync_file_fails(self):
        image = appimage(UPDATE_INFORMATION)
        self.assert_one_problem(self.check(image, zsync(image)[:-1]), "block checksums")
        self.assert_one_problem(self.check(image, zsync(image, Hash_Lengths="")), "laid out")


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""Builds the Android APKs of a release into dist/android and checks each one.

Usage: android_release.py

Needs the key in CRUSTYFIN_KEYSTORE (a path), CRUSTYFIN_KEYSTORE_PASSWORD, CRUSTYFIN_KEY_ALIAS and
CRUSTYFIN_KEY_PASSWORD. See docs/android/RELEASING.md. GRADLE replaces the project's own Gradle wrapper.
"""

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tomllib
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "dist/android"
APP_ID = "io.github.denindavis01.crustyfin"
# Each APK, its processors, and the last digit of its version code (app/build.gradle.kts).
APKS = [
    ("arm64-v8a", ["arm64-v8a"], 3),
    ("armeabi-v7a", ["armeabi-v7a"], 1),
    ("universal", ["arm64-v8a", "armeabi-v7a", "x86_64"], 0),
]
KEY = ["CRUSTYFIN_KEYSTORE", "CRUSTYFIN_KEYSTORE_PASSWORD", "CRUSTYFIN_KEY_ALIAS", "CRUSTYFIN_KEY_PASSWORD"]
WINDOWS = os.name == "nt"


def tool(name: str) -> str:
    sdk = os.environ.get("ANDROID_HOME") or pathlib.Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk"
    ending = (".bat" if name == "apksigner" else ".exe") if WINDOWS else ""
    return str(pathlib.Path(sdk) / "build-tools/36.0.0" / (name + ending))


def output(*command: str) -> str:
    return subprocess.run(command, check=True, capture_output=True, text=True, encoding="utf-8").stdout


def build(abis: list[str]) -> pathlib.Path:
    gradle = [os.environ["GRADLE"]] if "GRADLE" in os.environ else ["bash", "./gradlew"]
    built = ROOT / "android/app/build/outputs/apk/release"
    shutil.rmtree(built, ignore_errors=True)
    subprocess.run(
        [*gradle, "--console=plain", ":app:assembleRelease", f"-Pabis={','.join(abis)}"],
        cwd=ROOT / "android", check=True,
    )
    return built / "app-release.apk"


def problems(apk: pathlib.Path, abis: list[str], version: str, code: int) -> list[str]:
    """What is wrong with a finished APK."""
    found = []
    badging = output(tool("aapt2"), "dump", "badging", str(apk))
    package = re.search(r"package: name='([^']*)' versionCode='([^']*)' versionName='([^']*)'", badging).groups()
    if package != (APP_ID, str(code), version):
        found.append(f"it is {package}, not {(APP_ID, str(code), version)}")
    if "application-debuggable" in badging:
        found.append("it can be debugged")
    with zipfile.ZipFile(apk) as z:
        names = z.namelist()
        # Only test builds know these addresses, and may reach nothing else.
        if any(b"10.0.2.2" in z.read(name) for name in names if name.endswith(".dex")):
            found.append("it only reaches the test servers")
    libraries = {tuple(name.split("/")[1:]) for name in names if name.startswith("lib/")}
    if {abi for abi, _ in libraries} != set(abis):
        found.append(f"it has libraries for {sorted({abi for abi, _ in libraries})}")
    found += [f"it has no core for {abi}" for abi in abis if (abi, "libcrustyfin_ffi.so") not in libraries]
    return found


def main() -> int:
    missing = [name for name in KEY if not os.environ.get(name)]
    if missing:
        print(f"android_release.py: not set: {', '.join(missing)}", file=sys.stderr)
        return 1
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    major, minor, patch = map(int, version.split("."))
    shutil.rmtree(OUT, ignore_errors=True)
    OUT.mkdir(parents=True)

    signers = set()
    for name, abis, digit in APKS:
        apk = OUT / f"CrustyFin-{version}-android-{name}.apk"
        shutil.copyfile(build(abis), apk)
        code = (major * 10_000 + minor * 100 + patch) * 10 + digit
        if found := problems(apk, abis, version, code):
            print(f"android_release.py: {apk.name}: {'; '.join(found)}", file=sys.stderr)
            return 1
        subprocess.run([sys.executable, str(ROOT / "tools/test-servers/check_16kb.py"), str(apk)], check=True)
        # Fails if there is no valid signature.
        certificates = output(tool("apksigner"), "verify", "--print-certs", str(apk))
        signers.add(re.search(r"certificate SHA-256 digest: ([0-9a-f]{64})", certificates)[1])
        print(f"{apk.name}: version code {code}, {apk.stat().st_size / 1e6:.1f} MB", flush=True)
    if len(signers) != 1:
        print(f"android_release.py: signed by different keys: {signers}", file=sys.stderr)
        return 1
    print(f"Signed by {signers.pop()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

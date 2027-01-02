"""Submits a CrustyFin release to winget, Microsoft's package manager. Run by winget.yml.

winget.py make <version> <folder>     fill in packaging/windows/winget for a published release
winget.py submit <version> <folder> <link to the test run>   open the pull request

Both use the gh command. "submit" needs GH_TOKEN to be a classic token with the public_repo scope:
GitHub's other tokens can't open a pull request in someone else's repository.
"""
import json
import pathlib
import re
import subprocess
import sys

APP = "repos/denindavis01/CrustyFin"
FORK = "repos/denindavis01/winget-pkgs"
UPSTREAM = "repos/microsoft/winget-pkgs"
PACKAGE = "denindavis01.CrustyFin"
FOLDER = "manifests/d/denindavis01/CrustyFin"
SETUP = "CrustyFin-windows-x86_64-setup.exe"
TEMPLATES = pathlib.Path(__file__).parents[2] / "packaging/windows/winget"
AUTHOR = {"name": "denindavis01", "email": "82563914+denindavis01@users.noreply.github.com"}


def gh(path, body=None, missing_ok=False):
    """Calls GitHub's API. With missing_ok, returns None for something that doesn't exist."""
    send = ["--input", "-"] if body else []
    run = subprocess.run(["gh", "api", path, *send], input=json.dumps(body) if body else None,
                         capture_output=True, text=True, encoding="utf-8")
    if run.returncode:
        if missing_ok and "HTTP 404" in run.stderr:
            return None
        sys.exit(f"{path}: {run.stderr.strip()} {run.stdout[:500]}")
    return json.loads(run.stdout)


def fill_in(template, version, sha256, date):
    text = template.replace("{version}", version).replace("{sha256}", sha256).replace("{date}", date)
    if re.search(r"\{(version|sha256|date)\}", text):
        sys.exit("A placeholder was left")
    return text


def make(version, folder):
    release = gh(f"{APP}/releases/tags/v{version}")
    setup = [a for a in release["assets"] if a["name"] == SETUP]
    # GitHub's own hash of the file people download.
    digest = setup[0].get("digest") or "" if setup else ""
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
        sys.exit(f"Release {version} has no {SETUP} with a checksum")
    folder.mkdir(parents=True, exist_ok=True)
    for template in sorted(TEMPLATES.glob("*.yaml")):
        text = fill_in(template.read_text(encoding="utf-8"), version,
                       digest.removeprefix("sha256:").upper(), release["published_at"][:10])
        (folder / template.name).write_text(text, encoding="utf-8", newline="\n")
    print(f"Wrote the manifests of {version} to {folder}")


def submit(version, folder, tested):
    branch = f"{PACKAGE}-{version}"
    if gh(f"{UPSTREAM}/contents/{FOLDER}/{version}", missing_ok=True):
        print(f"winget already has {version}")
        return
    pulls = gh(f"{UPSTREAM}/pulls?state=open&head=denindavis01:{branch}")
    if pulls:
        print(f"Already submitted: {pulls[0]['html_url']}")
        return
    files = sorted(folder.glob("*.yaml"))
    if [f.name for f in files] != sorted(t.name for t in TEMPLATES.glob("*.yaml")):
        sys.exit(f"Unexpected files in {folder}: {files}")

    # The fork's master may be old. That doesn't matter: the commit only adds new files.
    base = gh(f"{FORK}/git/ref/heads/master")["object"]["sha"]
    tree = [{"path": f"{FOLDER}/{version}/{f.name}", "mode": "100644", "type": "blob",
             "content": f.read_text(encoding="utf-8")} for f in files]
    tree = gh(f"{FORK}/git/trees",
              {"base_tree": gh(f"{FORK}/git/commits/{base}")["tree"]["sha"], "tree": tree})["sha"]
    title = f"Update: {PACKAGE} to {version}"
    commit = gh(f"{FORK}/git/commits", {"message": title, "tree": tree, "parents": [base],
                                        "author": AUTHOR, "committer": AUTHOR})["sha"]
    if gh(f"{FORK}/git/ref/heads/{branch}", missing_ok=True):
        sys.exit(f"The fork already has a branch {branch}, without an open pull request. "
                 "Look at what happened to it, then delete it to submit again.")
    gh(f"{FORK}/git/refs", {"ref": f"refs/heads/{branch}", "sha": commit})
    body = f"""## 📖 Description

Updates CrustyFin to {version}: https://github.com/denindavis01/CrustyFin/releases/tag/v{version}

## ✅ Checklist

- [x] Signed the [Contributor License Agreement](https://cla.opensource.microsoft.com)
- [ ] Linked to an issue (not applicable)

## 📦 Manifest Checklist

- [x] Checked that there aren't other open [pull requests](https://github.com/microsoft/winget-pkgs/pulls) for the same manifest update/change
- [x] This PR only modifies one (1) manifest
- [x] Validated manifest with `winget validate --manifest <path>`
- [x] Tested manifest with `winget install --manifest <path>`
- [x] Manifest conforms to the [1.28 schema](https://github.com/microsoft/winget-pkgs/tree/master/doc/manifest/schema/1.28.0)

CrustyFin's release workflow made this pull request. It installed and uninstalled this version with winget on a GitHub-hosted Windows machine first: {tested}
"""
    pull = gh(f"{UPSTREAM}/pulls", {"title": title, "head": f"denindavis01:{branch}",
                                    "base": "master", "body": body})
    print(f"Submitted: {pull['html_url']}")


def main():
    if {"make": 4, "submit": 5}.get(sys.argv[1] if len(sys.argv) > 1 else "") != len(sys.argv):
        sys.exit(__doc__)
    version, folder = sys.argv[2], pathlib.Path(sys.argv[3])
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit(f"Not a version: {version}")
    if sys.argv[1] == "make":
        make(version, folder)
    else:
        submit(version, folder, sys.argv[4])


if __name__ == "__main__":
    main()

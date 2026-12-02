"""What release-manifests.py writes, with no network and nothing uploaded:

    python scripts/test-release-manifests.py

(release.sh --check runs it, so check.sh does before every push.)
"""
import importlib.util
import json
import os
import sys
import tempfile

sys.dont_write_bytecode = True

here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("release_manifests", os.path.join(here, "release-manifests.py"))
rm = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rm)

failed = 0


def check(ok, what):
    global failed
    print("ok  " if ok else "FAIL", what)
    failed += 0 if ok else 1


def stops(run):
    try:
        run()
    except SystemExit as e:
        return bool(e.code)
    return False


BASE = "https://downloads.noobify.xyz"
SUM = "0123456789abcdef" * 4
OTHER = "f" * 64


def env(version, **more):
    return {"NOOBIFY_VERSION": version, "NOOBIFY_SUM": SUM, "NOOBIFY_DOWNLOAD_BASE": BASE, "NOOBIFY_NOTES": f"What {version} brings.", "NOOBIFY_DOWNLOAD_PAGE": "https://noobify.xyz/", "NOOBIFY_PUBLISHED": "2026-11-28T12:00:00Z", **more}


def read(out, name):
    with open(os.path.join(out, *name.split("/")), encoding="utf-8") as f:
        return json.load(f)


def entry(version, sha=SUM, **more):
    return {"version": version, "url": f"{BASE}/v{version}/Noobify-{version}-setup.exe", "sha256": sha, "prerelease": "-beta." in version, "published_at": "2026-01-01T00:00:00Z", "notes": "", **more}


with tempfile.TemporaryDirectory() as out:
    # A stable version, the first ever published.
    names = rm.write(out, env("0.5.1"), None)
    check(sorted(names) == ["latest.json", "releases.json", "v0.5.1/manifest.json"], "a stable version: its manifest, latest.json and releases.json")
    latest = read(out, "latest.json")
    check(latest == {"version": "0.5.1", "url": f"{BASE}/v0.5.1/Noobify-0.5.1-setup.exe", "sha256": SUM, "notes": "What 0.5.1 brings.", "page": "https://noobify.xyz/"}, "the manifest names the setup program under v<version>/")
    check(read(out, "v0.5.1/manifest.json") == latest, "the version's own manifest is the same")
    check(not os.path.exists(os.path.join(out, "latest-experimental.json")), "and the experimental manifest is left alone")
    check(read(out, "releases.json") == {"releases": [{"version": "0.5.1", "url": latest["url"], "sha256": SUM, "prerelease": False, "published_at": "2026-11-28T12:00:00Z", "notes": "What 0.5.1 brings.", "zip": f"{BASE}/v0.5.1/Noobify-0.5.1.zip"}]}, "releases.json lists it, with its portable zip beside the setup program")
    check(set(latest) == {"version", "url", "sha256", "notes", "page"}, "the manifest noobify reads gets nothing new")

with tempfile.TemporaryDirectory() as out:
    # An experimental one, signed, among others already published.
    there = json.dumps({"releases": [entry("0.5.0"), entry("0.5.1", extra="kept"), {"version": "someday"}, "odd", entry("0.5.0.1"), entry("0.6.0-beta.1")], "also": "dropped"})
    names = rm.write(out, env("0.6.0-beta.2", NOOBIFY_SIGNED="1", NOOBIFY_SUM=SUM.upper()), there)
    check(sorted(names) == ["latest-experimental.json", "releases.json", "v0.6.0-beta.2/manifest.json"], "an experimental version: latest-experimental.json, not latest.json")
    check(not os.path.exists(os.path.join(out, "latest.json")), "latest.json is left alone")
    early = read(out, "latest-experimental.json")
    check(early["signed"] is True and early["sha256"] == SUM and early["url"] == f"{BASE}/v0.6.0-beta.2/Noobify-0.6.0-beta.2-setup.exe", "its manifest says it is signed, the checksum in small letters")
    listed = read(out, "releases.json")["releases"]
    check([r["version"] if isinstance(r, dict) else r for r in listed] == ["0.6.0-beta.2", "0.6.0-beta.1", "0.5.1", "0.5.0.1", "0.5.0", "someday", "odd"], "releases.json: newest first, a hotfix after its version, every older one kept")
    check(listed[0]["prerelease"] is True and listed[2] == entry("0.5.1", extra="kept"), "older entries are kept exactly as they were")

with tempfile.TemporaryDirectory() as out:
    # The same version again.
    there = json.dumps({"releases": [entry("0.5.1"), entry("0.5.0")]})
    rm.write(out, env("0.5.1"), there)
    listed = read(out, "releases.json")["releases"]
    check([r["version"] for r in listed] == ["0.5.1", "0.5.0"] and listed[0]["published_at"] == "2026-01-01T00:00:00Z", "the same setup program published again: listed once, out when it first was")
    check(stops(lambda: rm.write(out, env("0.5.1", NOOBIFY_SUM=OTHER), there)), "another setup program for a version already out: refused")
    check(read(out, "latest.json")["sha256"] == SUM, "and nothing is written over")

with tempfile.TemporaryDirectory() as out:
    for bad in ["", "not json", "[]", "{}", '{"releases": {}}', "null", "<html>404</html>"]:
        check(stops(lambda: rm.write(out, env("0.5.1"), bad)) and not os.listdir(out), f"a releases.json that doesn't read ({bad or 'empty'}) stops the release, nothing written")
    check(stops(lambda: rm.write(out, env("0.5.1-rc.1"), None)) and stops(lambda: rm.write(out, env("../0.5.1"), None)) and stops(lambda: rm.write(out, env("v0.5.1"), None)), "something that isn't a version: refused")
    check(stops(lambda: rm.write(out, env("0.5.1", NOOBIFY_DOWNLOAD_BASE="http://downloads.noobify.xyz"), None)), "a base that isn't https: refused")
    check(stops(lambda: rm.write(out, env("0.5.1", NOOBIFY_SUM="abc"), None)), "a checksum that isn't one: refused")
    check(not os.listdir(out), "and none of those wrote anything")

with tempfile.TemporaryDirectory() as out:
    # A base with a slash after it, or a folder in it.
    rm.write(out, env("0.5.1", NOOBIFY_DOWNLOAD_BASE="https://example.com/noobify/"), None)
    check(read(out, "latest.json")["url"] == "https://example.com/noobify/v0.5.1/Noobify-0.5.1-setup.exe", "the base may end in a slash")

LOG = """# Changelog

Intro, not a version.

## 0.5.1

What 0.5.1 brings.

### New
- **A thing**: It does <this> & "that".
- **Bare name**

### Odd
- **Not a group**: left out.

### Fixed
- **Another**: Fixed.

## 0.5.0

Older.

### Improved
- **Old**: Not 0.5.1's.
"""

with tempfile.TemporaryDirectory() as out:
    # The grouped changes from CHANGELOG.md, and the files' sizes.
    log = os.path.join(out, "CHANGELOG.md")
    with open(log, "w", encoding="utf-8") as f:
        f.write(LOG)
    rm.write(out, env("0.5.1", NOOBIFY_CHANGELOG=log, NOOBIFY_SETUP_SIZE="15728640", NOOBIFY_ZIP_SIZE="20971520"), None)
    one = read(out, "releases.json")["releases"][0]
    check(one["changes"] == [{"group": "New", "items": [{"name": "A thing", "about": 'It does <this> & "that".'}, {"name": "Bare name", "about": ""}]}, {"group": "Fixed", "items": [{"name": "Another", "about": "Fixed."}]}], "changes: this version's groups and entries as news.rs reads them, unknown groups left out, text as written")
    check(one["setup_size"] == 15728640 and one["zip_size"] == 20971520, "the setup program's and the zip's sizes")
    check("changes" not in read(out, "latest.json"), "and the manifest has none of it")
    rm.write(out, env("0.5.2", NOOBIFY_CHANGELOG=log, NOOBIFY_SETUP_SIZE="", NOOBIFY_ZIP_SIZE="-5"), json.dumps({"releases": [one]}))
    listed = read(out, "releases.json")["releases"]
    check("changes" not in listed[0] and "setup_size" not in listed[0] and "zip_size" not in listed[0], "a version with no section, and sizes that aren't any: left out")
    check(listed[1] == one, "and the older entry is kept as it was")
    check(rm.changes(LOG, "0.5.0") == [{"group": "Improved", "items": [{"name": "Old", "about": "Not 0.5.1's."}]}], "each version reads only its own section")

with open(os.path.join(here, "..", "CHANGELOG.md"), encoding="utf-8") as f:
    real = f.read()
stable = rm.changes(real, "0.5.0")
check([g["group"] for g in stable] == ["New", "Improved", "Changed", "Fixed"] and all(i["name"] and i["about"] for g in stable for i in g["items"]), "the real CHANGELOG.md's 0.5.0 reads as grouped changes, every entry named and said")

check(rm.order("0.5.0-beta.2") < rm.order("0.5.0") < rm.order("0.5.0.1") < rm.order("0.5.1-beta.1") and rm.order("latest") is None, "versions fall in the order the app puts them in")

print(f"{failed} failed" if failed else "all ok")
sys.exit(1 if failed else 0)

"""Writes what a release puts at noobify's downloads beside its files (release.sh runs
this; src/update.rs and relay/src/index.js read what it writes). Nothing here asks the
network anything or uploads anything.

    python scripts/release-manifests.py <out folder> [<the releases.json there now>]

From the environment: NOOBIFY_VERSION, NOOBIFY_SUM (the setup program's SHA-256),
NOOBIFY_DOWNLOAD_BASE (https://downloads.noobify.xyz), and optionally NOOBIFY_NOTES,
NOOBIFY_SIGNED=1, NOOBIFY_DOWNLOAD_PAGE, NOOBIFY_PUBLISHED (when, as
2026-11-28T12:00:00Z; now unless set), NOOBIFY_CHANGELOG (CHANGELOG.md, for this
version's grouped changes) and NOOBIFY_SETUP_SIZE / NOOBIFY_ZIP_SIZE (the files' sizes
in bytes).

Under <out folder>, at the paths they are served at under the base:

    v<version>/manifest.json    this version's own manifest, never replaced
    latest.json                 the same, for a stable version: the newest one
    latest-experimental.json    the same, for an experimental one (0.5.0-beta.1)
    releases.json               every version published, this one added

The manifest (see `Manifest` in src/update.rs):

    { "version": "0.5.1",
      "url": "<base>/v0.5.1/Noobify-0.5.1-setup.exe",
      "sha256": "<64 hex digits>",
      "notes": "the one line an update offer shows",
      "signed": true,              only when the setup program is code signed
      "page": "https://noobify.xyz/",
      "signature": "<128 hex digits>" }   added by release.sh (scripts/sign-manifest.mjs):
                                   noobify takes no manifest without it

releases.json (see `hosted_versions` in src/update.rs), newest first:

    { "releases": [
        { "version": "0.5.1", "url": "<as the manifest's>", "sha256": "<as the manifest's>",
          "prerelease": false, "published_at": "2026-11-28T12:00:00Z", "notes": "...",
          "zip": "<base>/v0.5.1/Noobify-0.5.1.zip",
          "setup_size": 12345678, "zip_size": 23456789,       when known
          "changes": [ { "group": "New", "items": [ { "name": "...", "about": "..." } ] } ] } ] }

`zip`, the sizes and `changes` are for the page of every version (relay/src/releases.js);
noobify itself passes them over, and older entries without them still read. `changes`
is this version's section of CHANGELOG.md as src/news.rs reads it, left out when there
is no section or nothing in it.

The versions already in the list are kept as they are, whatever else they hold. A list
that doesn't read stops the release: writing a new one would lose every older version.
So does a version that is in it already with another setup program: its files are
served as never changing, so copies that have them would be told a checksum theirs
doesn't have. Publish the next version instead.
"""
import datetime
import json
import os
import re
import sys

VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?(?:-beta\.(\d+))?$")


def order(version):
    """A version's place among the others, as `order` in src/update.rs: a hotfix (a
    fourth number) after its version, an experimental one before it."""
    m = VERSION.match(version) if isinstance(version, str) else None
    if not m:
        return None
    return ([int(m.group(i) or 0) for i in range(1, 5)], int(m.group(5)) if m.group(5) else float("inf"))


def setup_url(base, version):
    return f"{base}/v{version}/Noobify-{version}-setup.exe"


def zip_url(base, version):
    return f"{base}/v{version}/Noobify-{version}.zip"


GROUPS = ("New", "Improved", "Changed", "Fixed")


def changes(text, version):
    """`version`'s section of CHANGELOG.md (`text`) as `parse` in src/news.rs reads it:
    `### group` headings and `- **name**: about` entries, in order, each group with at
    least one entry. An entry before any heading is New, as there."""
    groups, inside = [], False
    for line in (l.strip() for l in text.splitlines()):
        if line.startswith("## "):
            if inside:
                break
            inside = line[3:].strip() == version
        elif not inside:
            continue
        elif line.startswith("### "):
            groups.append({"group": line[4:].strip(), "items": []})
        elif line.startswith("- **"):
            name, _, about = line[4:].partition("**")
            about = about.lstrip(":").strip()
            if not groups:
                groups.append({"group": "New", "items": []})
            groups[-1]["items"].append({"name": name.strip(), "about": about})
    return [g for g in groups if g["group"] in GROUPS and g["items"]]


def size(value):
    """A file's size in bytes from the environment, or None."""
    return int(value) if isinstance(value, str) and value.isdigit() and 0 < int(value) < 2**40 else None


def manifest(env):
    made = {
        "version": env["NOOBIFY_VERSION"],
        "url": setup_url(env["NOOBIFY_DOWNLOAD_BASE"].rstrip("/"), env["NOOBIFY_VERSION"]),
        "sha256": env["NOOBIFY_SUM"].lower(),
        "notes": env.get("NOOBIFY_NOTES", ""),
    }
    # Copies with Smart App Control on install only a signed setup (see update.rs).
    if env.get("NOOBIFY_SIGNED") == "1":
        made["signed"] = True
    if env.get("NOOBIFY_DOWNLOAD_PAGE"):
        made["page"] = env["NOOBIFY_DOWNLOAD_PAGE"]
    return made


def merged(existing, entry):
    """The list with `entry` in it, newest first. `existing` is releases.json's text,
    or None when there is none yet."""
    if existing is None:
        releases = []
    else:
        try:
            releases = json.loads(existing)["releases"]
        except (ValueError, KeyError, TypeError):
            releases = None
        if not isinstance(releases, list):
            raise SystemExit("release-manifests: the releases.json there now doesn't read; nothing written, so no older version is lost")
    kept = []
    for one in releases:
        if isinstance(one, dict) and one.get("version") == entry["version"]:
            if one.get("sha256") != entry["sha256"]:
                raise SystemExit(f"release-manifests: {entry['version']} is published already, with another setup program; publish the next version instead")
            # Published again as it was: when it first came out stays.
            entry = {**entry, "published_at": one.get("published_at") or entry["published_at"]}
        else:
            kept.append(one)
    known = [one for one in kept if isinstance(one, dict) and order(one.get("version"))]
    other = [one for one in kept if not (isinstance(one, dict) and order(one.get("version")))]
    known.append(entry)
    known.sort(key=lambda one: order(one["version"]), reverse=True)
    return {"releases": known + other}


def write(out, env, existing):
    version, base, sha = env["NOOBIFY_VERSION"], env["NOOBIFY_DOWNLOAD_BASE"].rstrip("/"), env["NOOBIFY_SUM"].lower()
    if not order(version):
        raise SystemExit(f"release-manifests: {version} is not a version")
    if not base.startswith("https://") or "?" in base or "#" in base:
        raise SystemExit("release-manifests: NOOBIFY_DOWNLOAD_BASE must start with https://, or noobify refuses the download")
    if not re.fullmatch(r"[0-9a-f]{64}", sha):
        raise SystemExit("release-manifests: NOOBIFY_SUM is not a SHA-256")
    early = "-beta." in version
    made = manifest(env)
    published = env.get("NOOBIFY_PUBLISHED") or datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    entry = {"version": version, "url": made["url"], "sha256": sha, "prerelease": early, "published_at": published, "notes": made["notes"], "zip": zip_url(base, version)}
    for key, name in (("setup_size", "NOOBIFY_SETUP_SIZE"), ("zip_size", "NOOBIFY_ZIP_SIZE")):
        if size(env.get(name)):
            entry[key] = size(env.get(name))
    if env.get("NOOBIFY_CHANGELOG"):
        with open(env["NOOBIFY_CHANGELOG"], encoding="utf-8") as f:
            grouped = changes(f.read(), version)
        if grouped:
            entry["changes"] = grouped
    files = {
        f"v{version}/manifest.json": made,
        "latest-experimental.json" if early else "latest.json": made,
        "releases.json": merged(existing, entry),
    }
    for path, content in files.items():
        full = os.path.join(out, *path.split("/"))
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8", newline="\n") as f:
            f.write(json.dumps(content, indent=2, ensure_ascii=False) + "\n")
    return list(files)


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    there = None
    if len(sys.argv) == 3:
        with open(sys.argv[2], encoding="utf-8") as f:
            there = f.read()
    for name in write(sys.argv[1], os.environ, there):
        print(name)

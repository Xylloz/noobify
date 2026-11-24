#!/usr/bin/env bash
# Has VirusTotal scan this version's setup program and zip, then says what it found
# in two places: at the end of the GitHub release's notes, and in the download page's
# README (between its <!-- vt --> marks), so the page always shows the newest scan.
#
#   VT_API_KEY=... GH_TOKEN=... ./virustotal.sh
#
# Run by the release workflow after Publish. Without VT_API_KEY it says so and does
# nothing: a release never waits on, or fails because of, VirusTotal.
set -euo pipefail
cd "$(dirname "$0")"

if [ -z "${VT_API_KEY:-}" ]; then
    echo "virustotal.sh: no VT_API_KEY, so no scan"
    exit 0
fi
repo="${NOOBIFY_RELEASE_REPO:-Xylloz/noobify-releases}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | sed 's/+/./')"
python="${PYTHON:-python3}"
vt() { curl -sS --fail-with-body -H "x-apikey: $VT_API_KEY" "$@"; }
json() { "$python" -c "import json,sys; d=json.load(sys.stdin); print($1)"; }

lines=()
for file in dist/Noobify-"$version"-setup.exe dist/Noobify-"$version".zip; do
    [ -f "$file" ] || { echo "virustotal.sh: no $file"; continue; }
    sha="$(sha256sum "$file" | cut -d' ' -f1)"
    # Uploaded only if VirusTotal hasn't seen this exact file; big files go to a
    # one-off upload address.
    if ! vt "https://www.virustotal.com/api/v3/files/$sha" > /dev/null 2>&1; then
        url="$(vt https://www.virustotal.com/api/v3/files/upload_url | json "d['data']")"
        analysis="$(vt -F "file=@$file" "$url" | json "d['data']['id']")"
        # A scan takes a few minutes; twenty at most.
        for _ in $(seq 40); do
            sleep 30
            status="$(vt "https://www.virustotal.com/api/v3/analyses/$analysis" | json "d['data']['attributes']['status']")"
            [ "$status" = completed ] && break
        done
    fi
    stats="$(vt "https://www.virustotal.com/api/v3/files/$sha" | json "' '.join(str(d['data']['attributes']['last_analysis_stats'].get(k,0)) for k in ('malicious','suspicious','undetected','harmless'))")"
    read -r bad odd clean harmless <<< "$stats"
    flagged=$((bad + odd))
    total=$((bad + odd + clean + harmless))
    name="$(basename "$file")"
    # Named for what it is, with the report linked apart: a file name as the link read
    # as the download itself.
    case "$name" in *-setup.exe) what="Installer" ;; *) what="Portable zip" ;; esac
    lines+=("- $what: **$flagged of $total** antivirus engines flagged it ([scan report](https://www.virustotal.com/gui/file/$sha))")
    echo "virustotal.sh: $name, $flagged of $total flagged"
done
[ ${#lines[@]} -gt 0 ] || exit 0
found="$(printf '%s\n' "${lines[@]}")"
why="These are links to VirusTotal's reports, not downloads. Windows' \"Windows protected your PC\" warning isn't one of these results: it shows for new apps that aren't code signed yet. Click **More info**, then **Run anyway**."

# The release's notes, with the scan added (or replaced, if this is run again).
notes="$(mktemp)"
gh release view "v$version" --repo "$repo" --json body --jq .body | FOUND="$found" WHY="$why" "$python" -c '
import os, re, sys
body = re.sub(r"\n*### (VirusTotal|Virus scans)\n.*?(?=\n#{2,3} |\Z)", "", sys.stdin.read(), flags=re.S).rstrip()
print(body + "\n\n### Virus scans\nEvery release is scanned by VirusTotal before you get it.\n\n" + os.environ["FOUND"] + "\n\n" + os.environ["WHY"])
' > "$notes"
gh release edit "v$version" --repo "$repo" --notes-file "$notes"

# The download page: the newest version's scan between the marks.
readme="$(mktemp)"
sha_now="$(gh api "repos/$repo/contents/README.md" --jq .sha)"
gh api "repos/$repo/contents/README.md" --jq .content | base64 -d > "$readme"
if grep -q '<!-- vt -->' "$readme"; then
    FOUND="$found" VERSION="$version" "$python" - "$readme" <<'EOF'
import os, re, sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
block = f"<!-- vt -->\nVirusTotal's scan of {os.environ['VERSION']}:\n\n{os.environ['FOUND']}\n<!-- /vt -->"
text = re.sub(r"<!-- vt -->.*?<!-- /vt -->", lambda _: block, text, flags=re.S)
open(path, "w", encoding="utf-8", newline="").write(text)
EOF
    gh api -X PUT "repos/$repo/contents/README.md" -f message="README: VirusTotal scan of $version" -f sha="$sha_now" -f content="$(base64 -w0 "$readme")" > /dev/null
fi
rm -f "$notes" "$readme"

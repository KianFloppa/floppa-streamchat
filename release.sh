#!/usr/bin/env bash
# Builds FloppaStreamChat.exe and puts it with version.json into updates/ (served by Cloudflare Pages
# at https://floppastreamchat.pages.dev). Every installed copy updates itself from there on its next start.
# Usage: ./release.sh "what changed, in plain language"
set -euo pipefail
cd "$(dirname "$0")"
# unit tests (emoji splitting, YouTube link parsing, ...) run on Linux
cargo test --release --target x86_64-unknown-linux-gnu --quiet
# no emoji or symbol glyphs in the app's UI text (same rule as the other KianFloppa apps)
python3 tools/glyph_check.py
cargo build --release --target x86_64-pc-windows-gnu
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
mkdir -p updates
cp target/x86_64-pc-windows-gnu/release/FloppaStreamChat.exe updates/FloppaStreamChat.exe
SHA=$(sha256sum updates/FloppaStreamChat.exe | cut -d' ' -f1)
NOTES=${1:-""}
DATE=$(TZ=Europe/Berlin date +%F)
python3 - "$VER" "$SHA" "$NOTES" "$DATE" <<'PY'
import json, sys, os
v, sha, notes, date = sys.argv[1:5]
json.dump({"version": v, "sha256": sha, "file": "FloppaStreamChat.exe", "notes": notes, "date": date}, open("updates/version.json", "w"), indent=2)
path = "updates/changelog.json"
log = json.load(open(path)) if os.path.exists(path) else []
log = [e for e in log if e.get("version") != v]
log.insert(0, {"version": v, "date": date, "notes": notes})
json.dump(log, open(path, "w"), indent=1, ensure_ascii=False)
PY
# the website (all pages, sitemap, feed, llms.txt) is generated from version.json and changelog.json
python3 tools/build_site.py
python3 tools/seo_check.py updates
python3 tools/csp_check.py --lint updates
echo "released $VER  sha256 $SHA"

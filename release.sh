#!/usr/bin/env bash
# Builds FloppaStreamChat.exe and puts it with version.json into updates/ (served by Cloudflare Pages
# at https://floppastreamchat.pages.dev). Every installed copy updates itself from there on its next start.
# Usage: ./release.sh "what changed, in plain language"
# WINDOWS_FIRST=1 ./release.sh "..."  builds only Windows (out sooner); Linux and Android keep their last files
# (version.json lists none for them, so those copies see no update yet) until a normal run of the same version.
set -euo pipefail
cd "$(dirname "$0")"
# PREBUILT=1: the programs are already in updates/ (cloud build, .github/workflows/release.yml); only write
# version.json, the changelog and the site. HAVE_APK=1 there means updates/FloppaStreamChat.apk is new.
PB=${PREBUILT:-}
if [ -z "$PB" ]; then
# unit tests (emoji splitting, YouTube link parsing, ...) run on Linux
cargo test --release --target x86_64-unknown-linux-gnu --quiet
# no emoji or symbol glyphs in the app's UI text (same rule as the other KianFloppa apps)
python3 tools/glyph_check.py
# Windows: MSVC target through cargo-xwin, so the WebView2 loader (TikTok page reader) is linked into the one exe
cargo xwin build --release --target x86_64-pc-windows-msvc
# Linux: built against glibc 2.28 with zig (pip install ziglang; cargo install cargo-zigbuild),
# so one file runs on Ubuntu 20.04+, Debian 10+, Fedora, Arch, SteamOS. GUI libraries load at runtime.
WF=${WINDOWS_FIRST:-}
[ -z "$WF" ] && cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.28
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
mkdir -p updates
cp target/x86_64-pc-windows-msvc/release/FloppaStreamChat.exe updates/FloppaStreamChat.exe
[ -z "$WF" ] && cp target/x86_64-unknown-linux-gnu/release/FloppaStreamChat updates/FloppaStreamChat-linux-x86_64
fi
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
WF=${WINDOWS_FIRST:-}
mkdir -p updates
# Android APK, signed with the release key (kept outside the repo, see tools/build_apk.sh). Without the key the
# APK stays at its last version: version.json then lists no Android file (Android copies see no update, no loop)
# and updates/android.json keeps the last APK for the download page.
if [ -n "$PB" ] && [ -n "${HAVE_APK:-}" ]; then
  ASHA=$(sha256sum updates/FloppaStreamChat.apk | cut -d' ' -f1)
elif [ -z "$PB" ] && [ -n "${APK_KEYSTORE:-}" ] && [ -z "$WF" ]; then
  ./tools/build_apk.sh
  ASHA=$(sha256sum updates/FloppaStreamChat.apk | cut -d' ' -f1)
else
  echo "APK_KEYSTORE not set: no new APK this time, Android stays at $(python3 -c 'import json;print(json.load(open("updates/android.json"))["version"])')"
  ASHA=""
fi
cp updates/version.json updates/version.json.prev 2>/dev/null || true
SHA=$(sha256sum updates/FloppaStreamChat.exe | cut -d' ' -f1)
if [ -z "$WF" ]; then LSHA=$(sha256sum updates/FloppaStreamChat-linux-x86_64 | cut -d' ' -f1); else LSHA=""; fi
NOTES=${1:-""}
DATE=$(TZ=Europe/Berlin date +%F)
python3 - "$VER" "$SHA" "$NOTES" "$DATE" "$LSHA" "$ASHA" <<'PY'
import json, sys, os
v, sha, notes, date, lsha, asha = sys.argv[1:7]
json.dump({"version": v, "sha256": sha, "file": "FloppaStreamChat.exe", "notes": notes, "date": date,
           **({"linux": {"file": "FloppaStreamChat-linux-x86_64", "sha256": lsha}} if lsha else {}),
           **({"android": {"file": "FloppaStreamChat.apk", "sha256": asha}} if asha else {})}, open("updates/version.json", "w"), indent=2)
old = json.load(open("updates/version.json.prev")) if os.path.exists("updates/version.json.prev") else {}
if lsha:
    json.dump({"version": v, "file": "FloppaStreamChat-linux-x86_64", "sha256": lsha}, open("updates/linux.json", "w"), indent=2)
elif not os.path.exists("updates/linux.json") and old.get("linux"):
    json.dump({"version": old["version"], **old["linux"]}, open("updates/linux.json", "w"), indent=2)
if asha:
    json.dump({"version": v, "file": "FloppaStreamChat.apk", "sha256": asha}, open("updates/android.json", "w"), indent=2)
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

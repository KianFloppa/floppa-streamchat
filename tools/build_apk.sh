#!/usr/bin/env bash
# Builds updates/FloppaStreamChat.apk (Android 8+, arm64) from the shared Rust library.
# Needs: Android NDK r27 + build-tools 35 + platform android-35 (ANDROID_HOME, default /opt/android),
# rustup target aarch64-linux-android, cargo-ndk, Java (keytool/apksigner), and the release key:
#   APK_KEYSTORE=/path/to/floppastreamchat-release.jks  APK_KEYPASS=...  (never commit the key!)
set -euo pipefail
cd "$(dirname "$0")/.."
A=${ANDROID_HOME:-/opt/android}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$A/android-ndk-r27d}
BT=${ANDROID_BUILD_TOOLS:-$A/android-15}
JAR=${ANDROID_JAR:-$A/android-35/android.jar}
: "${APK_KEYSTORE:?set APK_KEYSTORE to the release keystore}"
: "${APK_KEYPASS:?set APK_KEYPASS}"
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
IFS=. read -r MA MI PA <<< "$VER"
CODE=$((MA * 10000 + MI * 100 + PA))
cargo ndk -t arm64-v8a -P 26 rustc --lib --release --crate-type cdylib
W=target/apk; rm -rf "$W"; mkdir -p "$W/res" "$W/lib/arm64-v8a"
sed -e "s/@VERSION_CODE@/$CODE/" -e "s/@VERSION_NAME@/$VER/" android/AndroidManifest.xml > "$W/AndroidManifest.xml"
"$BT/aapt2" compile --dir android/res -o "$W/res.zip"
"$BT/aapt2" link -o "$W/base.apk" -I "$JAR" --manifest "$W/AndroidManifest.xml" "$W/res.zip"
cp target/aarch64-linux-android/release/libfloppa_streamchat.so "$W/lib/arm64-v8a/"
(cd "$W" && zip -q -r base.apk lib)
"$BT/zipalign" -f -p 4 "$W/base.apk" "$W/aligned.apk"
"$BT/apksigner" sign --ks "$APK_KEYSTORE" --ks-pass env:APK_KEYPASS --out updates/FloppaStreamChat.apk "$W/aligned.apk"
"$BT/apksigner" verify updates/FloppaStreamChat.apk
echo "apk $VER (code $CODE): $(du -h updates/FloppaStreamChat.apk | cut -f1)"

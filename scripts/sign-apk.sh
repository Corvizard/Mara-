#!/usr/bin/env bash
# Align and sign an unsigned release APK (plan 0013 step 4).
#
#   scripts/sign-apk.sh <unsigned.apk> <out.apk>
#
# Key: MARA_KEYSTORE, MARA_KEY_ALIAS, and the passwords in MARA_KEYSTORE_PASS /
# MARA_KEY_PASS (read by apksigner from the environment, never on the command line).
# Without MARA_KEYSTORE it uses this machine's Android *debug* key: fine for testing,
# not for publishing (a phone can't update a debug-signed app with a release-signed one).
set -euo pipefail

[[ $# -eq 2 ]] || { echo "usage: $0 <unsigned.apk> <out.apk>" >&2; exit 2; }
in="$1"
out="$2"

sdk="${ANDROID_HOME:-$HOME/Android/Sdk}"
tools="$(ls -d "$sdk"/build-tools/*/ | sort -V | tail -1)"
[[ -x "$tools/apksigner" ]] || { echo "sign-apk: no apksigner under $sdk/build-tools" >&2; exit 1; }

if [[ -z "${MARA_KEYSTORE:-}" ]]; then
    export MARA_KEYSTORE="$HOME/.android/debug.keystore" MARA_KEY_ALIAS=androiddebugkey
    export MARA_KEYSTORE_PASS=android MARA_KEY_PASS=android
    echo "sign-apk: no MARA_KEYSTORE, signing with the debug key" >&2
fi

aligned="${out%.apk}-aligned.apk"
"$tools/zipalign" -f -p 4 "$in" "$aligned"
"$tools/apksigner" sign --ks "$MARA_KEYSTORE" --ks-key-alias "$MARA_KEY_ALIAS" \
    --ks-pass env:MARA_KEYSTORE_PASS --key-pass env:MARA_KEY_PASS --out "$out" "$aligned"
rm -f "$aligned"
"$tools/apksigner" verify "$out"
echo "APK: $out"

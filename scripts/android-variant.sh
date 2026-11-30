#!/usr/bin/env bash
# Two Android packages from one codebase (plan 0009, ADR 0007).
#
# Tauri builds only from app/src-tauri/gen/android, and that project is tied to one app ID
# (the CLI refuses another identifier). So mara (org.mara.app) keeps gen/android and
# mara-sync (org.mara.sync) lives in gen/android-sync. For a mara-sync build the two are
# swapped by rename, and a trap always swaps them back.
#
#   scripts/android-variant.sh prepare           create/patch both generated projects
#   scripts/android-variant.sh sync <cmd...>     run <cmd> (from app/) with the sync project in place
#
# The generated projects are git-ignored and can be regenerated, so every change to them
# is applied here, idempotently, never by hand:
#   - mara-sync: release builds may use http:// (home servers; user decision 2026-11-27).
#   - mara: release builds drop the INTERNET permission, so Android enforces "no network".
#   - both: RECORD_AUDIO (+ MODIFY_AUDIO_SETTINGS) for audio notes (plan 0017).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
gen="$root/app/src-tauri/gen"
parked="$gen/android-mara-parked"

fail() { echo "android-variant: $*" >&2; exit 1; }

check_clean() {
    [[ ! -e "$parked" ]] || fail "$parked exists: an earlier swap was interrupted. Restore it: \
mv $gen/android $gen/android-sync && mv $parked $gen/android"
}

swap_in_sync() {
    mv "$gen/android" "$parked"
    mv "$gen/android-sync" "$gen/android"
}

swap_back() {
    [[ -e "$parked" ]] || return 0
    mv "$gen/android" "$gen/android-sync"
    mv "$parked" "$gen/android"
}

prepare() {
    check_clean
    [[ -d "$gen/android" ]] || (cd "$root/app" && npx tauri android init --ci)
    if [[ ! -d "$gen/android-sync" ]]; then
        mv "$gen/android" "$parked"
        trap swap_back_init EXIT
        (cd "$root/app" && npx tauri android init --ci --config src-tauri/tauri.sync.conf.json)
        mv "$gen/android" "$gen/android-sync"
        mv "$parked" "$gen/android"
        trap - EXIT
    fi
    grep -q 'applicationId = "org.mara.app"' "$gen/android/app/build.gradle.kts" \
        || fail "gen/android is not org.mara.app"
    grep -q 'applicationId = "org.mara.sync"' "$gen/android-sync/app/build.gradle.kts" \
        || fail "gen/android-sync is not org.mara.sync"

    # mara-sync: allow cleartext in release too (debug already allows it).
    sed -i 's/manifestPlaceholders\["usesCleartextTraffic"\] = "false"/manifestPlaceholders["usesCleartextTraffic"] = "true"/' \
        "$gen/android-sync/app/build.gradle.kts"

    # Both: the microphone, for audio notes (plan 0017). Android asks the user at the first
    # recording (wry requests it when the page does).
    for m in "$gen/android/app/src/main/AndroidManifest.xml" "$gen/android-sync/app/src/main/AndroidManifest.xml"; do
        grep -q 'android.permission.RECORD_AUDIO' "$m" \
            || sed -i 's|\(<uses-permission android:name="android.permission.INTERNET" />\)|\1\n    <uses-permission android:name="android.permission.RECORD_AUDIO" />\n    <uses-permission android:name="android.permission.MODIFY_AUDIO_SETTINGS" />|' "$m"
        grep -q 'android.permission.RECORD_AUDIO' "$m" || fail "couldn't add RECORD_AUDIO to $m"
    done

    # mara: a release-only manifest that removes INTERNET; Gradle merges it into release
    # builds only, so debug builds still reach the dev server.
    mkdir -p "$gen/android/app/src/release"
    cat > "$gen/android/app/src/release/AndroidManifest.xml" <<'EOF'
<?xml version="1.0" encoding="utf-8"?>
<!-- Written by scripts/android-variant.sh: the local-only mara never uses the network. -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:tools="http://schemas.android.com/tools">
    <uses-permission android:name="android.permission.INTERNET" tools:node="remove" />
</manifest>
EOF
    echo "android-variant: gen/android (org.mara.app) and gen/android-sync (org.mara.sync) ready"
}

# Undo a half-done init: drop the partial sync project and restore mara's.
swap_back_init() {
    if [[ -e "$parked" ]]; then
        rm -rf "$gen/android"
        mv "$parked" "$gen/android"
    fi
}

case "${1:-}" in
    prepare) prepare ;;
    sync)
        shift
        [[ $# -gt 0 ]] || fail "usage: $0 sync <command...>"
        prepare
        trap swap_back EXIT
        swap_in_sync
        (cd "$root/app" && "$@")
        ;;
    *) fail "usage: $0 prepare | sync <command...>" ;;
esac

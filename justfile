# Single entry point for every agent and human. Run `just` to list recipes.
# Intake (docs/procedures/intake.md) replaces these placeholders with real commands.
# Placeholders fail on purpose so "not configured" is never mistaken for "passing".

default:
    @just --list

# Install dependencies (npm packages + test browser; cargo fetches Rust crates on build)
setup:
    cd app && npm ci
    cd app && npx playwright install chromium

# Build both client apps: mara (core) and mara-sync
build:
    cd app && npx tauri build
    cd app && npx tauri build --features sync --config src-tauri/tauri.sync.conf.json

# Build the self-hosted sync server
build-server:
    cargo build --release -p mara-server

# Set the release version everywhere it lives: the workspace Cargo.toml (apps, server; the
# Tauri apps read it from there) and app/package.json. Example: just version 1.0.0
version v:
    sed -i 's/^version = ".*"/version = "{{v}}"/' Cargo.toml
    cd app && npm version --no-git-tag-version --allow-same-version {{v}} >/dev/null
    cargo update -q --workspace
    @grep -m1 '^version' Cargo.toml

# Run all tests (both feature sets)
test:
    cargo test --workspace
    cargo test --workspace --features mara-app/sync

# UI test: built UI in headless Chromium, Rust stood in (app/tests/ui.test.mjs)
test-ui:
    cd app && npm run test:ui

# Format check + lint + typecheck
lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy --workspace --all-targets --features mara-app/sync -- -D warnings
    cd app && npx tsc --noEmit

# ADR 0007: the mara build must contain no sync, network or crypto code
boundary:
    ./scripts/check-boundary.sh

# Run mara (core app) in dev mode
run *args:
    cd app && npx tauri dev {{args}}

# Android test APK for a phone: release build (small, fast), arm64, signed with this
# machine's Android *debug* key unless MARA_KEYSTORE is set (scripts/sign-apk.sh)
apk-test: android-prepare
    cd app && npx tauri android build --apk --target aarch64
    scripts/sign-apk.sh app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk target/mara-test-arm64.apk

# Create the Android release key (once; asks for passwords). Keep it and a backup safe:
# losing it means users must uninstall to update. CI setup: docs/dev/WORKFLOW.md "Release builds"
android-release-key path="~/.android/mara-release.jks":
    keytool -genkeypair -v -keystore {{path}} -alias mara -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Mara"

# Create/patch both generated Android projects: mara (gen/android) and mara-sync (gen/android-sync)
android-prepare:
    scripts/android-variant.sh prepare

# mara-sync test APK for a phone (org.mara.sync; installs next to mara)
apk-sync:
    scripts/android-variant.sh sync npx tauri android build --apk --target aarch64 --features sync --config src-tauri/tauri.sync.conf.json
    scripts/sign-apk.sh app/src-tauri/gen/android-sync/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk target/mara-sync-test-arm64.apk

# mara-sync debug APK for the x86_64 emulator
apk-sync-emu:
    scripts/android-variant.sh sync npx tauri android build --debug --apk --target x86_64 --features sync --config src-tauri/tauri.sync.conf.json
    @echo "APK: app/src-tauri/gen/android-sync/app/build/outputs/apk/universal/debug/app-universal-debug.apk"

# Local sync server for development (data in ./mara-data, git-ignored)
server:
    cargo run -p mara-server -- serve --data mara-data --listen 127.0.0.1:8787

# docs/SYNC-TEST.md; same data folder as `just server`.
# Sync server reachable from other devices on your network (phone, another PC)
server-lan:
    cargo run --release -p mara-server -- serve --data mara-data --listen 0.0.0.0:8787

# Create (or reset, if unencrypted) an account on the local server; asks for the password
server-add-user name:
    cargo run --release -p mara-server -- add-user {{name}} --data mara-data

# Run mara-sync in dev mode
run-sync *args:
    cd app && npx tauri dev --features sync --config src-tauri/tauri.sync.conf.json {{args}}

# Everything CI runs; must pass before work is called done
check: lint test test-ui boundary

# Is a STATUS.md handoff due? (handoff.every_n_commits in AGENT_SETTINGS.md)
handoff-due:
    @python3 -I scripts/agent/settings.py handoff-due

# Apply AGENT_SETTINGS.md `autonomy` to Claude Code / OpenCode permissions
agent-sync:
    @python3 -I scripts/agent/settings.py sync-permissions

# Show all agent settings
agent-settings:
    @python3 -I scripts/agent/settings.py show

# Search the shared knowledge base before solving a problem
kb-search *terms:
    @python3 -I ~/AI_BASE/knowledge/kb.py search {{terms}}

# Create a new knowledge-base topic
kb-new *topic:
    @python3 -I ~/AI_BASE/knowledge/kb.py new "{{topic}}"

# Find knowledge worth importing from another project
kb-harvest dir:
    @python3 -I ~/AI_BASE/knowledge/kb.py harvest "{{dir}}"

# Rebuild knowledge/INDEX.md after editing topics
kb-index:
    @python3 -I ~/AI_BASE/knowledge/kb.py index

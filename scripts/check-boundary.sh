#!/usr/bin/env bash
# ADR 0007: the `mara` build (mara-app without `sync`) must contain no sync, network,
# auth or crypto code. Fails if a forbidden crate or tokio's `net` feature appears.
set -euo pipefail

forbidden='^(mara-sync|reqwest|hyper|h2|h3|quinn|rustls|native-tls|openssl|tungstenite|tokio-tungstenite|socket2|argon2|chacha20poly1305|aes-gcm|ring|ed25519-dalek|x25519-dalek)$'

deps=$(cargo tree -p mara-app -e normal --prefix none | awk '{print $1}' | sort -u)
bad=$(grep -E "$forbidden" <<<"$deps" || true)
if [[ -n "$bad" ]]; then
  echo "boundary violated: mara build pulls in:" >&2
  echo "$bad" >&2
  exit 1
fi

if cargo tree -p mara-app -e features -i tokio 2>/dev/null | grep -q 'tokio feature "net"'; then
  echo "boundary violated: tokio's \"net\" feature is enabled in the mara build" >&2
  cargo tree -p mara-app -e features -i tokio | grep -B0 -A3 'tokio feature "net"' >&2
  exit 1
fi

# The UI is shared, so the mara bundle must not contain the sync UI either (plan 0005):
# it is loaded only behind VITE_MARA_SYNC, which Vite removes from non-sync builds.
ui_out=$(mktemp -d)
trap 'rm -rf "$ui_out"' EXIT
(cd app && npx vite build --outDir "$ui_out" --emptyOutDir --logLevel error)
if grep -rlE "mara-sync-ui|sync_connect|sync-panel" "$ui_out" >&2; then
  echo "boundary violated: sync UI code is in the mara bundle (files above)" >&2
  exit 1
fi

# And the Mara Sync bundle must contain it (2026-12-07: the flag lived in a git-ignored
# .env file, so every CI-built Mara Sync shipped without its sync UI).
sync_out=$(mktemp -d)
trap 'rm -rf "$ui_out" "$sync_out"' EXIT
(cd app && npx vite build --mode sync --outDir "$sync_out" --emptyOutDir --logLevel error)
if ! grep -rqE "sync_connect" "$sync_out"; then
  echo "broken: the Mara Sync bundle has no sync UI (is VITE_MARA_SYNC set for --mode sync?)" >&2
  exit 1
fi

echo "boundary ok: mara build has no sync, network or crypto crates, and no sync UI; Mara Sync has it"

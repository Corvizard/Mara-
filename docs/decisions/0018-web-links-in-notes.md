# 0018: Notes may show web links live; the device resolves them

- Date: 2026-11-29
- Status: accepted
- Decided by: user, with agent (plan 0016)
- Affects: **mara** and **mara-sync** (shared UI). `app/src/links.ts`, `app/src/canvas.ts`
  (link items), `app/src-tauri/tauri.conf.json` (CSP). Amends ADR 0007's "no network"
  for the local build.

## Context

The user wants URLs in notes (web pages, videos, images) that show their content when the
device can reach them and the plain URL when it can't, without the sync server carrying
media. ADR 0007 keeps `mara` free of network code.

## Decision

- A **`link` item stores only its URL** (plus position and size). Each device decides how
  to show it: image URL → image; video file URL → video player; YouTube → thumbnail, and
  the `youtube-nocookie.com` player only after pressing play; Vimeo → its player; anything
  else → a card with the URL. Whatever can't load (offline, blocked, gone) shows the card;
  going back online retries.
- **The webview loads these URLs, in both builds.** Rust stays network-free in `mara`
  (`just boundary` unchanged). Only URLs the user put in their notes are loaded, when the
  note is open. The `mara` Android release has no INTERNET permission, so there links
  always show as cards.
- **CSP** allows `https:`/`http:` for images and media and frames only from
  `www.youtube-nocookie.com` and `player.vimeo.com`. Scripts and `connect-src` stay
  app-only.
- Pasted or dropped images are still copied into the note (blobs); a link never is.

## Alternatives considered

- Live embeds only in Mara Sync: the user chose links in both builds.
- Arbitrary pages in frames: most sites forbid framing (`X-Frame-Options`), so they would
  show as broken boxes; a card that opens the browser is honest.
- Fetching page titles or previews: needs Rust network code in `mara`, or a server.

## Consequences

- Opening a note can contact the hosts of its links (they see your IP address). The user
  accepted this for links they add themselves.
- Uploaded videos (the Media button, 2026-11-29) are the opposite case: copied into the
  note like images (user's choice for now; at most 100 MB each), so they sync. Limits
  for a hosted service are a separate, later topic.
- Local files linked by path (plan 0016 step 3) follow the same "device resolves it" rule,
  via a per-device media folder.

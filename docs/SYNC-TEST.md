# Testing sync yourself (first time)

A hands-on test of Mara Sync with your own server: this Linux PC runs the server, your
Windows PC and your phone are the devices. About 30 minutes. For running a server for
real (HTTPS, a service that starts on boot) see [`SELF_HOSTING.md`](SELF_HOSTING.md).

**What you'll use**

| Role | Where | What |
|------|-------|------|
| Server | this Linux PC | `mara-server` (from the repo) |
| Device A | Windows PC | **Mara Sync** installer from the `v0.3.2` draft release (`Mara.Sync_0.3.2_x64-setup.exe`) |
| Device B | phone | `Mara-Sync-0.3.2-android-arm64-debugsigned.apk` from the same draft |
| Device C (optional) | this Linux PC | `just run-sync` (from the repo) |

Mara Sync is a separate app from Mara. **On a PC both share the same notes folder**, so
connecting Mara Sync uploads the notes you already have there. That's how it's meant to
work, but if you'd rather test with nothing personal, keep this in mind (on the phone the
two apps are separate).

## 1. Start the server (Linux PC)

In the repo folder:

```bash
just server-add-user test     # asks for a password: type it, then Enter
just server-lan               # leave this running; Ctrl+C stops it
```

The data goes to `mara-data/` in the repo (git-ignored). Delete that folder to start over.
The password you type is shown on screen; that's fine for a test account.

Check the server is reachable **from another device**: open
`http://192.168.0.10:8787/v1/health` in the phone's browser (same Wi-Fi). It should show
`mara-server 0.3.2`. `192.168.0.10` is this PC's address on your network today (`ip -4 addr`
shows it). If the phone can't open it, a firewall is blocking port 8787 on this PC.

## 2. Connect the first device (Windows)

1. Install `Mara.Sync_0.3.2_x64-setup.exe` (SmartScreen: "More info" → "Run anyway").
2. Open **Mara Sync** → the **Sync** button (top right).
3. Server: `http://192.168.0.10:8787` · Username: `test` · your password.
   Leave **Encrypt my notes (recommended)** ticked. **Connect.**
4. Then **Sync → Recovery code** and write the code down: on an encrypted account it's the
   only way back in if the password is lost.

(`http://` is fine on your own network; the app only warns for addresses outside it.)

## 3. Connect the second device (phone)

1. Download the Mara Sync APK on the phone and install it (allow "install unknown apps").
2. Open it → **Sync** → the same address, username and password → **Connect**.
   On Android 17, allow **Nearby devices** when asked: without it the phone can't reach
   a server on your network.
   The first device's notes should appear within a few seconds.

## 4. What to try

Tick these off; note anything odd (what you did, what you expected, what happened).

- [ ] A note made on Windows appears on the phone, and the other way round.
- [ ] Typing in a box on one device shows up on the other.
- [ ] Both devices edit the **same box** at the same time, then stop: both end with the
      same text, nothing lost.
- [ ] An image, a video and an audio recording made on one device play on the other.
- [ ] A folder, a renamed title, a deleted note carry over.
- [ ] **Offline:** turn the phone's Wi-Fi off, edit, turn it back on: the edits arrive.
      Same with the server stopped (Ctrl+C) and started again.
- [ ] **Encryption check** (on the Linux PC, while the server runs or not):
      `grep -r "some word from your notes" mara-data/` finds **nothing**: the server
      only holds ciphertext.
- [ ] **Password change** on one device (Sync → Change password): the other device stops
      syncing until you Disconnect and connect it with the new password.
- [ ] Optional: a third device on this PC with `just run-sync`.

## 5. Nearby devices (no server)

Needs builds with nearby sync (plan 0020; newer than `v0.3.2`): on this PC `just run-sync`,
on the phone `just apk-sync`. Both on the same Wi-Fi. The server can stay connected or
not: both kinds of sync run side by side.

1. On the PC: **Sync → Pair a device**. A 4-character code appears (works once, for
   2 minutes).
2. On the phone: **Sync → Enter a code**, type it, **Pair**. Android asks to allow
   *Nearby devices*: allow it. If the PC isn't found, open **Not found?** and type the
   address shown under the code on the PC.
3. Both list each other under **Nearby devices** with a green dot.

- [ ] A note made and typed in on one device appears on the other within about 15 s.
- [ ] Same-box edits, images, deletes: as in section 4, without the server.
- [ ] **Background (phone):** turn on *Keep syncing in the background* (Android asks to
      allow notifications; a "Mara Sync" notification stays while it's on). Go to the
      home screen, edit on the PC: within about 15 s the change is on the phone (open the
      app to see it). With the switch off, the phone catches up only when opened.
- [ ] **Coming home:** phone Wi-Fi off, edit on the PC, Wi-Fi on: the phone catches up
      without opening the app (background on).
- [ ] **Tray (PC):** turn on *Keep syncing in the tray when closed*, close the window:
      Mara Sync stays in the tray and keeps syncing; the tray menu has Open and Quit.
- [ ] **Rename** this device (the name link under the list): the other shows the new name.
- [ ] **Remove** a device (× by its name): it stops syncing and shows "pair again".
- [ ] A wrong code three times: pairing stops; a new code works.

## Afterwards

- Stop the server with Ctrl+C. To start over: Disconnect on each device, delete
  `mara-data/`, and run step 1 again.
- Known limits: no login rate limiting; images and media are never deleted from the
  server (`SELF_HOSTING.md` "Limits").

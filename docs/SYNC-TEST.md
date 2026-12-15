# Testing sync yourself

A hands-on test of Mara Sync with your own server: this Linux PC runs the server, your
Windows PC and your phone are the devices. About 45 minutes, plus 15 for the internet
part. For running a server for real (a service that starts on boot) see
[`SELF_HOSTING.md`](SELF_HOSTING.md).

**What you'll use** (from the `v0.3.8` draft release, or newer)

| Role | Where | What |
|------|-------|------|
| Server | this Linux PC | `mara-server` (from the repo: `just server-lan`) |
| Device A | Windows PC | `Mara.Sync_0.3.8_x64-setup.exe` |
| Device B | phone | `Mara-Sync-0.3.8-android-arm64-debugsigned.apk` |
| Device C (optional) | this Linux PC | `just run-sync` (from the repo) |

Mara Sync is a separate app from Mara. **On a PC both share the same notes folder**, so
connecting Mara Sync uploads the notes you already have there. That's how it's meant to
work, but if you'd rather test with nothing personal, keep this in mind (on the phone the
two apps are separate).

## 1. Start the server (Linux PC)

In the repo folder:

```bash
just server-lan               # leave this running; Ctrl+C stops it
```

On the first start it asks for three ports: press Enter for each (8787, 8788, 8443). It
then prints a **setup link** (`http://127.0.0.1:8788/?setup=…`) and the address for your
devices, e.g. `http://192.168.0.10:8787`. Open the setup link in a browser on this PC and
choose an admin password (10+ characters).

The data goes to `mara-data/` in the repo (git-ignored). Delete that folder to start over.

Check the server is reachable **from another device**: open
`http://192.168.0.10:8787/v1/health` in the phone's browser (same Wi-Fi). It should show
`mara-server 0.3.8`. If the phone can't open it, a firewall is blocking port 8787 on
this PC.

## 2. Create your account (Windows)

1. Admin page (<http://127.0.0.1:8788>) → **Accounts → Add an account** → username `test`
   → **Generate code**. Note the code.
2. On Windows, install `Mara.Sync_0.3.8_x64-setup.exe` (SmartScreen: "More info" → "Run
   anyway") and open **Mara Sync** → **Sync** (top right) → **I have an account code**.
3. Server `http://192.168.0.10:8787`, username `test`, the code, a new password twice.
   Leave **Encrypt my notes** ticked → **Create account**.
4. It offers a recovery code: **Make my recovery code** and write it down. On an encrypted
   account it's the only way back in if the password is lost.

- [ ] The admin page lists `test` as encrypted; the code is gone from the list.

## 3. Connect the phone

1. Install the APK on the phone (allow "install unknown apps").
2. Open it → **Sync → Connect to a server** → the same address, username and password →
   **Connect**. On Android 17, allow **Nearby devices** when asked: without it the phone
   can't reach a server on your network.
   The Windows notes should appear within a few seconds.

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
- [ ] **Encryption check** (on the Linux PC): `grep -r "some word from your notes"
      mara-data/` finds **nothing**: the server only holds ciphertext.
- [ ] **Password change** on one device (Sync → Change password): the other device stops
      syncing until you Disconnect and connect it with the new password.
- [ ] **Auto sync** (⋯ → Auto sync…): set the phone to *1 min*: a note made on the PC
      reaches it within about a minute. *Manual only*: nothing moves either way (not even
      your edits on the phone) until you press **Sync now**.
- [ ] **Sync log** (⋯ → Show sync log): the Sync panel lists the latest syncs (new,
      updated, sent, errors); it is still there after closing and reopening the app.
- [ ] Close Mara Sync on the PC, make a note on the phone, start the PC again: the note is
      listed within a few seconds, without another restart.
- [ ] Optional: a third device on this PC with `just run-sync`.

## 5. An account without a code (approval)

Needs Mara Sync **v0.3.9 or newer** on the phone (`v0.3.8` has no **Create an account**).
The admin page's **Who can create accounts** is *Anyone may ask; I approve each account* by default.

1. On the phone: **Sync → Disconnect**, then **Create an account** → the server address →
   **Next** → username `guest`, a password → **Ask for an account**. It shows **Waiting for
   approval**.
2. Close Mara Sync completely and open it again: **Sync** still shows **Waiting for
   approval** for `guest` (v0.3.10+). **Check now** keeps waiting.
3. Admin page → Accounts: `guest` waits → **Approve**.
4. On the phone, without touching anything: within about a minute a message says the
   account was approved; open **Sync** → recovery code offer → connected, with an empty
   notes list (a new account).

- [ ] Switch the mode to *Only people I give a code*: **Create an account** now says to ask
      for a code.
- [ ] Afterwards: Disconnect and connect the phone as `test` again; remove `guest` on the
      admin page if you like.

## 6. Nearby devices (no server)

On this PC `just run-sync` (or Mara Sync on Windows), the phone's Mara Sync; both on the
same Wi-Fi. The server can stay connected or not: both kinds of sync run side by side.

1. On the PC: **Sync → Pair a device**. A 4-character code appears (works once, for
   2 minutes).
2. On the phone: **Sync → Enter a code**, type it, **Pair**. Android asks to allow
   *Nearby devices*: allow it. If the PC isn't found, open **Not found?** and type the
   address shown under the code on the PC.
3. Both list each other under **Nearby devices** with a green dot.

- [ ] A note made and typed in on one device appears on the other within about 15 s
      (the default; **⋯ → Auto sync** changes it on each device).
- [ ] Same-box edits, images, deletes: as in section 4, without the server.
- [ ] **Background (phone):** turn on *Keep syncing in the background* (Android asks to
      allow notifications; a "Mara Sync" notification stays while it's on). Go to the
      home screen, edit on the PC: within about 15 s (or the phone's Auto sync interval) the change is on the phone (open the
      app to see it). With the switch off, the phone catches up only when opened.
- [ ] **Coming home:** phone Wi-Fi off, edit on the PC, Wi-Fi on: the phone catches up
      without opening the app (background on).
- [ ] **Tray (PC):** turn on *Keep syncing in the tray when closed*, close the window:
      Mara Sync stays in the tray and keeps syncing; the tray menu has Open and Quit.
- [ ] **Rename** this device (the name link under the list): the other shows the new name.
- [ ] **Remove** a device (× by its name): it stops syncing and shows "pair again".
- [ ] A wrong code three times: pairing stops; a new code works.

## 7. From outside your home (internet)

This PC's router refuses automatic forwarding of port 443 (found 2026-12-06), so forward
it by hand.

1. In the router: give this PC a fixed address (DHCP reservation), and forward TCP port
   **443** from the internet to this PC's port **8443**. Allow 8443 in this PC's firewall.
2. Admin page → **Internet access → I'll forward the port myself** → your public IP (the
   router's status page shows it) → **Start**. It checks reachability with Let's Encrypt's
   test service, then gets the real certificate; this takes up to a minute.
3. When it shows **on** with an address like `https://203.0.113.7`: on the phone, turn
   Wi-Fi **off** (mobile data), **Sync → Disconnect → Connect to a server** with that
   address, `test` and your password.

- [ ] The phone syncs on mobile data; edits reach Windows (still on the home address).
- [ ] On mobile data (v0.3.10+), **Create an account** with a new name: it waits; approve it on
      the admin page; the app connects by itself within about a minute.
- [ ] Stop the server and start it again: internet access comes back on by itself.
- [ ] **Turn off** on the admin page: the `https://` address stops answering.

If it fails, the page says why; note the message. Afterwards, remove the port forwarding
in the router if you don't want the server reachable from the internet.

## Afterwards

- Stop the server with Ctrl+C. To start over: Disconnect on each device, delete
  `mara-data/`, and run step 1 again.
- Email verification (on the admin page) isn't part of this test: it's built but paused
  and not yet tried with a real mail account.

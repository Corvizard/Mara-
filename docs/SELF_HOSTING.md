# Self-hosting Mara sync

`mara-server` keeps one person's (or a few people's) notes in step across their devices.
It's a single program with a data folder. No database, no containers needed.

> **Encryption:** when the first device connects to a new account with **"Encrypt my
> notes"** on (the default), the account is end-to-end encrypted: this server then stores
> only ciphertext under opaque names and can't read titles, text or images. Accounts made
> without it stay readable by the server, and an account can't switch later. (ADR 0011.)

## 1. Build or download

Download `mara-server-<version>-linux-x86_64.tar.gz` from the
[releases page](https://github.com/Corvizard/Mara-/releases) (check it against
`SHA256SUMS.txt`) and unpack it, or build it:

```bash
cargo build --release -p mara-server      # → target/release/mara-server
```

## 2. Create an account

```bash
printf '%s\n' 'your password here' | mara-server add-user alice --data /srv/mara
```

The password is read from standard input. To keep it out of your shell history, start the
line with a space (works when your shell ignores such lines, e.g. bash with
`HISTCONTROL=ignorespace`) or type it at the prompt instead of piping it. Only a salt and a hash of the derived key are
stored; the password itself is never written anywhere.

Run it again to reset the password of an **unencrypted** account. It refuses encrypted
accounts, because a password set on the server couldn't open their notes. Their users
change the password in the app (**Sync → Change password**), or, if they forgot it, reset
it with their recovery code (**Sync → Forgot password?**). Without the code and the
password, nobody can reset an encrypted account, including you.

### Accounts made from the app

People can also create their own account in Mara Sync. You decide how (the setting lives
in the data folder's `config.json`; commands work while the server runs):

```bash
mara-server signup request --data /srv/mara   # default: anyone may ask, you approve
mara-server signup invite  --data /srv/mara   # only with an invite code from you
mara-server signup open    --data /srv/mara   # anyone, at once (think before using it
                                              # on a server reachable from the internet)
mara-server accounts --data /srv/mara         # list; pending ones wait for approval
mara-server approve NAME --data /srv/mara
mara-server remove-user NAME --data /srv/mara # deletes the account and its notes (or
                                              # denies a request)
mara-server invite --data /srv/mara           # prints a single-use code (7 days)
mara-server invites / revoke-invite ID --data /srv/mara
```

The app sends only a login key derived from the password, never the password. At most
100 accounts and 20 waiting requests by default (`max_accounts`, `max_pending` in
`config.json`), and 3 sign-ups per address per hour (30 in all).

### Email verification (optional)

For servers open to strangers, new accounts can be made to verify an email address: the
app asks for one, the server mails a 6-digit code (15 minutes, 5 tries) and the account
works once it's entered. A home server can't send mail by itself, so give it an outgoing
mail account (for Gmail, an "app password"; port 465 is TLS, 587 STARTTLS):

```bash
mara-server mail smtp.gmail.com 465 you@gmail.com 'Mara <you@gmail.com>' --data /srv/mara
mara-server test-email you@gmail.com --data /srv/mara
mara-server verify-email on --data /srv/mara
```

The mail password is kept in `config.json`, readable by the server's user only. Addresses
are stored only for accounts made while verification is on, one account per address.
Unverified accounts are deleted after a day.

## 3. Run it

```bash
mara-server serve --data /srv/mara --listen 127.0.0.1:8787
```

### The admin page

`serve` also opens an admin page at <http://127.0.0.1:8788>, reachable only from the
server's own computer. It does what the account commands above do: approve requests,
remove accounts, make invites, choose who may sign up, set limits and the mail account.
On the first start the server prints a one-time setup link (in the console, or
`journalctl -u mara-server`); open it to choose the admin password (at least 10
characters). On a server without a screen, reach the page through SSH:

```bash
ssh -L 8788:127.0.0.1:8788 you@server    # then open http://127.0.0.1:8788 on your computer
```

`--admin ADDR` moves it (loopback addresses only); `--no-admin` turns it off. Forgot the
admin password? Stop the server, delete `admin.json` from the data folder, and start it
again for a new setup link.

As a systemd service:

```ini
# /etc/systemd/system/mara-server.service
[Unit]
Description=Mara sync server
After=network.target

[Service]
ExecStart=/usr/local/bin/mara-server serve --data /srv/mara --listen 127.0.0.1:8787
User=mara
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

## 4. Reach it from anywhere (HTTPS)

On your home network, devices connect to `http://<this computer's address>:8787`. To sync
from anywhere, the server needs to be reachable from the internet and use HTTPS. It does
both itself, with a free [Let's Encrypt](https://letsencrypt.org) certificate that renews
on its own.

**From the admin page** (recommended): **Internet access → Set up automatically**. The
server asks your router to forward port 443 to it (UPnP), checks with Let's Encrypt's test
service that the internet reaches it, gets the real certificate and starts HTTPS, without
a restart. The page then shows the address devices connect to (`https://<your public
address>`). It stays on across restarts until you turn it off.

If your router can't forward ports by itself (UPnP off or missing), do it by hand: give
this computer a fixed address on your network (a DHCP reservation), forward TCP port 443
to its port 8443 (`--https-listen` changes it), then use **I'll forward the port myself**
with your public IP address or a domain name that points to it.

**From the command line**, without the plain listener:

```bash
mara-server serve --https --data /srv/mara                 # asks the router
mara-server serve --https home.example.com --data /srv/mara # forwarded by hand
```

`--staging` uses Let's Encrypt's test certificates (devices won't trust them) to try the
setup without counting against Let's Encrypt's limits.

A certificate for a bare IP address lasts about 6 days and renews automatically; if your
provider changes your address, set it up again (or use a domain name with dynamic DNS).

### Other ways to reach your server

Port forwarding can't work when your provider shares one public address among customers
(CGNAT; the server tells you when it sees this) or when you can't change the router.

- **Tailscale** (or another VPN mesh): install it on the server and your devices, then
  connect to `http://<server>.ts.net:8787` or its `100.x.y.z` address. Nothing is exposed
  to the internet. The app accepts plain `http://` on Tailscale addresses.
- **Cloudflare Tunnel**: forwards `https://notes.example.com` to `127.0.0.1:8787` without
  opening ports. Cloudflare decrypts the traffic in between: use an **encrypted** account
  so it only ever sees encrypted notes.
- **A reverse proxy on a rented server** (VPS), for example Caddy:

  ```
  notes.example.com {
      reverse_proxy 127.0.0.1:8787
  }
  ```

Behind a tunnel or proxy every request seems to come from the proxy, so the per-address
limits (login attempts, sign-ups) apply to everyone together.

The app refuses `http://` for anything but this machine, your home network (private
addresses, `.local`, `.lan`, `.home.arpa`) and Tailscale (`100.64.0.0/10`, `.ts.net`): on
the internet, use `https://` (plan 0021 review R3).

## 5. Connect the app

In **Mara Sync**: the **Sync** button (top right) → server address
(`https://notes.example.com`, or `http://192.168.1.10:8787` at home), username, password →
**Connect**. Do the same on each device. Notes you already have are uploaded; notes from
other devices appear.

On Android, install **Mara Sync** (`org.mara.sync`; a separate app from the local-only
Mara) and connect the same way. It accepts `http://` for a server on your home network.

On an encrypted account, make a recovery code (**Sync → Recovery code**) and write it down.
After a password change, the other devices stop syncing until you Disconnect and connect
them again with the new password.

## Limits

The server protects itself against abuse (plan 0021); the values are built in for now:

- **Wrong passwords** slow down: after 5 wrong tries an account waits 2 s, doubling up to a
  minute; after 10 from one address (IPv6: one /64), 1 s doubling up to 15 minutes.
- **Storage per account**: 2 GiB, 10 000 notes, 20 000 images. A full account's devices
  show "the server's storage limit is reached".
- **Connections**: 1024 at once, 32 per address; closed after 60 s without traffic or
  15 minutes in all (clients reconnect). Requests made before logging in may carry at most
  16 KiB.
- **Sessions** end after a day unused or 30 days in all; devices log in again by themselves.
- Behind a reverse proxy or tunnel, every client seems to come from the proxy's address,
  so the per-address limits apply to all clients together.
- **Deleted notes** free their space on the server at once (a small marker stays; at most
  50 000 per account). **Images** that no device has reported in use for 30 days are
  deleted; devices report once a day after a full sync, so while no device syncs nothing
  is deleted.
- The data folder is made readable by the server's user only (it holds login hashes,
  wrapped keys and the server's secret).
- Pair devices for nearby sync on a network you trust (home, not café or hotel Wi-Fi):
  someone on the same network at that moment could take over the pairing (ADR 0022).
- Update every device's Mara Sync together with the server: older versions don't re-send
  a whole note when its records were freed (a note deleted on one device but still edited
  on an old one would arrive incomplete elsewhere).

## What's on disk

```
/srv/mara/secret                       random; used for fake salts and code hashes
/srv/mara/config.json                  sign-up mode, limits, mail account (owner-only)
/srv/mara/invites.json                 open invites, hashed
/srv/mara/admin.json                   admin page password: salt and hash
/srv/mara/users/<user>.json            salt, login key hash; encrypted accounts also the
                                       master key and recovery entry, both encrypted
/srv/mara/users/<user>.key             older servers' master key file (moved into .json)
/srv/mara/notes/<user>/<note>/records  edit log; devices replace old records with a snapshot
/srv/mara/blobs/<user>/<sha256>        images
```

Back up the whole folder. Stop the server first, or accept that a copy taken mid-write may
end in a partial record. The server cuts that off when it next reads the log.

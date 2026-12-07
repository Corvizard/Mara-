# Self-hosting Mara sync

`mara-server` keeps your notes in step across your devices (and, if you like, a few other
people's). It is one program and one data folder: no database, no containers.

**You need:** a computer that stays on, running Linux on x86_64 (64-bit Intel/AMD). Builds
for Windows and ARM (Raspberry Pi) are not available yet. On each device, the **Mara Sync**
app (not plain Mara, which never goes online).

**State of v0.3.4:** the server is managed from an admin page in your browser, but two
steps still need a terminal: starting the server and creating your account. The app's own
"Create account" form comes in a later version.

## Quick start (home network)

This gets your devices syncing on your home network. Reaching the server from outside
your home comes after, in [Sync from outside your home](#sync-from-outside-your-home).

### 1. Download

From the [releases page](https://github.com/Corvizard/Mara-/releases), download
`mara-server-<version>-linux-x86_64.tar.gz` and unpack it:

```bash
tar xzf mara-server-*-linux-x86_64.tar.gz
cd mara-server-*-linux-x86_64
```

(Optional: check it against `SHA256SUMS.txt` from the same page with `sha256sum`.)

### 2. Start the server

```bash
./mara-server serve --data ~/mara-data
```

The data folder is created if needed; everything the server keeps goes there. It prints:

```
mara-server: serving /home/you/mara-data on http://0.0.0.0:8787 …
mara-server: set the admin password (once) at http://127.0.0.1:8788/#setup=3f9c…
```

Leave it running in this terminal. (To run it in the background and at boot, see
[Run it as a service](#run-it-as-a-service).)

### 3. Set the admin password

Open the `#setup=` link from step 2 in a browser **on the same computer** and choose an
admin password (at least 10 characters). You land on the admin page. Later visits go to
<http://127.0.0.1:8788> and ask for that password.

### 4. Create your account

In a second terminal, in the same folder:

```bash
./mara-server add-user alice --data ~/mara-data
```

Type the account's password and press Enter (it shows as you type; clear the terminal
afterwards). Names are 1–32 of `a-z`, `0-9`, `_` and `-`; passwords at least 8
characters. The server stores only a salted hash. This works while the server runs, and
the account appears on the admin page.

### 5. Connect your devices

Find the server computer's address on your network:

```bash
hostname -I        # e.g. 192.168.1.10
```

On each device, in **Mara Sync**: **Sync** (top right) → **Server** → address
`http://192.168.1.10:8787`, your username and password → **Connect**. Notes already on the
device are uploaded; notes from other devices appear. On Android, install **Mara Sync**
(`org.mara.sync`) and connect the same way.

**Encrypt my notes** (on by default) is decided by the **first** device that connects to
an account: the server then holds only encrypted data it can't read, and that can't be
switched later. On an encrypted account, make a recovery code right away (**Sync →
Recovery code**) and keep it safe: without it and the password, nobody can get the notes
back, including you.

## Sync from outside your home

Devices accept plain `http://` only on your home network (private addresses, `.local`,
`.lan`, `.home.arpa`) and Tailscale. From anywhere else they need `https://`. The server
sets that up itself, with a free [Let's Encrypt](https://letsencrypt.org) certificate it
renews on its own.

**Already running a Cloudflare Tunnel or a website on port 443?** Use that instead: see
[the section below](#already-have-a-cloudflare-tunnel-or-a-website-on-port-443).

Otherwise, on the admin page, under **Internet access**:

- **Set up automatically** asks your router to forward port 443 to the server (UPnP).
  Many routers refuse this; then use the next option.
- **I'll forward the port myself:**
  1. In your router, give the server computer a fixed address (a "DHCP reservation").
  2. Forward TCP port **443** (from the internet) to that computer's port **8443**.
  3. Enter your public IP address (your router's status page shows it) or a domain name
     pointing to it, and press **Start**.

The server first checks with Let's Encrypt's test service that the internet reaches it,
then gets the real certificate and starts HTTPS next to the home-network address, without
a restart. When it shows **on**, it also shows the address for your devices, e.g.
`https://203.0.113.7`. On each device: **Sync → Disconnect**, then connect again with that
address. It stays on across restarts until you turn it off.

If it fails, the page says why: most often the port isn't forwarded, or another device
already uses port 443. A certificate for a bare IP address lasts about 6 days and renews by
itself; if your provider changes your address, set it up again (a domain name with dynamic
DNS avoids this).

### Already have a Cloudflare Tunnel or a website on port 443?

Then don't use the admin page's Internet access at all: let what you already have pass
Mara's traffic to the server's home-network port (8787, or what you gave `--listen`). It
provides HTTPS itself. Give Mara its own name, e.g. `notes.example.com`. The admin page
shows the same instructions with your port filled in (**Internet access → I already have a
Cloudflare Tunnel or a website on port 443**).

**Cloudflare Tunnel.** In the Cloudflare dashboard, open your tunnel (**Zero Trust →
Networks → Tunnels**) and add a **public hostname**: your Mara name, service type
**HTTP**, URL `localhost:8787`. If `cloudflared` runs on another computer, use the Mara
server's network address instead of `localhost`. With a config file instead, add this
before the catch-all rule and restart `cloudflared`:

```yaml
- hostname: notes.example.com
  service: http://localhost:8787
```

Cloudflare decrypts what passes through its tunnel, so use **encrypted** accounts: it then
sees only encrypted notes. If devices get errors that the browser doesn't, check that
Cloudflare's bot protection doesn't challenge this hostname (the app can't answer a
challenge page).

**A web server already on port 443.** Add a site for your Mara name that forwards to the
server. Caddy gets the certificate for the new name by itself:

```
notes.example.com {
    reverse_proxy localhost:8787
}
```

nginx (certificate for the new name as for your site, e.g. certbot):

```nginx
server {
    listen 443 ssl;
    server_name notes.example.com;
    # ssl_certificate / ssl_certificate_key as for your site
    client_max_body_size 100m;       # nginx's default 1 MB blocks images
    location / {
        proxy_pass http://localhost:8787;
        proxy_read_timeout 120s;
    }
}
```

In both cases devices connect to `https://notes.example.com`, and the server can keep its
default `--listen 0.0.0.0:8787` so devices at home also reach it directly. If you only
want it reachable through the tunnel or web server, start it with `--listen
127.0.0.1:8787` (same computer only).

Behind a tunnel or proxy every request seems to come from the proxy, so the limits on
wrong passwords and sign-ups count everyone together: someone guessing passwords can
make everyone wait.

### When port forwarding can't work

Some providers share one public address among many customers (CGNAT; the server tells you
when it sees this), and some routers can't be changed. Then use a Cloudflare Tunnel (see
above; free, needs a domain on Cloudflare) or **Tailscale** (or another VPN mesh): install
it on the server and on your devices, and connect to `http://<server>.<tailnet>.ts.net:8787`
or its `100.x.y.z` address. Nothing is exposed to the internet; the app accepts plain
`http://` on Tailscale addresses.

## The admin page

<http://127.0.0.1:8788>, reachable only from the server's own computer.

- **Accounts:** storage used per account; approve or deny requests; reset the password of
  an unencrypted account (encrypted ones can't be reset: their users change it in the app,
  or use their recovery code); remove an account and everything it stored.
- **Internet access:** see [above](#sync-from-outside-your-home).
- **Who can create accounts**, **Invites** and **Email verification** are for letting other
  people make their own accounts from the app. The app's form arrives in a later version;
  until then these settings have no visible effect.
  - Modes: *anyone may ask, I approve* (default), *only with an invite code*, or *anyone,
    at once*. Invite codes are single-use and valid 7 days.
  - Email verification makes new accounts confirm an address with a mailed 6-digit code.
    The server sends it through a mail account you own (for Gmail, create an "app
    password"; port 465). Save the account, send a test mail, then switch verification on.
- **Limits:** number of accounts and waiting requests; storage, notes and images per
  account (default 2 GB, 10 000, 20 000); optionally a total for all accounts.

**Server without a screen:** forward the page over SSH and open it on your own computer:

```bash
ssh -L 8788:127.0.0.1:8788 you@server      # then open http://127.0.0.1:8788
```

**Forgot the admin password:** stop the server, delete `admin.json` from the data folder,
start it again, and use the new setup link it prints.

## Run it as a service

To start it at boot and keep it running (systemd):

```bash
sudo useradd --system --home /srv/mara --create-home mara
sudo cp mara-server /usr/local/bin/
sudo tee /etc/systemd/system/mara-server.service <<'EOF'
[Unit]
Description=Mara sync server
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/mara-server serve --data /srv/mara/data
User=mara
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF
sudo systemctl enable --now mara-server
journalctl -u mara-server | grep setup=      # the admin setup link
```

Create accounts as that user: `sudo -u mara mara-server add-user alice --data
/srv/mara/data`.

## Limits and safety

The server is built to be safe on the open internet:

- **Wrong passwords** slow down: after 5 wrong tries an account waits 2 s, doubling up to a
  minute; after 10 from one address (IPv6: one /64), 1 s doubling up to 15 minutes.
- **Storage** per account as set on the admin page; a full account's devices say "the
  server's storage limit is reached". Deleted notes free their space at once. Images no
  device has reported in use for 30 days are deleted (devices report once a day; while no
  device syncs, nothing is deleted).
- **Connections:** 1024 at once, 32 per address, closed after 60 s idle or 15 minutes in
  all (devices reconnect). Requests before logging in carry at most 16 KiB.
- **Sessions** end after a day unused or 30 days in all; devices log in again by themselves.
- The data folder is readable by the server's user only.
- **Update the server and every device's Mara Sync together.** Older app versions don't
  re-send a whole note the server has trimmed, so a note deleted on one device but edited
  on an old one could arrive incomplete elsewhere.
- **Nearby sync** (device to device, no server): pair devices on a network you trust (home,
  not café or hotel Wi-Fi): someone on the same network at that moment could take over the
  pairing (ADR 0022).

## Backups and what's on disk

Back up the whole data folder. Stop the server first, or accept that a copy taken
mid-write may end in a partial record (the server cuts that off when it next reads it).

```
secret                       random; for fake salts and code hashes
config.json                  sign-up mode, limits, mail account, internet address (owner-only)
invites.json                 open invites, hashed
admin.json                   admin password: salt and hash
tls/                         certificates and Let's Encrypt account keys
users/<user>.json            salt, login key hash; encrypted accounts also the wrapped
                             master key and recovery entry
notes/<user>/<note>/records  edit log (devices compact it with snapshots)
blobs/<user>/<sha256>        images
```

## Command reference

All commands take `--data DIR` (default: `./mara-data`) and work while the server runs.

| Command | Does |
|---|---|
| `serve` | Run. Home network on `--listen` (default `0.0.0.0:8787`); admin page on `--admin` (default `127.0.0.1:8788`, loopback only; `--no-admin` turns it off); HTTPS from the page on `--https-listen` (default `0.0.0.0:8443`). |
| `serve --https [ADDRESS] [--staging]` | HTTPS only, set up from the command line instead of the page (`--listen` default `0.0.0.0:8443`). Without ADDRESS the router is asked. `--staging`: Let's Encrypt test certificates. |
| `add-user NAME` | Create an account, or reset an unencrypted account's password (password from stdin). |
| `accounts`, `approve NAME`, `remove-user NAME` | List accounts; approve a request; delete an account and its data (or deny a request). |
| `signup open\|request\|invite` | Who may create accounts from the app. |
| `invite`, `invites`, `revoke-invite ID` | Make, list and cancel invite codes. |
| `mail HOST PORT USER FROM`, `test-email ADDRESS`, `verify-email on\|off` | Mail account (password from stdin), test mail, email verification. |

## Building from source

With a Rust toolchain: `cargo build --release -p mara-server` in the repository →
`target/release/mara-server`. Not needed if you downloaded a release.

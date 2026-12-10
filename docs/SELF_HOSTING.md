# Self-hosting Mara sync

`mara-server` keeps your notes in step across your devices (and, if you like, a few other
people's). It is one program and one data folder: no database, no containers.

**You need:** a computer that stays on, running Linux or Windows on x86_64 (64-bit
Intel/AMD). ARM (Raspberry Pi) builds are not available yet. On each device, the **Mara Sync**
app (not plain Mara, which never goes online).

Everything after starting the server happens in your browser, on the server's admin page.

## Quick start (home network)

This gets your devices syncing on your home network. Reaching the server from outside
your home comes after, in [Sync from outside your home](#sync-from-outside-your-home).

### 1. Download

From the [releases page](https://github.com/Corvizard/Mara-/releases), download the
server for your system:

- **Windows:** `mara-server-<version>-windows-x86_64.zip`. Before unpacking, right-click
  it → **Properties** → tick **Unblock** → **OK** (otherwise Windows warns about every
  file in it). Then right-click → **Extract All**.
- **Linux:** `mara-server-<version>-linux-x86_64.tar.gz`, unpacked with
  `tar xzf mara-server-*-linux-x86_64.tar.gz`.

### 2. Start the server

**Windows:** double-click **Start Mara server** in the extracted folder. A window opens
and stays open while the server runs (closing it stops the server). On the first start it
asks which ports to use (press Enter for the defaults, below), then your browser opens the
admin page. If Windows says "Windows protected your PC", click **More info →
Run anyway** (the server isn't signed by a paid certificate). When Windows Firewall asks,
allow **private networks** (your home network). Your notes are kept in
`%LOCALAPPDATA%\mara-server`.

**Linux:** in the unpacked folder:

```bash
./mara-server serve --data ~/mara-data --open
```

On the first start it asks which ports to use (Enter keeps the default). `--open` opens
the admin page in your browser. Without a desktop, leave it out: the server prints a setup
link instead, which you open on the server's own computer (or through SSH, see [The admin
page](#the-admin-page)).

**Ports:** 8787 for devices, 8788 for the admin page (this computer only) and 8443 for
built-in HTTPS, unless you chose others at the first start. They are saved in the data
folder; change them on the admin page under **Ports** (applied at the next start). A
`--listen 0.0.0.0:PORT`, `--admin 127.0.0.1:PORT` or `--https-listen 0.0.0.0:PORT` flag
overrides the saved setting.

At every start the console prints the address devices use, for example:

```text
mara-server: in Mara Sync, use the server address
               http://192.168.1.10:8787      (devices on this network)
               http://127.0.0.1:8787         (this computer)
```

(The server listens on `0.0.0.0`, meaning "every network interface"; that is not an
address you can connect to.)

### 3. Set the admin password

The browser shows **Set the admin password**: choose one of at least 10 characters. It
protects the admin page; later visits go to <http://127.0.0.1:8788> and ask for it.

### 4. Add your account

Accounts are made in two halves: you name the account on the admin page, and its owner
(you, for your own) chooses the password in the app. The server never sees the password,
only a key derived from it.

1. Admin page → **Accounts → Add an account**: type a username (`a-z`, `0-9`, `_`, `-`)
   → **Generate code**. The page shows a code like `041M-1JZ9-Q293` once, with the
   server address to use at home (e.g. `http://192.168.1.10:8787`). The code works once,
   for 7 days, and only for that username; until it's used the account shows *code not
   used yet* (with **Revoke**).
2. In **Mara Sync** on your first device: **Sync** (top right) → **Server** → **I have an
   account code** → the server address, the username, the code and a new password (twice)
   → **Create account**. The device is then connected and syncing.

Others can also ask for an account themselves (**Create an account** in Mara Sync), which
you then approve: see [Who can create accounts](#the-admin-page).

For someone else, send them the address, username and code (any way you like: the code is
useless without the name, and is used up once their account exists). Codes work whatever
**Who can create accounts** says, and skip approval and email verification: you vouch for
the person.

(From a terminal: `mara-server invite NAME --data DIR` prints a code. `mara-server
add-user NAME` still creates an account with a password you type, for scripts.)

### 5. Connect your other devices

On each further device, in **Mara Sync**: **Sync** → **Server** → **Connect to a server**
→ the same address, username and password → **Connect**. Notes already on the device are
uploaded; notes from other devices appear. On Android, install **Mara Sync**
(`org.mara.sync`) and do the same.

**Encrypt my notes** (on by default) is decided by the **first** device that connects to
an account: the server then holds only encrypted data it can't read, and that can't be
switched later. On an encrypted account, make a recovery code right away (**Sync →
Recovery code**) and keep it safe: without it and the password, nobody can get the notes
back, including you.

**Same look everywhere** (optional): **⋯ → Appearance… → Same look on all my devices**, on
each device that should follow it. Colours and backdrop pictures then sync like a note
(encrypted on an encrypted account). The first time, if the device's look differs from
the shared one, it asks which to keep. Mara Sync v0.3.9 and older show this as an empty
"Untitled" note until updated.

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

Use them. Mara doesn't take them over: it gets **its own name** next to your existing
site, e.g. `notes.example.com`, and your tunnel or web server forwards that name to the
Mara server's devices port (8787, or the one you chose; admin page → Ports). Your existing site
keeps working unchanged, and your tunnel or web server provides the HTTPS.

**Leave the admin page's Internet access off, and enter nothing there.** Its address field
is for the server's own HTTPS, which needs port 443 itself. The server needs no setting
for this: the name goes into **Mara Sync** on each device, as the server address
`https://notes.example.com`. The admin page
shows the same instructions with your port filled in (**Internet access → I already have a
Cloudflare Tunnel or a website on port 443**).

**Cloudflare Tunnel.** One tunnel carries many names; Cloudflare routes each by name. In
the Cloudflare dashboard, open your tunnel (**Zero Trust → Networks → Tunnels**) and add a
**public hostname**: your Mara name, service type
**HTTP**, URL `localhost:8787`. If `cloudflared` runs on another computer, use the Mara
server's network address instead of `localhost`. With a config file instead, add this
before the catch-all rule and restart `cloudflared`:

```yaml
- hostname: notes.example.com
  service: http://localhost:8787
```

To leave your existing tunnel untouched, create a **second tunnel** for Mara instead and run
its `cloudflared` on the Mara server, with the same public hostname settings.

Cloudflare decrypts what passes through its tunnel, so use **encrypted** accounts: it then
sees only encrypted notes. If devices get errors that the browser doesn't, check that
Cloudflare's bot protection doesn't challenge this hostname (the app can't answer a
challenge page).

**A web server already on port 443.** One web server can host many sites on port 443 and
tells them apart by name. Point a DNS name for Mara at the same address as your site,
then add a **new** site for it that forwards to the Mara server; your existing site's
configuration stays as it is. Caddy gets the certificate for the new name by itself:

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

Behind a tunnel or proxy on the same computer, the server reads each visitor's own address
from the header the tunnel adds (`CF-Connecting-IP`, `X-Forwarded-For` or `X-Real-IP`), so
the limits on wrong passwords and sign-ups count each visitor on their own. Caddy and
nginx need no extra setting for this. A proxy on *another* computer isn't trusted this
way: there every visitor counts as that computer.

### When port forwarding can't work

Some providers share one public address among many customers (CGNAT; the server tells you
when it sees this), and some routers can't be changed. Then use a Cloudflare Tunnel (see
above; free, needs a domain on Cloudflare) or **Tailscale** (or another VPN mesh): install
it on the server and on your devices, and connect to `http://<server>.<tailnet>.ts.net:8787`
or its `100.x.y.z` address. Nothing is exposed to the internet; the app accepts plain
`http://` on Tailscale addresses.

## The admin page

<http://127.0.0.1:8788>, reachable only from the server's own computer.

- **Accounts:** add accounts by code (see [step 4](#4-add-your-account)); storage used per account, and **Storage…** to give one account its own limit (empty: the server's again); approve or deny requests; reset the password of
  an unencrypted account (encrypted ones can't be reset: their users change it in the app,
  or use their recovery code); remove an account and everything it stored.
- **Internet access:** see [above](#sync-from-outside-your-home).
- **Who can create accounts** is for people making accounts without a code: in Mara
  Sync, **Sync → Create an account** → the server address, then a username and password.
  - Modes: *Anyone may ask; I approve each account* (default), *Only people I give a
    code*, or *Anyone, at once*. A request shows under Accounts as waiting. The person's
    app remembers it (Sync shows **Waiting for approval**, even after a restart) and
    checks every minute while it's open: once you approve it, the app connects and starts
    syncing by itself (**Check now** checks at once). If you remove the request instead,
    their app says it was declined.
  - *Anyone, at once* needs a total storage limit for all accounts together (the page
    asks for one), so strangers can't fill the disk.
  - Email verification (new accounts confirm an address with a mailed code) is paused: it
    isn't on the page, as it hasn't been tried with a real mail account. Prefer approval
    or codes.
- **Limits:** number of accounts and waiting requests; storage, notes and images per
  account (default 2 GB, 10 000, 20 000); optionally a total for all accounts.

**Server without a screen:** forward the page over SSH and open it on your own computer:

```bash
ssh -L 8788:127.0.0.1:8788 you@server      # then open http://127.0.0.1:8788
```

**Forgot the admin password:** stop the server, delete `admin.json` from the data folder,
start it again, and use the new setup link it prints.

## Run it as a service

**Windows:** the simplest is to put a shortcut to **Start Mara server** in your Startup
folder (Win + R → `shell:startup`): the server then starts when you log in, in its own
window. To run it without anyone logged in, use Task Scheduler: **Create Task** → run
whether the user is logged on or not; trigger **At startup**; action: start
`mara-server.exe` with arguments `serve --data C:\Users\<you>\AppData\Local\mara-server`
(do the first start and the admin password with the launcher first).

**Linux:** to start it at boot and keep it running (systemd):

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

Make account codes as that user: `sudo -u mara mara-server invite alice --data
/srv/mara/data` (or on the admin page).

## Limits and safety

The server is built to be safe on the open internet:

- **Wrong passwords** slow down: after 10 from one address (IPv6: one /64), it waits 1 s,
  doubling up to 15 minutes. After 5 wrong tries at one account, new devices signing in
  to it wait 2 s, doubling up to 15 minutes (about 100 guesses a day). Devices that
  signed in to the account before don't wait for that, so someone guessing at your
  account can't keep your own devices out. A new password makes every device sign in
  again with it.
- **Storage** per account as set on the admin page; a full account's devices say "the
  server's storage limit is reached". Deleted notes free their space at once. Images no
  device has reported in use for 30 days are deleted (devices report once a day; while no
  device syncs, nothing is deleted).
- **Connections:** 1024 at once, 32 per address (no per-address limit for a tunnel or
  proxy on the same computer, which carries everyone), closed after 60 s idle or 15 minutes in
  all (devices reconnect). Requests before logging in carry at most 16 KiB.
- **Sessions** end after a day unused or 30 days in all; devices log in again by themselves.
- The data folder is readable by the server's user only (Linux; on Windows, keep it inside
  your user profile).
- **Update the server and every device's Mara Sync together.** Older app versions don't
  re-send a whole note the server has trimmed, so a note deleted on one device but edited
  on an old one could arrive incomplete elsewhere.
- **Nearby sync** (device to device, no server): pair devices on a network you trust (home,
  not café or hotel Wi-Fi): someone on the same network at that moment could take over the
  pairing (ADR 0022).

## Backups and what's on disk

The server prints the folder in use as its first line, and the admin page shows it under
**Data folder**.

**Moving it** (another disk, more room): admin page → **Data folder** → type the full
path of an empty or new folder → **Move at next start**, then restart the server. It
copies everything there, checks it, and deletes the old copy (it needs room for one copy
while moving; the console shows progress). The old folder keeps a file `moved-to.txt`
naming the new place, so the Windows launcher, a service or `--data OLD` keep working
unchanged. If anything fails, nothing is lost: it keeps using the old folder and the
page says why. If the new place is on a drive that isn't connected at a later start, the
server stops with a message instead of starting empty.

Back up the whole data folder. Stop the server first, or accept that a copy taken
mid-write may end in a partial record (the server cuts that off when it next reads it).

```
secret                       random; for fake salts and code hashes
config.json                  sign-up mode, limits (also per account), mail account, internet address, ports, a waiting move (owner-only)
invites.json                 open account codes (hashed) and their usernames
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
| `serve` | Run. Home network on `--listen` (default `0.0.0.0:` + the saved devices port, 8787); admin page on `--admin` (default `127.0.0.1:8788`, loopback only; `--no-admin` turns it off; `--open` opens it in the browser); HTTPS from the page on `--https-listen` (default `0.0.0.0:8443`). The first start in a console asks for the ports and saves them (Ports on the admin page). |
| `serve --https [ADDRESS] [--staging]` | HTTPS only, set up from the command line instead of the page (`--listen` default `0.0.0.0:8443`). Without ADDRESS the router is asked. `--staging`: Let's Encrypt test certificates. |
| `add-user NAME` | Create an account, or reset an unencrypted account's password (password from stdin). |
| `accounts`, `approve NAME`, `remove-user NAME` | List accounts; approve a request; delete an account and its data (or deny a request). |
| `invite NAME` | A one-time code that creates the account NAME; its owner sets the password in Mara Sync. |
| `invites`, `revoke-invite ID` | List and cancel open codes. |
| `signup open\|request\|invite` | Who may create accounts without a code (`invite`: nobody; `open` needs a total limit, set on the admin page). |
| `mail HOST PORT USER FROM`, `test-email ADDRESS`, `verify-email on\|off` | Mail account (password from stdin), test mail, email verification (paused: untried with real mail). |

## Building from source

With a Rust toolchain: `cargo build --release -p mara-server` in the repository →
`target/release/mara-server`. Not needed if you downloaded a release.

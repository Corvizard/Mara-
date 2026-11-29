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

## 3. Run it

```bash
mara-server serve --data /srv/mara --listen 127.0.0.1:8787
```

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

## 4. Put HTTPS in front (for anything beyond your home network)

The server speaks plain HTTP. On a home network that's acceptable; anywhere else, put a
reverse proxy with a certificate in front, for example Caddy:

```
notes.example.com {
    reverse_proxy 127.0.0.1:8787
}
```

The app warns before sending a login over `http://` to anything that isn't this machine
or a private network address.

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

- There is no login rate limiting. Use strong passwords, or limit requests to `/v1/login`
  and `/v1/recovery/key` in the reverse proxy.
- Images are never deleted from the server, even when no note uses them any more.

## What's on disk

```
/srv/mara/secret                       random; used for fake salts
/srv/mara/users/<user>.json            salt, login key hash; encrypted accounts also the
                                       master key and recovery entry, both encrypted
/srv/mara/users/<user>.key             older servers' master key file (moved into .json)
/srv/mara/notes/<user>/<note>/records  edit log; devices replace old records with a snapshot
/srv/mara/blobs/<user>/<sha256>        images
```

Back up the whole folder. Stop the server first, or accept that a copy taken mid-write may
end in a partial record. The server cuts that off when it next reads the log.

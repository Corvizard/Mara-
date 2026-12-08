//! `mara-server`: self-hosted sync for Mara. See `docs/SELF_HOSTING.md`.

use std::io::BufRead;
use std::sync::Arc;

use mara_server::Store;

const USAGE: &str = "usage:
  mara-server serve [--data DIR] [--listen ADDR]   (defaults: ./mara-data, 0.0.0.0:8787)
  mara-server serve --https [ADDRESS] [--staging] [--data DIR] [--listen ADDR]
      HTTPS with a free Let's Encrypt certificate, kept renewed. The router is asked to
      forward port 443 here (to --listen, default 0.0.0.0:8443) and for the public address.
      If it can't, forward the port by hand and give ADDRESS (your public IP address or
      domain). --staging: Let's Encrypt's test certificates (not trusted; for trying it
      out). See SELF_HOSTING.md.
  Both serve the admin page at http://127.0.0.1:8788 (this computer only); change it
  with --admin ADDR (a loopback address) or turn it off with --no-admin. --open opens it
  in the browser at start (the Windows launcher uses it). Without --https,
  the page can turn on internet access (HTTPS on --https-listen, default 0.0.0.0:8443).
  mara-server add-user NAME [--data DIR]           (reads the password from stdin)

Accounts and sign-up (also while the server runs; all take --data DIR):
  mara-server accounts                 list accounts (pending ones wait for approval)
  mara-server approve NAME             let a pending account log in
  mara-server remove-user NAME         delete an account and all it stored (or deny a request)
  mara-server signup MODE              who may create accounts from the app:
                                       open | request (you approve; default) |
                                       invite (only with a code from you)
  mara-server invite NAME              a code that creates the account NAME: its owner enters
                                       name and code in Mara Sync and chooses the password
                                       (works once, 7 days; works in every sign-up mode)
  mara-server invites                  list open codes
  mara-server revoke-invite ID         cancel a code

Email verification (sign-ups need an address and an emailed code):
  mara-server mail HOST PORT USER FROM  the outgoing mail account (password from stdin;
                                       PORT 465 = TLS, 587 = STARTTLS)
  mara-server test-email ADDRESS       send a test mail through it
  mara-server verify-email on|off      require verified addresses for new accounts";

fn main() {
    if let Err(e) = run() {
        eprintln!("mara-server: {e}");
        std::process::exit(1);
    }
}

/// Do the data-folder move the admin page asked for (plan 0023), before anything opens the
/// folder. A failure keeps the old folder in use and is shown on the page.
fn move_if_asked(data: &std::path::Path) {
    let settings = mara_server::config::Settings::open(data);
    let Some(to) = settings.get().move_to else {
        return;
    };
    let to = std::path::PathBuf::from(to);
    if data.canonicalize().ok() == to.canonicalize().ok() {
        // Moved already (stopped before this was cleared).
        let _ = settings.update(|c| c.move_to = None);
        return;
    }
    eprintln!("mara-server: moving the data folder to {} …", to.display());
    match mara_server::datadir::move_data(data, &to, |n| {
        eprintln!("mara-server:   {n} files copied")
    }) {
        Ok(()) => {
            let moved = mara_server::config::Settings::open(&to);
            let _ = moved.update(|c| {
                c.move_to = None;
                c.move_error = None;
            });
            eprintln!("mara-server: moved. The old folder only points here now.");
        }
        Err(e) => {
            eprintln!(
                "mara-server: couldn't move the data folder: {e}. Still using {}",
                data.display()
            );
            let _ = settings.update(|c| {
                c.move_to = None;
                c.move_error = Some(e);
            });
        }
    }
}

/// First start in a console: ask which ports to use (Enter keeps the default). Each is
/// tried at once, so a busy one is caught here rather than at start.
fn ask_ports(mut p: mara_server::config::Ports) -> Result<mara_server::config::Ports, String> {
    use std::io::{BufRead, Write};
    eprintln!("mara-server: first start. Which ports should it use? (Enter keeps the default)");
    let ask = |what: &str, default: u16, host: &str, taken: &[u16]| -> Result<u16, String> {
        loop {
            eprint!("  {what} [{default}]: ");
            std::io::stderr().flush().ok();
            let mut line = String::new();
            if std::io::stdin()
                .lock()
                .read_line(&mut line)
                .map_err(|e| e.to_string())?
                == 0
            {
                return Ok(default); // stdin closed: keep the default
            }
            let line = line.trim();
            let port = if line.is_empty() {
                default
            } else {
                match line.parse::<u16>() {
                    Ok(n) if n > 0 => n,
                    _ => {
                        eprintln!("    a port is a number from 1 to 65535");
                        continue;
                    }
                }
            };
            if taken.contains(&port) {
                eprintln!("    {port} is already used above; pick another");
                continue;
            }
            match std::net::TcpListener::bind((host, port)) {
                Ok(_) => return Ok(port),
                Err(e) => eprintln!("    can't use {port}: {e}"),
            }
        }
    };
    p.devices = ask("Port for devices (sync)", p.devices, "0.0.0.0", &[])?;
    p.admin = ask(
        "Port for the admin page (this computer only)",
        p.admin,
        "127.0.0.1",
        &[p.devices],
    )?;
    if p.https == p.devices || p.https == p.admin {
        p.https = (8443..u16::MAX)
            .find(|n| *n != p.devices && *n != p.admin)
            .unwrap_or(8443);
    }
    eprintln!("  Saved. Change them later on the admin page (Ports).");
    Ok(p)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |name: &str, default: &str| -> String {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| default.to_owned())
    };
    // The folder given, or where it was moved to (plan 0023).
    let data = mara_server::datadir::resolve(std::path::Path::new(&opt("--data", "mara-data")))?;
    if args.first().map(String::as_str) == Some("serve") {
        move_if_asked(&data);
    }
    let data = mara_server::datadir::resolve(&data)?
        .to_string_lossy()
        .into_owned();
    // The admin page's listener: loopback only (its Host checks assume it, and nothing
    // else on the network should reach it). A busy port isn't fatal.
    let admin = |port: u16| -> Result<Option<mara_server::AdminPage>, String> {
        if args.iter().any(|a| a == "--no-admin") {
            return Ok(None);
        }
        let addr: std::net::SocketAddr = opt("--admin", &format!("127.0.0.1:{port}"))
            .parse()
            .map_err(|_| "--admin takes an address like 127.0.0.1:8788")?;
        if !addr.ip().is_loopback() {
            return Err("--admin must be a loopback address (127.0.0.1 or [::1]); reach it from elsewhere through SSH".into());
        }
        match std::net::TcpListener::bind(addr) {
            Ok(listener) => Ok(Some(mara_server::AdminPage {
                listener,
                open: args.iter().any(|a| a == "--open"),
            })),
            Err(e) => {
                eprintln!("mara-server: no admin page: can't listen on {addr}: {e}");
                Ok(None)
            }
        }
    };
    match args.first().map(String::as_str) {
        Some("serve") if args.iter().any(|a| a == "--https") => {
            // The address after --https, if given; without it the router is asked.
            let address = args
                .iter()
                .position(|a| a == "--https")
                .and_then(|i| args.get(i + 1))
                .filter(|a| !a.starts_with("--"))
                .cloned();
            let staging = args.iter().any(|a| a == "--staging");
            let addr = opt("--listen", "0.0.0.0:8443");
            let store = Arc::new(Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?);
            let listener =
                std::net::TcpListener::bind(&addr).map_err(|e| format!("listen {addr}: {e}"))?;
            eprintln!("mara-server: serving {data} on {addr} (HTTPS)");
            let admin_port = store.settings.get().ports.admin;
            let note = if staging {
                " (staging certificate: devices won't trust it)"
            } else {
                ""
            };
            mara_server::serve_https_blocking(
                store,
                listener,
                std::path::Path::new(&data),
                address,
                staging,
                admin(admin_port)?,
                move |url| eprintln!("mara-server: ready. In Mara Sync, connect to {url}{note}"),
            )
        }
        Some("serve") => {
            let first = !std::path::Path::new(&data).join("config.json").exists();
            let store = Arc::new(Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?);
            let flags = ["--listen", "--admin", "--https-listen"];
            if first
                && !args.iter().any(|a| flags.contains(&a.as_str()))
                && std::io::IsTerminal::is_terminal(&std::io::stdin())
            {
                let ports = ask_ports(store.settings.get().ports)?;
                store.settings.update(|c| c.ports = ports)?;
            }
            let ports = store.settings.get().ports;
            let addr = opt("--listen", &format!("0.0.0.0:{}", ports.devices));
            let listener =
                std::net::TcpListener::bind(&addr).map_err(|e| format!("listen {addr}: {e}"))?;
            let at = listener.local_addr().map_err(|e| e.to_string())?;
            let mut lines = format!(
                "mara-server: data folder {data}\nmara-server: in Mara Sync, use the server address"
            );
            for (url, place) in mara_server::internet::device_urls(at) {
                lines += &format!("\n               {url:<28}  ({place})");
            }
            eprintln!(
                "{lines}\n             From outside your home: admin page → Internet access."
            );
            let https = opt("--https-listen", &format!("0.0.0.0:{}", ports.https));
            let admin = admin(ports.admin)?;
            mara_server::serve_with_admin_blocking(store, listener, admin, Some(https))
                .map_err(|e| e.to_string())
        }
        Some("add-user") => {
            let name = args.get(1).filter(|n| !n.starts_with("--")).ok_or(USAGE)?;
            eprintln!(
                "Password for {name} (one line on stdin; it is not stored, only a derived hash):"
            );
            let mut password = String::new();
            std::io::stdin()
                .lock()
                .read_line(&mut password)
                .map_err(|e| e.to_string())?;
            let password = password.trim_end_matches(['\n', '\r']);
            if password.chars().count() < 8 {
                return Err("use a password of at least 8 characters".into());
            }
            let store = Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?;
            store.set_user(name, password)?;
            eprintln!("mara-server: user {name} saved in {data}");
            Ok(())
        }
        Some(
            cmd @ ("accounts" | "approve" | "remove-user" | "signup" | "invite" | "invites"
            | "revoke-invite"),
        ) => {
            let store = Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?;
            let arg = || args.get(1).filter(|a| !a.starts_with("--")).ok_or(USAGE);
            match cmd {
                "accounts" => {
                    let accounts = store.accounts();
                    if accounts.is_empty() {
                        println!("no accounts");
                    }
                    for a in accounts {
                        let state = if a.pending {
                            "  (waiting for approval)"
                        } else {
                            ""
                        };
                        let mode = if a.encrypted { "encrypted" } else { "plain" };
                        println!("{:<32} {mode}{state}", a.user);
                    }
                }
                "approve" => {
                    let name = arg()?;
                    if !store.approve(name)? {
                        return Err(format!("{name} isn't waiting for approval"));
                    }
                    println!("{name} can log in now");
                }
                "remove-user" => {
                    let name = arg()?;
                    if !store.remove_user(name)? {
                        return Err(format!("no account {name}"));
                    }
                    println!("{name} and everything it stored are deleted");
                }
                "signup" => {
                    let mode: mara_server::config::Signup = arg()?.parse()?;
                    if mode == mara_server::config::Signup::Open
                        && store.settings.get().total_bytes.is_none()
                    {
                        return Err(format!(
                            "{} (admin page)",
                            mara_server::config::OPEN_NEEDS_TOTAL
                        ));
                    }
                    store.settings.update(|c| c.signup = mode)?;
                    println!("sign-up is now {}", arg()?);
                }
                "invite" => {
                    let name = arg()?;
                    let code = store.new_account_code(name)?;
                    println!(
                        "{code}\n(for the account {name}; works once, for {} days)",
                        mara_server::config::INVITE_DAYS
                    );
                }
                "invites" => {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs());
                    let list = store.settings.invites();
                    if list.is_empty() {
                        println!("no open codes");
                    }
                    for (id, expires, user) in list {
                        println!(
                            "{id}  {}  expires in {} h",
                            user.as_deref().unwrap_or("(any name)"),
                            expires.saturating_sub(now) / 3600
                        );
                    }
                }
                _ => {
                    let id = arg()?;
                    if !store.settings.revoke_invite(id)? {
                        return Err(format!("no open code {id}"));
                    }
                    println!("code {id} revoked");
                }
            }
            Ok(())
        }
        Some("mail") => {
            let a: Vec<&String> = args[1..]
                .iter()
                .take_while(|a| !a.starts_with("--"))
                .collect();
            let [host, port, user, from] = a[..] else {
                return Err(USAGE.into());
            };
            let port: u16 = port.parse().map_err(|_| "PORT is a number (465 or 587)")?;
            eprintln!(
                "Password for {user} at {host} (one line on stdin; kept in config.json, readable by this user only):"
            );
            let mut password = String::new();
            std::io::stdin()
                .lock()
                .read_line(&mut password)
                .map_err(|e| e.to_string())?;
            let smtp = mara_server::email::Smtp {
                host: host.clone(),
                port,
                user: user.clone(),
                password: password.trim_end_matches(['\n', '\r']).to_owned(),
                from: from.clone(),
            };
            let store = Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?;
            store.settings.update(|c| c.smtp = Some(smtp))?;
            println!("mail account saved; try it with: mara-server test-email ADDRESS");
            Ok(())
        }
        Some("test-email") => {
            let to = args.get(1).filter(|a| !a.starts_with("--")).ok_or(USAGE)?;
            let store = Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?;
            let smtp = store
                .settings
                .get()
                .smtp
                .ok_or("no mail account yet: set one with mara-server mail")?;
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            use mara_server::email::Mailer;
            rt.block_on(smtp.send(
                to,
                "Mara test mail",
                "Your Mara server can send email.".into(),
            ))?;
            println!("sent; check {to}'s inbox (and spam folder)");
            Ok(())
        }
        Some("verify-email") => {
            let on = match args.get(1).map(String::as_str) {
                Some("on") => true,
                Some("off") => false,
                _ => return Err(USAGE.into()),
            };
            let store = Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?;
            if on && store.settings.get().smtp.is_none() {
                return Err("set a mail account first: mara-server mail".into());
            }
            store.settings.update(|c| c.email_verification = on)?;
            println!("email verification is {}", if on { "on" } else { "off" });
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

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
  mara-server add-user NAME [--data DIR]           (reads the password from stdin)";

fn main() {
    if let Err(e) = run() {
        eprintln!("mara-server: {e}");
        std::process::exit(1);
    }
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
    let data = opt("--data", "mara-data");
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
                move |url| eprintln!("mara-server: ready. In Mara Sync, connect to {url}{note}"),
            )
        }
        Some("serve") => {
            let addr = opt("--listen", "0.0.0.0:8787");
            let store = Arc::new(Store::open(&data).map_err(|e| format!("data dir {data}: {e}"))?);
            let listener =
                std::net::TcpListener::bind(&addr).map_err(|e| format!("listen {addr}: {e}"))?;
            eprintln!(
                "mara-server: serving {data} on http://{addr} (put TLS in front for remote access)"
            );
            mara_server::serve_blocking(store, listener).map_err(|e| e.to_string())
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
        _ => Err(USAGE.into()),
    }
}

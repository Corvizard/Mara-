//! `mara-server`: self-hosted sync for Mara. See `docs/SELF_HOSTING.md`.

use std::io::BufRead;
use std::sync::Arc;

use mara_server::Store;

const USAGE: &str = "usage:
  mara-server serve [--data DIR] [--listen ADDR]   (defaults: ./mara-data, 0.0.0.0:8787)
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

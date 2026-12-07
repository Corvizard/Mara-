//! Internet access, switched on from the admin page (plan 0021 step 5) while the server
//! runs: forward port 443 (UPnP, or by hand), prove the address reaches this server with
//! a Let's Encrypt *staging* certificate (failures there don't count against the real
//! service's limits), then get the real certificate and serve HTTPS next to the plain
//! listener. The address is saved, so the next start turns it back on by itself.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::watch;

use crate::{Store, limits, tls, upnp};

/// Where internet access stands, for the admin page.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Off,
    /// Setting up; `step` says what it waits for.
    Working {
        step: String,
    },
    On {
        /// What devices connect to.
        url: String,
        /// The router forwards the port by itself (UPnP), rather than by hand.
        router: bool,
    },
    Failed {
        error: String,
    },
}

pub struct Internet {
    store: Arc<Store>,
    data: PathBuf,
    /// Where the HTTPS listener binds (default 0.0.0.0:8443).
    listen: String,
    /// The plain home-network port, for an existing tunnel or web server to forward to.
    plain_port: u16,
    app: axum::Router,
    status: Mutex<Status>,
    /// Set to true to end the setup, the HTTPS listener and the router forwarding.
    stop: Mutex<Option<watch::Sender<bool>>>,
}

/// Router forwarding for `port`, or why there is none. With `address` (forwarded by hand),
/// a router that won't forward is fine; without one it's the only way to learn the address.
pub(crate) async fn ask_router(
    port: u16,
    address: Option<&str>,
) -> Result<Option<(upnp::Router, IpAddr)>, String> {
    match upnp::Router::open(port).await {
        Ok((router, public)) => {
            eprintln!(
                "mara-server: the router forwards port {} to {} (UPnP); its internet address is {public}",
                upnp::PUBLIC_PORT,
                router.local()
            );
            if upnp::not_public(public) {
                let why = format!(
                    "your router's internet address {public} isn't public: your provider \
                     shares one address among customers (CGNAT), or another router sits in \
                     front of this one. Devices outside your home can't reach this server by \
                     port forwarding. See SELF_HOSTING.md, \"When port forwarding can't work\"."
                );
                if address.is_none() {
                    router.close().await;
                    return Err(why);
                }
                eprintln!("mara-server: warning: {why}");
            }
            Ok(Some((router, public)))
        }
        Err(e) if address.is_none() => Err(format!("{e}. {}", crate::BY_HAND)),
        Err(e) => {
            eprintln!(
                "mara-server: the router didn't forward the port ({e}); expecting it forwarded by hand"
            );
            Ok(None)
        }
    }
}

/// What devices type for `address`.
pub fn url_for(address: &str) -> String {
    match address.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => format!("https://[{ip}]"),
        _ => format!("https://{address}"),
    }
}

/// A public IP address or a domain name, lower-cased; None if it's neither.
pub fn check_address(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Ok(ip) = s.parse::<IpAddr>() {
        return (!upnp::not_public(ip)).then_some(s);
    }
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let ok = s.len() <= 253
        && s.contains('.')
        && s.split('.').all(label_ok)
        && !s
            .rsplit('.')
            .next()
            .unwrap_or("")
            .bytes()
            .all(|b| b.is_ascii_digit());
    ok.then_some(s)
}

impl Internet {
    pub fn new(
        store: Arc<Store>,
        data: PathBuf,
        listen: String,
        plain_port: u16,
        app: axum::Router,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            data,
            listen,
            plain_port,
            app,
            status: Mutex::new(Status::Off),
            stop: Mutex::default(),
        })
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn set(&self, s: Status) {
        *self.status.lock().unwrap() = s;
    }

    fn step(&self, step: &str) {
        eprintln!("mara-server: internet access: {step}");
        self.set(Status::Working { step: step.into() });
    }

    /// Start setting up, in the background; `address` None asks the router. Refused while
    /// a setup runs or access is on.
    pub fn start(self: &Arc<Self>, address: Option<String>) -> Result<(), String> {
        {
            let mut s = self.status.lock().unwrap();
            if matches!(*s, Status::Working { .. } | Status::On { .. }) {
                return Err("internet access is already on or being set up".into());
            }
            *s = Status::Working {
                step: "starting".into(),
            };
        }
        let (tx, rx) = watch::channel(false);
        *self.stop.lock().unwrap() = Some(tx.clone());
        let me = self.clone();
        tokio::spawn(async move {
            let mut stopped = rx.clone();
            let failed = tokio::select! {
                r = me.run(address, rx) => r.err(),
                _ = stopped.wait_for(|s| *s) => None,
            };
            // A failure after being turned off isn't news.
            if let Some(e) = failed
                && !*stopped.borrow()
            {
                eprintln!("mara-server: internet access failed: {e}");
                let _ = tx.send(true);
                me.set(Status::Failed { error: e });
            }
        });
        Ok(())
    }

    /// The server is stopping: end HTTPS and the router forwarding, keep the address.
    pub async fn shut_down(&self) {
        let Some(stop) = self.stop.lock().unwrap().take() else {
            return;
        };
        let _ = stop.send(true);
        // The listener task removes the forwarding once it sees the signal.
        tokio::time::timeout(std::time::Duration::from_secs(5), stop.closed())
            .await
            .ok();
    }

    /// The plain home-network port.
    pub fn plain_port(&self) -> u16 {
        self.plain_port
    }

    /// What devices at home type: this computer's network address and the plain port.
    /// "Connecting" a UDP socket sends nothing; it only picks the outgoing address.
    pub fn home_url(&self) -> Option<String> {
        home_ip().map(|ip| format!("http://{ip}:{}", self.plain_port))
    }

    /// The port the HTTPS listener uses (forward 443 to it by hand).
    pub fn port(&self) -> u16 {
        self.listen
            .rsplit(':')
            .next()
            .and_then(|p| p.parse().ok())
            .unwrap_or(443)
    }

    /// Turn internet access off and forget the address.
    pub fn stop(&self) -> Result<(), String> {
        if let Some(stop) = self.stop.lock().unwrap().take() {
            let _ = stop.send(true);
        }
        self.set(Status::Off);
        self.store.settings.update(|c| c.address = None).map(drop)
    }

    /// Runs until stopped (the caller drops it then) or failed.
    async fn run(
        &self,
        address: Option<String>,
        stop: watch::Receiver<bool>,
    ) -> Result<(), String> {
        let tcp = tokio::net::TcpListener::bind(&self.listen)
            .await
            .map_err(|e| format!("can't listen on {}: {e}", self.listen))?;
        let port = tcp.local_addr().map_err(|e| e.to_string())?.port();
        self.step("asking the router to forward port 443");
        let router = ask_router(port, address.as_deref()).await?;
        let address = match (address, &router) {
            (Some(a), _) => a,
            (None, Some((_, public))) => public.to_string(),
            (None, None) => unreachable!("ask_router refuses this"),
        };
        let by_router = router.is_some();
        let real = tls::Https::new(&self.data, &address, false).map_err(|e| e.to_string())?;
        let certs = real.certs.clone();
        let listener = tls::TlsListener::new(tcp, tls::server_config(certs.clone()))
            .map_err(|e| e.to_string())?;
        // Serve first: Let's Encrypt checks the address through this listener.
        let app = self
            .app
            .clone()
            .into_make_service_with_connect_info::<limits::PeerAddr>();
        let mut ended = stop;
        let mut router = router.map(|(r, _)| r);
        tokio::spawn(async move {
            let keep = async {
                match router.as_mut() {
                    Some(r) => r.keep().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                r = axum::serve(listener, app).into_future() => {
                    if let Err(e) = r { eprintln!("mara-server: HTTPS stopped: {e}"); }
                }
                () = keep => {}
                _ = ended.wait_for(|s| *s) => {}
            }
            if let Some(r) = &router {
                r.close().await;
                eprintln!("mara-server: removed the router's port forwarding");
            }
        });
        if !real.load_stored() {
            self.step("checking that the internet reaches this server (Let's Encrypt test)");
            let test = tls::Https::new(&self.data, &address, true)
                .map_err(|e| e.to_string())?
                .sharing(certs);
            test.obtain().await?;
            self.step("getting the certificate");
            real.obtain().await?;
        }
        let url = url_for(&address);
        self.store
            .settings
            .update(|c| c.address = Some(address.clone()))?;
        eprintln!("mara-server: internet access on. In Mara Sync, connect to {url}");
        self.set(Status::On {
            url,
            router: by_router,
        });
        Arc::new(real).keep_renewed().await;
        Ok(())
    }
}

/// This computer's address on the home network. "Connecting" a UDP socket sends nothing;
/// it only picks the outgoing interface.
pub fn home_ip() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// What devices type to reach a listener on `addr`, with where each works. 0.0.0.0 is
/// only where the server listens (every interface); nobody can connect to it.
pub fn device_urls(addr: std::net::SocketAddr) -> Vec<(String, &'static str)> {
    let port = addr.port();
    if !addr.ip().is_unspecified() {
        let place = if addr.ip().is_loopback() {
            "this computer only"
        } else {
            "this network"
        };
        return vec![(format!("http://{addr}"), place)];
    }
    let mut v = Vec::new();
    if let Some(ip) = home_ip() {
        v.push((format!("http://{ip}:{port}"), "devices on this network"));
    }
    v.push((format!("http://127.0.0.1:{port}"), "this computer"));
    v
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_public_ips_or_domain_names() {
        assert_eq!(
            check_address(" Mara.Example.COM. ").as_deref(),
            Some("mara.example.com")
        );
        assert_eq!(check_address("203.0.113.7").as_deref(), Some("203.0.113.7"));
        for bad in [
            "",
            "localhost",
            "192.168.1.4",
            "10.0.0.1",
            "100.64.1.1",
            "127.0.0.1",
            "1.2.3",
            "-a.example.com",
            "a..example.com",
            "a_b.example.com",
            "example.com/x",
            "evil.com:443",
        ] {
            assert!(check_address(bad).is_none(), "{bad}");
        }
        assert_eq!(url_for("2001:db8::1"), "https://[2001:db8::1]");
    }
}

//! Ask the home router (UPnP IGD) for its public address and to forward port 443 to this
//! server (plan 0021). The default way to set up HTTPS; when the router doesn't take part,
//! the user forwards the port by hand and gives the address (`--https ADDRESS`).
//!
//! The forwarding is held only while the server runs: leased for an hour, renewed every
//! 20 minutes, removed on a clean stop. No third-party service is asked anything.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use igd_next::aio::Gateway;
use igd_next::aio::tokio::Tokio;
use igd_next::{AddPortError, PortMappingProtocol, SearchOptions};

/// The port Let's Encrypt and devices reach from the internet.
pub const PUBLIC_PORT: u16 = 443;
const LEASE: u32 = 3600;
pub const RENEW_EVERY: Duration = Duration::from_secs(20 * 60);
const DESCRIPTION: &str = "Mara sync server";

/// The router and the forwarding made on it.
pub struct Router {
    gateway: Gateway<Tokio>,
    local: SocketAddr,
    /// 0 when the router only allows permanent forwardings.
    lease: u32,
}

/// Whether `ip` can't be someone's public address: the provider shares it (CGNAT,
/// 100.64.0.0/10) or there is another router in front (a private address).
pub fn not_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
        }
    }
}

/// This computer's address towards the router (nothing is sent).
fn local_ip_towards(router: SocketAddr) -> Option<IpAddr> {
    let any: SocketAddr = if router.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        "[::]:0".parse().ok()?
    };
    let s = UdpSocket::bind(any).ok()?;
    s.connect(router).ok()?;
    Some(s.local_addr().ok()?.ip())
}

impl Router {
    /// Find the router, read its public address and forward [`PUBLIC_PORT`] to `port` on
    /// this computer.
    pub async fn open(port: u16) -> Result<(Self, IpAddr), String> {
        let mut options = SearchOptions::default();
        options.timeout = Some(Duration::from_secs(5));
        let gateway = igd_next::aio::tokio::search_gateway(options)
            .await
            .map_err(|_| "no router answered (UPnP may be switched off on it)".to_owned())?;
        let public = gateway
            .get_external_ip()
            .await
            .map_err(|e| format!("the router didn't say its internet address ({e})"))?;
        let ip = local_ip_towards(gateway.addr).ok_or("couldn't tell this computer's address")?;
        let mut router = Self {
            gateway,
            local: SocketAddr::new(ip, port),
            lease: LEASE,
        };
        router.forward().await?;
        Ok((router, public))
    }

    async fn forward(&mut self) -> Result<(), String> {
        let add = |lease| {
            self.gateway.add_port(
                PortMappingProtocol::TCP,
                PUBLIC_PORT,
                self.local,
                lease,
                DESCRIPTION,
            )
        };
        match add(self.lease).await {
            Err(AddPortError::OnlyPermanentLeasesSupported) if self.lease != 0 => {
                self.lease = 0;
                add(0).await
            }
            other => other,
        }
        .map_err(|e| match e {
            AddPortError::PortInUse => {
                format!("the router already forwards port {PUBLIC_PORT} to another device")
            }
            AddPortError::SamePortValuesRequired => format!(
                "the router only forwards a port to the same port: run the server with \
                 --listen 0.0.0.0:{PUBLIC_PORT} (needs permission to use that port)"
            ),
            e => format!("the router refused to forward port {PUBLIC_PORT} ({e})"),
        })
    }

    /// Keep the forwarding, for as long as the server runs.
    pub async fn keep(&mut self) {
        loop {
            tokio::time::sleep(RENEW_EVERY).await;
            if let Err(e) = self.forward().await {
                eprintln!("mara-server: couldn't renew the router's port forwarding: {e}");
            }
        }
    }

    /// Remove the forwarding (on a clean stop).
    pub async fn close(&self) {
        let _ = self
            .gateway
            .remove_port(PortMappingProtocol::TCP, PUBLIC_PORT)
            .await;
    }

    pub fn local(&self) -> SocketAddr {
        self.local
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_and_private_addresses_are_not_public() {
        for ip in [
            "100.64.0.1",
            "100.127.255.254",
            "192.168.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "fd00::1",
            "fe80::1",
        ] {
            assert!(not_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "203.0.113.7",
            "100.63.255.255",
            "100.128.0.1",
            "8.8.8.8",
            "2001:db8::1",
        ] {
            assert!(!not_public(ip.parse().unwrap()), "{ip}");
        }
    }
}

/// Manual check against the real router (`cargo test -p mara-server -- --ignored upnp_probe
/// --nocapture`): finds it and reads its address; forwards nothing. Prints only the verdict.
#[cfg(test)]
#[tokio::test(flavor = "current_thread")]
#[ignore = "needs a real UPnP router"]
async fn upnp_probe() {
    let mut options = SearchOptions::default();
    options.timeout = Some(Duration::from_secs(5));
    match igd_next::aio::tokio::search_gateway(options).await {
        Err(e) => println!("PROBE: no UPnP router answered ({e})"),
        Ok(g) => match g.get_external_ip().await {
            Ok(ip) => println!(
                "PROBE: router at {} answered; internet address is {}",
                g.addr,
                if not_public(ip) {
                    "NOT public (CGNAT or double router)"
                } else {
                    "public"
                }
            ),
            Err(e) => println!("PROBE: router answered but gave no address ({e})"),
        },
    }
}

/// Manual check: which external ports the router lets UPnP forward (each mapping is
/// removed at once; nothing listens behind it).
#[cfg(test)]
#[tokio::test(flavor = "current_thread")]
#[ignore = "needs a real UPnP router"]
async fn upnp_ports_probe() {
    let mut options = SearchOptions::default();
    options.timeout = Some(Duration::from_secs(5));
    let g = igd_next::aio::tokio::search_gateway(options).await.unwrap();
    let ip = local_ip_towards(g.addr).unwrap();
    for port in [80u16, 443, 1024, 8443, 44300] {
        let r = g
            .add_port(
                PortMappingProtocol::TCP,
                port,
                SocketAddr::new(ip, 8443),
                60,
                "Mara probe",
            )
            .await;
        println!(
            "PORTS: external {port}: {}",
            match &r {
                Ok(()) => "allowed".to_owned(),
                Err(e) => format!("refused ({e})"),
            }
        );
        if r.is_ok() {
            g.remove_port(PortMappingProtocol::TCP, port).await.unwrap();
        }
    }
}

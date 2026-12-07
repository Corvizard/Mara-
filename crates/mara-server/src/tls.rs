//! Built-in HTTPS (plan 0021): the server gets its own certificate from Let's Encrypt and
//! keeps it renewed, so a user needs no reverse proxy.
//!
//! - **Validation** is TLS-ALPN-01 on the same listener that serves Mara: a connection that
//!   offers ALPN `acme-tls/1` gets the challenge certificate, every other one the real
//!   certificate ([`Certs`]). So one forwarded port (external 443) is all it takes.
//! - **Address**: a domain gets the default certificate; a bare IP address the `shortlived`
//!   profile (about 6 days), the only one Let's Encrypt issues for IP addresses.
//! - **Renewal**: when a third of the certificate's life is left; a failure keeps the
//!   current certificate and retries with growing gaps. A new certificate is swapped in
//!   without a restart.
//! - **Storage** in `<data>/tls/` (owner-only): the ACME account, `cert.pem`, `key.pem`,
//!   `cert.json` (which address it is for). A valid stored certificate is reused at start,
//!   which keeps restarts clear of Let's Encrypt's rate limits.

use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, Identifier, LetsEncrypt,
    NewAccount, NewOrder, OrderStatus, RetryPolicy,
};
use rcgen::{CertificateParams, CustomExtension, KeyPair, PKCS_ECDSA_P256_SHA256};
use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

use crate::limits::{Gate, Guarded};
use tokio_rustls::server::TlsStream;

/// ALPN of TLS-ALPN-01 validation (RFC 8737).
const ACME_TLS: &[u8] = b"acme-tls/1";
/// A TLS handshake that takes longer than this is dropped.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait between checks, so a changed clock or a manual file swap is noticed.
const MAX_SLEEP: Duration = Duration::from_secs(12 * 3600);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/* ------------------------------------------------------- certificates --- */

/// The certificate being served, and the validation certificate while one is wanted.
#[derive(Debug, Default)]
pub struct Certs {
    current: RwLock<Option<Arc<CertifiedKey>>>,
    challenge: RwLock<Option<Arc<CertifiedKey>>>,
}

impl ResolvesServerCert for Certs {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let validation = hello.alpn().is_some_and(|mut a| a.any(|p| p == ACME_TLS));
        if validation {
            self.challenge.read().unwrap().clone()
        } else {
            self.current.read().unwrap().clone()
        }
    }
}

impl Certs {
    /// Serve this certificate from now on (new connections; open ones keep theirs).
    pub fn install(&self, key: Arc<CertifiedKey>) {
        *self.current.write().unwrap() = Some(key);
    }
}

/// A certificate chain and its private key (both PEM), ready to serve.
fn certified(chain_pem: &str, key_pem: &str) -> Result<Arc<CertifiedKey>, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("certificate: {e}"))?;
    if chain.is_empty() {
        return Err("certificate: empty".into());
    }
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|e| format!("key: {e}"))?;
    let signer = provider()
        .key_provider
        .load_private_key(key)
        .map_err(|e| format!("key: {e}"))?;
    Ok(Arc::new(CertifiedKey::new(chain, signer)))
}

/// The TLS-ALPN-01 certificate for `name`: self-signed, carrying the key authorization's
/// digest in the `acmeIdentifier` extension.
fn challenge_cert(name: &str, digest: &[u8]) -> Result<Arc<CertifiedKey>, String> {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(|e| e.to_string())?;
    let mut params = CertificateParams::new(vec![name.to_owned()]).map_err(|e| e.to_string())?;
    params.custom_extensions = vec![CustomExtension::new_acme_identifier(digest)];
    let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
    let signer = provider()
        .key_provider
        .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            key.serialize_der(),
        )))
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(CertifiedKey::new(
        vec![cert.der().clone()],
        signer,
    )))
}

/* -------------------------------------------------- reading validity --- */

/// One DER element: (tag, contents, the rest).
fn tlv(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, b) = b.split_first()?;
    let (&first, mut b) = b.split_first()?;
    let len = if first < 0x80 {
        first as usize
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 || b.len() < n {
            return None;
        }
        let len = b[..n].iter().fold(0usize, |l, &x| (l << 8) | x as usize);
        b = &b[n..];
        len
    };
    (b.len() >= len).then(|| (tag, &b[..len], &b[len..]))
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// UTCTime (`YYMMDDHHMMSSZ`) or GeneralizedTime (`YYYYMMDDHHMMSSZ`) as Unix seconds.
fn asn1_time(tag: u8, s: &[u8]) -> Option<u64> {
    let s = std::str::from_utf8(s).ok()?.strip_suffix('Z')?;
    let (year, rest) = match tag {
        0x17 if s.len() == 12 => {
            let yy: i64 = s[..2].parse().ok()?;
            (if yy < 50 { 2000 + yy } else { 1900 + yy }, &s[2..])
        }
        0x18 if s.len() == 14 => (s[..4].parse().ok()?, &s[4..]),
        _ => return None,
    };
    let n = |i: usize| rest.get(i..i + 2)?.parse::<i64>().ok();
    let secs = days(year, n(0)?, n(2)?) * 86_400 + n(4)? * 3600 + n(6)? * 60 + n(8)?;
    u64::try_from(secs).ok()
}

/// A certificate's (not before, not after), in Unix seconds.
fn validity(cert: &[u8]) -> Option<(u64, u64)> {
    let (_, cert, _) = tlv(cert)?; // Certificate
    let (_, tbs, _) = tlv(cert)?; // TBSCertificate
    let mut rest = tbs;
    let (tag, _, r) = tlv(rest)?;
    if tag == 0xa0 {
        rest = r; // [0] version
    }
    for _ in 0..3 {
        rest = tlv(rest)?.2; // serial, signature algorithm, issuer
    }
    let (_, v, _) = tlv(rest)?; // Validity
    let (t1, a, v) = tlv(v)?;
    let (t2, b, _) = tlv(v)?;
    Some((asn1_time(t1, a)?, asn1_time(t2, b)?))
}

/// When to renew: with a third of the certificate's life left.
fn renew_at(not_before: u64, not_after: u64) -> u64 {
    not_after.saturating_sub(not_after.saturating_sub(not_before) / 3)
}

/* ----------------------------------------------------------- storage --- */

#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Meta {
    address: String,
    staging: bool,
}

fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, path)
}

/* --------------------------------------------------------- the manager --- */

/// Gets and renews this server's certificate.
pub struct Https {
    dir: PathBuf,
    address: String,
    staging: bool,
    pub certs: Arc<Certs>,
    /// Renewal time of the certificate being served.
    renew: RwLock<Option<u64>>,
}

impl Https {
    /// `address` is a domain or an IP address; `staging` uses Let's Encrypt's test server
    /// (its certificates aren't trusted by devices).
    pub fn new(data: &Path, address: &str, staging: bool) -> io::Result<Self> {
        let dir = data.join("tls");
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            address: address.trim().trim_end_matches('.').to_ascii_lowercase(),
            staging,
            certs: Arc::default(),
            renew: RwLock::new(None),
        })
    }

    /// Install certificates into `certs` (another manager's, so one listener serves both).
    pub fn sharing(mut self, certs: Arc<Certs>) -> Self {
        self.certs = certs;
        self
    }

    fn identifier(&self) -> Identifier {
        match self.address.parse::<IpAddr>() {
            Ok(ip) => Identifier::Ip(ip),
            Err(_) => Identifier::Dns(self.address.clone()),
        }
    }

    fn meta(&self) -> Meta {
        Meta {
            address: self.address.clone(),
            staging: self.staging,
        }
    }

    /// Use the stored certificate if it is for this address and not yet due for renewal.
    /// Returns whether one was installed.
    pub fn load_stored(&self) -> bool {
        let read = |f: &str| fs::read_to_string(self.dir.join(f)).ok();
        let (Some(meta), Some(chain), Some(key)) =
            (read("cert.json"), read("cert.pem"), read("key.pem"))
        else {
            return false;
        };
        if serde_json::from_str::<Meta>(&meta).ok() != Some(self.meta()) {
            return false;
        }
        self.install(&chain, &key).is_ok_and(|renew| renew > now())
    }

    /// Serve this certificate; returns when to renew it.
    fn install(&self, chain: &str, key: &str) -> Result<u64, String> {
        let certified = certified(chain, key)?;
        let (from, until) = validity(&certified.cert[0]).ok_or("certificate: unreadable dates")?;
        if until <= now() {
            return Err("certificate: expired".into());
        }
        let at = renew_at(from, until);
        self.certs.install(certified);
        *self.renew.write().unwrap() = Some(at);
        Ok(at)
    }

    async fn account(&self) -> Result<Account, String> {
        let path = self.dir.join(if self.staging {
            "account-staging.json"
        } else {
            "account.json"
        });
        let builder = Account::builder().map_err(|e| e.to_string())?;
        if let Some(creds) = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<AccountCredentials>(&b).ok())
        {
            return builder
                .from_credentials(creds)
                .await
                .map_err(|e| e.to_string());
        }
        let url = if self.staging {
            LetsEncrypt::Staging
        } else {
            LetsEncrypt::Production
        };
        let (account, creds) = builder
            .create(
                &NewAccount {
                    contact: &[],
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                },
                url.url().to_owned(),
                None,
            )
            .await
            .map_err(|e| e.to_string())?;
        let json = serde_json::to_vec(&creds).map_err(|e| e.to_string())?;
        write_private(&path, &json).map_err(|e| e.to_string())?;
        Ok(account)
    }

    /// Get a new certificate from Let's Encrypt and serve it. The listener must already be
    /// running: Let's Encrypt connects to it to check this server answers for the address.
    pub async fn obtain(&self) -> Result<(), String> {
        let account = self.account().await?;
        let ident = [self.identifier()];
        let mut new = NewOrder::new(&ident);
        if matches!(ident[0], Identifier::Ip(_)) {
            new = new.profile("shortlived");
        }
        let mut order = account.new_order(&new).await.map_err(|e| e.to_string())?;
        let mut auths = order.authorizations();
        while let Some(auth) = auths.next().await {
            let mut auth = auth.map_err(|e| e.to_string())?;
            match auth.status {
                AuthorizationStatus::Pending => {}
                AuthorizationStatus::Valid => continue,
                other => return Err(format!("Let's Encrypt refused the address ({other:?})")),
            }
            let mut ch = auth
                .challenge(ChallengeType::TlsAlpn01)
                .ok_or("Let's Encrypt offered no TLS-ALPN-01 check for this address")?;
            let digest = ch.key_authorization().digest();
            *self.certs.challenge.write().unwrap() =
                Some(challenge_cert(&self.address, digest.as_ref())?);
            ch.set_ready().await.map_err(|e| e.to_string())?;
        }
        let status = order.poll_ready(&RetryPolicy::default()).await;
        *self.certs.challenge.write().unwrap() = None;
        match status.map_err(|e| e.to_string())? {
            OrderStatus::Ready => {}
            other => return Err(validation_failed(&self.address, &format!("{other:?}"))),
        }
        let key = order.finalize().await.map_err(|e| e.to_string())?;
        let chain = order
            .poll_certificate(&RetryPolicy::default())
            .await
            .map_err(|e| e.to_string())?;
        self.install(&chain, &key)?;
        let meta = serde_json::to_vec(&self.meta()).map_err(|e| e.to_string())?;
        for (file, data) in [
            ("key.pem", key.as_bytes()),
            ("cert.pem", chain.as_bytes()),
            ("cert.json", &meta),
        ] {
            write_private(&self.dir.join(file), data).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Keep the certificate renewed, for as long as the server runs.
    pub async fn keep_renewed(self: Arc<Self>) {
        let mut backoff = Duration::from_secs(60);
        loop {
            let due = self.renew.read().unwrap().unwrap_or(0);
            let wait = Duration::from_secs(due.saturating_sub(now())).min(MAX_SLEEP);
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
                continue;
            }
            match self.obtain().await {
                Ok(()) => {
                    backoff = Duration::from_secs(60);
                    eprintln!("mara-server: new certificate for {} in use", self.address);
                }
                Err(e) => {
                    eprintln!(
                        "mara-server: couldn't renew the certificate (trying again in {} min): {e}",
                        backoff.as_secs() / 60
                    );
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 4).min(Duration::from_secs(6 * 3600));
                }
            }
        }
    }
}

/// Plain words for "Let's Encrypt couldn't reach us".
pub fn validation_failed(address: &str, detail: &str) -> String {
    format!(
        "Let's Encrypt couldn't check this server at {address} ({detail}). Check that:\n\
         - your router forwards port 443 (from the internet) to this computer's server port;\n\
         - {address} is your network's public address (your router's status page shows it);\n\
         - nothing else on this computer or network answers on that port.\n\
         If your router shows a different internet address, your provider may share one\n\
         address among customers (CGNAT); port forwarding can't work then. See\n\
         SELF_HOSTING.md, \"Other ways to reach your server\"."
    )
}

/* ------------------------------------------------------------ serving --- */

/// TLS settings that pick the certificate per connection from `certs`.
pub fn server_config(certs: Arc<Certs>) -> Arc<ServerConfig> {
    let mut cfg = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("ring supports the default versions")
        .with_no_client_auth()
        .with_cert_resolver(certs);
    cfg.alpn_protocols = vec![b"http/1.1".to_vec(), ACME_TLS.to_vec()];
    Arc::new(cfg)
}

/// A listener for `axum::serve` that hands over finished TLS connections. Handshakes run
/// in their own tasks, so a slow client can't hold up the others; validation connections
/// from Let's Encrypt end after the handshake.
pub struct TlsListener {
    rx: tokio::sync::mpsc::Receiver<(TlsStream<Guarded<TcpStream>>, std::net::SocketAddr)>,
    local: std::net::SocketAddr,
}

impl TlsListener {
    pub fn new(tcp: TcpListener, config: Arc<ServerConfig>) -> io::Result<Self> {
        let local = tcp.local_addr()?;
        let (tx, rx) = tokio::sync::mpsc::channel(64);
        let acceptor = TlsAcceptor::from(config);
        let gate = Arc::new(Gate::default());
        tokio::spawn(async move {
            loop {
                let (stream, addr) = match tcp.accept().await {
                    Ok(c) => c,
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                // Full, or too many from that address: close at once (before TLS work).
                let Some(pass) = gate.admit(addr) else {
                    continue;
                };
                let stream = Guarded::new(stream, pass);
                let (acceptor, tx) = (acceptor.clone(), tx.clone());
                tokio::spawn(async move {
                    let Ok(Ok(tls)) =
                        tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await
                    else {
                        return;
                    };
                    if tls.get_ref().1.alpn_protocol() == Some(ACME_TLS) {
                        return; // validation done by the handshake itself
                    }
                    let _ = tx.send((tls, addr)).await;
                });
            }
        });
        Ok(Self { rx, local })
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<Guarded<TcpStream>>;
    type Addr = std::net::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.rx.recv().await {
            Some(c) => c,
            // The accept task never ends while the listener lives.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn self_signed(name: &str, from: (i32, u8, u8), until: (i32, u8, u8)) -> (String, String) {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = CertificateParams::new(vec![name.to_owned()]).unwrap();
        p.not_before = rcgen::date_time_ymd(from.0, from.1, from.2);
        p.not_after = rcgen::date_time_ymd(until.0, until.1, until.2);
        (p.self_signed(&key).unwrap().pem(), key.serialize_pem())
    }

    #[test]
    fn reads_validity_dates() {
        let (pem, _) = self_signed("example.org", (2026, 1, 15), (2049, 12, 31));
        let der = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
        // 2026-01-15 and 2049-12-31 (UTCTime both; rcgen switches to GeneralizedTime in 2050).
        assert_eq!(validity(&der), Some((1_768_435_200, 2_524_521_600)));
        let (pem, _) = self_signed("example.org", (2026, 1, 15), (2051, 3, 1));
        let der = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
        assert_eq!(validity(&der).unwrap().1, 2_561_241_600);
        assert_eq!(validity(b"\x30\x03\x02\x01"), None);
    }

    #[test]
    fn renews_with_a_third_left() {
        // A 6-day certificate renews after 4 days; a 90-day one after 60.
        assert_eq!(renew_at(0, 6 * 86_400), 4 * 86_400);
        assert_eq!(renew_at(1000, 1000 + 90 * 86_400), 1000 + 60 * 86_400);
    }

    #[test]
    fn stored_certificates_are_reused_only_when_they_fit() {
        let data = std::env::temp_dir().join(format!("mara-tls-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let https = Https::new(&data, "203.0.113.7", false).unwrap();
        assert!(!https.load_stored());
        let (chain, key) = self_signed("203.0.113.7", (2020, 1, 1), (2049, 1, 1));
        fs::write(https.dir.join("cert.pem"), &chain).unwrap();
        fs::write(https.dir.join("key.pem"), &key).unwrap();
        fs::write(
            https.dir.join("cert.json"),
            serde_json::to_vec(&https.meta()).unwrap(),
        )
        .unwrap();
        assert!(https.load_stored());
        // Another address, or the staging certificate in production: get a new one.
        assert!(
            !Https::new(&data, "example.org", false)
                .unwrap()
                .load_stored()
        );
        assert!(
            !Https::new(&data, "203.0.113.7", true)
                .unwrap()
                .load_stored()
        );
        // Due for renewal (here: long expired) also means a new one.
        let (chain, key) = self_signed("203.0.113.7", (2020, 1, 1), (2021, 1, 1));
        fs::write(https.dir.join("cert.pem"), &chain).unwrap();
        fs::write(https.dir.join("key.pem"), &key).unwrap();
        assert!(!https.load_stored());
        fs::remove_dir_all(&data).unwrap();
    }
}

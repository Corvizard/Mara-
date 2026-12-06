//! The encrypted connection between two devices (plan 0020): TLS 1.3, where each side
//! presents its Ed25519 device key as a raw public key (RFC 7250) instead of a certificate.
//!
//! The handshake proves each side holds the private key of the key it presents. Which keys
//! are welcome is decided after the handshake (group members; anyone, while pairing), so
//! the verifiers here only check the handshake signatures.

use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{AlwaysResolvesClientRawPublicKeys, ClientConfig, ClientConnection};
use rustls::crypto::{CryptoProvider, verify_tls13_signature_with_raw_key};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer,
    UnixTime,
};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{AlwaysResolvesServerRawPublicKeys, ServerConfig, ServerConnection};
use rustls::sign::CertifiedKey;
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme, StreamOwned};

use super::group::{Identity, Key};

/// Protocol name in the TLS handshake: other software on the port is refused early.
const ALPN: &[u8] = b"mara-nearby/1";
/// A silent peer is given up on after this long.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// An Ed25519 public key as DER SubjectPublicKeyInfo: a fixed prefix, then the key.
const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

fn spki(key: &Key) -> Vec<u8> {
    [&SPKI_PREFIX[..], key].concat()
}

fn key_of(der: &[u8]) -> Option<Key> {
    der.strip_prefix(&SPKI_PREFIX[..])?.try_into().ok()
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Accepts any key whose handshake signature checks out.
#[derive(Debug)]
struct AnyKey(Arc<CryptoProvider>);

impl AnyKey {
    fn verify13(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        if key_of(cert).is_none() {
            return Err(rustls::Error::General("not an Ed25519 device key".into()));
        }
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.0.signature_verification_algorithms,
        )
    }
}

impl ServerCertVerifier for AnyKey {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 isn't used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify13(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

impl ClientCertVerifier for AnyKey {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 isn't used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify13(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

/// TLS settings for this device, both ways round.
pub struct Configs {
    pub server: Arc<ServerConfig>,
    pub client: Arc<ClientConfig>,
}

impl Configs {
    pub fn new(id: &Identity) -> Result<Self, String> {
        let p = provider();
        let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(id.pkcs8().to_vec()));
        let signer = p
            .key_provider
            .load_private_key(der)
            .map_err(|e| e.to_string())?;
        let key = Arc::new(CertifiedKey::new(
            vec![CertificateDer::from(spki(&id.public()))],
            signer,
        ));
        let verifier = Arc::new(AnyKey(p.clone()));

        let mut server = ServerConfig::builder_with_provider(p.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_client_cert_verifier(verifier.clone())
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(
                key.clone(),
            )));
        server.alpn_protocols = vec![ALPN.to_vec()];

        let mut client = ClientConfig::builder_with_provider(p)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(key)));
        client.alpn_protocols = vec![ALPN.to_vec()];
        Ok(Self {
            server: Arc::new(server),
            client: Arc::new(client),
        })
    }
}

pub type Incoming = StreamOwned<ServerConnection, TcpStream>;
pub type Outgoing = StreamOwned<ClientConnection, TcpStream>;

/// The key the other side proved in the handshake.
fn peer_key(certs: Option<&[CertificateDer<'_>]>) -> Result<Key, String> {
    certs
        .and_then(|c| c.first())
        .and_then(|c| key_of(c))
        .ok_or_else(|| "the other device sent no device key".to_owned())
}

fn handshake<C, S>(conn: &mut C, tcp: &mut TcpStream) -> Result<(), String>
where
    C: std::ops::DerefMut<Target = rustls::ConnectionCommon<S>>,
    S: rustls::SideData,
{
    while conn.is_handshaking() {
        conn.complete_io(tcp)
            .map_err(|e| format!("secure connection failed: {e}"))?;
    }
    Ok(())
}

/// Accept a connection from another device; returns it and the other device's key.
pub fn accept(cfg: &Configs, mut tcp: TcpStream) -> Result<(Incoming, Key), String> {
    tcp.set_read_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    let mut conn = ServerConnection::new(cfg.server.clone()).map_err(|e| e.to_string())?;
    handshake(&mut conn, &mut tcp)?;
    let key = peer_key(conn.peer_certificates())?;
    Ok((StreamOwned::new(conn, tcp), key))
}

/// Connect to another device; returns the connection and the other device's key.
pub fn connect(cfg: &Configs, mut tcp: TcpStream) -> Result<(Outgoing, Key), String> {
    tcp.set_read_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    let name = ServerName::try_from("mara-nearby").expect("a valid name");
    let mut conn = ClientConnection::new(cfg.client.clone(), name).map_err(|e| e.to_string())?;
    handshake(&mut conn, &mut tcp)?;
    let key = peer_key(conn.peer_certificates())?;
    Ok((StreamOwned::new(conn, tcp), key))
}

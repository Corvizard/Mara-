//! Built-in HTTPS (plan 0021): certificates are swapped without a restart, validation
//! connections get the challenge certificate, and the API answers over TLS. Let's Encrypt
//! itself isn't reachable from tests; `tls.rs` unit tests cover storage and renewal timing.

use std::sync::{Arc, Mutex};

use mara_server::tls::{Certs, TlsListener, server_config};
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::sign::CertifiedKey;
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn cert(name: &str) -> (Arc<CertifiedKey>, CertificateDer<'static>) {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let cert = CertificateParams::new(vec![name.to_owned()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let der = cert.der().clone();
    let signer = rustls::crypto::ring::default_provider()
        .key_provider
        .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            key.serialize_der(),
        )))
        .unwrap();
    (Arc::new(CertifiedKey::new(vec![der.clone()], signer)), der)
}

/// Accepts any certificate and remembers which one it saw.
#[derive(Debug, Default)]
struct Seen(Mutex<Option<CertificateDer<'static>>>);

impl ServerCertVerifier for Seen {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.0.lock().unwrap() = Some(end_entity.clone().into_owned());
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Connect with `alpn`, send `request` if any; returns the certificate seen and the reply.
async fn visit(
    addr: std::net::SocketAddr,
    alpn: &[u8],
    request: Option<&str>,
) -> (Option<CertificateDer<'static>>, String) {
    let seen = Arc::new(Seen::default());
    let mut cfg =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(seen.clone())
            .with_no_client_auth();
    cfg.alpn_protocols = vec![alpn.to_vec()];
    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let name = ServerName::try_from("localhost").unwrap();
    let Ok(mut tls) = tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(name, tcp)
        .await
    else {
        return (None, String::new());
    };
    let mut reply = String::new();
    if let Some(req) = request {
        tls.write_all(req.as_bytes()).await.unwrap();
        let _ = tls.read_to_string(&mut reply).await;
    }
    let cert = seen.0.lock().unwrap().clone();
    (cert, reply)
}

#[test]
fn certificates_swap_live_and_validation_gets_its_own() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let data = std::env::temp_dir().join(format!("mara-https-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let store = Arc::new(mara_server::Store::open(&data).unwrap());
        let certs = Arc::new(Certs::default());
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let listener = TlsListener::new(tcp, server_config(certs.clone())).unwrap();
        let addr = axum::serve::Listener::local_addr(&listener).unwrap();
        tokio::spawn(async move {
            axum::serve(
                listener,
                mara_server::app(store)
                    .into_make_service_with_connect_info::<mara_server::limits::PeerAddr>(),
            )
            .await
        });

        // No certificate yet: the handshake fails, nothing is served in the clear.
        assert!(visit(addr, b"http/1.1", None).await.0.is_none());

        let (first, first_der) = cert("first.example");
        certs.install(first);
        let get = "GET /v1/health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
        let (seen, reply) = visit(addr, b"http/1.1", Some(get)).await;
        assert_eq!(seen.as_ref(), Some(&first_der));
        assert!(
            reply.starts_with("HTTP/1.1 200") && reply.contains("mara-server"),
            "{reply}"
        );

        // Renewal: the new certificate is served at once, without a restart.
        let (second, second_der) = cert("second.example");
        certs.install(second);
        assert_eq!(
            visit(addr, b"http/1.1", None).await.0.as_ref(),
            Some(&second_der)
        );

        // Let's Encrypt's validation (ALPN acme-tls/1) never gets the real certificate:
        // with no challenge pending the handshake fails.
        assert!(visit(addr, b"acme-tls/1", None).await.0.is_none());
        std::fs::remove_dir_all(&data).unwrap();
    });
}

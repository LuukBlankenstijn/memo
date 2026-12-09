use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use memo_agent::config::{Platform, RegistryConfig};
use memo_agent::https::HttpsRegistry;
use memo_agent::registry::{Registry, RegistryError};
use memo_registry::http::{App, api};
use memo_registry::store::Store;
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const DEVICE: &str = "62GY7IB-6KZM3EF-QSW27AR-TIHUYMC-QIA666O-ZX6QW7X-GNYHWYT-C5CTMAQ";

struct Pki {
    ca: CertifiedIssuer<'static, KeyPair>,
}

impl Pki {
    fn new(name: &str) -> Pki {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, name);
        Pki {
            ca: CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap(),
        }
    }

    fn leaf(&self, names: &[&str]) -> (String, String) {
        let key = KeyPair::generate().unwrap();
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let certificate = CertificateParams::new(names)
            .unwrap()
            .signed_by(&key, &self.ca)
            .unwrap();
        (certificate.pem(), key.serialize_pem())
    }
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn serve(pki: &Pki) -> (u16, tokio::runtime::Runtime) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (cert, key) = pki.leaf(&["localhost"]);
    let mut roots = RootCertStore::empty();
    roots.add(pki.ca.der().clone()).unwrap();
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider())
        .build()
        .unwrap();
    let config = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![CertificateDer::from_pem_slice(cert.as_bytes()).unwrap()],
            PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap(),
        )
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let router = api(Arc::new(App {
        store: Store::in_memory().unwrap(),
        clock: Box::new(|| jiff::Timestamp::now().as_second()),
    }));
    runtime.spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let acceptor = acceptor.clone();
            let service = TowerToHyperService::new(router.clone());
            tokio::spawn(async move {
                if let Ok(stream) = acceptor.accept(stream).await {
                    let _ = Builder::new(TokioExecutor::new())
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                }
            });
        }
    });
    (port, runtime)
}

struct Client {
    dir: TempDir,
    registry: HttpsRegistry,
}

impl Client {
    fn new(port: u16, server_ca: &Pki) -> Client {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        fs::write(path("ca.pem"), server_ca.ca.pem()).unwrap();
        let registry = HttpsRegistry::new(RegistryConfig {
            url: format!("https://localhost:{port}"),
            cert_file: path("cert.pem"),
            key_file: path("key.pem"),
            ca_file: Some(path("ca.pem")),
        });
        Client { dir, registry }
    }

    fn issue(&self, pki: &Pki) {
        let (cert, key) = pki.leaf(&["device"]);
        fs::write(self.file("cert.pem"), cert).unwrap();
        fs::write(self.file("key.pem"), key).unwrap();
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn ids(registry: &HttpsRegistry) -> Vec<String> {
    registry
        .list()
        .unwrap()
        .into_iter()
        .map(|peer| peer.device_id)
        .collect()
}

#[test]
fn the_registry_client_speaks_mutual_tls_and_rereads_its_certificate() {
    let pki = Pki::new("memo test CA");
    let (port, _runtime) = serve(&pki);
    let client = Client::new(port, &pki);

    assert!(
        matches!(client.registry.list(), Err(RegistryError::Unavailable(_))),
        "a missing certificate is a registry failure"
    );

    client.issue(&pki);
    client
        .registry
        .register(DEVICE, Platform::Linux, &["dynamic".to_string()])
        .unwrap();
    assert_eq!(ids(&client.registry), [DEVICE]);

    client.issue(&pki);
    assert_eq!(
        ids(&client.registry),
        [DEVICE],
        "a renewed certificate is picked up"
    );

    client.issue(&Pki::new("someone else"));
    assert!(matches!(
        client.registry.list(),
        Err(RegistryError::Unavailable(_))
    ));

    client.issue(&pki);
    client.registry.delete(DEVICE).unwrap();
    client.registry.delete(DEVICE).unwrap();
    assert!(ids(&client.registry).is_empty());

    let rejected = client
        .registry
        .register("not-an-id", Platform::Linux, &["dynamic".to_string()]);
    assert!(matches!(rejected, Err(RegistryError::Rejected(_))));
}

#[test]
fn the_registry_certificate_must_come_from_the_configured_ca() {
    let pki = Pki::new("memo test CA");
    let (port, _runtime) = serve(&pki);
    let client = Client::new(port, &Pki::new("other CA"));
    client.issue(&pki);
    assert!(matches!(
        client.registry.list(),
        Err(RegistryError::Unavailable(_))
    ));
}

use std::fs;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::tls::{Certificate, Identity};

use crate::config::RegistryConfig;
use crate::registry::{HttpRegistry, Method, Reply, Transport};

const TIMEOUT: Duration = Duration::from_secs(20);

pub struct TlsTransport {
    config: RegistryConfig,
}

pub type HttpsRegistry = HttpRegistry<TlsTransport>;

impl HttpRegistry<TlsTransport> {
    pub fn new(config: RegistryConfig) -> HttpsRegistry {
        HttpRegistry::over(TlsTransport { config })
    }
}

impl TlsTransport {
    fn client(&self) -> Result<Client, String> {
        let read = |path: &std::path::Path| {
            fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
        };
        let mut pem = read(&self.config.cert_file)?;
        pem.push(b'\n');
        pem.extend(read(&self.config.key_file)?);
        let identity = Identity::from_pem(&pem)
            .map_err(|error| format!("invalid certificate or key: {error}"))?;
        let mut builder = Client::builder()
            .timeout(TIMEOUT)
            .https_only(true)
            .identity(identity);
        if let Some(ca_file) = &self.config.ca_file {
            let certificates = Certificate::from_pem_bundle(&read(ca_file)?)
                .map_err(|error| format!("invalid CA bundle: {error}"))?;
            builder = builder.tls_certs_only(certificates);
        }
        builder
            .build()
            .map_err(|error| format!("cannot set up TLS: {error}"))
    }
}

impl Transport for TlsTransport {
    fn send(&self, method: Method, path: &str, body: Option<String>) -> Result<Reply, String> {
        let client = self.client()?;
        let url = format!("{}{path}", self.config.url);
        let mut request = match method {
            Method::Get => client.get(url),
            Method::Put => client.put(url),
            Method::Delete => client.delete(url),
        };
        if let Some(body) = body {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body);
        }
        let response = request.send().map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        let body = response.text().map_err(|error| error.to_string())?;
        Ok(Reply { status, body })
    }
}

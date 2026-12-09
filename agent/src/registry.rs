use std::fs;
use std::time::Duration;

use memo_device_id::valid_device_id;
use reqwest::StatusCode;
use reqwest::blocking::{Client, Response};
use reqwest::tls::{Certificate, Identity};
use serde::{Deserialize, Serialize};

use crate::config::{Platform, RegistryConfig};

const TIMEOUT: Duration = Duration::from_secs(20);
const ADDRESS_SCHEMES: [&str; 7] = ["tcp", "tcp4", "tcp6", "quic", "quic4", "quic6", "relay"];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub device_id: String,
    pub platform: Platform,
    pub addresses: Vec<String>,
}

#[derive(Debug)]
pub enum RegistryError {
    Rejected(String),
    Unavailable(String),
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegistryError::Rejected(detail) => write!(f, "registry rejected the request: {detail}"),
            RegistryError::Unavailable(detail) => write!(f, "registry unavailable: {detail}"),
        }
    }
}

pub trait Registry {
    fn register(
        &self,
        id: &str,
        platform: Platform,
        addresses: &[String],
    ) -> Result<(), RegistryError>;
    fn list(&self) -> Result<Vec<Peer>, RegistryError>;
    fn delete(&self, id: &str) -> Result<(), RegistryError>;
}

pub fn valid_address(address: &str) -> bool {
    address == "dynamic"
        || (address.len() <= 2048
            && address.split_once("://").is_some_and(|(scheme, rest)| {
                ADDRESS_SCHEMES.contains(&scheme)
                    && !rest.is_empty()
                    && !rest.chars().any(char::is_whitespace)
            }))
}

pub fn valid_peer(peer: &Peer) -> bool {
    valid_device_id(&peer.device_id)
        && !peer.addresses.is_empty()
        && peer.addresses.iter().all(|address| valid_address(address))
}

pub struct HttpsRegistry {
    config: RegistryConfig,
}

#[derive(Serialize)]
struct Registration<'a> {
    platform: Platform,
    addresses: &'a [String],
}

#[derive(Deserialize)]
struct DeviceList {
    devices: Vec<serde_json::Value>,
}

impl HttpsRegistry {
    pub fn new(config: RegistryConfig) -> HttpsRegistry {
        HttpsRegistry { config }
    }

    fn client(&self) -> Result<Client, RegistryError> {
        let unavailable = |what: &str, error: &dyn std::fmt::Display| {
            RegistryError::Unavailable(format!("{what}: {error}"))
        };
        let mut pem = fs::read(&self.config.cert_file).map_err(|error| {
            unavailable(
                &format!("cannot read {}", self.config.cert_file.display()),
                &error,
            )
        })?;
        pem.push(b'\n');
        pem.extend(fs::read(&self.config.key_file).map_err(|error| {
            unavailable(
                &format!("cannot read {}", self.config.key_file.display()),
                &error,
            )
        })?);
        let identity = Identity::from_pem(&pem)
            .map_err(|error| unavailable("invalid certificate or key", &error))?;
        let mut builder = Client::builder()
            .timeout(TIMEOUT)
            .https_only(true)
            .identity(identity);
        if let Some(ca_file) = &self.config.ca_file {
            let bundle = fs::read(ca_file).map_err(|error| {
                unavailable(&format!("cannot read {}", ca_file.display()), &error)
            })?;
            let certificates = Certificate::from_pem_bundle(&bundle)
                .map_err(|error| unavailable("invalid CA bundle", &error))?;
            builder = builder.tls_certs_only(certificates);
        }
        builder
            .build()
            .map_err(|error| unavailable("cannot set up TLS", &error))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.config.url)
    }
}

fn send(request: reqwest::Result<Response>) -> Result<Response, RegistryError> {
    let response = request.map_err(|error| RegistryError::Unavailable(error.to_string()))?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().unwrap_or_default();
    let detail = format!("{status}: {body}");
    if status.is_client_error() {
        Err(RegistryError::Rejected(detail))
    } else {
        Err(RegistryError::Unavailable(detail))
    }
}

impl Registry for HttpsRegistry {
    fn register(
        &self,
        id: &str,
        platform: Platform,
        addresses: &[String],
    ) -> Result<(), RegistryError> {
        let client = self.client()?;
        send(
            client
                .put(self.url(&format!("/devices/{id}")))
                .json(&Registration {
                    platform,
                    addresses,
                })
                .send(),
        )
        .map(drop)
    }

    fn list(&self) -> Result<Vec<Peer>, RegistryError> {
        let client = self.client()?;
        let list: DeviceList = send(client.get(self.url("/devices")).send())?
            .json()
            .map_err(|error| RegistryError::Unavailable(format!("invalid device list: {error}")))?;
        Ok(list
            .devices
            .into_iter()
            .filter_map(
                |device| match serde_json::from_value::<Peer>(device.clone()) {
                    Ok(peer) if valid_peer(&peer) => Some(peer),
                    _ => {
                        eprintln!("warning: ignoring invalid registry entry {device}");
                        None
                    }
                },
            )
            .collect())
    }

    fn delete(&self, id: &str) -> Result<(), RegistryError> {
        let client = self.client()?;
        let response = client
            .delete(self.url(&format!("/devices/{id}")))
            .send()
            .map_err(|error| RegistryError::Unavailable(error.to_string()))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(());
        }
        send(Ok(response)).map(drop)
    }
}

use memo_device_id::valid_device_id;
use serde::{Deserialize, Serialize};

use crate::config::Platform;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Put,
    Delete,
}

pub struct Reply {
    pub status: u16,
    pub body: String,
}

pub trait Transport {
    fn send(&self, method: Method, path: &str, body: Option<String>) -> Result<Reply, String>;
}

pub struct HttpRegistry<T> {
    transport: T,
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

impl<T: Transport> HttpRegistry<T> {
    pub fn over(transport: T) -> HttpRegistry<T> {
        HttpRegistry { transport }
    }

    fn reply(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
    ) -> Result<Reply, RegistryError> {
        self.transport
            .send(method, path, body)
            .map_err(RegistryError::Unavailable)
    }

    fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
    ) -> Result<Reply, RegistryError> {
        success(self.reply(method, path, body)?)
    }
}

fn success(reply: Reply) -> Result<Reply, RegistryError> {
    match reply.status {
        200..=299 => Ok(reply),
        400..=499 => Err(RegistryError::Rejected(format!(
            "{}: {}",
            reply.status, reply.body
        ))),
        _ => Err(RegistryError::Unavailable(format!(
            "{}: {}",
            reply.status, reply.body
        ))),
    }
}

impl<T: Transport> Registry for HttpRegistry<T> {
    fn register(
        &self,
        id: &str,
        platform: Platform,
        addresses: &[String],
    ) -> Result<(), RegistryError> {
        let body = serde_json::to_string(&Registration {
            platform,
            addresses,
        })
        .map_err(|error| RegistryError::Unavailable(error.to_string()))?;
        self.call(Method::Put, &format!("/devices/{id}"), Some(body))
            .map(drop)
    }

    fn list(&self) -> Result<Vec<Peer>, RegistryError> {
        let reply = self.call(Method::Get, "/devices", None)?;
        let list: DeviceList = serde_json::from_str(&reply.body)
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
        let reply = self.reply(Method::Delete, &format!("/devices/{id}"), None)?;
        if reply.status == 404 {
            return Ok(());
        }
        success(reply).map(drop)
    }
}

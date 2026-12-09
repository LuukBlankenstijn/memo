use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use reqwest::Method;
use reqwest::blocking::Client;
use serde_json::Value;

use crate::config::{ApiKeySource, SyncthingConfig};

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum SyncthingError {
    Unavailable(String),
    Rejected(u16, String),
}

impl std::fmt::Display for SyncthingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncthingError::Unavailable(detail) => write!(f, "syncthing unavailable: {detail}"),
            SyncthingError::Rejected(status, body) => {
                write!(f, "syncthing answered {status}: {body}")
            }
        }
    }
}

pub struct Syncthing {
    client: Client,
    url: String,
    api_key: String,
}

pub fn read_api_key(source: &ApiKeySource) -> Result<String, String> {
    match source {
        ApiKeySource::Given(key) => Ok(key.clone()),
        ApiKeySource::File(path) => fs::read_to_string(path)
            .map(|key| key.trim().to_string())
            .map_err(|error| format!("cannot read {}: {error}", path.display())),
        ApiKeySource::ConfigXml(candidates) => candidates
            .iter()
            .find_map(|path| {
                fs::read_to_string(path)
                    .ok()
                    .and_then(|xml| api_key_from_xml(&xml))
            })
            .ok_or_else(|| {
                let tried: Vec<String> = candidates
                    .iter()
                    .map(|path: &PathBuf| path.display().to_string())
                    .collect();
                format!("no Syncthing API key found in {}", tried.join(", "))
            }),
    }
}

fn api_key_from_xml(xml: &str) -> Option<String> {
    let gui = &xml[xml.find("<gui")?..];
    let gui = &gui[..gui.find("</gui>")?];
    let start = gui.find("<apikey>")? + "<apikey>".len();
    let end = start + gui[start..].find("</apikey>")?;
    let key = gui[start..end].trim();
    (!key.is_empty()).then(|| key.to_string())
}

impl Syncthing {
    pub fn new(config: &SyncthingConfig) -> Result<Syncthing, String> {
        let builder = Client::builder().timeout(TIMEOUT);
        #[cfg(feature = "desktop")]
        let builder = builder.tls_certs_only([]);
        Ok(Syncthing {
            client: builder
                .build()
                .map_err(|error| format!("cannot set up the Syncthing client: {error:?}"))?,
            url: config.url.clone(),
            api_key: read_api_key(&config.api_key)?,
        })
    }

    fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Option<Value>, SyncthingError> {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.url))
            .header("X-API-Key", &self.api_key);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request
            .send()
            .map_err(|error| SyncthingError::Unavailable(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .map_err(|error| SyncthingError::Unavailable(error.to_string()))?;
        if status.is_server_error() {
            return Err(SyncthingError::Unavailable(format!("{status}: {text}")));
        }
        if !status.is_success() {
            return Err(SyncthingError::Rejected(status.as_u16(), text));
        }
        if text.trim().is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&text).map(Some).map_err(|error| {
            SyncthingError::Unavailable(format!("invalid JSON from {path}: {error}"))
        })
    }

    pub fn get(&self, path: &str) -> Result<Value, SyncthingError> {
        Ok(self.call(Method::GET, path, None)?.unwrap_or(Value::Null))
    }

    pub fn get_optional(&self, path: &str) -> Result<Option<Value>, SyncthingError> {
        match self.call(Method::GET, path, None) {
            Err(SyncthingError::Rejected(404, _)) => Ok(None),
            other => other,
        }
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<(), SyncthingError> {
        self.call(Method::POST, path, Some(body)).map(drop)
    }

    pub fn patch(&self, path: &str, body: &Value) -> Result<(), SyncthingError> {
        self.call(Method::PATCH, path, Some(body)).map(drop)
    }

    pub fn delete(&self, path: &str) -> Result<(), SyncthingError> {
        match self.call(Method::DELETE, path, None) {
            Err(SyncthingError::Rejected(404, _)) => Ok(()),
            other => other.map(drop),
        }
    }

    pub fn my_id(&self) -> Result<String, SyncthingError> {
        self.get("/rest/system/status")?["myID"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| SyncthingError::Unavailable("status without myID".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_comes_from_the_gui_section() {
        let xml = "<configuration><gui enabled=\"true\" tls=\"false\">\n<address>127.0.0.1:8384</address>\n<apikey>abc123</apikey>\n</gui></configuration>";
        assert_eq!(api_key_from_xml(xml).as_deref(), Some("abc123"));
        assert_eq!(api_key_from_xml("<gui><apikey></apikey></gui>"), None);
        assert_eq!(
            api_key_from_xml("<apikey>outside</apikey><gui></gui>"),
            None
        );
    }
}

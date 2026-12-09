use std::path::PathBuf;
use std::sync::Arc;

use memo_agent::config::{
    ApiKeySource, FolderConfig, Membership, Platform, SyncthingConfig, SyncthingOptions,
};
use memo_agent::reconcile::Reconciler;
use memo_agent::registry::{HttpRegistry, Method, Reply, Transport};
use memo_agent::state::StateFile;
use memo_agent::syncthing::Syncthing;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SyncError {
    #[error("{reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SyncError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> SyncError {
        SyncError::Failed {
            reason: error.reason,
        }
    }
}

#[derive(uniffi::Enum)]
pub enum HttpMethod {
    Get,
    Put,
    Delete,
}

#[derive(uniffi::Record)]
pub struct HttpReply {
    pub status: u16,
    pub body: String,
}

#[uniffi::export(with_foreign)]
pub trait RegistryTransport: Send + Sync {
    fn send(
        &self,
        method: HttpMethod,
        path: String,
        body: Option<String>,
    ) -> Result<HttpReply, SyncError>;
}

#[derive(uniffi::Record)]
pub struct SyncSettings {
    pub folder: String,
    pub state_file: String,
    pub syncthing_url: String,
    pub api_key: String,
    pub password_file: Option<String>,
    pub discovery: Option<String>,
    pub relay: Option<String>,
}

struct ForeignTransport(Arc<dyn RegistryTransport>);

impl Transport for ForeignTransport {
    fn send(&self, method: Method, path: &str, body: Option<String>) -> Result<Reply, String> {
        let method = match method {
            Method::Get => HttpMethod::Get,
            Method::Put => HttpMethod::Put,
            Method::Delete => HttpMethod::Delete,
        };
        self.0
            .send(method, path.to_string(), body)
            .map(|reply| Reply {
                status: reply.status,
                body: reply.body,
            })
            .map_err(|error| error.to_string())
    }
}

#[derive(uniffi::Object)]
pub struct SyncAgent {
    membership: Membership,
    syncthing: SyncthingConfig,
    state_file: StateFile,
    registry: HttpRegistry<ForeignTransport>,
}

#[uniffi::export]
impl SyncAgent {
    #[uniffi::constructor]
    pub fn new(settings: SyncSettings, transport: Arc<dyn RegistryTransport>) -> Arc<SyncAgent> {
        let options = SyncthingOptions {
            discovery: settings.discovery,
            relay: settings.relay,
        };
        Arc::new(SyncAgent {
            membership: Membership {
                platform: Platform::Android,
                addresses: vec!["dynamic".to_string()],
                folder: FolderConfig {
                    path: PathBuf::from(settings.folder),
                    encryption_password_file: settings.password_file.map(PathBuf::from),
                    versioning: None,
                },
                syncthing_options: Some(options),
            },
            syncthing: SyncthingConfig {
                url: settings.syncthing_url,
                api_key: ApiKeySource::Given(settings.api_key),
            },
            state_file: StateFile::new(PathBuf::from(settings.state_file)),
            registry: HttpRegistry::over(ForeignTransport(transport)),
        })
    }

    pub fn run_once(&self) -> Result<(), SyncError> {
        let failed = |reason: String| SyncError::Failed { reason };
        let syncthing = Syncthing::new(&self.syncthing).map_err(failed)?;
        Reconciler::new(&self.membership, &self.registry, &self.state_file)
            .run(Some(&syncthing))
            .map_err(|error| failed(error.to_string()))
    }
}

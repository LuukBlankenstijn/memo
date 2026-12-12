use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Linux,
    Android,
    Server,
}

#[derive(Debug)]
pub struct Config {
    pub membership: Membership,
    pub poll_interval: Duration,
    pub state_file: PathBuf,
    pub registry: RegistryConfig,
    pub syncthing: SyncthingConfig,
    pub reminders: bool,
    pub calendar: Option<CalendarConfig>,
}

#[derive(Clone, Debug)]
pub struct CalendarConfig {
    pub url: String,
    pub username: String,
    pub password_file: PathBuf,
    pub time_zone: jiff::tz::TimeZone,
    pub timed_duration: Duration,
    pub workspaces: Option<Vec<String>>,
    pub name_prefix: String,
}

#[derive(Debug)]
pub struct Membership {
    pub platform: Platform,
    pub addresses: Vec<String>,
    pub folder: FolderConfig,
    pub syncthing_options: Option<SyncthingOptions>,
}

#[derive(Clone, Debug)]
pub struct RegistryConfig {
    pub url: String,
    pub cert_file: PathBuf,
    pub key_file: PathBuf,
    pub ca_file: Option<PathBuf>,
}

#[derive(Debug)]
pub struct SyncthingConfig {
    pub url: String,
    pub api_key: ApiKeySource,
}

#[derive(Debug)]
pub enum ApiKeySource {
    File(PathBuf),
    ConfigXml(Vec<PathBuf>),
    Given(String),
}

#[derive(Debug)]
pub struct FolderConfig {
    pub path: PathBuf,
    pub versioning: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncthingOptions {
    pub discovery: Option<String>,
    pub relay: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    platform: Platform,
    poll_interval: Option<String>,
    addresses: Option<Vec<String>>,
    state_file: Option<PathBuf>,
    registry: RawRegistry,
    #[serde(default)]
    syncthing: RawSyncthing,
    #[serde(default)]
    folder: RawFolder,
    syncthing_options: Option<SyncthingOptions>,
    #[serde(default)]
    reminders: RawReminders,
    calendar: Option<RawCalendar>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegistry {
    url: String,
    cert_file: PathBuf,
    key_file: PathBuf,
    ca_file: Option<PathBuf>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSyncthing {
    url: Option<String>,
    api_key_file: Option<PathBuf>,
    config_xml: Option<PathBuf>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFolder {
    path: Option<PathBuf>,
    versioning: Option<toml::Value>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReminders {
    enable: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCalendar {
    url: String,
    username: String,
    password_file: PathBuf,
    time_zone: Option<String>,
    timed_duration: Option<String>,
    workspaces: Option<Vec<String>>,
    name_prefix: Option<String>,
}

pub struct Paths {
    pub home: Option<PathBuf>,
    pub state_home: Option<PathBuf>,
    pub data_home: Option<PathBuf>,
    pub config_home: Option<PathBuf>,
}

impl Paths {
    pub fn from_env() -> Paths {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Paths {
            home: var("HOME"),
            state_home: var("XDG_STATE_HOME"),
            data_home: var("XDG_DATA_HOME"),
            config_home: var("XDG_CONFIG_HOME"),
        }
    }

    fn xdg(&self, explicit: &Option<PathBuf>, fallback: &str) -> Option<PathBuf> {
        explicit
            .clone()
            .or_else(|| self.home.as_ref().map(|home| home.join(fallback)))
    }

    fn state_home(&self) -> Option<PathBuf> {
        self.xdg(&self.state_home, ".local/state")
    }

    fn data_home(&self) -> Option<PathBuf> {
        self.xdg(&self.data_home, ".local/share")
    }

    fn config_home(&self) -> Option<PathBuf> {
        self.xdg(&self.config_home, ".config")
    }
}

pub fn parse_duration(text: &str) -> Result<Duration, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .ok_or_else(|| format!("duration {text:?} needs a unit (s, m or h)"))?;
    let (number, unit) = text.split_at(split);
    let number: u64 = number
        .parse()
        .map_err(|_| format!("invalid duration {text:?}"))?;
    let seconds = match unit {
        "s" => number,
        "m" => number * 60,
        "h" => number * 3600,
        _ => return Err(format!("duration {text:?} needs a unit (s, m or h)")),
    };
    if seconds == 0 {
        return Err("durations must be positive".to_string());
    }
    Ok(Duration::from_secs(seconds))
}

pub fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?']).next().unwrap_or("");
    let host = match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(host, _)| host),
    };
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

impl Config {
    pub fn load(path: &Path, paths: &Paths) -> Result<Config, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        Config::parse(&text, paths)
    }

    pub fn parse(text: &str, paths: &Paths) -> Result<Config, String> {
        let raw: RawConfig = toml::from_str(text).map_err(|error| error.to_string())?;
        let platform = raw.platform;

        let poll_interval = match raw.poll_interval {
            Some(text) => parse_duration(&text)?,
            None if platform == Platform::Server => Duration::from_secs(10),
            None => Duration::from_secs(300),
        };

        let state_file = match raw.state_file {
            Some(path) => path,
            None => paths
                .state_home()
                .ok_or("state_file is not set and there is no XDG_STATE_HOME or HOME")?
                .join("memo/agent.json"),
        };

        let folder_path = match raw.folder.path {
            Some(path) => path,
            None if platform == Platform::Linux => paths
                .data_home()
                .ok_or("folder.path is not set and there is no XDG_DATA_HOME or HOME")?
                .join("memo"),
            None => return Err("folder.path is required on this platform".to_string()),
        };

        if platform != Platform::Server && raw.folder.versioning.is_some() {
            return Err("folder.versioning is only allowed on a server agent".to_string());
        }
        let versioning = match raw.folder.versioning {
            Some(value) => Some(serde_json::to_value(value).map_err(|error| error.to_string())?),
            None if platform == Platform::Server => Some(serde_json::json!({
                "type": "staggered",
                "params": {"maxAge": "31536000"},
            })),
            None => None,
        };

        let reminders = raw.reminders.enable.unwrap_or(platform == Platform::Linux);
        if reminders && platform != Platform::Linux {
            return Err("reminders.enable is only allowed on linux".to_string());
        }

        let calendar = raw
            .calendar
            .map(|calendar| calendar_config(calendar, platform))
            .transpose()?;

        let syncthing_url = raw
            .syncthing
            .url
            .unwrap_or_else(|| "http://127.0.0.1:8384".to_string());
        if !is_loopback_http(&syncthing_url) {
            return Err(format!(
                "syncthing.url {syncthing_url:?} must be an http URL on a loopback address"
            ));
        }
        let api_key = match (raw.syncthing.api_key_file, raw.syncthing.config_xml) {
            (Some(file), _) => ApiKeySource::File(file),
            (None, Some(xml)) => ApiKeySource::ConfigXml(vec![xml]),
            (None, None) => ApiKeySource::ConfigXml(
                [paths.state_home(), paths.config_home()]
                    .into_iter()
                    .flatten()
                    .map(|base| base.join("syncthing/config.xml"))
                    .collect(),
            ),
        };

        if !raw.registry.url.starts_with("https://") {
            return Err("registry.url must be an https URL".to_string());
        }

        Ok(Config {
            membership: Membership {
                platform,
                addresses: raw.addresses.unwrap_or_else(|| vec!["dynamic".to_string()]),
                folder: FolderConfig {
                    path: folder_path,
                    versioning,
                },
                syncthing_options: raw.syncthing_options,
            },
            poll_interval,
            state_file,
            registry: RegistryConfig {
                url: raw.registry.url.trim_end_matches('/').to_string(),
                cert_file: raw.registry.cert_file,
                key_file: raw.registry.key_file,
                ca_file: raw.registry.ca_file,
            },
            syncthing: SyncthingConfig {
                url: syncthing_url.trim_end_matches('/').to_string(),
                api_key,
            },
            reminders,
            calendar,
        })
    }
}

fn calendar_config(raw: RawCalendar, platform: Platform) -> Result<CalendarConfig, String> {
    if platform != Platform::Server {
        return Err("calendar is only allowed on a server agent".to_string());
    }
    if !raw.url.starts_with("https://") && !is_loopback_http(&raw.url) {
        return Err("calendar.url must be an https URL".to_string());
    }
    let zone_name = raw.time_zone.as_deref().unwrap_or("Europe/Amsterdam");
    let time_zone = jiff::tz::TimeZone::get(zone_name)
        .map_err(|error| format!("calendar.time_zone {zone_name:?}: {error}"))?;
    let timed_duration = match raw.timed_duration {
        Some(text) => parse_duration(&text)?,
        None => Duration::from_secs(60),
    };
    Ok(CalendarConfig {
        url: raw.url,
        username: raw.username,
        password_file: raw.password_file,
        time_zone,
        timed_duration,
        workspaces: raw.workspaces,
        name_prefix: raw.name_prefix.unwrap_or_else(|| "memo · ".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> Paths {
        Paths {
            home: Some("/home/u".into()),
            state_home: None,
            data_home: None,
            config_home: None,
        }
    }

    const REGISTRY: &str = "[registry]\nurl = \"https://memo.example.org/\"\ncert_file = \"/c.pem\"\nkey_file = \"/k.pem\"\n";

    #[test]
    fn linux_defaults_follow_xdg() {
        let config = Config::parse(&format!("platform = \"linux\"\n{REGISTRY}"), &paths()).unwrap();
        assert_eq!(config.poll_interval, Duration::from_secs(300));
        assert_eq!(
            config.state_file,
            PathBuf::from("/home/u/.local/state/memo/agent.json")
        );
        assert_eq!(
            config.membership.folder.path,
            PathBuf::from("/home/u/.local/share/memo")
        );
        assert_eq!(config.membership.addresses, ["dynamic"]);
        assert_eq!(config.registry.url, "https://memo.example.org");
        assert!(config.reminders);
        assert!(matches!(
            &config.syncthing.api_key,
            ApiKeySource::ConfigXml(candidates) if candidates == &[
                PathBuf::from("/home/u/.local/state/syncthing/config.xml"),
                PathBuf::from("/home/u/.config/syncthing/config.xml"),
            ]
        ));
    }

    #[test]
    fn server_defaults_poll_fast_and_version() {
        let config = Config::parse(
            &format!("platform = \"server\"\n[folder]\npath = \"/data\"\n{REGISTRY}"),
            &paths(),
        )
        .unwrap();
        assert_eq!(config.poll_interval, Duration::from_secs(10));
        assert_eq!(
            config.membership.folder.versioning.unwrap()["type"],
            "staggered"
        );
        assert!(!config.reminders);
    }

    #[test]
    fn misconfigurations_refuse_to_start() {
        for (text, needle) in [
            (
                "platform = \"linux\"\n[folder]\nversioning = { type = \"simple\" }\n",
                "versioning",
            ),
            (
                "platform = \"server\"\n[folder]\npath = \"/d\"\n[reminders]\nenable = true\n",
                "reminders",
            ),
            (
                "platform = \"linux\"\n[calendar]\nurl = \"https://dav.example.org\"\nusername = \"u\"\npassword_file = \"/p\"\n",
                "calendar",
            ),
            (
                "platform = \"server\"\n[folder]\npath = \"/d\"\n[calendar]\nurl = \"http://dav.example.org\"\nusername = \"u\"\npassword_file = \"/p\"\n",
                "https",
            ),
            (
                "platform = \"server\"\n[folder]\npath = \"/d\"\n[calendar]\nurl = \"https://dav.example.org\"\nusername = \"u\"\npassword_file = \"/p\"\ntime_zone = \"Mars/Olympus\"\n",
                "time_zone",
            ),
            ("platform = \"android\"\n", "folder.path"),
            (
                "platform = \"linux\"\n[syncthing]\nurl = \"http://10.0.0.2:8384\"\n",
                "loopback",
            ),
            ("platform = \"linux\"\npoll_interval = \"5\"\n", "unit"),
            ("platform = \"linux\"\nname = \"x\"\n", "unknown field"),
        ] {
            let error = Config::parse(&format!("{text}{REGISTRY}"), &paths()).unwrap_err();
            assert!(error.contains(needle), "{text}: {error}");
        }
        let error = Config::parse(
            "platform = \"linux\"\n[registry]\nurl = \"http://memo\"\ncert_file = \"/c\"\nkey_file = \"/k\"\n",
            &paths(),
        )
        .unwrap_err();
        assert!(error.contains("https"), "{error}");
    }

    #[test]
    fn loopback_detection() {
        for url in [
            "http://127.0.0.1:8384",
            "http://localhost:8384/",
            "http://[::1]:8384",
        ] {
            assert!(is_loopback_http(url), "{url}");
        }
        for url in [
            "http://10.1.2.3:8384",
            "http://example.org",
            "http://127.0.0.1.example.org",
            "https://127.0.0.1:8384",
        ] {
            assert!(!is_loopback_http(url), "{url}");
        }
    }
}

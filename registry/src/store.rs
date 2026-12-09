use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub const EXPIRY_SECONDS: i64 = 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Linux,
    Android,
    Server,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub platform: Platform,
    pub addresses: Vec<String>,
    pub last_seen: i64,
}

pub struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Store> {
        Store::init(Connection::open(path)?)
    }

    pub fn in_memory() -> rusqlite::Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(connection: Connection) -> rusqlite::Result<Store> {
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS devices (
                 id TEXT PRIMARY KEY,
                 platform TEXT NOT NULL,
                 addresses TEXT NOT NULL,
                 last_seen INTEGER NOT NULL
             );",
        )?;
        Ok(Store {
            connection: Mutex::new(connection),
        })
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn register(
        &self,
        id: &str,
        platform: Platform,
        addresses: Vec<String>,
        now: i64,
    ) -> rusqlite::Result<(Device, bool)> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let previous: Option<i64> = transaction
            .query_row("SELECT last_seen FROM devices WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        let created = previous.is_none_or(|last_seen| expired(last_seen, now));
        transaction.execute(
            "INSERT OR REPLACE INTO devices (id, platform, addresses, last_seen) VALUES (?1, ?2, ?3, ?4)",
            params![id, platform_name(platform), encode(&addresses), now],
        )?;
        transaction.commit()?;
        Ok((
            Device {
                id: id.to_string(),
                platform,
                addresses,
                last_seen: now,
            },
            created,
        ))
    }

    pub fn list(&self, now: i64) -> rusqlite::Result<Vec<Device>> {
        let connection = self.connection();
        let mut statement = connection.prepare(
            "SELECT id, platform, addresses, last_seen FROM devices WHERE last_seen > ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([now - EXPIRY_SECONDS], |row| {
            Ok(Device {
                id: row.get(0)?,
                platform: parse_platform(&row.get::<_, String>(1)?)?,
                addresses: decode(&row.get::<_, String>(2)?),
                last_seen: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn delete(&self, id: &str, now: i64) -> rusqlite::Result<bool> {
        let removed = self.connection().execute(
            "DELETE FROM devices WHERE id = ?1 AND last_seen > ?2",
            params![id, now - EXPIRY_SECONDS],
        )?;
        Ok(removed > 0)
    }

    pub fn purge(&self, now: i64) -> rusqlite::Result<usize> {
        self.connection().execute(
            "DELETE FROM devices WHERE last_seen <= ?1",
            [now - EXPIRY_SECONDS],
        )
    }

    pub fn healthy(&self) -> bool {
        self.connection()
            .query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            .is_ok()
    }
}

fn expired(last_seen: i64, now: i64) -> bool {
    last_seen <= now - EXPIRY_SECONDS
}

fn platform_name(platform: Platform) -> &'static str {
    match platform {
        Platform::Linux => "linux",
        Platform::Android => "android",
        Platform::Server => "server",
    }
}

fn parse_platform(name: &str) -> rusqlite::Result<Platform> {
    match name {
        "linux" => Ok(Platform::Linux),
        "android" => Ok(Platform::Android),
        "server" => Ok(Platform::Server),
        _ => Err(rusqlite::Error::InvalidColumnType(
            1,
            name.to_string(),
            rusqlite::types::Type::Text,
        )),
    }
}

fn encode(addresses: &[String]) -> String {
    serde_json::to_string(addresses).expect("a list of strings always serializes")
}

fn decode(addresses: &str) -> Vec<String> {
    serde_json::from_str(addresses).unwrap_or_default()
}

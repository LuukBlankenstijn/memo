use jiff::ZonedDateTime;
use jiff::civil::Time;
use serde::Deserialize;

pub trait Environment: Send + Sync {
    fn now(&self) -> ZonedDateTime;
    fn new_id(&self) -> String;
}

pub struct SystemEnvironment;

impl Environment for SystemEnvironment {
    fn now(&self) -> ZonedDateTime {
        ZonedDateTime::now()
    }

    fn new_id(&self) -> String {
        ulid::Ulid::generate().to_string()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub reminder_time: Time,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            reminder_time: Time::constant(9, 0, 0, 0),
        }
    }
}

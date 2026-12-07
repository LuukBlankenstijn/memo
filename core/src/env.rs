use jiff::ZonedDateTime;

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

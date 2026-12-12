#[cfg(feature = "desktop")]
pub mod caldav;
#[cfg(feature = "desktop")]
pub mod calendar;
pub mod config;
#[cfg(feature = "desktop")]
pub mod https;
#[cfg(feature = "desktop")]
mod icalendar;
pub mod reconcile;
pub mod registry;
#[cfg(feature = "desktop")]
pub mod reminders;
pub mod state;
pub mod syncthing;

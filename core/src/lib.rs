#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

mod api;
mod calendar;
mod env;
mod error;
pub mod folders;
mod frontmatter;
mod item;
mod markdown;
#[cfg(feature = "math")]
pub mod math;
mod mute;
mod rank;
pub mod schema;
mod search;
mod settings;
mod store;
pub mod views;
mod watch;

pub use api::{ErrorBody, ErrorReply, Reply, Request, Response};
pub use calendar::{DueStatus, SnoozeOption};
pub use env::{Environment, SystemEnvironment};
pub use error::{Error, ErrorCode, Result};
pub use item::{Kind, Priority};
pub use markdown::{Block, Check, Checklist, Inline, ListItem};
pub use mute::Day;
pub use search::{Field, Hit, SearchResults, Segment};
pub use store::Store;
pub use watch::{Changes, Watch};

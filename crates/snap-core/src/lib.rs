//! View-once photos over Matrix. No interface and no platform code, so all of it can be tested
//! against a real server from the command line.
//!
//! [`SignIn`] turns a server address into an [`Account`]. An [`Account`] keeps itself in sync,
//! sends photos from an outbox that survives restarts, and lets each received photo be opened
//! exactly once.

// The SDK's networking types nest deeply.
#![recursion_limit = "256"]

mod account;
mod error;
mod event;
mod files;
mod inbox;
mod journal;
mod notify;
mod outbox;
mod people;
mod sign_in;
mod store;
mod sync;

pub use account::{Account, Connection, Recovery, State};
pub use error::Error;
pub use event::PhotoEventContent;
pub use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
pub use notify::{Notice, read_push};
pub use people::{Activity, ActivityKind, Friend, Invite, Person, Waiting};
pub use sign_in::{App, Browser, Provider, ServerInfo, SignIn};
pub use store::Vault;

pub type Result<T, E = Error> = std::result::Result<T, E>;

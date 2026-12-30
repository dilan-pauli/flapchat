use matrix_sdk::ruma::{
    events::{macros::EventContent, room::EncryptedFile},
    serde::JsonObject,
};
use serde::{Deserialize, Serialize};

/// A view-once photo.
///
/// Deliberately not an ordinary image message: other apps would show it, save it and let it be
/// opened again. The photo is unreadable without the key inside `file`, and deleting this event
/// from the server deletes that key.
#[derive(Clone, Debug, Serialize, Deserialize, EventContent)]
#[ruma_event(type = "viewonce.photo.v1", kind = MessageLike)]
pub struct PhotoEventContent {
    pub file: EncryptedFile,
    /// How long the photo stays on screen.
    pub seconds: u32,
    /// Room for later versions to add to, without older ones losing it.
    #[serde(flatten)]
    pub extra: JsonObject,
}

impl PhotoEventContent {
    pub const TYPE: &str = "viewonce.photo.v1";
}

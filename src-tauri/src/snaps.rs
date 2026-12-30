//! Snaps held in memory, ready to show. Decrypted photos are never written to disk.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use serde::Serialize;

/// Enough for a burst, small enough that a phone never notices (about 0.5 MB each).
const MAX_HELD: usize = 20;

struct Held {
    summary: Summary,
    jpeg: Arc<[u8]>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub from: String,
    pub seconds: u32,
    pub opened: bool,
}

#[derive(Default)]
pub struct Snaps(Mutex<VecDeque<Held>>);

impl Snaps {
    pub fn add(&self, summary: Summary, jpeg: Vec<u8>) {
        let mut held = self.0.lock().unwrap();
        held.push_front(Held {
            summary,
            jpeg: jpeg.into(),
        });
        held.truncate(MAX_HELD);
    }

    /// Newest first.
    pub fn unopened(&self) -> Vec<Summary> {
        let held = self.0.lock().unwrap();
        held.iter()
            .filter(|h| !h.summary.opened)
            .map(|h| h.summary.clone())
            .collect()
    }

    pub fn photo(&self, id: &str) -> Option<Arc<[u8]>> {
        let held = self.0.lock().unwrap();
        held.iter()
            .find(|h| h.summary.id == id)
            .map(|h| h.jpeg.clone())
    }

    /// Records that a snap has been opened. Returns false if it already was, or is gone.
    pub fn reveal(&self, id: &str) -> bool {
        let mut held = self.0.lock().unwrap();
        held.iter_mut()
            .find(|h| h.summary.id == id && !h.summary.opened)
            .is_some_and(|h| {
                h.summary.opened = true;
                true
            })
    }

    pub fn burn(&self, id: &str) {
        self.0.lock().unwrap().retain(|h| h.summary.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(id: &str) -> Summary {
        Summary {
            id: id.into(),
            from: "me".into(),
            seconds: 5,
            opened: false,
        }
    }

    #[test]
    fn a_snap_opens_once() {
        let snaps = Snaps::default();
        snaps.add(snap("a"), vec![1, 2, 3]);

        assert!(snaps.reveal("a"));
        assert!(!snaps.reveal("a"));
        assert!(snaps.unopened().is_empty());
        // Still readable while it's on screen, gone afterwards.
        assert_eq!(snaps.photo("a").as_deref(), Some(&[1, 2, 3][..]));
        snaps.burn("a");
        assert!(snaps.photo("a").is_none());
    }

    #[test]
    fn newest_first_and_bounded() {
        let snaps = Snaps::default();
        for i in 0..MAX_HELD + 5 {
            snaps.add(snap(&i.to_string()), vec![]);
        }
        let ids: Vec<_> = snaps.unopened().into_iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), MAX_HELD);
        assert_eq!(ids[0], (MAX_HELD + 4).to_string());
    }
}

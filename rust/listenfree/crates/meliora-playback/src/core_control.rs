//! Process-independent control contract. A remote request is evaluated on the
//! playback pump, in the same ordered command stream as normal UI commands.
//! No remote thread may check an index and later use it against a changed queue.
use crate::{events::PlaybackCommand, queue::QueueItemData, thread::PlaybackState};
use meliora_settings::playback::PlaybackMode;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, SyncSender},
};

static REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct CoreRequest {
    id: u64,
    pub(crate) expected_revision: Option<u64>,
    pub(crate) expected_track: Option<u64>,
    pub(crate) command: Option<Box<PlaybackCommand>>,
    reply: SyncSender<CoreReply>,
}
impl PartialEq for CoreRequest {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl CoreRequest {
    pub fn new(
        expected_revision: Option<u64>,
        expected_track: Option<u64>,
        command: Option<PlaybackCommand>,
    ) -> (Self, Receiver<CoreReply>) {
        let (reply, receiver) = mpsc::sync_channel(1);
        (
            Self {
                id: REQUEST_ID.fetch_add(1, Ordering::Relaxed),
                expected_revision,
                expected_track,
                command: command.map(Box::new),
                reply,
            },
            receiver,
        )
    }
    pub(crate) fn finish(self, reply: CoreReply) {
        // Never block audio playback if the client has disconnected or timed out.
        let _ = self.reply.try_send(reply);
    }
}
#[derive(Debug, Clone)]
pub struct CoreReply {
    pub accepted: bool,
    pub queue_revision: u64,
    pub queue: Arc<Vec<QueueItemData>>,
    pub position: Option<usize>,
    pub current_uid: Option<u64>,
    pub current_path: Option<PathBuf>,
    pub playback_state: PlaybackState,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f64,
    pub mode: PlaybackMode,
    pub mixing: bool,
}

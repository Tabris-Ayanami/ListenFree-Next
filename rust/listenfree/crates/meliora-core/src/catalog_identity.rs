//! Persistable, strictly bounded provider identifiers; never media URLs,
//! cookies, credentials, request headers, or a playback grant.
use serde::{Deserialize, Serialize};

pub fn qq_mid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
        && value.bytes().any(|b| b != b'0')
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QqTrackMetadata {
    pub song_id: u64,
    pub media_mid: String,
    // Original QQ catalog file.size fields, in bytes, never URLs.
    // Fixed order: 128k, 320k, FLAC, FLAC 24 bit.
    pub quality_sizes: [u64; 4],
}
impl QqTrackMetadata {
    pub fn valid(&self) -> bool {
        self.song_id > 0
            && self.song_id < (1u64 << 53)
            && qq_mid(&self.media_mid)
            && self.quality_sizes.iter().all(|v| *v <= 1 << 40)
    }
    pub fn parse_json(value: &str) -> Option<Self> {
        if value.len() > 512 {
            return None;
        }
        let context: Self = serde_json::from_str(value).ok()?;
        context.valid().then_some(context)
    }
}

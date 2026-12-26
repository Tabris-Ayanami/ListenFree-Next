//! Small, UI-independent reducer for the notification-area tooltip and
//! transport command. Album art, PCM and position updates never enter it.
use crate::{events::{PlaybackCommand, PlaybackEvent}, thread::PlaybackState};

pub(crate) struct TrayState {
    has_track: bool,
    title: String,
    artist: String,
    state: PlaybackState,
}
impl Default for TrayState {
    fn default() -> Self {
        Self { has_track: false, title: String::new(), artist: String::new(), state: PlaybackState::Stopped }
    }
}
impl TrayState {
    /// True only if the presentation strings may actually have changed.
    pub(crate) fn ingest(&mut self, event: &PlaybackEvent) -> bool {
        match event {
            PlaybackEvent::SongChanged(_) => {
                let changed = !self.title.is_empty() || !self.artist.is_empty();
                self.has_track = true;
                self.title.clear();
                self.artist.clear();
                changed
            }
            PlaybackEvent::MetadataUpdate(meta) if self.has_track => {
                let title = meta.name.as_deref().unwrap_or_default();
                let artist = meta.artist.as_deref().unwrap_or_default();
                if title == self.title && artist == self.artist { return false; }
                self.title.clear(); self.title.push_str(title);
                self.artist.clear(); self.artist.push_str(artist);
                true
            }
            PlaybackEvent::StateChanged(state) => {
                self.state = *state;
                if *state == PlaybackState::Stopped {
                    let changed = !self.title.is_empty() || !self.artist.is_empty();
                    self.has_track = false;
                    self.title.clear();
                    self.artist.clear();
                    return changed;
                }
                false
            }
            _ => false,
        }
    }
    pub(crate) fn tooltip(&self, app_name: &str) -> String {
        match (self.title.is_empty(), self.artist.is_empty()) {
            (false, false) => format!("{} — {}", self.title, self.artist),
            (false, true) => self.title.clone(),
            (true, false) => self.artist.clone(),
            (true, true) => app_name.to_owned(),
        }
    }
    pub(crate) fn toggle_play(&self) -> PlaybackCommand {
        if self.state == PlaybackState::Playing { PlaybackCommand::Pause } else { PlaybackCommand::Play }
    }
}

/// Unload only when the independent icon owns the reopen route and no
/// original interface-dependent feature or pending prompt would be lost.
pub fn can_unload_interface(core_tray: bool, global_keys: bool, desktop_lyrics: bool,
    secondary_window: bool, pending: bool) -> bool {
    core_tray && !global_keys && !desktop_lyrics && !secondary_window && !pending
}

/// Preserve the original Windows 127 UTF-16 unit limit without splitting a
/// surrogate pair. Shared by the GUI fallback and independent icon.
pub fn write_tray_tip(buf: &mut [u16; 128], text: &str) {
    let mut count = 0;
    for unit in text.encode_utf16().take(127) {
        if count + 1 == 127 && (0xD800..=0xDBFF).contains(&unit) { break; }
        buf[count] = unit;
        count += 1;
    }
    buf[count] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_core::media::metadata::Metadata;
    use std::path::PathBuf;
    #[test]
    fn only_current_track_changes_the_tooltip_and_transport() {
        let mut state = TrayState::default();
        let meta = || PlaybackEvent::MetadataUpdate(Box::new(Metadata {
            name: Some("Diagnostic A".into()), artist: Some("Fixture".into()), ..Default::default()
        }));
        assert!(!state.ingest(&meta()));
        assert_eq!(state.tooltip("ListenFree Next"), "ListenFree Next");
        state.ingest(&PlaybackEvent::SongChanged(PathBuf::from("diagnostic.wav")));
        assert!(state.ingest(&meta()));
        assert_eq!(state.tooltip("ListenFree Next"), "Diagnostic A — Fixture");
        assert!(!state.ingest(&meta()));
        assert!(!state.ingest(&PlaybackEvent::StateChanged(PlaybackState::Playing)));
        assert!(matches!(state.toggle_play(), PlaybackCommand::Pause));
        assert!(state.ingest(&PlaybackEvent::SongChanged(PathBuf::from("next.wav"))));
        assert_eq!(state.tooltip("ListenFree Next"), "ListenFree Next");
        state.ingest(&meta());
        assert!(state.ingest(&PlaybackEvent::StateChanged(PlaybackState::Stopped)));
        assert!(!state.ingest(&meta()));
        assert!(matches!(state.toggle_play(), PlaybackCommand::Play));
    }
    #[test]
    fn unload_preserves_original_interactive_services() {
        assert!(can_unload_interface(true, false, false, false, false));
        assert!(!can_unload_interface(false, false, false, false, false));
        assert!(!can_unload_interface(true, true, false, false, false));
        assert!(!can_unload_interface(true, false, true, false, false));
        assert!(!can_unload_interface(true, false, false, true, false));
        assert!(!can_unload_interface(true, false, false, false, true));
    }
    #[test]
    fn original_utf16_boundary_and_clear() {
        let mut b = [0u16;128];
        write_tray_tip(&mut b, &format!("{}🧪", "A".repeat(126)));
        assert_eq!(b[126],0);
        assert_eq!(b[127],0);
        write_tray_tip(&mut b, &format!("{}🧪", "A".repeat(125)));
        assert!(b[125] >= 0xD800 && b[125] <= 0xDBFF);
        assert!(b[126] >= 0xDC00 && b[126] <= 0xDFFF);
        write_tray_tip(&mut b, "A");
        assert_eq!(b[1],0); // original NUL-terminated contract
    }
}

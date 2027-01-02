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

}

// Native menu selections and middle-click dispatch directly to the audio
// command queue; no tooltip lock, cached playing flag, IPC or GUI required.
pub(crate) const TRAY_PLAY_PAUSE:usize=1001;
pub(crate) const TRAY_PREVIOUS:usize=1002;
pub(crate) const TRAY_NEXT:usize=1003;
pub(crate) fn tray_transport_command(id:usize)->Option<PlaybackCommand>{
    match id{
        TRAY_PLAY_PAUSE=>Some(PlaybackCommand::TogglePlayPause),
        TRAY_PREVIOUS=>Some(PlaybackCommand::Previous),
        TRAY_NEXT=>Some(PlaybackCommand::Next),
        _=>None,
    }
}

/// Unload only when the independent icon owns the reopen route and no
/// original interface-dependent feature or pending prompt would be lost.
pub fn can_unload_interface(core_tray: bool, global_keys: bool, desktop_lyrics: bool,
    secondary_window: bool, pending: bool) -> bool {
    core_tray && !global_keys && !desktop_lyrics && !secondary_window && !pending
}

/// Original platform_settings.cpp glyph, generated only on preference change.
pub fn styled_tray_icon_resource(style: meliora_settings::interface::TrayIconStyle) -> Option<Vec<u8>> {
    use meliora_settings::interface::TrayIconStyle::*;
    let (outer, inner) = match style {
        Auto => return None,
        Light => ([255,255,255], [0x30,0x34,0x3b]),
        Dark => ([0x30,0x34,0x3b], [255,255,255]),
    };
    // 32×32 icon DIB (bottom-up BGRA, height includes 1-bit AND mask).
    // 4×4 subpixel coverage reproduces the original antialiased circle
    // and triangle without a second asset or a renderer in the core.
    let mut dib = vec![0u8; 40+32*32*4+32*4];
    dib[0..4].copy_from_slice(&40u32.to_le_bytes());
    dib[4..8].copy_from_slice(&32i32.to_le_bytes());
    dib[8..12].copy_from_slice(&64i32.to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&32u16.to_le_bytes());
    for row in 0..32 {
        let y = 31-row;
        for x in 0..32 {
            let mut count=0u16;
            let mut rgb=[0u16;3];
            for dy in 0..4 {
                for dx in 0..4 {
                    let sx=x as f32+(dx as f32+0.5)/4.;
                    let sy=y as f32+(dy as f32+0.5)/4.;
                    if (sx-16.).powi(2)+(sy-16.).powi(2)>14.*14. {continue;}
                    let inside=sx>=13. && sx<=24. && (sy-16.).abs()<=(24.-sx)*7./11.;
                    let color=if inside {inner} else {outer};
                    for i in 0..3 {rgb[i]+=color[i] as u16;}
                    count+=1;
                }
            }
            let i=40+(row*32+x)*4;
            if count>0 {
                dib[i]=(rgb[2]/count) as u8;
                dib[i+1]=(rgb[1]/count) as u8;
                dib[i+2]=(rgb[0]/count) as u8;
                dib[i+3]=((count*255+8)/16) as u8;
            } else {
                dib[40+32*32*4+row*4+x/8] |= 0x80>>(x%8);
            }
        }
    }
    Some(dib)
}

/// The close decision must use both the preference and a confirmed icon.
/// A stored hide preference alone cannot strand the last visible window.
pub fn effective_close_to_tray(enabled: bool, registered: bool, preferred: bool) -> bool {
    enabled && registered && preferred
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
        assert!(matches!(tray_transport_command(TRAY_PLAY_PAUSE).unwrap(), PlaybackCommand::TogglePlayPause));
        assert!(state.ingest(&PlaybackEvent::SongChanged(PathBuf::from("next.wav"))));
        assert_eq!(state.tooltip("ListenFree Next"), "ListenFree Next");
        state.ingest(&meta());
        assert!(state.ingest(&PlaybackEvent::StateChanged(PlaybackState::Stopped)));
        assert!(!state.ingest(&meta()));
        assert!(matches!(tray_transport_command(TRAY_PLAY_PAUSE).unwrap(), PlaybackCommand::TogglePlayPause));
    }
    #[test]
    fn native_menu_dispatch_preserves_every_transport_intent() {
        use PlaybackCommand::*;
        let (sender,mut receiver)=tokio::sync::mpsc::unbounded_channel();
        for id in [TRAY_PLAY_PAUSE,TRAY_PLAY_PAUSE,TRAY_PREVIOUS,TRAY_NEXT]{
            sender.send(tray_transport_command(id).unwrap()).unwrap();
        }
        assert!(matches!(receiver.try_recv(),Ok(TogglePlayPause)));
        assert!(matches!(receiver.try_recv(),Ok(TogglePlayPause)));
        assert!(matches!(receiver.try_recv(),Ok(Previous)));
        assert!(matches!(receiver.try_recv(),Ok(Next)));
        assert!(receiver.try_recv().is_err());
        assert!(tray_transport_command(1004).is_none());
        assert!(tray_transport_command(1005).is_none());
        assert!(tray_transport_command(0).is_none());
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
    fn tray_preferences_never_hide_without_confirmed_shell() {
        assert!(effective_close_to_tray(true,true,true));
        assert!(!effective_close_to_tray(false,true,true));
        assert!(!effective_close_to_tray(true,false,true));
        assert!(!effective_close_to_tray(true,true,false));
        use meliora_settings::interface::TrayIconStyle::*;
        assert!(styled_tray_icon_resource(Auto).is_none());
        let light=styled_tray_icon_resource(Light).unwrap();
        let dark=styled_tray_icon_resource(Dark).unwrap();
        let pixel=|x:usize,y:usize|40+((31-y)*32+x)*4;
        assert_eq!(&light[pixel(0,0)..pixel(0,0)+4], &[0,0,0,0]);
        assert_eq!(&light[pixel(8,16)..pixel(8,16)+4], &[255,255,255,255]);
        assert_eq!(&light[pixel(18,16)..pixel(18,16)+4], &[0x3b,0x34,0x30,255]);
        assert_eq!(&dark[pixel(18,16)..pixel(18,16)+4], &[255,255,255,255]);
        assert!(light[40..40+4096].chunks_exact(4).any(|p| p[3]>0 && p[3]<255));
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

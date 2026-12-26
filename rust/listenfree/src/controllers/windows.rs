//! Embedded GUI adapter for the shared native SMTC backend.
use super::PlaybackController;
use async_trait::async_trait;
use meliora_core::media::metadata::Metadata;
use meliora_playback::{
    events::{PlaybackCommand, RepeatState},
    thread::PlaybackState,
    windows_media::WindowsMediaController,
};
use raw_window_handle::RawWindowHandle;
use std::{ffi::c_void, path::Path};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Foundation::HWND;
pub struct WindowsController(WindowsMediaController);
impl WindowsController {
    pub fn init(
        cmd_tx: UnboundedSender<PlaybackCommand>,
        handle: Option<RawWindowHandle>,
    ) -> anyhow::Result<Box<dyn PlaybackController>> {
        let Some(RawWindowHandle::Win32(handle)) = handle else {
            anyhow::bail!("non-Win32 window handle during SMTC initialization");
        };
        let hwnd = HWND(handle.hwnd.get() as *mut c_void);
        Ok(Box::new(Self(WindowsMediaController::create(
            cmd_tx, hwnd,
        )?)))
    }
}
#[async_trait]
impl PlaybackController for WindowsController {
    async fn position_changed(&mut self, v: u64) -> anyhow::Result<()> {
        self.0.position_changed(v).await
    }
    async fn duration_changed(&mut self, v: u64) -> anyhow::Result<()> {
        self.0.duration_changed(v).await
    }
    async fn volume_changed(&mut self, v: f64) -> anyhow::Result<()> {
        self.0.volume_changed(v).await
    }
    async fn metadata_changed(&mut self, v: &Metadata) -> anyhow::Result<()> {
        self.0.metadata_changed(v).await
    }
    async fn album_art_changed(&mut self, v: &[u8]) -> anyhow::Result<()> {
        self.0.album_art_changed(v).await
    }
    async fn repeat_state_changed(&mut self, v: RepeatState) -> anyhow::Result<()> {
        self.0.repeat_state_changed(v).await
    }
    async fn playback_state_changed(&mut self, v: PlaybackState) -> anyhow::Result<()> {
        self.0.playback_state_changed(v).await
    }
    async fn shuffle_state_changed(&mut self, v: bool) -> anyhow::Result<()> {
        self.0.shuffle_state_changed(v).await
    }
    async fn new_file(&mut self, v: &Path) -> anyhow::Result<()> {
        self.0.new_file(v).await
    }
}

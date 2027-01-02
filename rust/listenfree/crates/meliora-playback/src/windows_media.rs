use std::{path::Path, time::Duration};

use tokio::sync::mpsc::{UnboundedSender, WeakUnboundedSender};
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode, MediaPlaybackStatus,
        MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsDisplayUpdater, SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    core::HSTRING,
};

use crate::{
    events::{PlaybackCommand, RepeatState},
    thread::PlaybackState,
};
use meliora_core::media::metadata::Metadata;

#[derive(Clone)]
struct WeakCommand(WeakUnboundedSender<PlaybackCommand>);
impl WeakCommand {
    fn send(&self, command: PlaybackCommand) {
        if let Some(tx) = self.0.upgrade() {
            let _ = tx.send(command);
        }
    }
}

pub struct WindowsMediaController {
    controls: SystemMediaTransportControls,
    display: SystemMediaTransportControlsDisplayUpdater,
    timeline: SystemMediaTransportControlsTimelineProperties,
    cmd_tx: WeakCommand,
    duration_seconds: u64,
    artwork_present: bool,
    /// Reuse one static, capped backing stream rather than retaining a new
    /// large WinRT image chain per song. Writers detach after each overwrite.
    album_art_stream: Option<InMemoryRandomAccessStream>,
}

impl WindowsMediaController {
    /// 注册 SMTC 的按钮、跳转定位、随机与循环请求处理器。
    pub fn connect_events(&mut self) -> anyhow::Result<()> {
        self.controls.SetIsEnabled(true)?;
        self.controls.SetIsNextEnabled(true)?;
        self.controls.SetIsPreviousEnabled(true)?;
        self.controls.SetIsPlayEnabled(true)?;
        self.controls.SetIsPauseEnabled(true)?;
        self.controls.SetIsStopEnabled(true)?;

        let cmd_tx = self.cmd_tx.clone();
        self.controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            // 事件负载或 getter 失败时跳过这次按钮事件，而不是让 SMTC 任务 panic
            // （那会让 SMTC 永久失效）。
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let Ok(event) = args.Button() else {
                return Ok(());
            };

            match event {
                SystemMediaTransportControlsButton::Play => {
                    let _ = cmd_tx.send(PlaybackCommand::Play);
                }
                SystemMediaTransportControlsButton::Pause => {
                    let _ = cmd_tx.send(PlaybackCommand::Pause);
                }
                SystemMediaTransportControlsButton::Next => {
                    let _ = cmd_tx.send(PlaybackCommand::Next);
                }
                SystemMediaTransportControlsButton::Previous => {
                    let _ = cmd_tx.send(PlaybackCommand::Previous);
                }
                SystemMediaTransportControlsButton::Stop => {
                    let _ = cmd_tx.send(PlaybackCommand::Stop);
                }
                _ => (),
            }

            Ok(())
        }))?;

        let cmd_tx = self.cmd_tx.clone();
        self.controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, args| {
                // 负载/getter 失败时跳过这次跳转定位事件
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                let Ok(position) = args.RequestedPlaybackPosition() else {
                    return Ok(());
                };

                // TimeSpan 以 100ns 为最小单位计量. Unknown/live timeline
                // has seek bounds of zero; ignore a negative/invalid request.
                if position.Duration >= 0 {
                    cmd_tx.send(PlaybackCommand::Seek(position.Duration as f64 / 10_000_000.0));
                }

                Ok(())
            }))?;

        let cmd_tx = self.cmd_tx.clone();
        self.controls
            .ShuffleEnabledChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                ShuffleEnabledChangeRequestedEventArgs,
            >::new(move |_, args| {
                // 负载/getter 失败时跳过这次随机播放事件
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                let Ok(shuffle) = args.RequestedShuffleEnabled() else {
                    return Ok(());
                };
                let _ = cmd_tx.send(PlaybackCommand::SetShuffle(shuffle));

                Ok(())
            }))?;

        let cmd_tx = self.cmd_tx.clone();
        self.controls
            .AutoRepeatModeChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                AutoRepeatModeChangeRequestedEventArgs,
            >::new(move |_, args| {
                // 负载/getter 失败时跳过这次循环模式事件
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                let Ok(mode) = args.RequestedAutoRepeatMode() else {
                    return Ok(());
                };

                let _ = cmd_tx.send(PlaybackCommand::SetRepeat(match mode {
                    MediaPlaybackAutoRepeatMode::List => RepeatState::Repeating,
                    MediaPlaybackAutoRepeatMode::Track => RepeatState::RepeatingOne,
                    _ => RepeatState::NotRepeating,
                }));

                Ok(())
            }))?;

        Ok(())
    }
}

impl WindowsMediaController {
    pub fn create(cmd_tx: UnboundedSender<PlaybackCommand>, hwnd: HWND) -> anyhow::Result<Self> {
        let interop: ISystemMediaTransportControlsInterop = windows::core::factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()?;
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
        let display = controls.DisplayUpdater()?;
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;

        let mut controller = Self {
            controls,
            display,
            timeline,
            cmd_tx: WeakCommand(cmd_tx.downgrade()),
            album_art_stream: None,
            duration_seconds: 0,
            artwork_present: false,
        };

        controller.connect_events()?;

        Ok(controller)
    }
}

impl WindowsMediaController {
    pub async fn position_changed(&mut self, new_position: u64) -> anyhow::Result<()> {
        self.timeline_changed(self.duration_seconds, new_position).await
    }
    pub async fn duration_changed(&mut self, new_duration: u64) -> anyhow::Result<()> {
        self.timeline_changed(new_duration, 0).await
    }
    /// Publish one coherent timeline, rather than announcing a zero position
    /// separately when duration changes. Unknown/live duration is not seekable.
    pub async fn timeline_changed(&mut self, duration: u64, position: u64) -> anyhow::Result<()> {
        self.duration_seconds = duration;
        let zero = Duration::ZERO.into();
        let end = Duration::from_secs(duration).into();
        self.timeline.SetStartTime(zero)?;
        self.timeline.SetMinSeekTime(zero)?;
        self.timeline.SetMaxSeekTime(end)?;
        self.timeline.SetEndTime(end)?;
        self.timeline.SetPosition(Duration::from_secs(position.min(duration)).into())?;
        self.controls.UpdateTimelineProperties(&self.timeline)?;
        Ok(())
    }

    pub async fn volume_changed(&mut self, _new_volume: f64) -> anyhow::Result<()> {
        Ok(())
    }

    pub async fn metadata_changed(&mut self, metadata: &Metadata) -> anyhow::Result<()> {
        // 整次更新只取一次 MusicProperties()：每次调用都会构建一个新的 WinRT 对象。
        // 属性写入顺序不变；getter 失败时整次更新直接跳过，而不是让控制器任务
        // panic（下一个播放事件会重试）。
        let music = self.display.MusicProperties()?;

        if let Some(title) = &metadata.name {
            music.SetTitle(&HSTRING::from(title))?;
        }

        if let Some(artist) = &metadata.artist {
            music.SetArtist(&HSTRING::from(artist))?;
        }

        if let Some(album) = &metadata.album {
            music.SetAlbumTitle(&HSTRING::from(album))?;
        }

        if let Some(track_number) = metadata.track_current {
            music.SetTrackNumber(track_number as u32)?;
        }

        if let Some(track_max) = metadata.track_max {
            music.SetAlbumTrackCount(track_max as u32)?;
        }

        self.display.Update()?;

        Ok(())
    }

    pub fn has_artwork(&self) -> bool { self.artwork_present }

    pub async fn album_art_changed(&mut self, album_art: &[u8]) -> anyhow::Result<()> {
        self.artwork_present = false;
        // Only a bounded, normalized static image is delivered to Windows.
        // No animated video, GPU texture, network URL or dynamic rotation.
        let png = meliora_core::media::system_media_thumbnail(album_art)?;
        let stream = match self.album_art_stream.take() {
            Some(stream) => stream,
            None => InMemoryRandomAccessStream::new()?,
        };
        overwrite_thumbnail_stream(&stream, &png).await?;
        let reference = RandomAccessStreamReference::CreateFromStream(&stream)?;
        self.display.SetThumbnail(&reference)?;
        self.display.Update()?;
        self.album_art_stream = Some(stream);
        self.artwork_present = true;
        Ok(())
    }

    pub fn clear_artwork(&mut self) -> anyhow::Result<()> {
        self.artwork_present = false;
        self.display.SetThumbnail(None::<&RandomAccessStreamReference>)?;
        self.display.Update()?;
        Ok(())
    }

    pub async fn repeat_state_changed(&mut self, repeat_state: RepeatState) -> anyhow::Result<()> {
        self.controls.SetAutoRepeatMode(match repeat_state {
            RepeatState::NotRepeating => MediaPlaybackAutoRepeatMode::None,
            RepeatState::Repeating => MediaPlaybackAutoRepeatMode::List,
            RepeatState::RepeatingOne => MediaPlaybackAutoRepeatMode::Track,
        })?;

        Ok(())
    }

    pub async fn playback_state_changed(
        &mut self,
        playback_state: PlaybackState,
    ) -> anyhow::Result<()> {
        let playback_state = match playback_state {
            PlaybackState::Stopped => MediaPlaybackStatus::Stopped,
            PlaybackState::Playing => MediaPlaybackStatus::Playing,
            PlaybackState::Paused => MediaPlaybackStatus::Paused,
        };

        self.controls.SetPlaybackStatus(playback_state)?;

        Ok(())
    }
    pub async fn shuffle_state_changed(&mut self, shuffling: bool) -> anyhow::Result<()> {
        self.controls.SetShuffleEnabled(shuffling)?;

        Ok(())
    }
    pub async fn new_file(&mut self, path: &Path) -> anyhow::Result<()> {
        self.artwork_present = false;
        self.display.ClearAll()?;
        self.display.SetType(MediaPlaybackType::Music)?;
        // 以 ".." 结尾的路径没有文件名，非 UTF-8 的名字会让 `to_str()` 失败；任一处
        // unwrap 都会在 pbc 任务里 panic，把它 unwind 掉并永久停用 SMTC。改为退回
        // 完整路径并替换非法 UTF-8。
        let file_name = path.file_name().unwrap_or(path.as_os_str());
        let title_string = HSTRING::from(file_name.to_string_lossy().as_ref());
        // 与 metadata_changed 同理：MusicProperties() 失败时跳过这次更新，而不是让
        // 控制器任务 panic。
        let music = self.display.MusicProperties()?;
        music.SetTitle(&title_string)?;
        self.display.Update()?;

        Ok(())
    }
    pub fn clear(&mut self) -> anyhow::Result<()> {
        self.artwork_present = false;
        self.display.ClearAll()?;
        self.display.Update()?;
        self.controls
            .SetPlaybackStatus(MediaPlaybackStatus::Stopped)?;
        Ok(())
    }
    pub fn deactivate(&self) {
        let _ = self.controls.SetIsEnabled(false);
    }
}


// Kept outside the controller so native tests can validate the actual WinRT
// stream-write contract without registering a desktop SMTC session.
async fn overwrite_thumbnail_stream(stream: &InMemoryRandomAccessStream, png: &[u8]) -> anyhow::Result<()> {
    stream.SetSize(0)?;
    stream.Seek(0)?;
    // DataWriter owns its output stream. Explicitly detach before dropping
    // the writer so that the shell's retained backing stream stays open.
    // IOutputStream is not Send. Keep its handle out of the async future;
    // the agile DataWriter retains the stream through StoreAsync/FlushAsync.
    let writer = {
        let output = stream.GetOutputStreamAt(0)?;
        DataWriter::CreateDataWriter(&output)?
    };
    writer.WriteBytes(png)?;
    let stored = writer.StoreAsync()?.await?;
    anyhow::ensure!(stored as usize == png.len(), "SMTC thumbnail short write");
    anyhow::ensure!(writer.FlushAsync()?.await?, "SMTC thumbnail flush failed");
    let _ = writer.DetachStream()?;
    stream.SetSize(png.len() as u64)?;
    stream.Seek(0)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{Storage::Streams::DataReader, Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED}};

    #[test]
    fn native_thumbnail_stream_rewinds_and_can_be_reused() {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap(); }
        struct Apartment;
        impl Drop for Apartment { fn drop(&mut self) { unsafe { RoUninitialize() } } }
        let _apartment = Apartment;
        futures::executor::block_on(async {
            let stream = InMemoryRandomAccessStream::new().unwrap();
            for sample in [&[1u8,2,3,4,5][..], &[9u8,8][..]] {
                overwrite_thumbnail_stream(&stream, sample).await.unwrap();
                assert_eq!(stream.Size().unwrap(), sample.len() as u64);
                assert_eq!(stream.Position().unwrap(), 0);
                let reference = RandomAccessStreamReference::CreateFromStream(&stream).unwrap();
                let readable = reference.OpenReadAsync().unwrap().await.unwrap();
                let input = readable.GetInputStreamAt(0).unwrap();
                let reader = DataReader::CreateDataReader(&input).unwrap();
                assert_eq!(reader.LoadAsync(sample.len() as u32).unwrap().await.unwrap(), sample.len() as u32);
                let mut actual = vec![0u8; sample.len()];
                reader.ReadBytes(&mut actual).unwrap();
                let _ = reader.DetachStream().unwrap();
                assert_eq!(&actual[..], sample);
            }
        });
    }
}

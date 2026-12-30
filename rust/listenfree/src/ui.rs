mod about;
pub mod app;
mod artist_picker;
mod audio_effects_modal;
pub use meliora_ui_core::assets;
pub use meliora_ui_core::availability;
pub use meliora_ui_core::caching;
mod command_palette;
pub(crate) mod close_request;
pub use meliora_ui_core::components;
pub use meliora_ui_core::constants;
mod controls;
pub use meliora_ui_core::design;
pub mod desktop_lyrics;
#[cfg(feature = "online_sources")]
pub(crate) mod downloads;
mod equalizer;
mod global_actions;
mod global_background;
mod custom_background;
mod background_media;
mod wallpaper_library;
mod wallpaper_preview;
mod wallpaper_picker;
#[cfg(any(windows,test))]
mod video_clock;
#[cfg(any(windows,test))]
mod video_loop_clock;
#[cfg(windows)]
mod video_mf;
#[cfg(windows)]
mod video_worker;
#[cfg(windows)]
mod global_video;
mod header;
mod immersive;
mod now_playing_morph;
pub use meliora_ui_core::keymap;
#[cfg(feature = "kugou")]
mod kugou;
pub mod library;
pub use meliora_ui_core::library_access;
pub mod library_table;
mod lyrics;
pub use meliora_ui_core::models;
pub use meliora_ui_core::navigation;
#[cfg(feature = "kugou")]
mod online_common;
#[cfg(feature = "kugou")]
mod online_track_row;
mod playback_bridge;
mod queue;
pub(crate) mod radio_wave;
pub use meliora_ui_core::queue_metadata;
mod right_sidebar;
pub use meliora_ui_core::scroll_follow;
pub mod search;
pub mod storage;
mod scroll_checkpoint;
// crate 内可见（非 pub）：托盘菜单需要打开设置窗口（tray.rs 在 crate 根，
// 私有模块对它不可见）。
pub(crate) mod settings;
pub use meliora_ui_core::theme;
mod toasts;
mod troubleshooting;
pub use meliora_ui_core::util;

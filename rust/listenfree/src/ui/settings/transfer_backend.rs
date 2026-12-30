//! Explicit portable settings whitelist from ListenFree settings_schema.h at
//! 09e69cfe. No generic Settings serialization, paths, account/source grants,
//! device operations, scripts, queue, or media. Unsupported original rows remain
//! visible in SettingsPage but are not exported or applied by this version.
use meliora_settings::{
    Settings,
    interface::{AlbumLayout, BackgroundMode},
    playback::{PlayActionBehavior, PlaybackMode},
};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

use super::shortcut_capture::model::{ShortcutAction, ShortcutGroup, find_conflict, validate_text};

pub(super) const CATEGORY_PLAYLISTS: &str = "playlists";

pub(super) const CATEGORIES: [(&str, &str, &str); 10] = [
    ("general", "基本", "General"),
    ("library", "资料库", "Library"),
    ("playback", "播放", "Playback"),
    ("appearance", "外观", "Appearance"),
    ("download", "下载", "Downloads"),
    ("source", "音源", "Sources"),
    ("shortcuts", "快捷键", "Shortcuts"),
    ("backup", "备份与恢复", "Backup & Restore"),
    ("other", "其他", "Other"),
    (CATEGORY_PLAYLISTS, "歌单", "Playlists"),
];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum PlaylistBackupTrack {
    Local {
        location: String,
    },
    Online {
        track: meliora_library::mixed_playlist::OnlineTrackRef,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct PlaylistBackupEntry {
    pub(super) name: String,
    #[serde(default)]
    pub(super) is_liked: bool,
    pub(super) tracks: Vec<PlaylistBackupTrack>,
}

pub(super) async fn collect_playlists(pool: &sqlx::SqlitePool) -> Result<Vec<PlaylistBackupEntry>> {
    use meliora_library::{
        db::{self, PlaylistTrackSortMethod},
        mixed_playlist::{self, MixedPlaylistRow},
    };
    let playlists = db::list_all_playlists(pool)
        .await
        .map_err(|_| "cannot read playlists")?;
    let mut entries = Vec::with_capacity(playlists.len());
    for pl in playlists.iter() {
        let rows = mixed_playlist::list(pool, pl.id, PlaylistTrackSortMethod::Custom)
            .await
            .map_err(|_| "cannot read playlist tracks")?;
        let mut tracks = Vec::with_capacity(rows.len());
        for row in rows {
            match row {
                MixedPlaylistRow::Local { row, .. } => {
                    tracks.push(PlaylistBackupTrack::Local {
                        location: row.location,
                    });
                }
                MixedPlaylistRow::Catalog(entry) => {
                    tracks.push(PlaylistBackupTrack::Online { track: entry.track });
                }
            }
        }
        entries.push(PlaylistBackupEntry {
            name: pl.name.0.to_string(),
            is_liked: pl.is_liked_songs(),
            tracks,
        });
    }
    Ok(entries)
}

pub(super) async fn restore_playlists(
    pool: &sqlx::SqlitePool,
    entries: &[PlaylistBackupEntry],
) -> Result<Vec<i64>> {
    use meliora_library::{db, mixed_playlist};
    let existing = db::list_all_playlists(pool)
        .await
        .map_err(|_| "cannot read playlists")?;
    let liked_id = existing.iter().find(|p| p.is_liked_songs()).map(|p| p.id);
    let mut user_by_name: std::collections::HashMap<String, i64> = existing
        .iter()
        .filter(|p| !p.is_liked_songs())
        .map(|p| (p.name.0.trim().to_string(), p.id))
        .collect();
    let mut touched = Vec::new();
    for entry in entries {
        let name = entry.name.trim();
        let target_id = if entry.is_liked {
            let Some(id) = liked_id else { continue };
            id
        } else {
            if name.is_empty() {
                continue;
            }
            if let Some(&id) = user_by_name.get(name) {
                id
            } else {
                let id = db::create_playlist(pool, name)
                    .await
                    .map_err(|_| "cannot create playlist")?;
                user_by_name.insert(name.to_owned(), id);
                id
            }
        };
        let mut modified = false;
        for track in &entry.tracks {
            match track {
                PlaylistBackupTrack::Online { track } => {
                    if mixed_playlist::add(pool, target_id, track.clone())
                        .await
                        .unwrap_or(false)
                    {
                        modified = true;
                    }
                }
                PlaylistBackupTrack::Local { location } => {
                    if let Ok(Some(track_id)) = sqlx::query_scalar::<_, i64>(
                        "SELECT id FROM track WHERE location = ?",
                    )
                    .bind(location)
                    .fetch_optional(pool)
                    .await
                    {
                        let exists: bool = sqlx::query_scalar(
                            "SELECT EXISTS(SELECT 1 FROM playlist_item WHERE playlist_id = ? AND track_id = ?)",
                        )
                        .bind(target_id)
                        .bind(track_id)
                        .fetch_one(pool)
                        .await
                        .unwrap_or(false);
                        if !exists && db::add_playlist_item(pool, target_id, track_id).await.is_ok()
                        {
                            modified = true;
                        }
                    }
                }
            }
        }
        if modified || !existing.iter().any(|p| p.id == target_id) {
            touched.push(target_id);
        }
    }
    Ok(touched)
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct DevicePathsBackup {
    #[serde(
        rename = "scanningPaths",
        alias = "libraryFolders",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub(super) scanning_paths: Vec<String>,
    #[serde(
        rename = "downloadDirectory",
        alias = "downloadFolder",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) download_directory: Option<String>,
}

impl DevicePathsBackup {
    pub(super) fn is_empty(&self) -> bool {
        self.scanning_paths.is_empty() && self.download_directory.is_none()
    }

    pub(super) fn has_for(&self, ids: &[String]) -> bool {
        (selected("library", ids) && !self.scanning_paths.is_empty())
            || (selected("download", ids) && self.download_directory.is_some())
    }
}

fn valid_device_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return false;
    }
    let path = Path::new(trimmed);
    path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

pub(super) fn resolve_device_paths(
    backup: &DevicePathsBackup,
    ids: &[String],
    create_missing: bool,
) -> (Vec<camino::Utf8PathBuf>, Option<std::path::PathBuf>) {
    if !create_missing {
        return (Vec::new(), None);
    }
    let mut scanning_paths = Vec::new();
    if selected("library", ids) {
        for raw in &backup.scanning_paths {
            if !valid_device_path(raw) {
                continue;
            }
            let p = Path::new(raw);
            let ready = if p.is_dir() {
                true
            } else if !p.exists() {
                fs::create_dir_all(p).is_ok()
            } else {
                false
            };
            if ready {
                let resolved = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
                if let Ok(utf8) = camino::Utf8PathBuf::try_from(resolved)
                    && !scanning_paths.contains(&utf8)
                {
                    scanning_paths.push(utf8);
                }
            }
        }
    }
    let mut download_dir = None;
    if selected("download", ids)
        && let Some(raw) = backup.download_directory.as_deref()
        && valid_device_path(raw)
    {
        let p = Path::new(raw);
        let ready = if p.is_dir() {
            true
        } else if !p.exists() {
            fs::create_dir_all(p).is_ok()
        } else {
            false
        };
        if ready {
            download_dir = Some(p.canonicalize().unwrap_or_else(|_| p.to_path_buf()));
        }
    }
    (scanning_paths, download_dir)
}

pub(super) fn apply_resolved_device_paths(
    settings: &mut Settings,
    scanning_paths: Vec<camino::Utf8PathBuf>,
    download_directory: Option<std::path::PathBuf>,
) -> bool {
    let mut library_changed = false;
    for path in scanning_paths {
        if !settings.scanning.paths.contains(&path) {
            settings.scanning.paths.push(path);
            library_changed = true;
        }
    }
    if let Some(dir) = download_directory {
        settings.download.folder = Some(dir);
    }
    library_changed
}

const LIMIT: usize = 2 * 1024 * 1024;
type Values = Map<String, Value>;
type Result<T> = std::result::Result<T, &'static str>;

/// Each mapping is a real implemented original setting, not a serialization
/// of all internal Meliora preferences. QML names and categories are canonical.
macro_rules! booleans {
    ($macro:ident, $($args:ident),*) => {
        $macro! { $($args),*;
            "general", "window.startInFullScreen", interface.start_in_full_screen;
            "library", "library.autoWatch", scanning.watch_for_changes;
            "playback", "playback.autoPlayOnLaunch", playback.auto_play_on_launch;
            "playback", "playback.restorePosition", playback.restore_position;
            "playback", "playback.skipOnError", playback.skip_on_error;
            "playback", "playback.transition.smart", playback.smart_transition;
            "playback", "playback.clearShuffleHistory", playback.clear_shuffle_history;
            "playback", "playback.preventSystemSleep", playback.prevent_idle;
            "appearance", "appearance.dynamicArtworkEnabled", interface.dynamic_artwork_enabled;
            "appearance", "lyrics.currentLineScaleEnabled", interface.lyrics_current_line_scale;
            "appearance", "lyrics.inactiveBlurEnabled", interface.lyrics_inactive_blur;
            "appearance", "lyrics.springScrollingEnabled", interface.lyrics_spring_scrolling;
            "appearance", "lyrics.showTranslation", interface.lyrics_show_translation;
            "appearance", "lyrics.showRomanization", interface.lyrics_show_romanization;
            "appearance", "lyrics.wordTimingEnabled", interface.lyrics_word_timing;
            "appearance", "lyrics.karaokeEnabled", interface.lyrics_karaoke;
            "source", "account.bilibili.sourceEnabled", interface.bilibili_source_enabled;
            "download", "download.enabled", download.enabled;
            "download", "download.lyrics.externalFile", download.external_lyrics;
            "download", "download.lyrics.content.Original", download.lyric_original;
            "download", "download.lyrics.content.Translation", download.lyric_translation;
            "download", "download.lyrics.content.Romanization", download.lyric_romanization;
            "download", "download.lyrics.content.WordTiming", download.lyric_word_timing;
            "download", "download.embedContent.Artwork", download.embed_artwork;
            "download", "download.embedContent.Lyrics", download.embed_lyrics;
            "download", "download.embedContent.Artist", download.embed_artist;
            "download", "download.embedContent.Album", download.embed_album;
            "download", "download.tryAlternateSource", download.try_alternate_source;
            "backup", "settingsBackup.includeDevicePaths", interface.backup_include_device_paths;
            "other", "search.focusOnLaunch", interface.focus_search_on_launch;
            "other", "list.rememberScrollPosition", interface.remember_scroll_position;
            "other", "tray.enabled", interface.tray_enabled;
            "shortcuts", "shortcuts.application.enabled", interface.application_shortcuts_enabled;
            "shortcuts", "shortcuts.global.enabled", interface.global_shortcuts_enabled;
        }
    };
}
macro_rules! collect_bools {
    ($s:ident,$values:ident; $($cat:literal,$key:literal,$a:ident.$b:ident;)*) => {
        $($values.insert($key.to_owned(),json!($s.$a.$b));)*
    }
}
macro_rules! category_bools {
    ($key:ident; $($cat:literal,$name:literal,$a:ident.$b:ident;)*) => {
        match $key { $($name => Some($cat),)* _=>None }
    }
}
macro_rules! set_bools {
    ($key:ident,$v:ident,$s:ident; $($cat:literal,$name:literal,$a:ident.$b:ident;)*) => {
        match $key { $($name => { $s.$a.$b=$v.as_bool().ok_or("invalid setting value")?; return Ok(()); },)* _=>{} }
    }
}
fn category(key: &str) -> Option<&'static str> {
    if let Some(c) = booleans!(category_bools, key) {
        return Some(c);
    }
    if ShortcutAction::from_key(key).is_some() {
        return Some("shortcuts");
    }
    match key {
        "ui.language" | "ui.motionEnabled" | "ui.motionStyle" | "ui.fontFamily" | "ui.refreshRateLimit" => Some("general"),
        "source.nameStyle" => Some("source"),
        "download.fileNameTemplate"|"download.maxConcurrent"|"download.existingFilePolicy"|"download.lyrics.encoding"=>Some("download"),
        "playback.defaultMode" | "playback.playActionBehavior" | "playback.quality" | "window.showTaskbarProgress" => {
            Some("playback")
        }
        "appearance.albumLayout"
        | "nowPlaying.playerStyle"
        | "nowPlaying.backgroundStyle"
        | "immersive.background" | "immersive.lyricStyle" | "immersive.visualization" | "immersive.visualHeight" | "immersive.hideDelay"
        | "lyrics.chineseConversion"
        | "lyrics.glowColor"
        | "appearance.controlAccentColor"
        | "lyrics.alignment"
        | "lyrics.currentLineAnchor"
        | "lyrics.secondaryLineOrder"
        | "lyrics.textSize"
        | "lyrics.inactiveBlurStrength"
        | "background.color"
        | "background.mask"
        | "background.autoBlurPx"
        | "background.blur"
        | "background.type" => Some("appearance"),
        "settingsBackup.devicePathHandling" => Some("backup"),
        "appearance.mode" | "window.closeAction" | "tray.iconStyle" => Some("other"),
        _ => None,
    }
}
fn color_string(rgba: u32) -> String {
    let [r, g, b, a] = rgba.to_be_bytes();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{a:02x}{r:02x}{g:02x}{b:02x}")
    }
}
fn parse_color(s: &str) -> Result<u32> {
    let h = s.strip_prefix('#').ok_or("invalid color")?;
    if !matches!(h.len(), 6 | 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid color");
    }
    let n = u32::from_str_radix(h, 16).map_err(|_| "invalid color")?;
    Ok(if h.len() == 6 {
        n << 8 | 255
    } else {
        n.rotate_left(8)
    })
}
fn values(s: &Settings) -> Values {
    let mut v = Values::new();
    booleans!(collect_bools, s, v);
    let mut add = |key: &str, value: Value| {
        v.insert(key.into(), value);
    };
    add(
        "ui.language",
        json!(
            if s.interface.language.starts_with("zh") || s.interface.language.is_empty() {
                "ZhCn"
            } else {
                "EnUs"
            }
        ),
    );
    add("ui.motionEnabled", json!(!s.interface.reduced_motion));
    add("ui.motionStyle",json!(s.interface.motion_style.setting_value()));
    add("ui.refreshRateLimit",match s.interface.animation_refresh_rate.limit_hz() {
        Some(hz)=>json!(hz),
        None=>json!("Unlimited"),
    });
    add("source.nameStyle",json!(if s.interface.source_original_names {"Original"}else{"Alias"}));
    add("download.fileNameTemplate",json!(s.download.file_name_template.setting_value()));
    add("download.maxConcurrent",json!(s.download.limit()));
    add("download.existingFilePolicy",json!(s.download.existing_file_policy.setting_value()));
    add("download.lyrics.encoding",json!(s.download.lyric_encoding.setting_value()));
    if valid_font_name(&s.interface.font_family) {
        add("ui.fontFamily", json!(&s.interface.font_family));
    }
    add("nowPlaying.playerStyle", json!(s.interface.now_playing_player_style.setting_value()));
    add("nowPlaying.backgroundStyle", json!(s.interface.now_playing_background.setting_value()));
    add("immersive.background",json!(&s.interface.immersive.background));
    add("immersive.lyricStyle",json!(&s.interface.immersive.lyric_style));
    add("immersive.visualization",json!(&s.interface.immersive.visualization));
    add("immersive.visualHeight",json!(s.interface.immersive.height()));
    add("immersive.hideDelay",json!(s.interface.immersive.delay()));
    add(
        "appearance.albumLayout",
        json!(s.interface.album_layout.setting_value()),
    );

    add(
        "playback.defaultMode",
        json!(
            s.playback
                .default_mode
                .unwrap_or_default()
                .as_setting_value()
        ),
    );
    add(
        "playback.playActionBehavior",
        json!(s.playback.play_action_behavior.as_setting_value()),
    );
    add("playback.quality", json!(s.playback.lx_streaming_quality.as_setting_value()));
    add(
        "window.showTaskbarProgress",
        json!(s.interface.show_taskbar_progress),
    );
    let l = s.interface.lyric_display_options();
    add("lyrics.chineseConversion", json!(l.chinese_conversion.setting_value()));
    add("lyrics.glowColor", json!(l.glow_style.setting_value()));
    add("appearance.controlAccentColor", json!(s.interface.control_accent_style.setting_value()));
    add("lyrics.alignment", json!(l.alignment));
    add("lyrics.currentLineAnchor", json!(l.anchor));
    add("lyrics.textSize", json!(l.text_size_px));
    add("lyrics.inactiveBlurStrength", json!(l.inactive_blur_strength));
    add(
        "lyrics.secondaryLineOrder",
        json!(if s.interface.lyrics_romanization_first {
            "RomanizationFirst"
        } else {
            "TranslationFirst"
        }),
    );
    add(
        "background.color",
        json!(color_string(s.interface.background_color_rgba)),
    );
    add(
        "background.mask",
        json!(s.interface.background_mask.min(100)),
    );
    if let Some(px) = s.interface.background_auto_blur_px { add("background.autoBlurPx", json!(px.min(192))); }
    add("background.blur",json!(s.interface.background_blur_px.min(192)));
    // Unsupported types are preserved in ordinary profiles but never imported
    // as an active, functional device-dependent background.
    if matches!(
        s.interface.background_mode,
        BackgroundMode::Color | BackgroundMode::AutoCover | BackgroundMode::Image
    ) || (cfg!(windows)&&matches!(s.interface.background_mode,BackgroundMode::Video|BackgroundMode::Wallpaper)) {
        add(
            "background.type",
            json!(s.interface.background_mode.setting_value()),
        );
    }
    add(
        "appearance.mode",
        json!(match s.interface.theme.as_deref() {
            Some("light") => "Light",
            Some("dark") => "Dark",
            _ => "System",
        }),
    );
    add(
        "window.closeAction",
        json!(if s.interface.close_to_tray {
            "MinimizeToTray"
        } else {
            "Quit"
        }),
    );
    add("tray.iconStyle",json!(s.interface.tray_icon_style.setting_value()));
    add(
        "settingsBackup.devicePathHandling",
        json!(if s.interface.backup_device_path_handling == "Create" {
            "Create"
        } else {
            "Ignore"
        }),
    );
    for action in ShortcutAction::ALL {
        let i = action.index();
        let binding = if i < ShortcutAction::APP_COUNT {
            &s.interface.application_shortcuts[i]
        } else {
            &s.interface.global_shortcuts[i - ShortcutAction::APP_COUNT]
        };
        if let Ok(parsed) = validate_text(binding, action.group()) {
            add(
                action.key(),
                json!(parsed.map(|p| p.format_portable()).unwrap_or_default()),
            );
        }
    }
    v
}
/// This is a single local family name, never a path, URL or control sequence.
/// Host additionally checks the actual installed font catalog before preview
/// and export, so untrusted backup strings are never reflected as font names.
fn valid_font_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 256
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '/' | '\\'
                        | ':'
                        | '\u{202a}'
                        | '\u{202b}'
                        | '\u{202c}'
                        | '\u{202d}'
                        | '\u{202e}'
                        | '\u{2066}'
                        | '\u{2067}'
                        | '\u{2068}'
                        | '\u{2069}'
                )
        })
}
fn enum_text<'a>(v: &'a Value, allowed: &[&str]) -> Result<&'a str> {
    v.as_str()
        .filter(|s| allowed.contains(s))
        .ok_or("invalid setting value")
}
fn integer(v: &Value, min: u32, max: u32) -> Result<u32> {
    let n = v
        .as_f64()
        .filter(|n| {
            n.is_finite() && n.fract() == 0. && *n >= f64::from(min) && *n <= f64::from(max)
        })
        .ok_or("invalid numeric setting")?;
    Ok(n as u32)
}
fn set(s: &mut Settings, key: &str, v: &Value) -> Result<()> {
    booleans!(set_bools, key, v, s);
    let b = || v.as_bool().ok_or("invalid setting value");
    match key {
        "ui.language" => {
            s.interface.language = if enum_text(v, &["ZhCn", "EnUs"])? == "ZhCn" {
                "zh-CN"
            } else {
                "en"
            }
            .into()
        }
        "ui.motionEnabled" => s.interface.reduced_motion = !b()?,
        "ui.motionStyle" => s.interface.motion_style =
            meliora_settings::interface::UiMotionStyle::from_setting(enum_text(v,&["Elegant","Bright"])?)
                .ok_or("invalid motion style")?,
        "ui.refreshRateLimit" => s.interface.animation_refresh_rate =
            if v.as_str()==Some("Unlimited") {
                meliora_settings::interface::UiAnimationRate::Unlimited
            } else {
                meliora_settings::interface::UiAnimationRate::from_hz(integer(v,60,120)?)
                    .ok_or("invalid animation refresh rate")?
            },
        "source.nameStyle" => s.interface.source_original_names=enum_text(v,&["Original","Alias"])?=="Original",
        "ui.fontFamily" => {
            s.interface.font_family = v
                .as_str()
                .filter(|v| valid_font_name(v))
                .ok_or("invalid font family")?
                .into()
        }
        "nowPlaying.playerStyle" => {
            s.interface.now_playing_player_style=meliora_settings::interface::NowPlayingPlayerStyle::parse(enum_text(v,&["Classic","Overflow","Vinyl"])?);
        }
        "nowPlaying.backgroundStyle" => {
            s.interface.now_playing_background = meliora_settings::interface::NowPlayingBackgroundStyle::parse(enum_text(v, &["SolidMaterial", "BlurredArtwork","DynamicFlow"])?);
        }
        "immersive.background" => s.interface.immersive.background=enum_text(v,&["aura","blur","mv"])?.into(),
        "immersive.lyricStyle" => s.interface.immersive.lyric_style=enum_text(v,&["fume","classic","cadenza","partita","cappella","tilt","claddagh","diorama","monet","pendolo","sonnet","tempera","still"])?.into(),
        "immersive.visualization" => s.interface.immersive.visualization=enum_text(v,&["none","spectrum","ambient"])?.into(),
        "immersive.visualHeight" => s.interface.immersive.visual_height=v.as_u64().filter(|n|(40..=240).contains(n)).ok_or("invalid immersive height")? as u16,
        "immersive.hideDelay" => s.interface.immersive.hide_delay=v.as_u64().filter(|n|(1..=10).contains(n)).ok_or("invalid immersive hide delay")? as u8,
        "appearance.albumLayout" => {
            s.interface.album_layout = match enum_text(v, &["Flow", "Grid", "Mosaic"])? {
                "Grid" => AlbumLayout::Grid,
                "Mosaic" => AlbumLayout::Mosaic,
                _ => AlbumLayout::Flow,
            }
        }
        "playback.defaultMode" => {
            s.playback.default_mode = Some(
                match enum_text(
                    v,
                    &[
                        "LoopAll",
                        "LoopOne",
                        "Shuffle",
                        "Endless",
                        "StopAfterCurrent",
                    ],
                )? {
                    "LoopOne" => PlaybackMode::LoopOne,
                    "Shuffle" => PlaybackMode::Shuffle,
                    "Endless" => PlaybackMode::Endless,
                    "StopAfterCurrent" => PlaybackMode::StopAfterCurrent,
                    _ => PlaybackMode::LoopAll,
                },
            )
        }
        "playback.playActionBehavior" => {
            s.playback.play_action_behavior =
                if enum_text(v, &["AppendToQueue", "ReplaceCurrentList"])? == "ReplaceCurrentList" {
                    PlayActionBehavior::ReplaceCurrentList
                } else {
                    PlayActionBehavior::AppendToQueue
                }
        }
        "playback.quality" => {
            s.playback.lx_streaming_quality = meliora_settings::playback::LxStreamingQuality::from_setting_value(
                enum_text(v, &["flac", "320k", "128k"])?
            ).ok_or("invalid quality")?;
        }
        "window.showTaskbarProgress" => s.interface.show_taskbar_progress = b()?,
        "download.fileNameTemplate"=>s.download.file_name_template=meliora_settings::download::FileNameTemplate::parse(enum_text(v,&["TitleArtist","ArtistTitle","TitleOnly"])?).ok_or("invalid filename template")?,
        "download.maxConcurrent"=>s.download.max_concurrent=integer(v,1,6)? as u8,
        "download.existingFilePolicy"=>s.download.existing_file_policy=meliora_settings::download::ExistingFilePolicy::parse(enum_text(v,&["Skip","AutoRename","Overwrite"])?).ok_or("invalid existing file policy")?,
        "download.lyrics.encoding"=>s.download.lyric_encoding=meliora_settings::download::LyricEncoding::parse(enum_text(v,&["Utf8","Gbk"])?).ok_or("invalid lyric encoding")?,
        "lyrics.chineseConversion" => {
            s.interface.lyrics_chinese_conversion = meliora_settings::interface::LyricChineseConversion::from_setting(
                enum_text(v, &["Off", "Simplified", "Traditional"])?
            ).ok_or("invalid conversion")?;
        }
        "lyrics.glowColor" => {
            s.interface.lyrics_glow_style = meliora_settings::interface::LyricGlowStyle::from_setting(
                enum_text(v, &["Monochrome", "ThemeAccent"])?
            ).ok_or("invalid lyric glow color")?;
        }
        "appearance.controlAccentColor" => {
            s.interface.control_accent_style = meliora_settings::interface::ControlAccentStyle::from_setting(
                enum_text(v, &["Monochrome", "ThemeAccent"])?
            ).ok_or("invalid control accent color")?;
        }
        "lyrics.alignment" => {
            s.interface.lyrics_alignment = enum_text(v, &["Left", "Center", "Right"])?.into()
        }
        "lyrics.currentLineAnchor" => {
            s.interface.lyrics_current_line_anchor =
                enum_text(v, &["Center", "Upper", "Lower"])?.into()
        }
        "lyrics.secondaryLineOrder" => {
            s.interface.lyrics_romanization_first =
                enum_text(v, &["TranslationFirst", "RomanizationFirst"])? == "RomanizationFirst"
        }
        "lyrics.textSize" => s.interface.lyrics_text_size = integer(v, 16, 48)?,
        "lyrics.inactiveBlurStrength" => s.interface.lyrics_inactive_blur_strength = integer(v, 0, 200)?,
        "background.mask" => s.interface.background_mask = integer(v, 0, 100)? as u8,
        "background.autoBlurPx" => s.interface.background_auto_blur_px = Some(integer(v, 0, 192)? as u16),
        "background.blur" => s.interface.background_blur_px=integer(v,0,192)? as u16,
        "background.color" => {
            s.interface.background_color_rgba = parse_color(v.as_str().ok_or("invalid color")?)?
        }
        "background.type" => {
            s.interface.background_mode=match enum_text(v,if cfg!(windows){&["Color","AutoCover","Image","Video","Wallpaper"]}else{&["Color","AutoCover","Image"]})? {"Color"=>BackgroundMode::Color,"Image"=>BackgroundMode::Image,"Video"=>BackgroundMode::Video,"Wallpaper"=>BackgroundMode::Wallpaper,_=>BackgroundMode::AutoCover};
        }
        "appearance.mode" => {
            s.interface.theme = Some(
                match enum_text(v, &["System", "Light", "Dark"])? {
                    "Light" => "light",
                    "Dark" => "dark",
                    _ => "system",
                }
                .into(),
            )
        }
        "tray.iconStyle" => {
            s.interface.tray_icon_style=meliora_settings::interface::TrayIconStyle::from_setting(enum_text(v,&["Auto","Light","Dark"])?)
                .ok_or("invalid tray style")?;
        }
        "window.closeAction" => {
            s.interface.close_to_tray =
                enum_text(v, &["Quit", "MinimizeToTray"])? == "MinimizeToTray"
        }
        "settingsBackup.devicePathHandling" => {
            s.interface.backup_device_path_handling = enum_text(v, &["Ignore", "Create"])?.into()
        }
        _ => {
            let action = ShortcutAction::from_key(key).ok_or("unsupported setting")?;
            let text = v
                .as_str()
                .filter(|s| s.len() <= 128 && !s.chars().any(char::is_control))
                .ok_or("invalid shortcut")?;
            let binding = validate_text(text, action.group())
                .map_err(|_| "invalid shortcut")?
                .map(|p| p.format_portable())
                .unwrap_or_default();
            if action.group() == ShortcutGroup::Application {
                s.interface.application_shortcuts[action.index()] = binding
            } else {
                s.interface.global_shortcuts[action.index() - ShortcutAction::APP_COUNT] = binding
            }
        }
    }
    Ok(())
}
fn validate_ids(ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.iter().any(|id| !CATEGORIES.iter().any(|c| c.0 == id)) {
        return Err("invalid categories");
    }
    Ok(())
}
fn selected(category: &str, ids: &[String]) -> bool {
    ids.iter().any(|id| id == category)
}
fn selected_values(mut values: Values, ids: &[String]) -> Values {
    values.retain(|key, _| category(key).is_some_and(|c| selected(c, ids)));
    values
}
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn export_bytes(s: &Settings, ids: &[String], font_available: bool) -> Result<Vec<u8>> {
    export_bytes_with_playlists(s, ids, font_available, None)
}

pub(super) fn export_bytes_with_playlists(
    s: &Settings,
    ids: &[String],
    font_available: bool,
    playlists: Option<&[PlaylistBackupEntry]>,
) -> Result<Vec<u8>> {
    validate_ids(ids)?;
    let include_playlists = selected(CATEGORY_PLAYLISTS, ids);
    let mut v = selected_values(values(s), ids);
    if !font_available {
        v.remove("ui.fontFamily");
    }
    let device_paths = if s.interface.backup_include_device_paths {
        let scanning_paths = if selected("library", ids) {
            s.scanning
                .paths
                .iter()
                .map(|p| p.as_str().to_owned())
                .collect()
        } else {
            Vec::new()
        };
        let download_directory = if selected("download", ids) {
            s.download
                .folder
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
        } else {
            None
        };
        let dp = DevicePathsBackup {
            scanning_paths,
            download_directory,
        };
        (!dp.is_empty()).then_some(dp)
    } else {
        None
    };
    if v.is_empty() && !(include_playlists && playlists.is_some()) && device_paths.is_none() {
        return Err("no implemented settings in selection");
    }
    let mut root = json!({
        "format": "ListenFree.Settings",
        "version": 1,
        "appVersion": crate::VERSION_STRING,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "categories": ids,
        "settings": v
    });
    if let Some(obj) = root.as_object_mut() {
        if include_playlists
            && let Some(entries) = playlists
        {
            obj.insert("playlists".to_owned(), json!(entries));
        }
        if let Some(dp) = device_paths {
            obj.insert("devicePaths".to_owned(), json!(dp));
        }
    }
    serde_json::to_vec_pretty(&root).map_err(|_| "cannot serialize backup")
}
/// No overwrite: even a malicious/accidentally selected existing file is never
/// destroyed. Stage in the same directory, fsync, atomically publish with the
/// filesystem's no-clobber hard-link operation. Fail safely if unsupported.
/// Guard both native file picker and its path-entry fallback against creating
/// a backup where the live settings profile belongs (including when absent).
pub(super) fn export_file_checked(path: &Path, bytes: &[u8], profile: &Path) -> Result<()> {
    let parent = path.parent().and_then(|p| p.canonicalize().ok());
    let profile_parent = profile.parent().and_then(|p| p.canonicalize().ok());
    if parent.is_some()
        && parent == profile_parent
        && path
            .file_name()
            .zip(profile.file_name())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    {
        return Err("cannot write backup over active settings");
    }
    export_file(path, bytes)
}
pub(super) fn export_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        || path.exists()
    {
        return Err("choose a new .json file");
    }
    let dir = path.parent().ok_or("invalid destination")?;
    let temp = dir.join(format!(
        ".listenfree-settings-{:032x}.tmp",
        rand::random::<u128>()
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| "cannot create backup")?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| fs::hard_link(&temp, path));
    let _ = fs::remove_file(&temp);
    result.map_err(|_| "cannot save backup (choose a new file on a supported filesystem)")
}
pub(super) struct Pending {
    values: Values,
    playlists: Vec<PlaylistBackupEntry>,
    device_paths: DevicePathsBackup,
    ignored: usize,
}
impl Pending {
    pub(super) fn retain_available_font(&mut self, available: impl FnOnce(&str) -> bool) {
        if self
            .values
            .get("ui.fontFamily")
            .and_then(Value::as_str)
            .is_some_and(|name| !available(name))
        {
            self.values.remove("ui.fontFamily");
            self.ignored += 1;
        }
    }

    pub(super) fn playlists_for(&self, ids: &[String]) -> Option<Vec<PlaylistBackupEntry>> {
        if selected(CATEGORY_PLAYLISTS, ids) && !self.playlists.is_empty() {
            Some(self.playlists.clone())
        } else {
            None
        }
    }

    pub(super) fn device_paths_for(&self, ids: &[String]) -> Option<DevicePathsBackup> {
        if !self.device_paths.has_for(ids) {
            return None;
        }
        Some(DevicePathsBackup {
            scanning_paths: if selected("library", ids) {
                self.device_paths.scanning_paths.clone()
            } else {
                Vec::new()
            },
            download_directory: if selected("download", ids) {
                self.device_paths.download_directory.clone()
            } else {
                None
            },
        })
    }

    pub(super) fn has_settings_for(&self, ids: &[String]) -> bool {
        !selected_values(self.values.clone(), ids).is_empty()
    }

    pub(super) fn preview(&self, chinese: bool) -> String {
        let mut out = if chinese {
            if self.playlists.is_empty() {
                format!(
                    "可导入 {} 项设置；忽略 {} 项。确认后应用所选分类。\n",
                    self.values.len(),
                    self.ignored
                )
            } else {
                let total_tracks: usize = self.playlists.iter().map(|p| p.tracks.len()).sum();
                format!(
                    "可导入 {} 项设置、{} 个歌单（共 {} 首）；忽略 {} 项。确认后应用所选分类。\n",
                    self.values.len(),
                    self.playlists.len(),
                    total_tracks,
                    self.ignored
                )
            }
        } else if self.playlists.is_empty() {
            format!(
                "{} settings can be imported; {} ignored. Apply selected categories after confirmation.\n",
                self.values.len(),
                self.ignored
            )
        } else {
            let total_tracks: usize = self.playlists.iter().map(|p| p.tracks.len()).sum();
            format!(
                "{} settings and {} playlists ({} tracks) can be imported; {} ignored. Apply selected categories after confirmation.\n",
                self.values.len(),
                self.playlists.len(),
                total_tracks,
                self.ignored
            )
        };
        for (k, v) in &self.values {
            out.push_str(&format!(
                "{k} = {}\n",
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string())
            ))
        }
        if !self.device_paths.is_empty() {
            if !self.device_paths.scanning_paths.is_empty() {
                out.push_str(&format!(
                    "[{}] {} ({})\n",
                    if chinese { "本机路径" } else { "Device paths" },
                    if chinese { "音乐目录" } else { "Music folders" },
                    self.device_paths.scanning_paths.len()
                ));
            }
            if self.device_paths.download_directory.is_some() {
                out.push_str(&format!(
                    "[{}] {}\n",
                    if chinese { "本机路径" } else { "Device paths" },
                    if chinese { "下载目录" } else { "Download folder" }
                ));
            }
        }
        for pl in &self.playlists {
            out.push_str(&format!(
                "[{}] {} ({})\n",
                if chinese { "歌单" } else { "Playlist" },
                pl.name,
                pl.tracks.len()
            ));
        }
        out
    }
    pub(super) fn apply(&self, current: &Settings, ids: &[String]) -> Result<Settings> {
        apply_values(current, selected_values(self.values.clone(), ids), ids)
    }
}
pub(super) fn inspect_file(path: &Path) -> Result<Pending> {
    if !fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64) {
        return Err("invalid or oversized backup");
    }
    let f = fs::File::open(path).map_err(|_| "cannot read backup")?;
    if !f
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
    {
        return Err("invalid or oversized backup");
    }
    let mut bytes = Vec::new();
    f.take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read backup")?;
    inspect(&bytes)
}
fn inspect(bytes: &[u8]) -> Result<Pending> {
    if bytes.len() > LIMIT {
        return Err("oversized backup");
    }
    let d: Value = serde_json::from_slice(bytes).map_err(|_| "invalid backup JSON")?;
    if d["format"] != "ListenFree.Settings" || d["version"] != 1 {
        return Err("unsupported backup format");
    }
    let ids = d["categories"]
        .as_array()
        .ok_or("invalid categories")?
        .iter()
        .map(|v| v.as_str().ok_or("invalid categories").map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    validate_ids(&ids)?;
    let entries = d["settings"].as_object().ok_or("invalid settings")?;
    let mut values = Values::new();
    let mut ignored = usize::from(d.get("libraryFolders").is_some());
    let mut scratch = Settings::default();
    for (k, v) in entries {
        let Some(c) = category(k) else {
            ignored += 1;
            continue;
        };
        if !selected(c, &ids) {
            return Err("setting outside declared categories");
        }
        if k == "background.type" && (!cfg!(windows)&&matches!(v.as_str(),Some("Video"|"Wallpaper"))) {
            ignored += 1;
            continue;
        }
        set(&mut scratch, k, v)?;
        // Store only validated, normalized, safe values before preview.
        let normalized = self::values(&scratch)
            .remove(k)
            .ok_or("unsupported setting")?;
        values.insert(k.clone(), normalized);
    }
    let mut playlists = Vec::new();
    if let Some(raw_playlists) = d.get("playlists") {
        if !selected(CATEGORY_PLAYLISTS, &ids) {
            ignored += 1;
        } else {
            let parsed: Vec<PlaylistBackupEntry> = serde_json::from_value(raw_playlists.clone())
                .map_err(|_| "invalid playlists backup")?;
            if parsed.len() > 256 {
                return Err("too many playlists in backup");
            }
            for mut entry in parsed {
                entry.name = entry
                    .name
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect();
                let mut valid_tracks = Vec::with_capacity(entry.tracks.len().min(5000));
                for track in entry.tracks.into_iter().take(5000) {
                    match track {
                        PlaylistBackupTrack::Local { location } => {
                            if !location.trim().is_empty()
                                && location.len() <= 2048
                                && !location.chars().any(char::is_control)
                            {
                                valid_tracks.push(PlaylistBackupTrack::Local { location });
                            } else {
                                ignored += 1;
                            }
                        }
                        PlaylistBackupTrack::Online { track } => {
                            if let Ok(valid) = track.validated() {
                                valid_tracks.push(PlaylistBackupTrack::Online { track: valid });
                            } else {
                                ignored += 1;
                            }
                        }
                    }
                }
                entry.tracks = valid_tracks;
                playlists.push(entry);
            }
        }
    }
    let mut device_paths = DevicePathsBackup::default();
    if let Some(raw_dp) = d.get("devicePaths") {
        if let Ok(parsed) = serde_json::from_value::<DevicePathsBackup>(raw_dp.clone()) {
            if selected("library", &ids) {
                for raw in parsed.scanning_paths.into_iter().take(128) {
                    if valid_device_path(&raw) {
                        device_paths.scanning_paths.push(raw);
                    } else {
                        ignored += 1;
                    }
                }
            } else {
                ignored += parsed.scanning_paths.len();
            }
            if let Some(raw_dl) = parsed.download_directory {
                if selected("download", &ids) && valid_device_path(&raw_dl) {
                    device_paths.download_directory = Some(raw_dl);
                } else {
                    ignored += 1;
                }
            }
        } else {
            ignored += 1;
        }
    }
    if values.is_empty() && playlists.is_empty() && device_paths.is_empty() {
        return Err("no implemented settings in backup");
    }
    Ok(Pending {
        values,
        playlists,
        device_paths,
        ignored,
    })
}
pub(super) fn reset(current: &Settings, ids: &[String]) -> Result<Settings> {
    let mut next=apply_values(
        current,
        selected_values(values(&Settings::default()), ids),
        ids,
    )?;
    // Absent is the original width-dependent default, not a fixed 32px.
    if ids.iter().any(|id| id=="appearance") { next.interface.background_auto_blur_px=None; next.interface.background_image_path=None; next.interface.background_video_path=None; next.interface.background_wallpaper_path=None; next.interface.background_wallpaper_folder=None; }
    Ok(next)
}
fn apply_values(current: &Settings, values: Values, ids: &[String]) -> Result<Settings> {
    validate_ids(ids)?;
    if values.is_empty() {
        return Err("no implemented settings in selection");
    }
    let mut next = current.clone();
    let shortcut_changed = values.keys().any(|k| category(k) == Some("shortcuts"));
    for (k, v) in values {
        set(&mut next, &k, &v)?
    }
    if shortcut_changed {
        let all: [String; ShortcutAction::TOTAL_COUNT] = std::array::from_fn(|i| {
            if i < ShortcutAction::APP_COUNT {
                next.interface.application_shortcuts[i].clone()
            } else {
                next.interface.global_shortcuts[i - ShortcutAction::APP_COUNT].clone()
            }
        });
        for action in ShortcutAction::ALL {
            if let Some(binding) = validate_text(&all[action.index()], action.group())
                .map_err(|_| "invalid shortcut")?
                && find_conflict(action, binding, &all).is_some()
            {
                return Err("conflicting shortcuts");
            }
        }
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn round_trip_selected_and_private_excluded() {
        let mut s = Settings::default();
        s.interface.background_color_rgba = 0x22334480;
        s.interface.background_mask = 51;
        s.interface.background_auto_blur_px=Some(77);
        s.interface.background_mode = BackgroundMode::Color;
        s.interface.now_playing_background = meliora_settings::interface::NowPlayingBackgroundStyle::DynamicFlow;
        s.interface.now_playing_player_style = meliora_settings::interface::NowPlayingPlayerStyle::Overflow;
        s.interface.album_layout = AlbumLayout::Mosaic;
        s.interface.language = "en".into();
        s.scanning.paths.push("/private/test-music".into());
        let raw = export_bytes(&s, &ids(&["appearance", "general", "library"]), true).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("/private/"));
        assert!(!text.contains("libraryFolders"));
        let plan = inspect(&raw).unwrap();
        let current = Settings::default();
        let imported = plan.apply(&current, &ids(&["appearance"])).unwrap();
        assert_eq!(imported.interface.background_color_rgba, 0x22334480);
        assert_eq!(imported.interface.background_mask, 51);
        assert_eq!(imported.interface.background_auto_blur_px,Some(77));
        assert_eq!(reset(&imported,&ids(&["appearance"])).unwrap().interface.background_auto_blur_px,None);
        assert_eq!(imported.interface.background_mode, BackgroundMode::Color);
        assert_eq!(imported.interface.now_playing_background, meliora_settings::interface::NowPlayingBackgroundStyle::DynamicFlow);
        assert_eq!(imported.interface.now_playing_player_style,meliora_settings::interface::NowPlayingPlayerStyle::Overflow);
        assert_eq!(reset(&imported,&ids(&["appearance"])).unwrap().interface.now_playing_player_style,meliora_settings::interface::NowPlayingPlayerStyle::Classic);
        assert_eq!(reset(&imported, &ids(&["appearance"])).unwrap().interface.now_playing_background,
            meliora_settings::interface::NowPlayingBackgroundStyle::SolidMaterial);
        assert_eq!(imported.interface.album_layout, AlbumLayout::Mosaic);
        assert_eq!(imported.interface.language, current.interface.language);
        assert_eq!(imported.scanning, current.scanning);
        assert_eq!(
            reset(&imported, &ids(&["appearance"]))
                .unwrap()
                .interface
                .background_mask,
            0
        );
    }
    #[test]
    fn original_immersive_preferences_survive_backup_and_defaults() {
        let mut source=Settings::default();let prefs=&mut source.interface.immersive;
        prefs.background="blur".into();prefs.lyric_style="partita".into();prefs.visualization="ambient".into();prefs.visual_height=200;prefs.hide_delay=8;
        let raw=export_bytes(&source,&ids(&["appearance"]),true).unwrap();
        let imported=inspect(&raw).unwrap().apply(&Settings::default(),&ids(&["appearance"])).unwrap();
        assert_eq!(imported.interface.immersive,source.interface.immersive);
        assert_eq!(reset(&imported,&ids(&["appearance"])).unwrap().interface.immersive,meliora_settings::interface::ImmersivePreferences::default());
    }
    #[test]
    fn original_lyric_chinese_conversion_portable_and_resettable() {
        use meliora_settings::interface::LyricChineseConversion as Mode;
        let mut source = Settings::default();
        source.interface.lyrics_chinese_conversion = Mode::Traditional;
        let raw = export_bytes(&source, &ids(&["appearance"]), true).unwrap();
        let imported = inspect(&raw).unwrap().apply(&Settings::default(), &ids(&["appearance"])).unwrap();
        assert_eq!(imported.interface.lyrics_chinese_conversion, Mode::Traditional);
        assert_eq!(reset(&imported, &ids(&["appearance"])).unwrap().interface.lyrics_chinese_conversion, Mode::Off);
    }
    #[test]
    fn original_lyric_blur_and_spring_portable_and_resettable() {
        let mut source = Settings::default();
        source.interface.lyrics_inactive_blur = false;
        source.interface.lyrics_inactive_blur_strength = 157;
        source.interface.lyrics_spring_scrolling = false;
        let raw = export_bytes(&source, &ids(&["appearance"]), true).unwrap();
        let imported = inspect(&raw).unwrap().apply(&Settings::default(), &ids(&["appearance"])).unwrap();
        assert!(!imported.interface.lyrics_inactive_blur);
        assert_eq!(imported.interface.lyrics_inactive_blur_strength, 157);
        assert!(!imported.interface.lyrics_spring_scrolling);
        let restored = reset(&imported, &ids(&["appearance"])).unwrap();
        assert!(restored.interface.lyrics_inactive_blur);
        assert_eq!(restored.interface.lyrics_inactive_blur_strength, 100);
        assert!(restored.interface.lyrics_spring_scrolling);
        assert!(restored.interface.lyrics_current_line_scale);
    }
    #[test]
    fn image_mode_and_blur_portable_but_local_image_never_exported_or_overwritten() {
        let mut source=Settings::default();
        source.interface.background_mode=BackgroundMode::Image;
        source.interface.background_blur_px=81;
        source.interface.background_image_path=Some("/private/source-wallpaper.png".into());
        let raw=export_bytes(&source,&ids(&["appearance"]),true).unwrap();
        let text=String::from_utf8_lossy(&raw);
        assert!(!text.contains("/private/") && !text.contains("background.image"));
        let mut receiver=Settings::default();
        receiver.interface.background_image_path=Some("/private/receiver-wallpaper.jpg".into());
        let imported=inspect(&raw).unwrap().apply(&receiver,&ids(&["appearance"])).unwrap();
        assert_eq!(imported.interface.background_mode,BackgroundMode::Image);
        assert_eq!(imported.interface.background_blur_px,81);
        assert_eq!(imported.interface.background_image_path,receiver.interface.background_image_path);
        let reset=reset(&imported,&ids(&["appearance"])).unwrap();
        assert_eq!(reset.interface.background_blur_px,56);
        assert_eq!(reset.interface.background_image_path,None);
        assert_eq!(reset.interface.background_mode,BackgroundMode::AutoCover);
    }
    #[test]
    fn original_motion_style_is_portable_and_strict() {
        use meliora_settings::interface::UiMotionStyle;
        let mut s=Settings::default();
        s.interface.motion_style=UiMotionStyle::Bright;
        let raw=export_bytes(&s,&ids(&["general"]),true).unwrap();
        let imported=inspect(&raw).unwrap().apply(&Settings::default(),&ids(&["general"])).unwrap();
        assert_eq!(imported.interface.motion_style,UiMotionStyle::Bright);
        assert_eq!(reset(&imported,&ids(&["general"])).unwrap().interface.motion_style,UiMotionStyle::Elegant);
        for invalid in [json!("bright"),json!("Slow"),json!(0.72),json!(true)] {
            let raw=json!({"format":"ListenFree.Settings","version":1,"categories":["general"],
              "settings":{"ui.motionStyle":invalid}});
            assert!(inspect(&serde_json::to_vec(&raw).unwrap()).is_err());
        }
    }
    #[test]
    fn original_animation_rate_is_portable_and_strict() {
        use meliora_settings::interface::UiAnimationRate;
        let mut s=Settings::default();
        assert_eq!(s.interface.animation_refresh_rate,UiAnimationRate::Hz60);
        s.interface.animation_refresh_rate=UiAnimationRate::Hz120;
        let raw=export_bytes(&s,&ids(&["general"]),true).unwrap();
        let imported=inspect(&raw).unwrap().apply(&Settings::default(),&ids(&["general"])).unwrap();
        assert_eq!(imported.interface.animation_refresh_rate,UiAnimationRate::Hz120);
        assert_eq!(reset(&imported,&ids(&["general"])).unwrap().interface.animation_refresh_rate,UiAnimationRate::Hz60);
        s.interface.animation_refresh_rate=UiAnimationRate::Unlimited;
        let raw=export_bytes(&s,&ids(&["general"]),true).unwrap();
        let imported=inspect(&raw).unwrap().apply(&Settings::default(),&ids(&["general"])).unwrap();
        assert_eq!(imported.interface.animation_refresh_rate,UiAnimationRate::Unlimited);
        assert_eq!(imported.interface.animation_refresh_rate.limit_hz(),None);
        for invalid in [json!(165),json!(75),json!("120"),json!(90.5),json!(0),json!("unlimited")] {
            let raw=json!({"format":"ListenFree.Settings","version":1,"categories":["general"],
              "settings":{"ui.refreshRateLimit":invalid}});
            assert!(inspect(&serde_json::to_vec(&raw).unwrap()).is_err());
        }
    }
    #[test]
    fn original_provider_names_round_trip_without_source_credentials() {
        let mut s=Settings::default();
        assert!(!s.interface.source_original_names);
        s.interface.source_original_names=true;
        let raw=export_bytes(&s,&ids(&["source"]),true).unwrap();
        let p=inspect(&raw).unwrap();
        let imported=p.apply(&Settings::default(),&ids(&["source"])).unwrap();
        assert!(imported.interface.source_original_names);
        assert!(!reset(&imported,&ids(&["source"])).unwrap().interface.source_original_names);
        let invalid=json!({"format":"ListenFree.Settings","version":1,"categories":["source"],
          "settings":{"source.nameStyle":"Unrecognized"}});
        assert!(inspect(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    #[test]
    fn original_launch_search_focus_round_trips_only_other_category(){
        let mut s=Settings::default();
        assert!(!s.interface.focus_search_on_launch);
        s.interface.focus_search_on_launch=true;
        let raw=export_bytes(&s,&ids(&["other"]),true).unwrap();
        let text=String::from_utf8_lossy(&raw);
        assert!(text.contains("search.focusOnLaunch"));
        let imported=inspect(&raw).unwrap().apply(&Settings::default(),&ids(&["other"])).unwrap();
        assert!(imported.interface.focus_search_on_launch);
        assert!(!reset(&imported,&ids(&["other"])).unwrap().interface.focus_search_on_launch);
        let general=export_bytes(&s,&ids(&["general"]),true).unwrap();
        assert!(!String::from_utf8_lossy(&general).contains("search.focusOnLaunch"));
    }
    #[test]
    fn tray_preferences_roundtrip_other_without_changing_close_preference() {
        use meliora_settings::interface::TrayIconStyle;
        let mut s=Settings::default();
        s.interface.tray_enabled=false;
        s.interface.tray_icon_style=TrayIconStyle::Light;
        s.interface.close_to_tray=true;
        let raw=export_bytes(&s,&ids(&["other"]),true).unwrap();
        let imported=inspect(&raw).unwrap().apply(&Settings::default(),&ids(&["other"])).unwrap();
        assert!(!imported.interface.tray_enabled);
        assert_eq!(imported.interface.tray_icon_style,TrayIconStyle::Light);
        assert!(imported.interface.close_to_tray);
        let reset=reset(&imported,&ids(&["other"])).unwrap();
        assert!(reset.interface.tray_enabled);
        assert_eq!(reset.interface.tray_icon_style,TrayIconStyle::Auto);
        assert!(!reset.interface.close_to_tray);
        let general=export_bytes(&s,&ids(&["general"]),true).unwrap();
        assert!(!String::from_utf8_lossy(&general).contains("tray.enabled"));
        let invalid=json!({"format":"ListenFree.Settings","version":1,"categories":["other"],"settings":{"tray.iconStyle":"Unknown"}});
        assert!(inspect(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    #[test]
    fn close_confirmation_is_portable_but_os_startup_registration_is_not() {
        let mut s = Settings::default();
        s.interface.close_to_tray = true;
        let raw = export_bytes(&s, &ids(&["other", "general"]), true).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("window.askBeforeClosing"));
        assert!(!text.contains("app.launchAtLogin"));
        assert!(text.contains("window.closeAction"));
        // Legacy backups containing obsolete window.askBeforeClosing are gracefully ignored.
        let legacy = json!({
            "format": "ListenFree.Settings",
            "version": 1,
            "categories": ["other"],
            "settings": {
                "window.askBeforeClosing": true,
                "window.closeAction": "MinimizeToTray"
            }
        });
        let plan = inspect(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(plan.ignored, 1);
        let imported = plan.apply(&Settings::default(), &ids(&["other"])).unwrap();
        assert!(imported.interface.close_to_tray);
        assert!(!imported.interface.ask_before_closing);
        assert!(!reset(&imported, &ids(&["other"])).unwrap().interface.close_to_tray);
        let old = json!({"format":"ListenFree.Settings","version":1,"categories":["general"],
            "settings":{"app.launchAtLogin":true}});
        let p = inspect(&serde_json::to_vec(&old).unwrap());
        // An exclusively unsupported old entry may be rejected wholesale or
        // omitted, but it must never become an applicable setting.
        if let Ok(p) = p { assert_eq!(p.ignored, 1); }
    }
    #[test]
    fn local_video_path_is_not_in_portable_backup_and_reset_only_clears_path(){
        let mut source=Settings::default();source.interface.background_mode=BackgroundMode::Video;source.interface.background_video_path=Some("/private/source-video.mp4".into());
        let raw=export_bytes(&source,&ids(&["appearance"]),true).unwrap();let text=String::from_utf8_lossy(&raw);assert!(!text.contains("/private/"));assert!(!text.contains("background.video"));
        let mut receiver=Settings::default();receiver.interface.background_video_path=Some("/private/receiver-video.mp4".into());
        let imported=inspect(&raw).unwrap().apply(&receiver,&ids(&["appearance"])).unwrap();assert_eq!(imported.interface.background_video_path,receiver.interface.background_video_path);
        assert_eq!(reset(&imported,&ids(&["appearance"])).unwrap().interface.background_video_path,None);
    }
    #[test]
    fn wallpaper_project_and_extra_folder_are_local_only(){
        let mut source=Settings::default();source.interface.background_mode=BackgroundMode::Wallpaper;source.interface.background_wallpaper_path=Some("/private/project.json".into());source.interface.background_wallpaper_folder=Some("/private/steam".into());
        let raw=export_bytes(&source,&ids(&["appearance"]),true).unwrap();let text=String::from_utf8_lossy(&raw);assert!(!text.contains("/private/"));assert!(!text.contains("background.wallpaper"));
        let mut receiver=Settings::default();receiver.interface.background_wallpaper_path=Some("/private/receiver.json".into());receiver.interface.background_wallpaper_folder=Some("/private/receiver-steam".into());
        let imported=inspect(&raw).unwrap().apply(&receiver,&ids(&["appearance"])).unwrap();assert_eq!(imported.interface.background_wallpaper_path,receiver.interface.background_wallpaper_path);assert_eq!(imported.interface.background_wallpaper_folder,receiver.interface.background_wallpaper_folder);
        let reset=reset(&imported,&ids(&["appearance"])).unwrap();assert!(reset.interface.background_wallpaper_path.is_none()&&reset.interface.background_wallpaper_folder.is_none());
    }
    #[test]
    fn ignored_secrets_never_previewed_and_invalid_rejected() {
        let d = json!({"format":"ListenFree.Settings","version":1,"categories":["appearance","source"],"settings":{"background.color":"#112233","background.image":"/private/ABC","token":"SECRET","background.type":"Video"},"libraryFolders":["/private/XYZ"]});
        let p = inspect(&serde_json::to_vec(&d).unwrap()).unwrap();
        let preview = p.preview(false);
        assert!(
            !preview.contains("SECRET")
                && !preview.contains("/private/")
                && (cfg!(windows)||!preview.contains("Video"))
        );
        assert_eq!(p.ignored, if cfg!(windows){3}else{4});
        for (key, v) in [
            ("background.color", json!("#invalid")),
            ("background.mask", json!(101)),
            ("lyrics.textSize", json!(16.5)),
            ("lyrics.inactiveBlurStrength", json!(201)),
            ("lyrics.inactiveBlurStrength", json!(-1)),
            ("lyrics.inactiveBlurStrength", json!(50.5)),
            ("ui.language", json!("EnUs")),
        ] {
            let d = json!({"format":"ListenFree.Settings","version":1,"categories":["appearance"],"settings":{(key):v}});
            assert!(inspect(&serde_json::to_vec(&d).unwrap()).is_err());
        }
        assert!(inspect(&vec![0; LIMIT + 1]).is_err());
    }
    #[test]
    fn export_no_clobber_and_import_bound() {
        let dir = std::env::temp_dir().join(format!(
            "listenfree-backup-test-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        let forbidden = dir.join("live-settings.json");
        assert!(export_file_checked(&forbidden, b"fixture", &forbidden).is_err());
        assert!(!forbidden.exists());
        let raw = export_bytes(&Settings::default(), &ids(&["general"]), true).unwrap();
        export_file(&path, &raw).unwrap();
        assert_eq!(fs::read(&path).unwrap(), raw);
        assert!(export_file(&path, b"replacement").is_err());
        assert_eq!(fs::read(&path).unwrap(), raw);
        assert!(inspect_file(&path).is_ok());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn library_reset_preserves_existing_roots_and_internal_preferences() {
        let mut current = Settings::default();
        current
            .scanning
            .paths
            .push("/synthetic/owned-library".into());
        current.scanning.watch_for_changes = false;
        current.playback.always_repeat = true; // internal Meliora-only value
        let next = reset(&current, &ids(&["library"])).unwrap();
        assert_eq!(next.scanning.paths, current.scanning.paths);
        assert!(next.scanning.watch_for_changes);
        assert_eq!(next.playback, current.playback);
    }
    #[test]
    fn imported_unknown_font_is_ignored_before_preview() {
        let d = json!({"format":"ListenFree.Settings","version":1,"categories":["general"],
            "settings":{"ui.fontFamily":"Unknown font fixture","ui.motionEnabled":false}});
        let mut p = inspect(&serde_json::to_vec(&d).unwrap()).unwrap();
        p.retain_available_font(|name| name == "SystemDefault");
        assert!(!p.preview(false).contains("Unknown font fixture"));
        assert_eq!(p.ignored, 1);
        let current = Settings::default();
        let next = p.apply(&current, &ids(&["general"])).unwrap();
        assert_eq!(next.interface.font_family, current.interface.font_family);
        assert!(next.interface.reduced_motion);
    }
    #[test]
    fn shortcut_conflict_is_atomic() {
        let raw=serde_json::to_vec(&json!({"format":"ListenFree.Settings","version":1,"categories":["shortcuts"],"settings":{"shortcuts.application.next":"Ctrl+Left"}})).unwrap();
        let p = inspect(&raw).unwrap();
        assert!(p.apply(&Settings::default(), &ids(&["shortcuts"])).is_err());
    }
    #[test]
    fn playlists_category_round_trips_independently_and_with_settings() {
        let entries = vec![PlaylistBackupEntry {
            name: "My Mix".into(),
            is_liked: false,
            tracks: vec![PlaylistBackupTrack::Local {
                location: "C:/Music/demo.flac".into(),
            }],
        }];
        let raw = export_bytes_with_playlists(
            &Settings::default(),
            &ids(&[CATEGORY_PLAYLISTS]),
            true,
            Some(&entries),
        )
        .unwrap();
        let pending = inspect(&raw).unwrap();
        assert!(!pending.has_settings_for(&ids(&[CATEGORY_PLAYLISTS])));
        let restored = pending.playlists_for(&ids(&[CATEGORY_PLAYLISTS])).unwrap();
        assert_eq!(restored, entries);
        assert!(pending.preview(true).contains("My Mix"));
    }
    #[test]
    fn dynamic_artwork_and_alternate_source_round_trip() {
        let mut s = Settings::default();
        assert!(s.interface.dynamic_artwork_enabled);
        assert!(s.download.try_alternate_source);
        s.interface.dynamic_artwork_enabled = false;
        s.download.try_alternate_source = false;
        let raw = export_bytes(&s, &ids(&["appearance", "download"]), true).unwrap();
        let imported = inspect(&raw)
            .unwrap()
            .apply(&Settings::default(), &ids(&["appearance", "download"]))
            .unwrap();
        assert!(!imported.interface.dynamic_artwork_enabled);
        assert!(!imported.download.try_alternate_source);
        let restored = reset(&imported, &ids(&["appearance", "download"])).unwrap();
        assert!(restored.interface.dynamic_artwork_enabled);
        assert!(restored.download.try_alternate_source);
    }
    #[test]
    fn device_paths_export_and_import_respects_ignore_vs_create() {
        let root = std::env::temp_dir().join(format!(
            "listenfree-device-paths-test-{:032x}",
            rand::random::<u128>()
        ));
        let music_dir = root.join("music");
        let dl_dir = root.join("downloads");
        let mut source = Settings::default();
        source.interface.backup_include_device_paths = true;
        source.interface.backup_device_path_handling = "Create".into();
        source
            .scanning
            .paths
            .push(camino::Utf8PathBuf::try_from(music_dir.clone()).unwrap());
        source.download.folder = Some(dl_dir.clone());
        let raw = export_bytes(&source, &ids(&["library", "download", "backup"]), true).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("devicePaths"));
        let pending = inspect(&raw).unwrap();
        assert!(pending.device_paths_for(&ids(&["library", "download"])).is_some());

        // "Ignore" mode must not create directories or modify local paths.
        let (ignored_scan, ignored_dl) = resolve_device_paths(
            pending.device_paths_for(&ids(&["library", "download"])).as_ref().unwrap(),
            &ids(&["library", "download"]),
            false,
        );
        assert!(ignored_scan.is_empty() && ignored_dl.is_none());
        assert!(!music_dir.exists() && !dl_dir.exists());

        // "Create" mode creates missing folders and applies valid local paths.
        let (created_scan, created_dl) = resolve_device_paths(
            pending.device_paths_for(&ids(&["library", "download"])).as_ref().unwrap(),
            &ids(&["library", "download"]),
            true,
        );
        assert_eq!(created_scan.len(), 1);
        assert!(created_dl.is_some());
        assert!(music_dir.is_dir() && dl_dir.is_dir());
        let mut receiver = Settings::default();
        assert!(apply_resolved_device_paths(&mut receiver, created_scan, created_dl));
        assert_eq!(receiver.scanning.paths.len(), 1);
        assert!(receiver.download.folder.is_some());
        let _ = fs::remove_dir_all(&root);
    }
}

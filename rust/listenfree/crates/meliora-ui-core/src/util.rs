use std::path::Path;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, Entity, Render, RenderImage, Rgba, SharedString};
use rustc_hash::FxHashMap;
use tracing::debug;

use crate::{
    components::icons::{VOLUME, VOLUME_OFF},
    models::PlaybackInfo,
};
use meliora_playback::{interface::PlaybackInterface, thread::PlaybackState};
use meliora_settings::SettingsGlobal;

/// 读取 `interface.reduced_motion`——动画降级的统一入口。
///
/// 消灭的是重复：此前 15 处各自铺开同一条六行设置链（还有两种拼写）。已经
/// 持有整份 `Settings` 的调用点（`scrollbar.rs`、`release_view.rs` 一次要读
/// 多个字段）直接读字段即可，不必再折到这里——那会多一次全局查找。
/// 设置随改随存，读取本身只是实体解引用，可以在 render 与帧回调里随手调用。
pub fn reduced_motion_enabled(cx: &App) -> bool {
    cx.global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .reduced_motion
}

/// The original global AppTheme motion rhythm. This scales decorative
/// transition durations, never audio time, lyrics timestamps or refresh Hz.
pub fn motion_style(cx: &App) -> meliora_settings::interface::UiMotionStyle {
    cx.global::<SettingsGlobal>().model.read(cx).interface.motion_style
}
pub fn bright_motion_style(cx: &App) -> bool { motion_style(cx).is_bright() }
pub fn motion_duration_ms(cx: &App, base: u64) -> u64 {
    motion_style(cx).duration_ms(base)
}

/// 读取 `interface.effective_full_width()`——库的三个视图（歌单、表格壳、曲目
/// 列表）曾各自铺开同一条五行链，且 `settings` 除这一个值外别无他用。
pub fn full_width_enabled(cx: &App) -> bool {
    cx.global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .effective_full_width()
}

/// 读取 `interface.two_column_library`。与上面两个同族：四处调用点只需要这一个值，
/// 却各自铺开同一条六行链；已经持有整份 `Settings` 的站点（`library.rs` 的
/// 双栏渲染、`release_view.rs`、`artist_detail_view.rs` 一次读多个字段）不算，
/// 折到这里反而多一次全局查找。
pub fn two_column_enabled(cx: &App) -> bool {
    cx.global::<SettingsGlobal>()
        .model
        .read(cx)
        .interface
        .two_column_library
}

/// 距可见窗口这么远之外的行仍保持缓存。在带内滚回去会复用已有的行实体，而不是在
/// UI 线程上重跑它们的 DB/stat 构建管线；这条带必须比任何视口都宽，
/// 这样可见的行永不会被修剪掉。
pub const VIEW_KEEP_AROUND: usize = 128;

pub fn prune_views<T>(
    views_model: &Entity<FxHashMap<usize, Entity<T>>>,
    render_counter: &Entity<usize>,
    current: usize,
    cx: &mut App,
) -> bool
where
    T: Render,
{
    let last = *render_counter.read(cx);
    let mut to_remove: Vec<usize> = Vec::new();
    let mut did_remove = false;

    // 修剪掉「上一窗口与当前窗口的并集再加 keep-around 带」之外的视图。
    // 两个滚动方向都能覆盖：向上（current < last）与以往行为完全一致，
    // 而向下滚动如今也会修剪远处上方的行，不再在长距离单向滚动时把整张表的
    // 行视图都累积下来。不要修剪第一个视图，这样与 uniform_list 仍能配合工作。
    let lower = last.min(current).saturating_sub(VIEW_KEEP_AROUND);
    let upper = last.max(current) + 1 + VIEW_KEEP_AROUND;
    for idx in views_model.read(cx).keys() {
        if (*idx < lower || *idx >= upper) && *idx != 0_usize {
            to_remove.push(*idx);
        }
    }

    if !to_remove.is_empty() {
        views_model.update(cx, |m, _| {
            for idx in to_remove {
                debug!("Removing view at index: {}", idx);
                did_remove |= m.remove(&idx).is_some();
            }
        });
    }

    // 更新渲染计数
    render_counter.update(cx, |m, _| {
        *m = current;
    });

    did_remove
}

pub fn create_or_retrieve_view<K: Copy + Eq + std::hash::Hash + 'static, T>(
    views_model: &Entity<FxHashMap<K, Entity<T>>>,
    key: K,
    creation_fn: impl FnOnce(&mut App) -> Entity<T>,
    cx: &mut App,
) -> Entity<T>
where
    T: Render,
{
    let view = views_model.read(cx).get(&key).cloned();
    match view {
        Some(view) => view,
        None => {
            let view = creation_fn(cx);
            views_model.update(cx, |m, _| {
                m.insert(key, view.clone());
            });
            view
        }
    }
}

/// 为一整批「所属元素已不存在」的图片丢掉它们的图集瓦片。与旧的
/// `drop_image_from_app` 不同，这里容忍回收过程中窗口消失（跳过而不是 panic），
/// 这在排空渲染缓存的逐出队列时很关键：缓存活得比任何单个窗口都久。
///
/// panic 的 drop 没有降级路径：构建配置设了 `panic = "abort"`（Cargo.toml），
/// 所以 `drop_image` 内部的 panic——例如 etagere 在图集回收某页之后的过期瓦片
/// 代际断言——会直接终止进程；什么都捕获不到，也泄漏不了。
pub fn reclaim_images_from_app(cx: &mut App, images: Vec<Arc<RenderImage>>) {
    if images.is_empty() {
        return;
    }
    cx.defer(move |cx| {
        for image in images {
            for window in cx.windows() {
                let image = image.clone();
                let _ = window.update(cx, move |_, window, _| {
                    let _ = window.drop_image(image);
                });
            }
        }
    });
}

pub fn reveal_path_for_file_manager(path: &Path, cx: &mut App) {
    #[cfg(windows)]
    {
        // Windows 的怪癖：路径可能带 `\\?\` 长路径前缀送达，交给文件管理器之前
        // 必须把它剥掉。
        let path_for_reveal = match path.to_string_lossy().strip_prefix("\\\\?\\") {
            Some(stripped) => PathBuf::from(stripped),
            None => path.to_path_buf(),
        };

        cx.reveal_path(path_for_reveal.as_path());
    }

    #[cfg(not(windows))]
    {
        cx.reveal_path(path);
    }
}

/// 把秒数拆成 (时, 分, 秒)；负输入钳位到零。
fn split_duration(secs: i64) -> (i64, i64, i64) {
    let secs = secs.max(0);
    (secs / 3_600, (secs % 3_600) / 60, secs % 60)
}

/// 紧凑时长格式：不足 1 小时为 "m:ss"（如 "2:22"、"0:45"），达到 1 小时为 "h:mm:ss"（如 "1:02:03"）。
/// 直接复用 [`format_duration`]，保证全 app（播放队列等）时长显示一致。
pub fn format_duration_compact(secs: i64) -> String {
    format_duration(secs, false)
}

/// 时长格式：达到 1 小时为 "h:mm:ss"；不足 1 小时为 "m:ss"，`pad_minutes` 为
/// true 时分钟补零成 "mm:ss"。
pub fn format_duration(secs: i64, pad_minutes: bool) -> String {
    let (hours, minutes, seconds) = split_duration(secs);

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else if pad_minutes {
        format!("{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// 共用跳转定位闸门（scrubber）：只有在曲目真的已加载（`duration_ms > 0`）且播放
/// 未停止时，才跳到当前曲目 `duration_ms`（换算成秒）的 `fraction` 处。播放栏
/// 的 scrubber（`controls::Scrubber`）与沉浸播放卡（`immersive::ImmersiveProgress`）
/// 都把它们的滑块 `on_change` 处理器汇入这里。只在交互时刻调用——绝不在渲染路径上。
pub fn seek_to_fraction(fraction: f64, duration_ms: u64, cx: &mut App) {
    if duration_ms == 0 {
        return;
    }
    if *cx.global::<PlaybackInfo>().playback_state.read(cx) == PlaybackState::Stopped {
        return;
    }
    cx.global::<PlaybackInterface>()
        .seek(fraction * duration_ms as f64 / 1_000.0);
}

/// 播放栏次级控件与沉浸播放卡共用的静音切换判定：`volume <= 0.0` 视为已静音；
/// 对已静音的按钮切换会恢复 `prev_volume`，对有声的则静音（音量 0.0）。
/// 返回 `(target_volume, icon_path)`；调用方保留自己的外观（tooltip、尺寸、悬停
/// 样式），只消费这个判定。纯函数、零分配。
pub fn volume_toggle_target(volume: f64, prev_volume: f64) -> (f64, &'static str) {
    if volume <= 0.0 {
        (prev_volume, VOLUME_OFF)
    } else {
        (0.0, VOLUME)
    }
}

/// 采样率徽章文本的三分支构造（沉浸页与播放栏 InfoSection 两处共用）：
/// ≥88.2k 追加 Hi-Res 标记、整千走整数 k、其余保留一位小数。纯函数；
/// 热路径调用方（沉浸页）自持按采样率整值键的缓存，本函数只管格式。
pub fn sample_rate_badge_text(sample_rate: u32) -> SharedString {
    let rate_khz = sample_rate as f32 / 1000.0;
    SharedString::from(if sample_rate >= 88_200 {
        format!("{rate_khz:.1}k Hi-Res")
    } else if sample_rate.is_multiple_of(1000) {
        format!("{}k", sample_rate / 1000)
    } else {
        format!("{rate_khz:.1}k")
    })
}

/// 已格式化时间标签的整秒缓存。这些标签每秒才变一次，而周围的视图在位置 tick 上
/// 以 ~30Hz 重渲染，所以把格式化好的标签集以整秒 `(position_secs, duration_secs)`
/// 为键保存，键不动就原样复用——失效点正好就是秒边界。对标签元组泛型：播放栏
/// scrubber 缓存三个标签（位置 / 时长 / 「剩余 -」），沉浸播放卡两个（已播 / 总长）。
/// 命中路径上的 `T: Clone` 是 `SharedString` 的引用计数自增，不是分配
/// （GPUI 热路径纪律）。
pub struct CachedTimeText<T> {
    position_secs: u64,
    duration_secs: u64,
    labels: T,
}

impl<T: Clone + Default> CachedTimeText<T> {
    /// 未播种的缓存：`u64::MAX` 这个键永远匹配不上真实的秒数，从而强制首次
    /// `resolve` 去构建。
    pub fn unseeded() -> Self {
        Self {
            position_secs: u64::MAX,
            duration_secs: u64::MAX,
            labels: T::default(),
        }
    }
}

impl<T: Clone> CachedTimeText<T> {
    /// 整秒键没变时返回缓存的标签，否则经 `build(position_secs, duration_secs)`
    /// 重建并存下结果。`build` 每个秒边界至多运行一次。
    pub fn resolve(
        &mut self,
        position_secs: u64,
        duration_secs: u64,
        build: impl FnOnce(u64, u64) -> T,
    ) -> T {
        if self.position_secs == position_secs && self.duration_secs == duration_secs {
            self.labels.clone()
        } else {
            let labels = build(position_secs, duration_secs);
            self.position_secs = position_secs;
            self.duration_secs = duration_secs;
            self.labels = labels.clone();
            labels
        }
    }
}

/// 封面主题色板（在 Oklab / Oklch 感知色彩空间内按色度 × 面积打分提取）：
/// 供主界面进度条/高亮按钮、播放详情页纯色/动态流转背景、黑胶光环与歌词主题色泛光共用。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverPalette {
    /// 浅色界面下的强调色（进度条、开关、激活图标；对白底具备良好对比度）。
    pub accent_light: Rgba,
    /// 深色界面与详情页下的强调色（进度条、光环、高亮图标；对深底明亮通透）。
    pub accent_dark: Rgba,
    /// 播放详情「纯色」背景底色（深邃克制的专辑同色系质感）。
    pub solid_bg: Rgba,
    /// 播放详情「纯色」背景柔和次级渐变色。
    pub solid_glow: Rgba,
    /// 播放详情「动态流转」三色氛围场 `[base, primary_orb, secondary_orb]`。
    pub flow_palette: [Rgba; 3],
    /// 歌词「主题色」泛光颜色（高明度、高纯净度光晕）。
    pub lyric_glow: Rgba,
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn srgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let lr = srgb_to_linear(r);
    let lg = srgb_to_linear(g);
    let lb = srgb_to_linear(b);
    let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).max(0.0).cbrt();
    let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).max(0.0).cbrt();
    let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).max(0.0).cbrt();
    (
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    )
}

#[inline]
fn oklab_to_linear_srgb(l_in: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let l_ = l_in + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l_in - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l_in - 0.0894841775 * a - 1.2914855480 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    (
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    )
}

/// 将 Oklch `(l, c, h_rad)` 安全裁剪回 sRGB 色域内（保持色相与明度，二分收敛最大可用色度），
/// 防止高饱和度直接截断单通道造成的偏色（如紫偏蓝、橙偏黄）。
fn oklch_to_rgba_gamut(l: f32, c: f32, h: f32) -> Rgba {
    let l = l.clamp(0.0, 1.0);
    let c = c.max(0.0);
    let (sin_h, cos_h) = h.sin_cos();
    let in_gamut = |chroma: f32| {
        let (r, g, b) = oklab_to_linear_srgb(l, chroma * cos_h, chroma * sin_h);
        r >= -1e-4 && r <= 1.0001 && g >= -1e-4 && g <= 1.0001 && b >= -1e-4 && b <= 1.0001
    };
    let final_c = if in_gamut(c) {
        c
    } else {
        let (mut lo, mut hi) = (0.0f32, c);
        for _ in 0..12 {
            let mid = (lo + hi) * 0.5;
            if in_gamut(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    };
    let (lr, lg, lb) = oklab_to_linear_srgb(l, final_c * cos_h, final_c * sin_h);
    Rgba::new(linear_to_srgb(lr), linear_to_srgb(lg), linear_to_srgb(lb), 1.0)
}

fn palette_from_oklch_pair(
    primary: (f32, f32, f32),
    secondary: (f32, f32, f32),
    mean: (f32, f32, f32),
    achromatic: bool,
) -> CoverPalette {
    if achromatic {
        // 黑白/灰阶封面：保留优雅克制的冷银灰与深石墨基调，避免强行造出虚假彩色。
        let neutral_h = 4.35; // 极淡冷蓝灰
        return CoverPalette {
            accent_light: oklch_to_rgba_gamut(0.42, 0.025, neutral_h),
            accent_dark: oklch_to_rgba_gamut(0.84, 0.022, neutral_h),
            solid_bg: oklch_to_rgba_gamut(0.22, 0.014, neutral_h),
            solid_glow: oklch_to_rgba_gamut(0.30, 0.018, neutral_h),
            flow_palette: [
                oklch_to_rgba_gamut(0.18, 0.012, neutral_h),
                oklch_to_rgba_gamut(0.34, 0.020, neutral_h),
                oklch_to_rgba_gamut(0.28, 0.018, neutral_h + 0.5),
            ],
            lyric_glow: oklch_to_rgba_gamut(0.88, 0.018, neutral_h),
        };
    }

    let (pl, pc, ph) = primary;
    let (sl, sc, sh) = secondary;
    let (ml, mc, mh) = mean;

    // 浅色强调色（Material Light Primary Tone ~45-52）：色彩纯净、白底清晰可读。
    let accent_light = oklch_to_rgba_gamut(
        (0.46 + (pl - 0.5) * 0.14).clamp(0.42, 0.55),
        (pc * 1.15).clamp(0.11, 0.21),
        ph,
    );
    // 深色/详情页强调色（Material Dark Primary Tone ~72-80）：通透耐看、不刺眼。
    let accent_dark = oklch_to_rgba_gamut(
        (0.74 + (pl - 0.5) * 0.10).clamp(0.69, 0.80),
        (pc * 1.10).clamp(0.11, 0.19),
        ph,
    );
    // 歌词高亮颜色（字体本身 + 泛光）：在暗底上清晰鲜明、色相一眼可辨而不刺眼。
    let lyric_glow = oklch_to_rgba_gamut(
        (0.75 + (pl - 0.5) * 0.08).clamp(0.71, 0.81),
        (pc * 1.38).clamp(0.16, 0.24),
        ph,
    );
    // 详情页「纯色」背景：保留专辑真实色相的深邃哑光色，兼顾白色歌词超高对比度。
    let solid_l = (0.24 + (ml - 0.45) * 0.08).clamp(0.21, 0.29);
    let solid_c = (pc * 0.58).clamp(0.042, 0.095);
    let solid_bg = oklch_to_rgba_gamut(solid_l, solid_c, ph);
    let solid_glow = oklch_to_rgba_gamut(
        (solid_l + 0.09).clamp(0.29, 0.38),
        (sc.max(pc * 0.8) * 0.62).clamp(0.05, 0.11),
        sh,
    );
    // 详情页「动态流转」三色氛围场：深邃丝绒底色 + 鲜明通透的主/副流光色块，避免灰蒙混沌。
    let flow_base = oklch_to_rgba_gamut(
        (0.14 + (ml - 0.45) * 0.05).clamp(0.11, 0.18),
        (mc.max(pc * 0.42) * 0.56).clamp(0.036, 0.082),
        if mc > 0.03 { mh } else { ph },
    );
    let flow_a = oklch_to_rgba_gamut(
        (0.57 + (pl - 0.5) * 0.12).clamp(0.50, 0.65),
        (pc * 1.22).clamp(0.15, 0.225),
        ph,
    );
    let flow_b = oklch_to_rgba_gamut(
        (0.49 + (sl - 0.5) * 0.12).clamp(0.42, 0.57),
        (sc.max(pc * 0.88) * 1.15).clamp(0.135, 0.21),
        sh,
    );

    CoverPalette {
        accent_light,
        accent_dark,
        solid_bg,
        solid_glow,
        flow_palette: [flow_base, flow_a, flow_b],
        lyric_glow,
    }
}

/// 从用户自选纯色（`RRGGBB` 或 `RRGGBBAA` 高 24 位）派生协调的 UI 主题色板。
pub fn cover_palette_from_rgb(rgb24: u32) -> CoverPalette {
    let r = ((rgb24 >> 16) & 0xff) as f32 / 255.0;
    let g = ((rgb24 >> 8) & 0xff) as f32 / 255.0;
    let b = (rgb24 & 0xff) as f32 / 255.0;
    let (l, a, bb) = srgb_to_oklab(r, g, b);
    let c = (a * a + bb * bb).sqrt();
    let h = bb.atan2(a);
    let achromatic = c < 0.025;
    let secondary = ((l + 0.06).clamp(0.25, 0.75), (c * 0.85).max(0.04), h + 0.55);
    palette_from_oklch_pair((l, c, h), secondary, (l, c, h), achromatic)
}

/// Oklch 感知色彩空间封面主题色板提取（BGRA `RenderImage`）。
/// 参考 Material Color Utilities 的色相占比加权 + 色度评分，避开灰黑噪点，
/// 输出既忠实于封面色调又柔和耐看的完整 UI/背景色板。
pub fn extract_cover_palette(image: &RenderImage) -> Option<CoverPalette> {
    let bytes = image.as_bytes(0)?;
    if bytes.is_empty() {
        return None;
    }
    extract_cover_palette_bgra(bytes)
}

fn extract_cover_palette_bgra(bytes: &[u8]) -> Option<CoverPalette> {
    let pixel_count = bytes.len() / 4;
    if pixel_count == 0 {
        return None;
    }
    const HUE_BINS: usize = 24;
    const LIGHT_BINS: usize = 4;
    const TOTAL_BINS: usize = HUE_BINS * LIGHT_BINS;
    #[derive(Clone, Copy, Default)]
    struct Bin {
        sum_l: f64,
        sum_a: f64,
        sum_b: f64,
        weight: f64,
        count: u32,
    }
    let mut bins = [Bin::default(); TOTAL_BINS];
    let mut hue_pop = [0u32; HUE_BINS];
    let mut mean_l = 0.0f64;
    let mut mean_a = 0.0f64;
    let mut mean_b = 0.0f64;
    let mut total_pixels = 0u32;
    let mut chromatic_pixels = 0u32;

    let stride = pixel_count.div_ceil(3000).max(1);
    for pixel in bytes.as_chunks::<4>().0.iter().step_by(stride) {
        if pixel[3] < 128 {
            continue;
        }
        let r = pixel[2] as f32 / 255.0;
        let g = pixel[1] as f32 / 255.0;
        let b = pixel[0] as f32 / 255.0;
        let (l, a, bb) = srgb_to_oklab(r, g, b);
        mean_l += l as f64;
        mean_a += a as f64;
        mean_b += bb as f64;
        total_pixels += 1;

        let c = (a * a + bb * bb).sqrt();
        if c < 0.030 || l < 0.12 || l > 0.94 {
            continue;
        }
        chromatic_pixels += 1;
        let h_norm = bb.atan2(a).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        let h_bin = ((h_norm * HUE_BINS as f32).floor() as usize).min(HUE_BINS - 1);
        let l_bin = (((l - 0.12) / 0.82 * LIGHT_BINS as f32).floor() as usize).min(LIGHT_BINS - 1);
        hue_pop[h_bin] += 1;

        let w = (0.35 + (c as f64) * 5.0) * (1.0 - ((l as f64) - 0.54).abs().min(0.45));
        let slot = &mut bins[h_bin * LIGHT_BINS + l_bin];
        slot.sum_l += (l as f64) * w;
        slot.sum_a += (a as f64) * w;
        slot.sum_b += (bb as f64) * w;
        slot.weight += w;
        slot.count += 1;
    }

    if total_pixels == 0 {
        return None;
    }
    let ml = (mean_l / total_pixels as f64) as f32;
    let ma = (mean_a / total_pixels as f64) as f32;
    let mb = (mean_b / total_pixels as f64) as f32;
    let mc = (ma * ma + mb * mb).sqrt();
    let mh = mb.atan2(ma);

    if chromatic_pixels == 0 || (chromatic_pixels as f32 / total_pixels as f32) < 0.015 {
        return Some(palette_from_oklch_pair((ml, mc, mh), (ml, mc, mh), (ml, mc, mh), true));
    }

    // 30° 平滑色相窗口占比（类似 Material Color Utilities 的 excited hue proportion）。
    let mut excited = [0.0f32; HUE_BINS];
    for i in 0..HUE_BINS {
        let prev = (i + HUE_BINS - 1) % HUE_BINS;
        let next = (i + 1) % HUE_BINS;
        excited[i] =
            (hue_pop[prev] + hue_pop[i] + hue_pop[next]) as f32 / chromatic_pixels as f32;
    }

    let mut candidates: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(32);
    for (idx, bin) in bins.iter().enumerate() {
        if bin.count == 0 || bin.weight <= 0.0 {
            continue;
        }
        let h_bin = idx / LIGHT_BINS;
        let l = (bin.sum_l / bin.weight) as f32;
        let a = (bin.sum_a / bin.weight) as f32;
        let b = (bin.sum_b / bin.weight) as f32;
        let c = (a * a + b * b).sqrt();
        let h = b.atan2(a);
        let pop = (bin.count as f32 / chromatic_pixels as f32).max(0.001);
        let hue_share = excited[h_bin].max(pop);
        // Material 风格：高色度优先，同时对真实大面积色相给予稳定加权，抑制孤立噪点。
        let chroma_term = (c / 0.16).min(1.55).powf(0.85);
        let lightness_term = 1.0 - ((l - 0.54).abs() * 0.65).min(0.42);
        let score = hue_share.powf(0.55) * (0.28 + chroma_term) * lightness_term;
        candidates.push((score, l, c, h));
    }
    candidates.sort_by(|x, y| y.0.total_cmp(&x.0));

    let Some(&(_, pl, pc, ph)) = candidates.first() else {
        return Some(palette_from_oklch_pair((ml, mc, mh), (ml, mc, mh), (ml, mc, mh), true));
    };

    // 挑选与主色色相拉开 ≥38° 的高分伴随色；单色封面则合成邻近和谐色。
    let hue_diff = |h1: f32, h2: f32| {
        let d = (h1 - h2).rem_euclid(std::f32::consts::TAU);
        d.min(std::f32::consts::TAU - d)
    };
    let secondary = candidates
        .iter()
        .skip(1)
        .find(|&&(_, _, c, h)| c >= 0.045 && hue_diff(ph, h) >= 0.66)
        .map(|&(_, l, c, h)| (l, c, h))
        .unwrap_or_else(|| {
            (
                (pl + if pl > 0.55 { -0.12 } else { 0.12 }).clamp(0.25, 0.80),
                (pc * 0.92).clamp(0.08, 0.20),
                ph + 0.95,
            )
        });

    Some(palette_from_oklch_pair((pl, pc, ph), secondary, (ml, mc, mh), false))
}

/// 封面主题色提取（BGRA `RenderImage`）：返回适合暗底/高亮展示的封面主强调色。
pub fn extract_accent(image: &RenderImage) -> Option<Rgba> {
    let bytes = image.as_bytes(0)?;
    if bytes.is_empty() {
        return None;
    }
    dominant_accent_bgra(bytes)
}

fn dominant_accent_bgra(bytes: &[u8]) -> Option<Rgba> {
    extract_cover_palette_bgra(bytes).map(|p| p.accent_dark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_time_text_reuses_labels_until_second_moves() {
        let mut cache = CachedTimeText::unseeded();
        let first = cache.resolve(1, 60, |p, d| format!("{p}/{d}"));
        assert_eq!(first, "1/60");
        // 同一个整秒键：交回缓存的那一组，`build` 不会重跑。
        let again = cache.resolve(1, 60, |_, _| String::from("rebuilt"));
        assert_eq!(again, "1/60");
        // 秒边界移动了：用新键重建。
        let moved = cache.resolve(2, 60, |p, d| format!("{p}/{d}"));
        assert_eq!(moved, "2/60");
        // 键的两半中任一半移动都会使其失效。
        let duration_moved = cache.resolve(2, 61, |p, d| format!("{p}/{d}"));
        assert_eq!(duration_moved, "2/61");
    }

    /// 把单个 BGRA 像素重复 `count` 次铺成原始字节缓冲。
    fn repeated_pixel(pixel: [u8; 4], count: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(count * 4);
        for _ in 0..count {
            bytes.extend_from_slice(&pixel);
        }
        bytes
    }

    #[test]
    fn dominant_accent_prefers_saturated_pixels() {
        // BGRA：大多是灰像素，夹着鲜艳的红——红色必须胜出。
        let grey = [128u8, 128, 128, 255];
        let red = [40u8, 30, 220, 255];
        let mut bytes = repeated_pixel(grey, 100);
        bytes.extend(repeated_pixel(red, 20));
        let accent = dominant_accent_bgra(&bytes).unwrap();
        assert!(accent.red > 0.65, "red channel should dominate: {accent:?}");
        assert!(accent.red > accent.green * 1.4 && accent.red > accent.blue * 1.4);
    }

    #[test]
    fn dominant_accent_ignores_transparent_pixels() {
        let bytes = repeated_pixel([0, 0, 0, 0], 32);
        assert!(dominant_accent_bgra(&bytes).is_none());
    }

    #[test]
    fn dominant_accent_lifts_dark_winners() {
        // 只有一桶接近纯黑：提升必须把亮度抬起来。
        let dark = [10u8, 12, 16, 255];
        let bytes = repeated_pixel(dark, 64);
        let accent = dominant_accent_bgra(&bytes).unwrap();
        let luminance = 0.2126 * accent.red + 0.7152 * accent.green + 0.0722 * accent.blue;
        assert!(
            luminance >= 0.34,
            "dark accent should be lifted: {accent:?}"
        );
    }

    #[test]
    fn cover_palette_extracts_distinct_two_tone_flow_and_readable_solid_bg() {
        // BGRA: blue + warm orange cover
        let mut bytes = repeated_pixel([230, 110, 30, 255], 120);
        bytes.extend(repeated_pixel([40, 130, 235, 255], 80));
        let p = extract_cover_palette_bgra(&bytes).unwrap();
        // Solid background stays deep for white lyric legibility
        let solid_lum = 0.2126 * p.solid_bg.red + 0.7152 * p.solid_bg.green + 0.0722 * p.solid_bg.blue;
        assert!(solid_lum > 0.02 && solid_lum < 0.22, "solid_bg should be rich & dark: {:?}", p.solid_bg);
        // Light accent is darker than dark accent for opposite surface polarity
        let light_lum = 0.2126 * p.accent_light.red + 0.7152 * p.accent_light.green + 0.0722 * p.accent_light.blue;
        let dark_lum = 0.2126 * p.accent_dark.red + 0.7152 * p.accent_dark.green + 0.0722 * p.accent_dark.blue;
        assert!(dark_lum > light_lum, "dark accent should be lighter than light accent");
        // Flow palette produces distinct orbs
        let [base, a, b] = p.flow_palette;
        let dist = (a.red - b.red).abs() + (a.green - b.green).abs() + (a.blue - b.blue).abs();
        assert!(dist > 0.30, "flow orbs should separate hues: a={a:?} b={b:?}");
        assert!(base.red + base.green + base.blue < a.red + a.green + a.blue);
    }
}

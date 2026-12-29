//! 零分配空间音效与声场处理器（运行在播放线程的设备采样率平面缓冲上）。
//!
//! 处理链顺序：
//! 1. 80 Hz 低频搁架 (`bass_boost_db`) + 3.0 kHz 人声临场搁架 (`vocal_clarity_db`)
//! 2. Mid-Side 立体声声场宽度 (`stereo_width`) 与等功率能量补偿
//! 3. Meier 风格自然耳机串扰 (`crossfeed`, ~700 Hz 低通异侧交叉)
//! 4. 立体声 Freeverb/Schroeder 房间混响（每声道 4 并联阻尼梳状滤波器 + 2 串联全通扩散器，
//!    带左右声道立体声扩展偏移）
//!
//! 旁路（`!enabled`）时按位直通、零开销；`process()` 热路径零堆分配。

use std::f64::consts::PI;

use meliora_settings::spatial::SpatialAudioSettings;

/// 参数平滑子块大小（48 kHz 下约 2.7 ms）。
const SUB_BLOCK_FRAMES: usize = 128;
/// 单极点参数平滑时间常数（秒）。
const SMOOTHING_TAU_SECONDS: f64 = 0.025;
/// 收敛判定的绝对容差。
const CONVERGENCE_EPS: f64 = 1e-4;
const DENORMAL_THRESHOLD: f64 = 1e-30;

const BASS_SHELF_HZ: f64 = 80.0;
const VOCAL_SHELF_HZ: f64 = 3_000.0;
const CROSSFEED_CUTOFF_HZ: f64 = 700.0;
/// Meier 自然串扰最大异侧馈送系数（约 -9.1 dB）。
const CROSSFEED_MAX_BLEED: f64 = 0.35;

/// Freeverb 基准采样率与经典互质延迟线长度（44.1 kHz 采样点数）。
const BASE_SAMPLE_RATE: f64 = 44_100.0;
const COMB_DELAYS_44K: [usize; 4] = [1116, 1277, 1422, 1617];
const ALLPASS_DELAYS_44K: [usize; 2] = [556, 441];
const STEREO_SPREAD_44K: usize = 23;
const ALLPASS_FEEDBACK: f64 = 0.5;
/// 4 路并联梳状滤波器的输入归一化增益，避免多路叠加削波。
const REVERB_INPUT_GAIN: f64 = 0.22;

#[inline]
fn flush_denormal(x: f64) -> f64 {
    if x.abs() < DENORMAL_THRESHOLD {
        0.0
    } else {
        x
    }
}

#[inline]
fn smoothing_coeff(sample_rate: f64) -> f64 {
    let fs = sample_rate.clamp(8_000.0, 384_000.0);
    1.0 - (-(SUB_BLOCK_FRAMES as f64) / (fs * SMOOTHING_TAU_SECONDS)).exp()
}

#[inline]
fn crossfeed_alpha(sample_rate: f64) -> f64 {
    let fs = sample_rate.clamp(8_000.0, 384_000.0);
    let cutoff = CROSSFEED_CUTOFF_HZ.min(0.45 * fs);
    1.0 - (-2.0 * PI * cutoff / fs).exp()
}

#[inline]
fn scale_delay(base_44k: usize, sample_rate: f64) -> usize {
    let fs = sample_rate.clamp(8_000.0, 384_000.0);
    ((base_44k as f64 * (fs / BASE_SAMPLE_RATE)).round() as usize).max(1)
}

/// 归一化（a0 = 1）搁架双二阶系数。
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShelfBiquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    identity: bool,
}

impl ShelfBiquad {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
        identity: true,
    };

    /// RBJ Audio EQ Cookbook 低频搁架（slope S = 1.0，平滑无过冲）。
    fn low_shelf(sample_rate: f64, frequency: f64, gain_db: f64) -> Self {
        if !gain_db.is_finite() || gain_db.abs() < 1e-5 {
            return Self::IDENTITY;
        }
        let fs = sample_rate.clamp(8_000.0, 384_000.0);
        let f0 = frequency.clamp(10.0, 0.45 * fs);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega = 2.0 * PI * f0 / fs;
        let (sin, cos) = omega.sin_cos();
        // S = 1.0 => alpha = sin(omega) / sqrt(2)
        let two_sqrt_a_alpha = (2.0 * a).sqrt() * sin;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos);
        let a2 = (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            identity: false,
        }
    }

    /// RBJ Audio EQ Cookbook 高频/临场搁架（slope S = 1.0）。
    fn high_shelf(sample_rate: f64, frequency: f64, gain_db: f64) -> Self {
        if !gain_db.is_finite() || gain_db.abs() < 1e-5 {
            return Self::IDENTITY;
        }
        let fs = sample_rate.clamp(8_000.0, 384_000.0);
        let f0 = frequency.clamp(10.0, 0.45 * fs);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega = 2.0 * PI * f0 / fs;
        let (sin, cos) = omega.sin_cos();
        let two_sqrt_a_alpha = (2.0 * a).sqrt() * sin;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos);
        let a2 = (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            identity: false,
        }
    }

    #[inline]
    fn process(&self, x: f64, state: &mut BiquadState) -> f64 {
        let y = self.b0 * x + state.s1;
        state.s1 = self.b1 * x - self.a1 * y + state.s2;
        state.s2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    s1: f64,
    s2: f64,
}

impl BiquadState {
    #[inline]
    fn flush_denormals(&mut self) {
        self.s1 = flush_denormal(self.s1);
        self.s2 = flush_denormal(self.s2);
    }
}

/// 预分配环形缓冲阻尼梳状滤波器（Freeverb LBCF）。
struct CombFilter {
    buffer: Vec<f64>,
    idx: usize,
    filter_store: f64,
}

impl CombFilter {
    fn new(delay_len: usize) -> Self {
        Self {
            buffer: vec![0.0; delay_len.max(1)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    fn resize(&mut self, delay_len: usize) {
        let len = delay_len.max(1);
        self.buffer.clear();
        self.buffer.resize(len, 0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }

    #[inline]
    fn process(&mut self, input: f64, feedback: f64, damp1: f64, damp2: f64) -> f64 {
        let output = self.buffer[self.idx];
        self.filter_store = output * damp2 + self.filter_store * damp1;
        self.buffer[self.idx] = input + self.filter_store * feedback;
        self.idx += 1;
        if self.idx >= self.buffer.len() {
            self.idx = 0;
        }
        output
    }

    #[inline]
    fn flush_denormals(&mut self) {
        self.filter_store = flush_denormal(self.filter_store);
    }
}

/// 预分配环形缓冲全通扩散器（Schroeder / Freeverb Allpass）。
struct AllpassFilter {
    buffer: Vec<f64>,
    idx: usize,
}

impl AllpassFilter {
    fn new(delay_len: usize) -> Self {
        Self {
            buffer: vec![0.0; delay_len.max(1)],
            idx: 0,
        }
    }

    fn resize(&mut self, delay_len: usize) {
        let len = delay_len.max(1);
        self.buffer.clear();
        self.buffer.resize(len, 0.0);
        self.idx = 0;
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.idx = 0;
    }

    #[inline]
    fn process(&mut self, input: f64) -> f64 {
        let buf_out = self.buffer[self.idx];
        let output = -input + buf_out;
        self.buffer[self.idx] = input + buf_out * ALLPASS_FEEDBACK;
        self.idx += 1;
        if self.idx >= self.buffer.len() {
            self.idx = 0;
        }
        output
    }
}

/// 单声道 Freeverb 混响支路：4 并联阻尼梳状 + 2 串联全通。
struct ReverbChannel {
    combs: [CombFilter; 4],
    allpasses: [AllpassFilter; 2],
}

impl ReverbChannel {
    fn new(sample_rate: f64, stereo_offset_44k: usize) -> Self {
        Self {
            combs: COMB_DELAYS_44K
                .map(|d| CombFilter::new(scale_delay(d + stereo_offset_44k, sample_rate))),
            allpasses: ALLPASS_DELAYS_44K
                .map(|d| AllpassFilter::new(scale_delay(d + stereo_offset_44k, sample_rate))),
        }
    }

    fn set_sample_rate(&mut self, sample_rate: f64, stereo_offset_44k: usize) {
        for (comb, base) in self.combs.iter_mut().zip(COMB_DELAYS_44K) {
            comb.resize(scale_delay(base + stereo_offset_44k, sample_rate));
        }
        for (ap, base) in self.allpasses.iter_mut().zip(ALLPASS_DELAYS_44K) {
            ap.resize(scale_delay(base + stereo_offset_44k, sample_rate));
        }
    }

    fn reset(&mut self) {
        for comb in &mut self.combs {
            comb.reset();
        }
        for ap in &mut self.allpasses {
            ap.reset();
        }
    }

    #[inline]
    fn process(&mut self, input: f64, feedback: f64, damp1: f64, damp2: f64) -> f64 {
        let mut sum = 0.0;
        for comb in &mut self.combs {
            sum += comb.process(input, feedback, damp1, damp2);
        }
        let mut out = sum;
        for ap in &mut self.allpasses {
            out = ap.process(out);
        }
        out
    }

    #[inline]
    fn flush_denormals(&mut self) {
        for comb in &mut self.combs {
            comb.flush_denormals();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SmoothedSpatial {
    stereo_width: f64,
    room_size: f64,
    room_mix: f64,
    crossfeed: f64,
    bass_boost_db: f64,
    vocal_clarity_db: f64,
}

impl SmoothedSpatial {
    fn from_settings(s: &SpatialAudioSettings) -> Self {
        let mut clean = *s;
        clean.sanitize();
        Self {
            stereo_width: f64::from(clean.stereo_width),
            room_size: f64::from(clean.room_size),
            room_mix: f64::from(clean.room_mix),
            crossfeed: f64::from(clean.crossfeed),
            bass_boost_db: f64::from(clean.bass_boost_db),
            vocal_clarity_db: f64::from(clean.vocal_clarity_db),
        }
    }

    #[inline]
    fn step_toward(&mut self, target: &Self, coeff: f64) {
        self.stereo_width += (target.stereo_width - self.stereo_width) * coeff;
        self.room_size += (target.room_size - self.room_size) * coeff;
        self.room_mix += (target.room_mix - self.room_mix) * coeff;
        self.crossfeed += (target.crossfeed - self.crossfeed) * coeff;
        self.bass_boost_db += (target.bass_boost_db - self.bass_boost_db) * coeff;
        self.vocal_clarity_db += (target.vocal_clarity_db - self.vocal_clarity_db) * coeff;
    }

    #[inline]
    fn converged_with(&self, target: &Self) -> bool {
        (self.stereo_width - target.stereo_width).abs() <= CONVERGENCE_EPS
            && (self.room_size - target.room_size).abs() <= CONVERGENCE_EPS
            && (self.room_mix - target.room_mix).abs() <= CONVERGENCE_EPS
            && (self.crossfeed - target.crossfeed).abs() <= CONVERGENCE_EPS
            && (self.bass_boost_db - target.bass_boost_db).abs() <= CONVERGENCE_EPS
            && (self.vocal_clarity_db - target.vocal_clarity_db).abs() <= CONVERGENCE_EPS
    }
}

/// 零分配空间声场处理器。
pub struct SpatialProcessor {
    sample_rate: f64,
    channels: usize,
    enabled: bool,
    last_config: Option<SpatialAudioSettings>,
    current: SmoothedSpatial,
    target: SmoothedSpatial,
    moving: bool,
    smoothing_coeff: f64,
    crossfeed_alpha: f64,
    bass_biquad: ShelfBiquad,
    vocal_biquad: ShelfBiquad,
    bass_states: Vec<BiquadState>,
    vocal_states: Vec<BiquadState>,
    /// Meier 自然串扰的 1 阶低通差分状态：lp(L - R)。
    cf_lp_diff: f64,
    reverb_left: ReverbChannel,
    reverb_right: ReverbChannel,
    /// 混响延迟线是否有非零尾音需要清零。
    reverb_dirty: bool,
}

impl SpatialProcessor {
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        let ch = channels.max(1);
        let default_params = SmoothedSpatial::from_settings(&SpatialAudioSettings::default());
        Self {
            sample_rate: fs,
            channels: ch,
            enabled: false,
            last_config: None,
            current: default_params,
            target: default_params,
            moving: false,
            smoothing_coeff: smoothing_coeff(fs),
            crossfeed_alpha: crossfeed_alpha(fs),
            bass_biquad: ShelfBiquad::IDENTITY,
            vocal_biquad: ShelfBiquad::IDENTITY,
            bass_states: vec![BiquadState::default(); ch],
            vocal_states: vec![BiquadState::default(); ch],
            cf_lp_diff: 0.0,
            reverb_left: ReverbChannel::new(fs, 0),
            reverb_right: ReverbChannel::new(fs, STEREO_SPREAD_44K),
            reverb_dirty: false,
        }
    }

    /// 空间处理器当前是否对信号产生可听改变（供后置频谱与削波检测门控）。
    pub fn audible(&self) -> bool {
        if !self.enabled {
            return false;
        }
        let active = |p: &SmoothedSpatial| {
            (p.stereo_width - 1.0).abs() > 1e-4
                || p.room_mix > 1e-4
                || p.crossfeed > 1e-4
                || p.bass_boost_db > 1e-4
                || p.vocal_clarity_db > 1e-4
        };
        active(&self.current) || active(&self.target)
    }

    pub fn set_config(&mut self, config: &SpatialAudioSettings) {
        let mut clean = *config;
        clean.sanitize();
        if self.last_config == Some(clean) {
            return;
        }
        let toggled = clean.enabled != self.enabled;
        self.enabled = clean.enabled;
        self.last_config = Some(clean);
        let next_target = SmoothedSpatial::from_settings(&clean);
        self.target = next_target;

        if toggled {
            // 开关切换时自动清零延迟线与滤波器状态，杜绝陈旧混响尾音或爆音。
            self.reset();
            self.current = next_target;
            self.moving = false;
            self.recompute_shelves();
        } else if !self.enabled {
            self.current = next_target;
            self.moving = false;
            self.recompute_shelves();
        } else {
            self.moving = !self.current.converged_with(&self.target);
        }
    }

    /// 复位所有滤波器状态与混响延迟线（跳转、暂停恢复、采样率变更或开关切换）。
    pub fn reset(&mut self) {
        self.bass_states.fill(BiquadState::default());
        self.vocal_states.fill(BiquadState::default());
        self.cf_lp_diff = 0.0;
        self.reverb_left.reset();
        self.reverb_right.reset();
        self.reverb_dirty = false;
    }

    /// 采样率变更时重新缩放延迟线长度、更新系数并复位状态。
    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        if !sample_rate.is_finite() || sample_rate <= 0.0 || sample_rate == self.sample_rate {
            return;
        }
        self.sample_rate = sample_rate;
        self.smoothing_coeff = smoothing_coeff(sample_rate);
        self.crossfeed_alpha = crossfeed_alpha(sample_rate);
        self.reverb_left.set_sample_rate(sample_rate, 0);
        self.reverb_right
            .set_sample_rate(sample_rate, STEREO_SPREAD_44K);
        self.recompute_shelves();
        self.reset();
    }

    /// 按设备声道数调整每声道搁架滤波器状态并复位。
    pub fn set_channel_count(&mut self, channels: usize) {
        let ch = channels.max(1);
        if ch == self.channels {
            return;
        }
        self.channels = ch;
        self.bass_states.resize(ch, BiquadState::default());
        self.vocal_states.resize(ch, BiquadState::default());
        self.reset();
    }

    #[inline]
    fn recompute_shelves(&mut self) {
        self.bass_biquad =
            ShelfBiquad::low_shelf(self.sample_rate, BASS_SHELF_HZ, self.current.bass_boost_db);
        self.vocal_biquad = ShelfBiquad::high_shelf(
            self.sample_rate,
            VOCAL_SHELF_HZ,
            self.current.vocal_clarity_db,
        );
    }

    /// 就地处理 `frames` 个平面样本。旁路时严格按位直通、零开销；全程零堆分配。
    pub fn process(&mut self, planar: &mut [Vec<f64>], frames: usize) {
        if !self.enabled || frames == 0 || planar.is_empty() {
            return;
        }

        let channels = self.channels.min(planar.len());
        let max_frames = planar
            .iter()
            .take(channels)
            .map(Vec::len)
            .min()
            .unwrap_or(0)
            .min(frames);
        if max_frames == 0 {
            return;
        }

        let mut offset = 0;
        while offset < max_frames {
            let n = SUB_BLOCK_FRAMES.min(max_frames - offset);

            let prev_bass = self.current.bass_boost_db;
            let prev_vocal = self.current.vocal_clarity_db;
            if self.moving {
                self.current.step_toward(&self.target, self.smoothing_coeff);
                if self.current.converged_with(&self.target) {
                    self.current = self.target;
                    self.moving = false;
                }
                if (self.current.bass_boost_db - prev_bass).abs() > 1e-6
                    || (self.current.vocal_clarity_db - prev_vocal).abs() > 1e-6
                {
                    self.recompute_shelves();
                }
            }

            // 1. 80 Hz 低频搁架 + 3 kHz 人声临场搁架（所有声道）
            if !self.bass_biquad.identity {
                for ch in 0..channels {
                    let state = &mut self.bass_states[ch];
                    for sample in &mut planar[ch][offset..offset + n] {
                        *sample = self.bass_biquad.process(*sample, state);
                    }
                    state.flush_denormals();
                }
            }
            if !self.vocal_biquad.identity {
                for ch in 0..channels {
                    let state = &mut self.vocal_states[ch];
                    for sample in &mut planar[ch][offset..offset + n] {
                        *sample = self.vocal_biquad.process(*sample, state);
                    }
                    state.flush_denormals();
                }
            }

            // 2. Mid-Side 立体声宽度 + 3. Meier 耳机自然串扰（立体声前置对）
            if channels >= 2 {
                let width = self.current.stereo_width;
                let width_active = (width - 1.0).abs() > 1e-5;
                let width_comp = if width > 1.0 {
                    (2.0 / (1.0 + width * width)).sqrt()
                } else {
                    1.0
                };
                let cf_bleed = self.current.crossfeed * CROSSFEED_MAX_BLEED;
                let cf_active = cf_bleed > 1e-5;
                let cf_alpha = self.crossfeed_alpha;

                let (left_slice, right_rest) = planar.split_at_mut(1);
                let left = &mut left_slice[0][offset..offset + n];
                let right = &mut right_rest[0][offset..offset + n];

                if width_active || cf_active {
                    for i in 0..n {
                        let mut l = left[i];
                        let mut r = right[i];

                        if width_active {
                            let m = 0.5 * (l + r);
                            let s = 0.5 * (l - r) * width;
                            l = (m + s) * width_comp;
                            r = (m - s) * width_comp;
                        }

                        if cf_active {
                            self.cf_lp_diff += cf_alpha * ((l - r) - self.cf_lp_diff);
                            l -= cf_bleed * self.cf_lp_diff;
                            r += cf_bleed * self.cf_lp_diff;
                        }

                        left[i] = l;
                        right[i] = r;
                    }
                    self.cf_lp_diff = flush_denormal(self.cf_lp_diff);
                } else if self.cf_lp_diff != 0.0 {
                    self.cf_lp_diff = 0.0;
                }

                // 4. 立体声 Freeverb/Schroeder 房间混响
                let wet = self.current.room_mix;
                if wet > 1e-5 {
                    let room_size = self.current.room_size;
                    let feedback = 0.68 + 0.24 * room_size;
                    let damp1 = 0.45 - 0.25 * room_size;
                    let damp2 = 1.0 - damp1;
                    let dry_gain = 1.0 - 0.35 * wet;
                    let wet_gain = wet * 0.85;

                    for i in 0..n {
                        let l = left[i];
                        let r = right[i];
                        let in_l = (0.75 * l + 0.25 * r) * REVERB_INPUT_GAIN;
                        let in_r = (0.75 * r + 0.25 * l) * REVERB_INPUT_GAIN;
                        let rev_l = self.reverb_left.process(in_l, feedback, damp1, damp2);
                        let rev_r = self.reverb_right.process(in_r, feedback, damp1, damp2);
                        left[i] = l * dry_gain + rev_l * wet_gain;
                        right[i] = r * dry_gain + rev_r * wet_gain;
                    }
                    self.reverb_left.flush_denormals();
                    self.reverb_right.flush_denormals();
                    self.reverb_dirty = true;
                } else if self.reverb_dirty && self.target.room_mix <= 1e-5 {
                    self.reverb_left.reset();
                    self.reverb_right.reset();
                    self.reverb_dirty = false;
                }
            } else {
                // 单声道回退：保留房间混响支持
                let wet = self.current.room_mix;
                if wet > 1e-5 {
                    let room_size = self.current.room_size;
                    let feedback = 0.68 + 0.24 * room_size;
                    let damp1 = 0.45 - 0.25 * room_size;
                    let damp2 = 1.0 - damp1;
                    let dry_gain = 1.0 - 0.35 * wet;
                    let wet_gain = wet * 0.85;
                    let mono = &mut planar[0][offset..offset + n];
                    for sample in mono.iter_mut() {
                        let x = *sample;
                        let rev =
                            self.reverb_left
                                .process(x * REVERB_INPUT_GAIN, feedback, damp1, damp2);
                        *sample = x * dry_gain + rev * wet_gain;
                    }
                    self.reverb_left.flush_denormals();
                    self.reverb_dirty = true;
                } else if self.reverb_dirty && self.target.room_mix <= 1e-5 {
                    self.reverb_left.reset();
                    self.reverb_dirty = false;
                }
            }

            offset += n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meliora_settings::spatial::SpatialPreset;
    use meliora_test_support::alloc_guard::count_allocations;

    const FS: f64 = 48_000.0;

    fn sine(freq: f64, frames: usize, sample_rate: f64) -> Vec<f64> {
        (0..frames)
            .map(|i| (2.0 * PI * freq * i as f64 / sample_rate).sin())
            .collect()
    }

    fn rms(samples: &[f64]) -> f64 {
        let sum: f64 = samples.iter().map(|s| s * s).sum();
        (sum / samples.len().max(1) as f64).sqrt()
    }

    #[test]
    fn bypass_is_bit_exact_and_zero_alloc() {
        let mut proc = SpatialProcessor::new(FS, 2);
        let dry_l = sine(440.0, 1024, FS);
        let dry_r = sine(880.0, 1024, FS);
        let mut buf = vec![dry_l.clone(), dry_r.clone()];

        let ((), allocs) = count_allocations(|| {
            proc.process(&mut buf, 1024);
        });
        assert_eq!(allocs, 0);
        assert_eq!(buf[0], dry_l);
        assert_eq!(buf[1], dry_r);
        assert!(!proc.audible());
    }

    #[test]
    fn active_processing_is_zero_allocation_and_finite_for_all_presets() {
        let mut proc = SpatialProcessor::new(FS, 2);
        let dry_l = sine(120.0, 1024, FS);
        let dry_r = sine(2_500.0, 1024, FS);
        let mut buf = vec![vec![0.0; 1024], vec![0.0; 1024]];

        for preset in [
            SpatialPreset::Off,
            SpatialPreset::ConcertHall,
            SpatialPreset::Theater,
            SpatialPreset::Club,
            SpatialPreset::Studio,
            SpatialPreset::Surround3D,
            SpatialPreset::HeadphoneNatural,
        ] {
            let cfg = preset.values();
            let roundtrip: SpatialAudioSettings =
                serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
            assert_eq!(roundtrip, cfg);

            proc.set_config(&roundtrip);
            buf[0].copy_from_slice(&dry_l);
            buf[1].copy_from_slice(&dry_r);

            let ((), allocs) = count_allocations(|| {
                for _ in 0..4 {
                    proc.process(&mut buf, 1024);
                }
            });
            assert_eq!(allocs, 0, "process() must never allocate for {preset:?}");
            assert!(
                buf.iter().flatten().all(|s| s.is_finite()),
                "NaN/Inf detected for {preset:?}"
            );
        }
    }

    #[test]
    fn stereo_width_collapses_to_mono_at_zero_and_widens_above_one() {
        let mut proc = SpatialProcessor::new(FS, 2);
        let frames = 1024;
        let left = sine(440.0, frames, FS);
        let right = vec![0.0; frames];

        // width = 0.0 -> L == R (pure mono)
        proc.set_config(&SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::Custom,
            stereo_width: 0.0,
            ..Default::default()
        });
        let mut mono_buf = vec![left.clone(), right.clone()];
        proc.process(&mut mono_buf, frames);
        for i in 0..frames {
            assert!((mono_buf[0][i] - mono_buf[1][i]).abs() < 1e-12);
            assert!((mono_buf[0][i] - 0.5 * left[i]).abs() < 1e-12);
        }

        // width = 1.8 -> side/mid ratio rises while energy compensation prevents clipping
        proc.set_config(&SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::Custom,
            stereo_width: 1.8,
            ..Default::default()
        });
        let mut wide_buf = vec![vec![0.0; frames], vec![0.0; frames]];
        for _ in 0..16 {
            wide_buf[0].copy_from_slice(&left);
            wide_buf[1].copy_from_slice(&right);
            proc.process(&mut wide_buf, frames);
        }
        let side: Vec<f64> = wide_buf[0]
            .iter()
            .zip(&wide_buf[1])
            .map(|(l, r)| 0.5 * (l - r))
            .collect();
        let mid: Vec<f64> = wide_buf[0]
            .iter()
            .zip(&wide_buf[1])
            .map(|(l, r)| 0.5 * (l + r))
            .collect();
        let ratio = rms(&side) / rms(&mid);
        assert!(
            ratio > 1.7 && ratio < 1.9,
            "expected side/mid ratio near 1.8, got {ratio}"
        );
        let peak = wide_buf
            .iter()
            .flatten()
            .fold(0.0_f64, |acc, &s| acc.max(s.abs()));
        assert!(peak < 1.0, "energy compensation should avoid clipping hard-panned input (peak={peak})");
    }

    #[test]
    fn crossfeed_bleeds_low_frequencies_and_preserves_mono_neutrality() {
        let mut proc = SpatialProcessor::new(FS, 2);
        proc.set_config(&SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::Custom,
            crossfeed: 1.0,
            ..Default::default()
        });
        let frames = 2048;

        // Hard-panned 100 Hz bass bleeds noticeably into opposite ear.
        let low = sine(100.0, frames, FS);
        let mut low_buf = vec![low.clone(), vec![0.0; frames]];
        proc.process(&mut low_buf, frames);
        let low_bleed = rms(&low_buf[1][frames / 2..]);

        // Hard-panned 8 kHz treble is head-shadowed (much less bleed than bass).
        proc.reset();
        let high = sine(8_000.0, frames, FS);
        let mut high_buf = vec![high.clone(), vec![0.0; frames]];
        proc.process(&mut high_buf, frames);
        let high_bleed = rms(&high_buf[1][frames / 2..]);

        assert!(low_bleed > 0.15, "expected low-freq bleed, got {low_bleed}");
        assert!(
            high_bleed < low_bleed * 0.25,
            "expected head-shadow attenuation at 8 kHz (low={low_bleed}, high={high_bleed})"
        );

        // Centered mono input is unaffected by Meier crossfeed.
        proc.reset();
        let mut mono_buf = vec![low.clone(), low.clone()];
        proc.process(&mut mono_buf, frames);
        for i in 0..frames {
            assert!((mono_buf[0][i] - low[i]).abs() < 1e-12);
            assert!((mono_buf[1][i] - low[i]).abs() < 1e-12);
        }
    }

    #[test]
    fn reverb_produces_decaying_stereo_tail_and_resets_cleanly() {
        let mut proc = SpatialProcessor::new(FS, 2);
        proc.set_config(&SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::ConcertHall,
            stereo_width: 1.0,
            room_size: 0.75,
            room_mix: 0.6,
            crossfeed: 0.0,
            bass_boost_db: 0.0,
            vocal_clarity_db: 0.0,
        });

        // Feed a short impulse burst then silence and observe smooth exponential decay.
        let mut impulse = vec![vec![0.0; 2048], vec![0.0; 2048]];
        for i in 0..32 {
            impulse[0][i] = 0.8;
            impulse[1][i] = 0.8;
        }
        proc.process(&mut impulse, 2048);

        let mut early = vec![vec![0.0; 4096], vec![0.0; 4096]];
        proc.process(&mut early, 4096);
        let early_rms = rms(&early[0]);
        assert!(early_rms > 1e-3, "reverb should produce audible tail");
        // Stereo spread offset should decorrelate L and R tails.
        let diff_rms = rms(
            &early[0]
                .iter()
                .zip(&early[1])
                .map(|(l, r)| l - r)
                .collect::<Vec<_>>(),
        );
        assert!(diff_rms > 1e-4, "stereo reverb should have L/R spread");

        // Advance ~3 seconds of silence and confirm tail decays cleanly without blowing up.
        let mut late = vec![vec![0.0; 4096], vec![0.0; 4096]];
        for _ in 0..36 {
            late[0].fill(0.0);
            late[1].fill(0.0);
            proc.process(&mut late, 4096);
        }
        let late_rms = rms(&late[0]);
        assert!(
            late_rms < early_rms * 0.1,
            "reverb tail must decay (early={early_rms}, late={late_rms})"
        );

        // Disabling and re-enabling auto-resets delay lines so zero residual leaks.
        proc.set_config(&SpatialAudioSettings::default());
        proc.set_config(&SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::ConcertHall,
            room_mix: 0.6,
            room_size: 0.75,
            ..Default::default()
        });
        let mut silent = vec![vec![0.0; 2048], vec![0.0; 2048]];
        proc.process(&mut silent, 2048);
        assert_eq!(rms(&silent[0]), 0.0);
    }

    #[test]
    fn bass_and_vocal_shelves_boost_target_bands() {
        let mut proc = SpatialProcessor::new(FS, 2);
        proc.set_config(&SpatialAudioSettings {
            enabled: true,
            preset: SpatialPreset::Custom,
            bass_boost_db: 6.0,
            vocal_clarity_db: 6.0,
            ..Default::default()
        });
        let frames = 8192;

        // 40 Hz is well below 80 Hz low-shelf -> ~+6 dB (≈ 2.0x).
        let sub = sine(40.0, frames, FS);
        let mut sub_buf = vec![sub.clone(), sub.clone()];
        proc.process(&mut sub_buf, frames);
        let sub_gain = rms(&sub_buf[0][frames / 2..]) / rms(&sub[frames / 2..]);
        assert!(sub_gain > 1.7 && sub_gain < 2.2, "expected ~2x sub gain, got {sub_gain}");

        // 8 kHz is well above 3 kHz presence shelf -> ~+6 dB (≈ 2.0x).
        proc.reset();
        let presence = sine(8_000.0, frames, FS);
        let mut pres_buf = vec![presence.clone(), presence.clone()];
        proc.process(&mut pres_buf, frames);
        let pres_gain = rms(&pres_buf[0][frames / 2..]) / rms(&presence[frames / 2..]);
        assert!(
            pres_gain > 1.7 && pres_gain < 2.2,
            "expected ~2x vocal presence gain, got {pres_gain}"
        );
    }
}

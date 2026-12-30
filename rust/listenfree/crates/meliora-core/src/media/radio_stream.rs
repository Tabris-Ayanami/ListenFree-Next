//! Live internet radio & HLS audio stream decoder built on `zed_reqwest`,
//! `symphonia` (MP3/OGG/Vorbis/Opus/FLAC/WAV/MP4), and `symphonia-adapter-fdk-aac`
//! (raw ADTS AAC & HLS MPEG-TS AAC segments).
use std::{
    collections::VecDeque,
    ffi::OsStr,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

use symphonia::core::{
    audio::{Audio, Channels, GenericAudioBufferRef},
    codecs::{
        audio::{
            AudioCodecParameters, AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_AAC,
        },
        registry::RegisterableAudioDecoder,
    },
    io::MediaSource,
    packet::Packet,
    units::{Duration as SymDuration, Timestamp},
};
use symphonia_adapter_fdk_aac::AacDecoder;
use url::Url;
use zed_reqwest::StatusCode;

use crate::{
    devices::{channels::ChannelLayout, format::ChannelSpec, resample::SampleInto},
    media::{
        errors::{
            ChannelRetrievalError, FrameDurationError, MetadataError, PlaybackReadError,
            PlaybackStartError, SeekError, TrackDurationError,
        },
        metadata::Metadata,
        pipeline::{ChannelProducers, DecodeResult},
        symphonia::SymphoniaProvider,
        traits::MediaStream,
    },
    online_sources::radio_playback::{
        extract_playlist_stream_url, parse_public_radio_url, valid_public_radio_url,
    },
    sync::{RecoveredCondvar, RecoveredMutex},
};

const LIVE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const LIVE_READ_TIMEOUT: Duration = Duration::from_secs(15);
const LIVE_BUFFER_CAP: usize = 512 * 1024;
const HLS_MANIFEST_LIMIT: usize = 512 * 1024;
const HLS_SEGMENT_LIMIT: usize = 4 * 1024 * 1024;

fn radio_stream_client() -> io::Result<zed_reqwest::Client> {
    zed_reqwest::Client::builder()
        .connect_timeout(LIVE_CONNECT_TIMEOUT)
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .user_agent("ListenFree Next")
        .build()
        .map_err(|_| io::Error::other("radio stream HTTP client unavailable"))
}

/// Fetches a public HTTP(S) radio endpoint following up to 5 validated public redirects.
async fn fetch_public_radio_response(url: &Url) -> io::Result<(Url, zed_reqwest::Response)> {
    let client = radio_stream_client()?;
    let mut current = url.clone();
    for hop in 0..=5usize {
        if !valid_public_radio_url(current.as_str()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "radio stream URL blocked by public origin policy",
            ));
        }
        let resp = tokio::time::timeout(
            LIVE_CONNECT_TIMEOUT,
            client
                .get(current.clone())
                .header("Accept", "*/*")
                .header("Accept-Encoding", "identity")
                .send(),
        )
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "radio connection timed out"))?
        .map_err(|e| io::Error::other(format!("radio HTTP error: {}", e.without_url())))?;

        if hop < 5
            && matches!(
                resp.status(),
                StatusCode::MOVED_PERMANENTLY
                    | StatusCode::FOUND
                    | StatusCode::SEE_OTHER
                    | StatusCode::TEMPORARY_REDIRECT
                    | StatusCode::PERMANENT_REDIRECT
            )
        {
            let Some(loc) = resp
                .headers()
                .get(zed_reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Err(io::Error::other("radio redirect missing location"));
            };
            current = current
                .join(loc)
                .map_err(|_| io::Error::other("invalid radio redirect URL"))?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(io::Error::other(format!(
                "radio stream rejected (HTTP {})",
                resp.status()
            )));
        }
        return Ok((current, resp));
    }
    Err(io::Error::other("radio stream exceeded redirect limit"))
}

/// Strips Shoutcast/Icecast inline ICY metadata blocks when a server forces
/// `icy-metaint` despite `Icy-MetaData` not being requested.
struct IcyStripper {
    metaint: usize,
    until_meta: usize,
    meta_remaining: usize,
}

impl IcyStripper {
    fn new(metaint: usize) -> Self {
        Self {
            metaint,
            until_meta: metaint,
            meta_remaining: 0,
        }
    }

    fn strip_into(&mut self, input: &[u8], out: &mut Vec<u8>) {
        if self.metaint == 0 {
            out.extend_from_slice(input);
            return;
        }
        let mut i = 0;
        while i < input.len() {
            if self.meta_remaining > 0 {
                let skip = self.meta_remaining.min(input.len() - i);
                i += skip;
                self.meta_remaining -= skip;
                if self.meta_remaining == 0 {
                    self.until_meta = self.metaint;
                }
            } else if self.until_meta == 0 {
                let len_byte = input[i] as usize;
                i += 1;
                self.meta_remaining = len_byte * 16;
                if self.meta_remaining == 0 {
                    self.until_meta = self.metaint;
                }
            } else {
                let take = self.until_meta.min(input.len() - i);
                out.extend_from_slice(&input[i..i + take]);
                i += take;
                self.until_meta -= take;
            }
        }
    }
}

/// Extracts elementary audio PES payload (ADTS AAC or MP3) from 188-byte
/// MPEG-TS packets (`stream_id` in `0xC0..=0xDF`).
fn extract_ts_audio_pes(ts: &[u8], out: &mut Vec<u8>) {
    let mut offset = 0usize;
    while offset < ts.len() && ts[offset] != 0x47 {
        offset += 1;
    }
    let mut audio_pid: Option<u16> = None;
    while offset + 188 <= ts.len() {
        let pkt = &ts[offset..offset + 188];
        if pkt[0] != 0x47 {
            offset += 1;
            while offset < ts.len() && ts[offset] != 0x47 {
                offset += 1;
            }
            continue;
        }
        offset += 188;
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = (((pkt[1] & 0x1f) as u16) << 8) | (pkt[2] as u16);
        let afc = (pkt[3] >> 4) & 0x03;
        if (afc & 0x01) == 0 {
            continue; // no payload
        }
        let mut pos = 4usize;
        if (afc & 0x02) != 0 {
            if pos >= 188 {
                continue;
            }
            let adapt_len = pkt[pos] as usize;
            pos += 1 + adapt_len;
        }
        if pos >= 188 {
            continue;
        }
        if pusi && pos + 9 <= 188 && pkt[pos] == 0x00 && pkt[pos + 1] == 0x00 && pkt[pos + 2] == 0x01
        {
            let stream_id = pkt[pos + 3];
            if (0xc0..=0xdf).contains(&stream_id) {
                audio_pid = Some(pid);
                let hdr_len = pkt[pos + 8] as usize;
                let data_start = pos + 9 + hdr_len;
                if data_start < 188 {
                    out.extend_from_slice(&pkt[data_start..188]);
                }
            }
        } else if audio_pid == Some(pid) {
            out.extend_from_slice(&pkt[pos..188]);
        }
    }
}

/// Parses an HLS media or master playlist; returns `(is_master, target_duration_secs, entries)`.
fn parse_hls_playlist(text: &str, base: &Url) -> (bool, f64, Vec<Url>) {
    let mut is_master = false;
    let mut target_duration = 6.0f64;
    let mut entries = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("#EXT-X-STREAM-INF") {
            is_master = true;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXT-X-TARGETDURATION:") {
            if let Ok(v) = rest.trim().parse::<f64>()
                && v.is_finite()
                && v >= 1.0
            {
                target_duration = v.clamp(2.0, 20.0);
            }
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        if let Ok(resolved) = base.join(trimmed)
            && valid_public_radio_url(resolved.as_str())
        {
            entries.push(resolved);
        }
    }
    (is_master, target_duration, entries)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AdtsHeader {
    header_len: usize,
    frame_len: usize,
    profile_object_type: u8,
    sample_rate_index: u8,
    sample_rate: u32,
    channels: u8,
}

const ADTS_SAMPLE_RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

/// Parses a 7/9-byte ADTS AAC sync header. Rejects MP3 headers (`layer != 00`).
fn parse_adts_header(buf: &[u8]) -> Option<AdtsHeader> {
    if buf.len() < 7 {
        return None;
    }
    // 12-bit syncword `0xFFF` + 2-bit layer MUST be `00` (distinguishes AAC ADTS from MP3).
    if buf[0] != 0xff || (buf[1] & 0xf6) != 0xf0 {
        return None;
    }
    let protection_absent = (buf[1] & 0x01) != 0;
    let header_len = if protection_absent { 7 } else { 9 };
    let profile_object_type = ((buf[2] >> 6) & 0x03) + 1;
    let sample_rate_index = (buf[2] >> 2) & 0x0f;
    let sample_rate = *ADTS_SAMPLE_RATES.get(sample_rate_index as usize)?;
    let channels = ((buf[2] & 0x01) << 2) | ((buf[3] >> 6) & 0x03);
    let frame_len = (((buf[3] & 0x03) as usize) << 11)
        | ((buf[4] as usize) << 3)
        | (((buf[5] >> 5) as usize) & 0x07);
    if frame_len <= header_len || frame_len > 8192 {
        return None;
    }
    Some(AdtsHeader {
        header_len,
        frame_len,
        profile_object_type,
        sample_rate_index,
        sample_rate,
        channels: if channels == 0 { 2 } else { channels.min(2) },
    })
}

fn looks_like_adts_aac(buf: &[u8], content_type: &str) -> bool {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("audio/aac") || ct.contains("audio/aacp") {
        return true;
    }
    // Skip leading ID3v2 tag if present.
    let mut start = 0usize;
    if buf.len() >= 10 && &buf[0..3] == b"ID3" {
        let sz = (((buf[6] & 0x7f) as usize) << 21)
            | (((buf[7] & 0x7f) as usize) << 14)
            | (((buf[8] & 0x7f) as usize) << 7)
            | ((buf[9] & 0x7f) as usize);
        start = (10 + sz).min(buf.len());
    }
    // Verify two consecutive ADTS sync frames (or one valid header if buffer is short).
    let scan_end = buf.len().saturating_sub(7).min(start + 256);
    for i in start..=scan_end {
        if let Some(hdr) = parse_adts_header(&buf[i..]) {
            if i + hdr.frame_len + 7 <= buf.len() {
                if parse_adts_header(&buf[i + hdr.frame_len..]).is_some() {
                    return true;
                }
            } else {
                return true;
            }
        }
    }
    false
}

/// Shared bounded byte ring connecting background live HTTP/HLS producer thread
/// to the synchronous playback decoder thread.
struct RingState {
    buf: VecDeque<u8>,
    eof: bool,
    closed: bool,
    error: Option<String>,
}

struct ByteRing {
    state: Mutex<RingState>,
    signal: Condvar,
}

impl ByteRing {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(RingState {
                buf: VecDeque::with_capacity(64 * 1024),
                eof: false,
                closed: false,
                error: None,
            }),
            signal: Condvar::new(),
        })
    }

    fn push_blocking(&self, data: &[u8]) -> bool {
        if data.is_empty() {
            return !self.is_closed();
        }
        let mut st = self.state.lock_recovered();
        let mut off = 0;
        while off < data.len() {
            while st.buf.len() >= LIVE_BUFFER_CAP && !st.closed {
                st = self.signal.wait_recovered(st);
            }
            if st.closed {
                return false;
            }
            let space = LIVE_BUFFER_CAP - st.buf.len();
            let take = space.min(data.len() - off);
            st.buf.extend(&data[off..off + take]);
            off += take;
            self.signal.notify_all();
        }
        true
    }

    fn finish(&self, err: Option<String>) {
        let mut st = self.state.lock_recovered();
        st.eof = true;
        if let Some(e) = err {
            st.error = Some(e);
        }
        self.signal.notify_all();
    }

    fn close(&self) {
        let mut st = self.state.lock_recovered();
        st.closed = true;
        self.signal.notify_all();
    }

    fn is_closed(&self) -> bool {
        self.state.lock_recovered().closed
    }

    fn read_blocking(&self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let deadline = Instant::now() + LIVE_READ_TIMEOUT;
        let mut st = self.state.lock_recovered();
        loop {
            if !st.buf.is_empty() {
                let n = st.buf.len().min(out.len());
                let (a, b) = st.buf.as_slices();
                let first = a.len().min(n);
                out[..first].copy_from_slice(&a[..first]);
                if first < n {
                    out[first..n].copy_from_slice(&b[..n - first]);
                }
                st.buf.drain(..n);
                self.signal.notify_all();
                return Ok(n);
            }
            if st.closed {
                return Ok(0);
            }
            if let Some(err) = st.error.take() {
                return Err(io::Error::other(err));
            }
            if st.eof {
                return Ok(0);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "live radio stream stalled",
                ));
            }
            let (next, _) = self.signal.wait_timeout_recovered(st, deadline - now);
            st = next;
        }
    }
}

/// Non-seekable live `MediaSource` backed by [`ByteRing`] + background producer thread.
struct LiveRingSource {
    ring: Arc<ByteRing>,
    pos: u64,
}

impl Drop for LiveRingSource {
    fn drop(&mut self) {
        self.ring.close();
    }
}

impl Read for LiveRingSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.ring.read_blocking(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for LiveRingSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match pos {
            SeekFrom::Current(0) => Ok(self.pos),
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "live radio stream is not seekable",
            )),
        }
    }
}

impl MediaSource for LiveRingSource {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

/// Streaming ADTS AAC [`MediaStream`] backed by `symphonia_adapter_fdk_aac::AacDecoder`.
/// Handles AAC-LC, HE-AAC (SBR), and HE-AACv2 streams from Icecast, Radio Browser,
/// and NetEase Broadcast HLS `.ts` channels.
struct AdtsAacStream {
    ring: Arc<ByteRing>,
    raw_buf: Vec<u8>,
    decoder: Option<Box<dyn AudioDecoder>>,
    sample_rate: u32,
    channels: usize,
    frame_samples: u64,
    decoded_frames_total: u64,
    pts: u64,
    pending_pcm: Option<(Vec<Vec<f64>>, usize, u32)>,
    conversion_buf: Vec<Vec<f64>>,
    eof: bool,
}

impl AdtsAacStream {
    fn new(ring: Arc<ByteRing>) -> Self {
        Self {
            ring,
            raw_buf: Vec::with_capacity(16 * 1024),
            decoder: None,
            sample_rate: 44_100,
            channels: 2,
            frame_samples: 2048,
            decoded_frames_total: 0,
            pts: 0,
            pending_pcm: None,
            conversion_buf: Vec::new(),
            eof: false,
        }
    }

    fn next_adts_frame(&mut self) -> Result<Option<(AdtsHeader, Vec<u8>)>, PlaybackReadError> {
        let mut tmp = [0u8; 8192];
        loop {
            // Find ADTS sync word in `raw_buf`.
            if let Some(pos) = self.find_sync_offset() {
                if pos > 0 {
                    self.raw_buf.drain(..pos);
                }
                if self.raw_buf.len() >= 7
                    && let Some(hdr) = parse_adts_header(&self.raw_buf)
                {
                    if self.raw_buf.len() >= hdr.frame_len {
                        let payload = self.raw_buf[hdr.header_len..hdr.frame_len].to_vec();
                        self.raw_buf.drain(..hdr.frame_len);
                        return Ok(Some((hdr, payload)));
                    }
                }
            } else if self.raw_buf.len() > 16 * 1024 {
                let keep = self.raw_buf.len() - 6;
                self.raw_buf.drain(..keep);
            }
            if self.eof {
                return Ok(None);
            }
            match self.ring.read_blocking(&mut tmp) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(None);
                }
                Ok(n) => self.raw_buf.extend_from_slice(&tmp[..n]),
                Err(e) => return Err(PlaybackReadError::DecodeFatal(format!("radio IO: {e}"))),
            }
        }
    }

    fn find_sync_offset(&self) -> Option<usize> {
        if self.raw_buf.len() < 7 {
            return None;
        }
        (0..=self.raw_buf.len() - 7).find(|&i| parse_adts_header(&self.raw_buf[i..]).is_some())
    }

    fn ensure_decoder(&mut self, hdr: AdtsHeader) -> Result<(), PlaybackStartError> {
        if self.decoder.is_some() {
            return Ok(());
        }
        let mut params = AudioCodecParameters::new();
        params.for_codec(CODEC_ID_AAC);
        params.with_sample_rate(hdr.sample_rate);
        params.with_channels(Channels::Discrete(hdr.channels as u16));
        // 2-byte AudioSpecificConfig: 5-bit AOT | 4-bit freqIdx | 4-bit chCfg | 3-bit 0
        let aot = hdr.profile_object_type.clamp(1, 4);
        let asc0 = (aot << 3) | ((hdr.sample_rate_index >> 1) & 0x07);
        let asc1 = ((hdr.sample_rate_index & 0x01) << 7) | ((hdr.channels & 0x0f) << 3);
        params.with_extra_data(Box::new([asc0, asc1]));

        let dec = AacDecoder::try_registry_new(&params, &AudioDecoderOptions::default())
            .map_err(|_| PlaybackStartError::Undecodable)?;
        self.decoder = Some(dec);
        self.sample_rate = hdr.sample_rate;
        self.channels = hdr.channels as usize;
        Ok(())
    }

    fn decode_one_packet(
        &mut self,
        payload: &[u8],
    ) -> Result<Option<(usize, u32)>, PlaybackReadError> {
        let Some(dec) = self.decoder.as_mut() else {
            return Err(PlaybackReadError::NeverStarted);
        };
        let packet = Packet::new(
            0,
            Timestamp::new(self.pts.min(i64::MAX as u64) as i64),
            SymDuration::new(1024),
            payload.to_vec().into_boxed_slice(),
        );
        self.pts = self.pts.saturating_add(1024);
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(_) => return Ok(None),
        };
        let frames = decoded.frames();
        if frames == 0 {
            return Ok(None);
        }
        let spec = decoded.spec();
        let rate = spec.rate();
        let ch_count = spec.channels().count().max(1);
        self.sample_rate = rate;
        self.channels = ch_count;
        self.frame_samples = self.frame_samples.max(frames as u64);

        while self.conversion_buf.len() < ch_count {
            self.conversion_buf.push(Vec::with_capacity(frames));
        }
        for buf in &mut self.conversion_buf[..ch_count] {
            buf.clear();
        }
        match decoded {
            GenericAudioBufferRef::S16(v) => {
                for ch in 0..ch_count {
                    if let Some(plane) = v.plane(ch) {
                        self.conversion_buf[ch]
                            .extend(plane[..frames.min(plane.len())].iter().map(|&s| s.sample_into()));
                    }
                }
            }
            GenericAudioBufferRef::F32(v) => {
                for ch in 0..ch_count {
                    if let Some(plane) = v.plane(ch) {
                        self.conversion_buf[ch]
                            .extend(plane[..frames.min(plane.len())].iter().map(|&s| s.sample_into()));
                    }
                }
            }
            _ => return Ok(None),
        }
        Ok(Some((frames, rate)))
    }
}

impl Drop for AdtsAacStream {
    fn drop(&mut self) {
        self.ring.close();
    }
}

impl MediaStream for AdtsAacStream {
    fn close(&mut self) {
        self.ring.close();
        self.decoder = None;
        self.pending_pcm = None;
    }

    fn start_playback(&mut self) -> Result<(), PlaybackStartError> {
        // Warm-up decode up to 6 frames so HE-AAC (SBR) reports its true final
        // upsampled sample rate & channel count before AudioPipeline allocates.
        for _ in 0..6 {
            let Some((hdr, payload)) = self
                .next_adts_frame()
                .map_err(|e| PlaybackStartError::MediaError(format!("{e:?}")))?
            else {
                return Err(PlaybackStartError::NothingToPlay);
            };
            self.ensure_decoder(hdr)?;
            if let Ok(Some((frames, rate))) = self.decode_one_packet(&payload) {
                let pcm = self.conversion_buf[..self.channels].to_vec();
                self.pending_pcm = Some((pcm, frames, rate));
                return Ok(());
            }
        }
        if self.decoder.is_some() {
            Ok(())
        } else {
            Err(PlaybackStartError::Undecodable)
        }
    }

    fn stop_playback(&mut self) {
        self.ring.close();
    }

    fn seek(&mut self, _time: f64) -> Result<(), SeekError> {
        Err(SeekError::Unknown("live radio stream is not seekable".into()))
    }

    fn frame_duration(&self) -> Result<u64, FrameDurationError> {
        Ok(self.frame_samples.max(2048))
    }

    fn read_metadata(&mut self) -> Result<Metadata, MetadataError> {
        Ok(Metadata::default())
    }

    fn metadata_updated(&self) -> bool {
        false
    }

    fn read_image(&mut self) -> Result<Option<Box<[u8]>>, MetadataError> {
        Ok(None)
    }

    fn duration_ms(&self) -> Result<u64, TrackDurationError> {
        Err(TrackDurationError::NeverStarted)
    }

    fn position_ms(&self) -> Result<u64, TrackDurationError> {
        if self.sample_rate == 0 {
            return Ok(0);
        }
        Ok(self
            .decoded_frames_total
            .saturating_mul(1000)
            / u64::from(self.sample_rate))
    }

    fn channels(&self) -> Result<ChannelSpec, ChannelRetrievalError> {
        Ok(ChannelSpec::Layout(ChannelLayout::from_count_canonical(
            self.channels.clamp(1, 2) as u16,
        )))
    }

    fn sample_rate(&self) -> Result<u32, ChannelRetrievalError> {
        Ok(self.sample_rate.max(8_000))
    }

    fn decode_into(&mut self, output: &mut ChannelProducers) -> Result<DecodeResult, PlaybackReadError> {
        if let Some((pcm, frames, rate)) = self.pending_pcm.take() {
            if pcm.len() != output.channel_count() {
                return Err(PlaybackReadError::ChannelCountChanged(pcm.len()));
            }
            output
                .write_vecs_nonblocking(&pcm)
                .map_err(|e| PlaybackReadError::Unknown(format!("radio write failed: {e:?}")))?;
            self.decoded_frames_total = self.decoded_frames_total.saturating_add(frames as u64);
            return Ok(DecodeResult::Decoded { frames, rate });
        }
        for _ in 0..16 {
            let Some((hdr, payload)) = self.next_adts_frame()? else {
                return Ok(DecodeResult::Eof);
            };
            if self.decoder.is_none() {
                self.ensure_decoder(hdr)
                    .map_err(|e| PlaybackReadError::DecodeFatal(format!("{e:?}")))?;
            }
            if let Some((frames, rate)) = self.decode_one_packet(&payload)? {
                if self.channels != output.channel_count() {
                    return Err(PlaybackReadError::ChannelCountChanged(self.channels));
                }
                output
                    .write_vecs_nonblocking(&self.conversion_buf[..self.channels])
                    .map_err(|e| {
                        PlaybackReadError::Unknown(format!("radio write failed: {e:?}"))
                    })?;
                self.decoded_frames_total =
                    self.decoded_frames_total.saturating_add(frames as u64);
                return Ok(DecodeResult::Decoded { frames, rate });
            }
        }
        Ok(DecodeResult::Eof)
    }

    fn set_looping(&mut self, _enabled: bool) {}
}

fn spawn_hls_producer(
    initial_playlist_url: Url,
    initial_manifest: String,
    ring: Arc<ByteRing>,
) {
    let _ = thread::Builder::new()
        .name("listenfree-radio-hls".into())
        .spawn(move || {
            crate::RUNTIME.block_on(async move {
                let mut playlist_url = initial_playlist_url;
                let mut manifest = Some(initial_manifest);
                let mut seen: VecDeque<String> = VecDeque::with_capacity(64);
                let mut consecutive_errors = 0u32;

                while !ring.is_closed() {
                    let text = if let Some(m) = manifest.take() {
                        m
                    } else {
                        match fetch_text_bounded(&playlist_url, HLS_MANIFEST_LIMIT).await {
                            Ok((resolved_url, body)) => {
                                playlist_url = resolved_url;
                                consecutive_errors = 0;
                                body
                            }
                            Err(e) => {
                                consecutive_errors += 1;
                                if consecutive_errors >= 5 {
                                    ring.finish(Some(format!("HLS manifest failed: {e}")));
                                    return;
                                }
                                tokio::time::sleep(Duration::from_secs(2)).await;
                                continue;
                            }
                        }
                    };

                    let (is_master, target_dur, entries) = parse_hls_playlist(&text, &playlist_url);
                    if is_master {
                        if let Some(variant) = entries.into_iter().next() {
                            playlist_url = variant;
                            continue;
                        }
                        ring.finish(Some("HLS master playlist had no valid variants".into()));
                        return;
                    }

                    let mut pushed_any = false;
                    // On initial join of a live stream, start near the live edge (last 2 segments).
                    let start_idx = if seen.is_empty() && entries.len() > 2 {
                        entries.len() - 2
                    } else {
                        0
                    };
                    for seg_url in entries.into_iter().skip(start_idx) {
                        if ring.is_closed() {
                            return;
                        }
                        let key = seg_url.as_str().to_owned();
                        if seen.iter().any(|s| s == &key) {
                            continue;
                        }
                        seen.push_back(key);
                        while seen.len() > 64 {
                            seen.pop_front();
                        }
                        pushed_any = true;
                        match fetch_bytes_bounded(&seg_url, HLS_SEGMENT_LIMIT).await {
                            Ok(bytes) => {
                                consecutive_errors = 0;
                                let mut payload = Vec::new();
                                if bytes.first() == Some(&0x47)
                                    || seg_url.path().to_ascii_lowercase().ends_with(".ts")
                                {
                                    extract_ts_audio_pes(&bytes, &mut payload);
                                } else {
                                    payload = bytes;
                                }
                                if !payload.is_empty() && !ring.push_blocking(&payload) {
                                    return;
                                }
                            }
                            Err(_) => {
                                consecutive_errors += 1;
                                if consecutive_errors >= 6 {
                                    ring.finish(Some("HLS segment stream failed".into()));
                                    return;
                                }
                            }
                        }
                    }

                    let poll_secs = if pushed_any {
                        (target_dur * 0.5).clamp(1.5, 4.0)
                    } else {
                        (target_dur * 0.4).clamp(1.0, 3.0)
                    };
                    let steps = (poll_secs * 5.0).ceil() as usize;
                    for _ in 0..steps {
                        if ring.is_closed() {
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            });
        });
}

async fn fetch_text_bounded(url: &Url, limit: usize) -> io::Result<(Url, String)> {
    let (resolved, mut resp) = fetch_public_radio_response(url).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = tokio::time::timeout(LIVE_READ_TIMEOUT, resp.chunk())
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "HLS fetch timed out"))?
        .map_err(|e| io::Error::other(format!("HLS body error: {}", e.without_url())))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(io::Error::other("HLS playlist exceeded size limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| io::Error::other("HLS playlist was not UTF-8"))?;
    Ok((resolved, text))
}

async fn fetch_bytes_bounded(url: &Url, limit: usize) -> io::Result<Vec<u8>> {
    let (_, mut resp) = fetch_public_radio_response(url).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = tokio::time::timeout(LIVE_READ_TIMEOUT, resp.chunk())
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "HLS segment timed out"))?
        .map_err(|e| io::Error::other(format!("HLS segment error: {}", e.without_url())))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(io::Error::other("HLS segment exceeded size limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn spawn_direct_live_producer(
    mut response: zed_reqwest::Response,
    mut stripper: IcyStripper,
    ring: Arc<ByteRing>,
) {
    let _ = thread::Builder::new()
        .name("listenfree-radio-live".into())
        .spawn(move || {
            crate::RUNTIME.block_on(async move {
                let mut clean = Vec::with_capacity(16 * 1024);
                while !ring.is_closed() {
                    match tokio::time::timeout(LIVE_READ_TIMEOUT, response.chunk()).await {
                        Ok(Ok(Some(chunk))) => {
                            if chunk.is_empty() {
                                continue;
                            }
                            clean.clear();
                            stripper.strip_into(&chunk, &mut clean);
                            if !clean.is_empty() && !ring.push_blocking(&clean) {
                                return;
                            }
                        }
                        Ok(Ok(None)) => {
                            ring.finish(None);
                            return;
                        }
                        Ok(Err(e)) => {
                            ring.finish(Some(format!("radio stream error: {}", e.without_url())));
                            return;
                        }
                        Err(_) => {
                            ring.finish(Some("radio stream stalled".into()));
                            return;
                        }
                    }
                }
            });
        });
}

fn hint_from_content_type_or_url(content_type: &str, url: &Url) -> Option<&'static str> {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("audio/mpeg") || ct.contains("audio/mp3") {
        return Some("mp3");
    }
    if ct.contains("audio/ogg") || ct.contains("application/ogg") {
        return Some("ogg");
    }
    if ct.contains("audio/flac") {
        return Some("flac");
    }
    if ct.contains("audio/mp4") || ct.contains("audio/m4a") {
        return Some("m4a");
    }
    if ct.contains("audio/wav") {
        return Some("wav");
    }
    let path = url.path().to_ascii_lowercase();
    if path.ends_with(".mp3") {
        Some("mp3")
    } else if path.ends_with(".ogg") || path.ends_with(".oga") || path.ends_with(".opus") {
        Some("ogg")
    } else if path.ends_with(".flac") {
        Some("flac")
    } else if path.ends_with(".m4a") || path.ends_with(".mp4") {
        Some("m4a")
    } else {
        None
    }
}

/// Opens a live radio stream URL (HTTP MP3/OGG/FLAC, raw ADTS AAC, or HLS `.m3u8` / `.ts`)
/// into a [`MediaStream`]. Finite NetEase podcast episodes use `http_source`'s ranged stream.
pub fn open_live_radio_media(url: &Url) -> anyhow::Result<Box<dyn MediaStream>> {
    let mut current_url = url.clone();
    for _ in 0..2 {
        let (resolved_url, mut response) =
            crate::RUNTIME.block_on(fetch_public_radio_response(&current_url))?;
        let content_type = response
            .headers()
            .get(zed_reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let metaint = response
            .headers()
            .get("icy-metaint")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let mut stripper = IcyStripper::new(metaint);

        let is_hls_url = resolved_url.path().to_ascii_lowercase().ends_with(".m3u8")
            || content_type.to_ascii_lowercase().contains("mpegurl");

        if is_hls_url {
            let manifest_bytes = crate::RUNTIME.block_on(async {
                let mut buf = Vec::new();
                while let Some(chunk) = tokio::time::timeout(LIVE_READ_TIMEOUT, response.chunk())
                    .await
                    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "HLS timed out"))?
                    .map_err(|e| io::Error::other(format!("HLS body: {}", e.without_url())))?
                {
                    if buf.len() + chunk.len() > HLS_MANIFEST_LIMIT {
                        return Err(io::Error::other("HLS playlist too large"));
                    }
                    buf.extend_from_slice(&chunk);
                }
                Ok::<_, io::Error>(buf)
            })?;
            let manifest = String::from_utf8(manifest_bytes)
                .map_err(|_| anyhow::anyhow!("HLS manifest is not UTF-8"))?;
            // Some `.m3u` URLs serve a simple non-HLS redirect playlist with mpegurl content-type.
            if let Some(target) = extract_playlist_stream_url(&manifest, &resolved_url) {
                current_url = target;
                continue;
            }
            let ring = ByteRing::new();
            spawn_hls_producer(resolved_url, manifest, ring.clone());
            // Sniff initial extracted audio bytes from the first HLS segment to choose ADTS AAC vs MP3.
            let mut sniff = vec![0u8; 2048];
            let mut got = 0usize;
            while got < 512 {
                let n = ring.read_blocking(&mut sniff[got..])?;
                if n == 0 {
                    break;
                }
                got += n;
            }
            sniff.truncate(got);
            if sniff.is_empty() {
                ring.close();
                anyhow::bail!("HLS live stream produced no audio data");
            }
            let is_adts = looks_like_adts_aac(&sniff, "");
            // Prepend sniffed bytes back onto the front of the ring before handing off.
            {
                let mut st = ring.state.lock_recovered();
                for &b in sniff.iter().rev() {
                    st.buf.push_front(b);
                }
            }
            if is_adts {
                return Ok(Box::new(AdtsAacStream::new(ring)));
            }
            let source = LiveRingSource { ring, pos: 0 };
            return SymphoniaProvider
                .open_source(Box::new(source), Some(OsStr::new("mp3")))
                .map_err(|e| anyhow::anyhow!("failed to probe HLS audio stream: {e}"));
        }

        // Direct HTTP live stream: read initial sniff chunk (~1-4 KB) to detect PLS/M3U, ADTS AAC, or MP3/OGG.
        let mut sniff = Vec::with_capacity(4096);
        crate::RUNTIME.block_on(async {
            while sniff.len() < 1024 {
                match tokio::time::timeout(LIVE_READ_TIMEOUT, response.chunk()).await {
                    Ok(Ok(Some(chunk))) => {
                        if chunk.is_empty() {
                            continue;
                        }
                        stripper.strip_into(&chunk, &mut sniff);
                    }
                    Ok(Ok(None)) => break,
                    Ok(Err(e)) => {
                        return Err(io::Error::other(format!(
                            "radio sniff error: {}",
                            e.without_url()
                        )));
                    }
                    Err(_) => {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "radio initial read timed out",
                        ));
                    }
                }
            }
            Ok(())
        })?;

        if sniff.is_empty() {
            anyhow::bail!("radio stream returned empty response");
        }
        // Unwrap text `.pls` / `.m3u` served without extension.
        if sniff.len() <= 8192
            && (sniff.starts_with(b"[playlist]")
                || sniff.starts_with(b"#EXTM3U")
                || content_type.to_ascii_lowercase().contains("scpls"))
            && let Ok(text) = std::str::from_utf8(&sniff)
            && let Some(target) = extract_playlist_stream_url(text, &resolved_url)
            && parse_public_radio_url(target.as_str()).is_some()
        {
            current_url = target;
            continue;
        }

        let ring = ByteRing::new();
        let _ = ring.push_blocking(&sniff);
        spawn_direct_live_producer(response, stripper, ring.clone());

        if looks_like_adts_aac(&sniff, &content_type) {
            return Ok(Box::new(AdtsAacStream::new(ring)));
        }

        let hint = hint_from_content_type_or_url(&content_type, &resolved_url);
        let source = LiveRingSource { ring, pos: 0 };
        return SymphoniaProvider
            .open_source(Box::new(source), hint.map(OsStr::new))
            .map_err(|e| anyhow::anyhow!("failed to probe live radio stream: {e}"));
    }

    anyhow::bail!("radio playlist redirect depth exceeded")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icy_stripper_removes_inline_metadata_blocks_cleanly() {
        let mut s = IcyStripper::new(4);
        // 4 audio bytes, len=1 (16 meta bytes), 4 audio bytes, len=0 (0 meta bytes), 2 audio bytes
        let mut raw = Vec::new();
        raw.extend_from_slice(b"ABCD");
        raw.push(1);
        raw.extend_from_slice(b"StreamTitle='X';");
        raw.extend_from_slice(b"EFGH");
        raw.push(0);
        raw.extend_from_slice(b"IJ");
        let mut out = Vec::new();
        for chunk in raw.chunks(3) {
            s.strip_into(chunk, &mut out);
        }
        assert_eq!(out, b"ABCDEFGHIJ");
    }

    #[test]
    fn adts_parser_distinguishes_aac_from_mp3_and_parses_header() {
        // Real Qingting FM ADTS header: fff9584010dffc01 (AAC-LC, 24kHz, 1ch, len=134)
        let adts = [0xff, 0xf9, 0x58, 0x40, 0x10, 0xdf, 0xfc, 0x01];
        let hdr = parse_adts_header(&adts).unwrap();
        assert_eq!(hdr.header_len, 7);
        assert_eq!(hdr.sample_rate, 24_000);
        assert_eq!(hdr.channels, 1);
        assert_eq!(hdr.frame_len, 134);
        // MP3 frame sync (MPEG1 Layer III: 0xFF 0xFB -> layer bits = 01 != 00) must NOT match ADTS.
        let mp3 = [0xff, 0xfb, 0x90, 0x64, 0x00, 0x00, 0x00];
        assert!(parse_adts_header(&mp3).is_none());
    }

    #[test]
    fn mpeg_ts_extractor_recovers_audio_pes_payload() {
        let mut pkt = [0u8; 188];
        pkt[0] = 0x47;
        pkt[1] = 0x41; // PUSI=1, PID high=0x01
        pkt[2] = 0x01; // PID=0x101
        pkt[3] = 0x10; // payload only
        // PES header at offset 4: 00 00 01 C0 00 00 80 00 00
        pkt[4..13].copy_from_slice(&[0x00, 0x00, 0x01, 0xc0, 0x00, 0x00, 0x80, 0x00, 0x00]);
        pkt[13..21].copy_from_slice(&[0xff, 0xf9, 0x58, 0x40, 0x10, 0xdf, 0xfc, 0x01]);
        let mut out = Vec::new();
        extract_ts_audio_pes(&pkt, &mut out);
        assert_eq!(&out[..8], &[0xff, 0xf9, 0x58, 0x40, 0x10, 0xdf, 0xfc, 0x01]);
    }

    #[test]
    fn hls_parser_resolves_protocol_relative_segments() {
        let base = Url::parse("https://ls-open.qingting.fm/live/5022382/24k.m3u8").unwrap();
        let body = "#EXTM3U\n#EXT-X-TARGETDURATION:8\n#EXTINF:7.04,\n//ls-hw-ot.qtfm.cn/live/5022382/24k/seg1.ts\n";
        let (master, dur, segs) = parse_hls_playlist(body, &base);
        assert!(!master);
        assert_eq!(dur, 8.0);
        assert_eq!(segs.len(), 1);
        assert_eq!(
            segs[0].as_str(),
            "https://ls-hw-ot.qtfm.cn/live/5022382/24k/seg1.ts"
        );
    }

    #[test]
    #[ignore = "live network radio decode probe; run explicitly"]
    fn live_radio_providers_decode_pcm() {
        use crate::media::pipeline::ChannelBuffers;
        use crate::online_sources::{
            OnlineIdentity, media_access,
            radio_catalog::{Directory, Provider, Request},
            radio_playback::AuthorizedRadioTrack,
        };
        let dir = Directory::default();

        let test_play = |label: &str, track: AuthorizedRadioTrack| {
            let url = crate::RUNTIME
                .block_on(track.resolve_stream_url(false))
                .unwrap_or_else(|e| panic!("{label}: resolve failed: {e}"));
            let access = media_access(&OnlineIdentity::AuthorizedRadio(track));
            let mut stream = crate::media::http_source::open_http_media_with_access(
                std::path::Path::new(url.as_str()),
                None,
                false,
                access,
            )
            .unwrap_or_else(|e| panic!("{label}: open failed ({url}): {e}"));
            stream
                .start_playback()
                .unwrap_or_else(|e| panic!("{label}: start failed: {e:?}"));
            let ch = stream.channels().unwrap().count() as usize;
            let rate = stream.sample_rate().unwrap();
            let (mut prod, _cons) = ChannelBuffers::new(ch, 65_536).split();
            let mut decoded_frames = 0usize;
            for _ in 0..8 {
                match stream.decode_into(&mut prod).unwrap() {
                    DecodeResult::Decoded { frames, .. } => {
                        decoded_frames += frames;
                    }
                    DecodeResult::Eof => break,
                }
            }
            stream.close();
            println!("{label}: OK! rate={rate}Hz ch={ch} decoded_frames={decoded_frames}");
            assert!(decoded_frames > 0, "{label}: decoded zero frames");
        };

        // 1. NetEase Broadcast FM (live HLS MPEG-TS ADTS AAC)
        let ne_fm = crate::RUNTIME
            .block_on(dir.load(&Request {
                provider: Provider::Netease,
                podcast_mode: false,
                podcast: None,
                query: String::new(),
                category: String::new(),
                page: 1,
                refresh: false,
            }))
            .expect("netease broadcast load");
        let fm_row = ne_fm.rows.first().expect("netease broadcast row");
        test_play(
            &format!("NetEase FM ({})", fm_row.title),
            AuthorizedRadioTrack::new(fm_row.identity.clone(), None).unwrap(),
        );

        // 2. NetEase Podcast Program (finite MP3)
        let ne_pod = crate::RUNTIME
            .block_on(dir.load(&Request {
                provider: Provider::Netease,
                podcast_mode: true,
                podcast: None,
                query: String::new(),
                category: String::new(),
                page: 1,
                refresh: false,
            }))
            .expect("netease podcast load");
        let pod_row = ne_pod.rows.first().expect("netease podcast row");
        let ne_prog = crate::RUNTIME
            .block_on(dir.load(&Request {
                provider: Provider::Netease,
                podcast_mode: true,
                podcast: Some(pod_row.identity.id.clone()),
                query: String::new(),
                category: String::new(),
                page: 1,
                refresh: false,
            }))
            .expect("netease program load");
        let prog_row = ne_prog.rows.first().expect("netease program row");
        test_play(
            &format!("NetEase Podcast ({})", prog_row.title),
            AuthorizedRadioTrack::new(prog_row.identity.clone(), None).unwrap(),
        );

        // 3. Radio Browser (live HTTP MP3/AAC)
        let rb = crate::RUNTIME
            .block_on(dir.load(&Request {
                provider: Provider::Browser,
                podcast_mode: false,
                podcast: None,
                query: String::new(),
                category: "US".into(),
                page: 1,
                refresh: false,
            }))
            .expect("radio browser load");
        let mut rb_ok = false;
        for row in rb.rows.iter().take(5) {
            let hint = dir.stream_url(&row.identity);
            let track = AuthorizedRadioTrack::new(row.identity.clone(), hint).unwrap();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                test_play(&format!("RadioBrowser ({})", row.title), track);
            }));
            if res.is_ok() {
                rb_ok = true;
                break;
            }
        }
        assert!(rb_ok, "Radio Browser failed for top 5 stations");

        // 4. Icecast (live HTTP MP3/AAC/OGG)
        let ic = crate::RUNTIME
            .block_on(dir.load(&Request {
                provider: Provider::Icecast,
                podcast_mode: false,
                podcast: None,
                query: String::new(),
                category: String::new(),
                page: 1,
                refresh: false,
            }))
            .expect("icecast load");
        let mut ic_ok = false;
        for row in ic.rows.iter().take(5) {
            let hint = dir.stream_url(&row.identity);
            let track = AuthorizedRadioTrack::new(row.identity.clone(), hint).unwrap();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                test_play(&format!("Icecast ({})", row.title), track);
            }));
            if res.is_ok() {
                ic_ok = true;
                break;
            }
        }
        assert!(ic_ok, "Icecast failed for top 5 stations");
    }
}

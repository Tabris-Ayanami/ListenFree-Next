//! 元数据标签写入库与音乐库歌手匹配共用的文本归一化。

/// 归一化人名以做身份比对：转小写、按非字母数字切分、token 排序、
/// 用单个空格拼接。扫描器的歌手匹配与标签写入的歌手分组都以它为键，
/// 于是两侧对"同一个歌手"的判定保持一致。
pub fn token_key(value: &str) -> String {
    let lowered = value.to_lowercase();
    let mut tokens: Vec<&str> = lowered
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    tokens.sort_unstable();
    tokens.join(" ")
}

/// 解码外部文本侧车（`.lrc` 等）：严格 UTF-8 优先，失败按 GBK 解码（中文曲库
/// 的旧歌词文件常见编码），GBK 也有坏字节时才 lossy 兜底——整文件拒读会让歌词
/// 静默不入库且每次重扫重复失败。
pub fn decode_sidecar_text(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let (text, _, had_errors) = encoding_rs::GBK.decode(bytes);
    if had_errors {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        text.into_owned()
    }
}

/// Maximum local lyric payload accepted during both indexing and playback.
pub const LOCAL_LYRIC_LIMIT: usize = 8 * 1024 * 1024;

/// Maximum decrypted KRC plaintext payload (4 MiB).
const MAX_KRC_PLAIN_BYTES: usize = 4 * 1024 * 1024;

/// KuGou KRC XOR obfuscation key applied after the 4-byte (`krc1`) header.
const KRC_KEY: [u8; 16] = [
    64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105,
];

fn sidecar_bytes(track: &std::path::Path, extension: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    track.file_stem()?;
    let file = std::fs::File::open(track.with_extension(extension)).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LOCAL_LYRIC_LIMIT as u64 {
        return None;
    }
    let mut data = Vec::with_capacity(metadata.len() as usize + 1);
    file.take(LOCAL_LYRIC_LIMIT as u64 + 1).read_to_end(&mut data).ok()?;
    (data.len() <= LOCAL_LYRIC_LIMIT).then_some(data)
}

fn read_local_text_sidecar(track: &std::path::Path, extension: &str) -> Option<String> {
    let text = decode_sidecar_text(&sidecar_bytes(track, extension)?);
    (!text.trim_start_matches('\u{feff}').trim().is_empty()).then_some(text)
}

pub fn read_local_lrc(track: &std::path::Path) -> Option<String> {
    read_local_text_sidecar(track, "lrc")
}

pub fn read_local_yrc(track: &std::path::Path) -> Option<String> {
    read_local_text_sidecar(track, "yrc")
}

pub fn read_local_qrc(track: &std::path::Path) -> Option<String> {
    read_local_text_sidecar(track, "qrc")
}

/// Decrypts raw binary KuGou KRC bytes (`4-byte header + XOR(zlib(utf8))`)
/// using a bounded pure-Rust RFC 1950/1951 inflater. Returns `None` on
/// truncated, corrupt, oversized, or non-UTF-8 payloads.
pub fn decrypt_krc_bytes(raw: &[u8]) -> Option<String> {
    if raw.len() <= 4 || raw.len() > LOCAL_LYRIC_LIMIT {
        return None;
    }
    let mut xored = Vec::with_capacity(raw.len() - 4);
    for (i, &byte) in raw[4..].iter().enumerate() {
        xored.push(byte ^ KRC_KEY[i % KRC_KEY.len()]);
    }
    let plain = inflate_zlib(&xored, MAX_KRC_PLAIN_BYTES)?;
    if plain.is_empty() {
        return None;
    }
    String::from_utf8(plain).ok()
}

/// Reads a local `.krc` sidecar: transparently decrypts binary `krc1` files
/// into UTF-8 plaintext and also accepts plain UTF-8 KRC text. Never stores
/// corrupt binary bytes or NUL-containing data in the lyrics index.
pub fn read_local_krc(track: &std::path::Path) -> Option<String> {
    let data = sidecar_bytes(track, "krc")?;
    if data.starts_with(b"krc1") {
        let text = decrypt_krc_bytes(&data)?;
        return (!text.contains('\0') && !text.trim_start_matches('\u{feff}').trim().is_empty())
            .then_some(text);
    }
    if data.contains(&0) {
        return None;
    }
    let text = String::from_utf8(data).ok()?;
    (!text.trim_start_matches('\u{feff}').trim().is_empty()).then_some(text)
}

// --- Bounded RFC 1950 (zlib) + RFC 1951 (DEFLATE) decompressor ---

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn fill(&mut self, needed: u32) -> bool {
        while self.bit_count < needed && self.pos < self.data.len() {
            self.bit_buf |= u64::from(self.data[self.pos]) << self.bit_count;
            self.pos += 1;
            self.bit_count += 8;
        }
        self.bit_count >= needed
    }

    fn read_bits(&mut self, count: u32) -> Option<u32> {
        if count == 0 {
            return Some(0);
        }
        if !self.fill(count) {
            return None;
        }
        let val = (self.bit_buf & ((1u64 << count) - 1)) as u32;
        self.bit_buf >>= count;
        self.bit_count -= count;
        Some(val)
    }

    fn align_to_byte(&mut self) {
        let drop_bits = self.bit_count % 8;
        self.bit_buf >>= drop_bits;
        self.bit_count -= drop_bits;
    }

    fn read_aligned_byte(&mut self) -> Option<u8> {
        if self.bit_count >= 8 {
            let b = (self.bit_buf & 0xFF) as u8;
            self.bit_buf >>= 8;
            self.bit_count -= 8;
            Some(b)
        } else if self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }
}

const DEFLATE_MAX_BITS: usize = 15;

struct CanonicalHuffman {
    counts: [u16; DEFLATE_MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl CanonicalHuffman {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; DEFLATE_MAX_BITS + 1];
        for &len in lengths {
            let l = usize::from(len);
            if l > DEFLATE_MAX_BITS {
                return None;
            }
            if l > 0 {
                counts[l] = counts[l].checked_add(1)?;
            }
        }
        let mut left: i32 = 1;
        for &count in &counts[1..=DEFLATE_MAX_BITS] {
            left <<= 1;
            left -= i32::from(count);
            if left < 0 {
                return None;
            }
        }
        let mut offsets = [0usize; DEFLATE_MAX_BITS + 1];
        let mut total = 0usize;
        for len in 1..=DEFLATE_MAX_BITS {
            offsets[len] = total;
            total += usize::from(counts[len]);
        }
        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            let l = usize::from(len);
            if l > 0 {
                symbols[offsets[l]] = sym as u16;
                offsets[l] += 1;
            }
        }
        Some(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Option<u16> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for &count_u16 in &self.counts[1..=DEFLATE_MAX_BITS] {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(count_u16);
            if code - count < first {
                return self.symbols.get(index + (code - first) as usize).copied();
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

fn inflate_huffman_block(
    reader: &mut BitReader<'_>,
    litlen: &CanonicalHuffman,
    dist: &CanonicalHuffman,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Option<()> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    loop {
        let sym = litlen.decode(reader)?;
        match sym {
            0..=255 => {
                if out.len() >= max_out {
                    return None;
                }
                out.push(sym as u8);
            }
            256 => return Some(()),
            257..=285 => {
                let idx = usize::from(sym - 257);
                let length = usize::from(LEN_BASE[idx])
                    + reader.read_bits(u32::from(LEN_EXTRA[idx]))? as usize;
                let dsym = usize::from(dist.decode(reader)?);
                if dsym >= DIST_BASE.len() {
                    return None;
                }
                let distance = usize::from(DIST_BASE[dsym])
                    + reader.read_bits(u32::from(DIST_EXTRA[dsym]))? as usize;
                if distance == 0 || distance > out.len() {
                    return None;
                }
                if out.len().checked_add(length)? > max_out {
                    return None;
                }
                for _ in 0..length {
                    let b = out[out.len() - distance];
                    out.push(b);
                }
            }
            _ => return None,
        }
    }
}

fn inflate_zlib(input: &[u8], max_out: usize) -> Option<Vec<u8>> {
    if input.len() < 6 {
        return None;
    }
    let cmf = input[0];
    let flg = input[1];
    if (cmf & 0x0F) != 8 || (cmf >> 4) > 7 {
        return None;
    }
    if ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return None;
    }
    if (flg & 0x20) != 0 {
        return None;
    }

    let mut reader = BitReader::new(&input[2..]);
    let mut out = Vec::new();
    let mut fixed_trees: Option<(CanonicalHuffman, CanonicalHuffman)> = None;

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_to_byte();
                let len = u16::from_le_bytes([
                    reader.read_aligned_byte()?,
                    reader.read_aligned_byte()?,
                ]);
                let nlen = u16::from_le_bytes([
                    reader.read_aligned_byte()?,
                    reader.read_aligned_byte()?,
                ]);
                if (len ^ nlen) != 0xFFFF {
                    return None;
                }
                let len = usize::from(len);
                if out.len().checked_add(len)? > max_out {
                    return None;
                }
                for _ in 0..len {
                    out.push(reader.read_aligned_byte()?);
                }
            }
            1 => {
                let (litlen, dist) = fixed_trees.get_or_insert_with(|| {
                    let mut ll = [0u8; 288];
                    ll[..=143].fill(8);
                    ll[144..=255].fill(9);
                    ll[256..=279].fill(7);
                    ll[280..=287].fill(8);
                    let dl = [5u8; 32];
                    (
                        CanonicalHuffman::from_lengths(&ll).expect("valid fixed litlen table"),
                        CanonicalHuffman::from_lengths(&dl).expect("valid fixed dist table"),
                    )
                });
                inflate_huffman_block(&mut reader, litlen, dist, &mut out, max_out)?;
            }
            2 => {
                const CL_ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let hlit = reader.read_bits(5)? as usize + 257;
                let hdist = reader.read_bits(5)? as usize + 1;
                let hclen = reader.read_bits(4)? as usize + 4;
                if hlit > 286 || hdist > 32 {
                    return None;
                }
                let mut cl_lengths = [0u8; 19];
                for &slot in &CL_ORDER[..hclen] {
                    cl_lengths[slot] = reader.read_bits(3)? as u8;
                }
                let cl_tree = CanonicalHuffman::from_lengths(&cl_lengths)?;
                let total = hlit + hdist;
                let mut lengths = Vec::with_capacity(total);
                while lengths.len() < total {
                    let sym = cl_tree.decode(&mut reader)?;
                    match sym {
                        0..=15 => lengths.push(sym as u8),
                        16 => {
                            let prev = *lengths.last()?;
                            let repeat = reader.read_bits(2)? as usize + 3;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            lengths.resize(lengths.len() + repeat, prev);
                        }
                        17 => {
                            let repeat = reader.read_bits(3)? as usize + 3;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            lengths.resize(lengths.len() + repeat, 0);
                        }
                        18 => {
                            let repeat = reader.read_bits(7)? as usize + 11;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            lengths.resize(lengths.len() + repeat, 0);
                        }
                        _ => return None,
                    }
                }
                if lengths[256] == 0 {
                    return None;
                }
                let litlen = CanonicalHuffman::from_lengths(&lengths[..hlit])?;
                let dist = CanonicalHuffman::from_lengths(&lengths[hlit..])?;
                inflate_huffman_block(&mut reader, &litlen, &dist, &mut out, max_out)?;
            }
            _ => return None,
        }
        if bfinal != 0 {
            break;
        }
    }

    reader.align_to_byte();
    let expected = u32::from_be_bytes([
        reader.read_aligned_byte()?,
        reader.read_aligned_byte()?,
        reader.read_aligned_byte()?,
        reader.read_aligned_byte()?,
    ]);
    if adler32(&out) != expected {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wraps `plain` into a valid RFC 1950 zlib stored-block stream (level 0)
    /// and encrypts it into binary `krc1` bytes for deterministic unit tests.
    fn make_krc1_stored(plain: &[u8]) -> Vec<u8> {
        let mut zlib = vec![0x78u8, 0x01u8];
        let mut offset = 0usize;
        while offset < plain.len() || offset == 0 {
            let chunk_len = (plain.len() - offset).min(65535);
            let is_final = u8::from(offset + chunk_len >= plain.len());
            zlib.push(is_final);
            let len = chunk_len as u16;
            zlib.extend_from_slice(&len.to_le_bytes());
            zlib.extend_from_slice(&(!len).to_le_bytes());
            zlib.extend_from_slice(&plain[offset..offset + chunk_len]);
            offset += chunk_len;
            if is_final == 1 {
                break;
            }
        }
        zlib.extend_from_slice(&adler32(plain).to_be_bytes());
        let mut out = b"krc1".to_vec();
        for (i, byte) in zlib.into_iter().enumerate() {
            out.push(byte ^ KRC_KEY[i % KRC_KEY.len()]);
        }
        out
    }

    #[test]
    fn decode_sidecar_text_prefers_utf8_then_gbk() {
        assert_eq!(
            decode_sidecar_text("[00:01.00]歌词".as_bytes()),
            "[00:01.00]歌词"
        );
        // GBK 的「你好」（非合法 UTF-8，GBK 可解）
        assert_eq!(decode_sidecar_text(&[0xC4, 0xE3, 0xBA, 0xC3]), "你好");
    }

    #[test]
    fn decrypt_krc_bytes_roundtrips_stored_fixed_and_dynamic_huffman_and_rejects_corrupt() {
        let sample = "[0,2000]<0,500,0>你好<500,1500,0>世界\n";
        let encrypted = make_krc1_stored(sample.as_bytes());
        assert_eq!(decrypt_krc_bytes(&encrypted).as_deref(), Some(sample));
        // Real fixed-Huffman (btype=1) zlib stream for b"hello hello hello!":
        let fixed_zlib: &[u8] = &[
            0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x90, 0x8a, 0x00, 0x40,
            0xcc, 0x06, 0x9e,
        ];
        assert_eq!(
            inflate_zlib(fixed_zlib, 1024).as_deref(),
            Some(b"hello hello hello!".as_slice())
        );
        // Real dynamic-Huffman (btype=2) zlib stream for 12 lines of CJK+ASCII KRC:
        let dynamic_zlib: &[u8] = &[
            0x78, 0x9c, 0x75, 0xd2, 0xbd, 0x0d, 0x02, 0x31, 0x0c, 0x86, 0xe1, 0x3e, 0x53, 0x30,
            0x40, 0x0a, 0x3b, 0xff, 0x91, 0x4e, 0x4c, 0x70, 0x3d, 0x45, 0x44, 0x07, 0x05, 0x0d,
            0x48, 0x4c, 0x43, 0xc7, 0x0e, 0xb0, 0xd3, 0xcd, 0x81, 0x73, 0x74, 0xce, 0x97, 0xd2,
            0x9f, 0xf4, 0x34, 0xd6, 0xdb, 0xc8, 0x72, 0x21, 0x3a, 0x2f, 0x64, 0x03, 0x91, 0xa5,
            0xe3, 0x7a, 0xbb, 0x5f, 0xe9, 0xb0, 0xf4, 0x23, 0xed, 0xc3, 0xe9, 0xf1, 0xbc, 0xc8,
            0xc0, 0x24, 0x57, 0xd9, 0x97, 0xed, 0xf5, 0xde, 0x3e, 0x5f, 0x32, 0xcd, 0xf5, 0x6d,
            0xe4, 0xac, 0x39, 0x03, 0xce, 0xa6, 0x05, 0xcc, 0x9d, 0xe6, 0x0e, 0x70, 0x67, 0x5a,
            0xc2, 0xdc, 0x6b, 0xee, 0x01, 0xf7, 0xa6, 0x15, 0xcc, 0x83, 0xe6, 0x01, 0xf0, 0x60,
            0x5a, 0xdf, 0x90, 0x8f, 0xda, 0x47, 0xe0, 0xa3, 0xf8, 0xc9, 0xf3, 0x92, 0xf6, 0x09,
            0xf8, 0x24, 0x7e, 0xf2, 0xbd, 0xac, 0x7d, 0x06, 0x3e, 0x8b, 0x9f, 0xbc, 0xaf, 0x68,
            0x5f, 0x80, 0x2f, 0xe2, 0x27, 0xff, 0xab, 0xda, 0x57, 0xe0, 0xeb, 0xbf, 0x1d, 0x18,
            0xcf, 0x10, 0x1f, 0xa3, 0xfa, 0xb8, 0xe7, 0x37, 0xeb, 0x6f, 0x0c, 0x10, 0x16, 0xc8,
            0xe6, 0x07, 0x9e, 0x2e, 0xd0, 0x24,
        ];
        let mut expected_dyn = String::new();
        for i in 0..12 {
            expected_dyn.push_str(&format!(
                "[{},1800]<0,400,0>Line{i} <400,600,0>Word{i} <1000,800,0>星河{i}\n",
                i * 2000
            ));
        }
        let mut krc1_dyn = b"krc1".to_vec();
        for (i, &b) in dynamic_zlib.iter().enumerate() {
            krc1_dyn.push(b ^ KRC_KEY[i % KRC_KEY.len()]);
        }
        assert_eq!(
            decrypt_krc_bytes(&krc1_dyn).as_deref(),
            Some(expected_dyn.as_str())
        );
        // Corrupt header, bad checksum, truncated payload, and oversized cap fail cleanly.
        assert!(decrypt_krc_bytes(b"krc1\x00\xff").is_none());
        assert!(decrypt_krc_bytes(b"krc1").is_none());
        let mut bad_adler = encrypted.clone();
        *bad_adler.last_mut().unwrap() ^= 0x01;
        assert!(decrypt_krc_bytes(&bad_adler).is_none());
        assert!(inflate_zlib(fixed_zlib, 10).is_none());
    }

    #[test]
    fn read_local_krc_yrc_qrc_handle_encrypted_and_plain_sidecars() {
        let dir = meliora_test_support::TestDir::new("local-sidecar-formats");
        let track = dir.join("demo.flac");
        std::fs::write(&track, b"").unwrap();
        let krc_plain = "[1000,2000]<0,500,0>你好<500,1500,0>世界";
        std::fs::write(track.with_extension("krc"), make_krc1_stored(krc_plain.as_bytes())).unwrap();
        assert_eq!(read_local_krc(&track).as_deref(), Some(krc_plain));

        let yrc_plain = "[1000,2000](1000,500,0)你(1500,500,0)好";
        std::fs::write(track.with_extension("yrc"), yrc_plain).unwrap();
        assert_eq!(read_local_yrc(&track).as_deref(), Some(yrc_plain));

        let qrc_plain = "[1000,2000]你(1000,500)好(1500,500)";
        std::fs::write(track.with_extension("qrc"), qrc_plain).unwrap();
        assert_eq!(read_local_qrc(&track).as_deref(), Some(qrc_plain));
    }
}

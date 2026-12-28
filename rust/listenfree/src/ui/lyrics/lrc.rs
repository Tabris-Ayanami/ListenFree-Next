use gpui::SharedString;

/// 歌词行内的一个带时间的字（酷狗 KRC 卡拉OK 数据）。
/// 文本用 `SharedString`，好让逐帧渲染的克隆只是引用计数加一，而不是新起一次堆上
/// `String` 分配。
#[derive(Clone)]
pub struct LrcWord {
    /// 字的起始偏移，单位毫秒（相对整首曲目）。
    pub time_ms: u64,
    /// 字的持续时长，单位毫秒。
    pub duration_ms: u64,
    pub text: SharedString,
}

/// LRC 文件里的一条带时间的行。
#[derive(Clone)]
pub struct LrcLine {
    /// 时间戳，单位毫秒。
    pub time_ms: u64,
    pub text: SharedString,
    /// 可选的译文，由 KRC 解析填充（`[language:]` 块）。
    pub translation: Option<SharedString>,
    pub romanization: Option<SharedString>,
    /// 逐字卡拉OK 时间；普通 LRC 行为空。
    pub words: Vec<LrcWord>,
}

/// All playback cursors use the last row at or before the clock. As in
/// parseTimedLyrics (kuwo_lyrics.h), a timestamp has one focusable row.
/// A flattened .lrc can put translations/readings after the entire song.
pub(super) fn focus_rows(mut lines: Vec<LrcLine>) -> Vec<LrcLine> {
    // Stable sort keeps the author's order for equally informative rows.
    lines.sort_by_key(|row| (row.time_ms, row.text.trim().is_empty(), row.words.is_empty()));
    lines.dedup_by(|extra, main| {
        if main.time_ms != extra.time_ms {
            return false;
        }
        let text = extra.text.trim();
        if text.is_empty() || text == main.text.trim()
            || Some(text) == main.translation.as_deref()
            || Some(text) == main.romanization.as_deref()
        {
            return true;
        }
        // The application writes flattened LRC in original/translation/reading
        // order. A Latin reading can also appear without a Chinese translation.
        let kana = main.text.chars().any(|c| matches!(c, 'ぁ'..='ヿ' | 'ｦ'..='ﾟ'));
        let latin = text.chars().any(|c| c.is_ascii_alphabetic())
            && text.chars().all(|c| !c.is_alphabetic() || c <= 'ɏ');
        if main.romanization.is_none() && latin && (kana || main.translation.is_some()) {
            main.romanization = Some(extra.text.clone());
        } else if main.translation.is_none() {
            main.translation = Some(extra.text.clone());
        }
        true
    });
    lines
}

/// An enhanced LRC marker is an absolute media timestamp, not an LX
/// offset. Only pairs of supplied boundaries yield a timed span.
fn enhanced_lrc(body: &str) -> Option<(SharedString, Vec<LrcWord>)> {
    let marker = |tag: &str| {
        let (m, rest) = tag.split_once(':')?;
        let (s, _) = rest.split_once('.').unwrap_or((rest, ""));
        (m.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u64>().ok()? < 60)
            .then(|| parse_time_tag(tag))?
    };
    let mut rest = body;
    let mut text = String::new();
    let mut words = Vec::new();
    while !rest.is_empty() {
        let (tag, tail) = rest.strip_prefix('<')?.split_once('>')?;
        let start = marker(tag)?;
        if tail.is_empty() { break; }
        let end = tail.find('<').unwrap_or(tail.len());
        let word = &tail[..end];
        rest = &tail[end..];
        let duration_ms = if rest.is_empty() {
            // A final word without an end marker has an onset, no known duration.
            0
        } else {
            marker(rest[1..].split_once('>')?.0)?.checked_sub(start)?
        };
        if !word.is_empty() {
            text.push_str(word);
            words.push(LrcWord { time_ms: start, duration_ms, text: word.into() });
        }
    }
    (!words.is_empty()).then(|| (text.into(), words))
}

/// 解析形如 `mm:ss.xx` / `mm:ss.xxx`，以及旧版 LRC 常见的无小数秒 `mm:ss`
/// 的时间标签（无小数部分按 0ms 接受——曾因整行被拒导致整首降级纯文本）。
/// 返回毫秒时间；格式非法时返回 `None`。
fn parse_time_tag(tag: &str) -> Option<u64> {
    let (minutes_str, after_colon) = tag.split_once(':')?;
    let minutes: u64 = minutes_str.trim().parse().ok()?;
    let (seconds_str, frac_str) = after_colon.split_once('.').unwrap_or((after_colon, ""));
    let seconds: u64 = seconds_str.trim().parse().ok()?;

    // 归一化成毫秒
    let frac_ms = match frac_str.len() {
        0 => 0,
        1 => frac_str.parse::<u64>().ok()? * 100,
        2 => frac_str.parse::<u64>().ok()? * 10,
        3 => frac_str.parse::<u64>().ok()?,
        _ => return None,
    };

    // 畸形大数值在 release 下会回绕出错误时间，饱和而不是回绕
    Some(
        minutes
            .saturating_mul(60_000)
            .saturating_add(seconds.saturating_mul(1_000))
            .saturating_add(frac_ms),
    )
}

/// 尝试解析 LRC 文件的一行。行上有多个时间标签时返回带对应数量条目的
/// `Some(vec)`；这行没有有效时间标签时返回 `None`。
fn parse_lrc_line(line: &str) -> Option<Vec<LrcLine>> {
    let mut timestamps: Vec<u64> = Vec::new();
    let mut rest = line;

    while rest.starts_with('[') {
        let end = rest.find(']')?;
        let tag = &rest[1..end];
        rest = &rest[end + 1..];

        if let Some(ms) = parse_time_tag(tag) {
            timestamps.push(ms);
        } else {
            // 元数据或未知标签——停止继续消耗标签。
            break;
        }
    }

    if timestamps.is_empty() {
        return None;
    }

    let rest = rest.trim();
    if timestamps.len() == 1 && rest.starts_with('<') {
        if let Some((text, words)) = enhanced_lrc(rest) {
            return Some(vec![LrcLine { time_ms: timestamps[0], text, words,
                translation: None, romanization: None }]);
        }
        // A malformed sibling or multi-stamp line must not discard the
        // valid LX timing in this line.
        if let Some(lines) = parse_lxlyric(line) { return Some(lines); }
    }
    let text: SharedString = rest.into();
    Some(
        timestamps
            .into_iter()
            .map(|time_ms| LrcLine {
                time_ms,
                text: text.clone(),
                translation: None,
                romanization: None,
                words: Vec::new(),
            })
            .collect(),
    )
}

/// 尝试把 `content` 当作 LRC 文件解析。
///
/// 至少找到一条带时间的行时，返回按时间戳排好序的 `Some(lines)`。
/// 完全没有时间标签时返回 `None`（纯文本）。
pub fn parse_lrc(content: &str) -> Option<Vec<LrcLine>> {
    // UTF-8 BOM（Windows 记事本默认）不在 trim 的空白集合里，留着会让首行的
    // starts_with('[') 失败被当元数据丢掉。
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut lines: Vec<LrcLine> = Vec::new();

    for line in content.lines() {
        let line = line.trim();
        if let Some(parsed) = parse_lrc_line(line) {
            lines.extend(parsed);
        }
    }

    if lines.is_empty() {
        return None;
    }

    Some(focus_rows(lines))
}

/// LX source word timing, distinct from KRC's three-number tags.
/// Each two-number tag is relative to the timestamp of its own line.
/// Reject a damaged timed document (the caller can prefer the separate plain
/// lyric supplied by the source). Do not invent time for untimed lines.
pub fn parse_lxlyric(content: &str) -> Option<Vec<LrcLine>> {
    if content.len() > 1024 * 1024 {
        return None;
    }
    let mut result = Vec::new();
    let mut has_timing = false;
    for line in content.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        let Some((tag, mut rest)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else {
            continue;
        };
        let Some(time_ms) = parse_time_tag(tag) else {
            continue; // LRC metadata, not a timed line.
        };
        // Multiple ordinary LRC timestamps are not LX timing syntax.
        if rest.starts_with('[') {
            return None;
        }
        if !rest.starts_with('<') {
            result.push(LrcLine {
                time_ms,
                text: rest.trim().into(),
                translation: None,
                romanization: None,
                words: Vec::new(),
            });
            continue;
        }
        let mut text = String::new();
        let mut words = Vec::new();
        let mut previous_offset = 0;
        while !rest.is_empty() {
            let (timing, tail) = rest.strip_prefix('<')?.split_once('>')?;
            let (offset, duration) = timing.split_once(',')?;
            let parse = |s: &str| -> Option<u64> {
                if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                s.parse().ok()
            };
            let offset = parse(offset)?;
            let duration_ms = parse(duration)?;
            if offset < previous_offset {
                return None;
            }
            let start = time_ms.checked_add(offset)?;
            start.checked_add(duration_ms)?;
            let end = tail.find('<').unwrap_or(tail.len());
            let word = &tail[..end];
            if word.is_empty() {
                return None;
            }
            text.push_str(word);
            words.push(LrcWord {
                time_ms: start,
                duration_ms,
                text: word.into(),
            });
            previous_offset = offset;
            rest = &tail[end..];
        }
        has_timing = true;
        result.push(LrcLine {
            time_ms,
            text: text.into(),
            translation: None,
            romanization: None,
            words,
        });
    }
    if !has_timing {
        return None;
    }
    Some(focus_rows(result))
}

/// Source-provider boundary: malformed or omitted LX timing falls back to
/// separate ordinary LRC. Translation and romanization are separate future
/// provider mappings, never timing substitutes.
pub fn parse_source_lyrics(lyric: &str, lxlyric: Option<&str>) -> Option<Vec<LrcLine>> {
    lxlyric.and_then(parse_lxlyric).or_else(|| parse_lrc(lyric))
}

/// Decode timing tuples already present in an owner's legacy Kuwo lyric
/// file. This does not retrieve anything from a service. The original header
/// is octal; its decimal digits select the two timing divisors
/// (ListenFree src/online/kuwo_lyrics.h, 09e69cfe).
pub(crate) fn parse_kuwo_timed(content: &str) -> Option<Vec<LrcLine>> {
    if content.len() > 2 * 1024 * 1024 { return None; }
    let tag = content.split_once("[kuwo:")?.1.split_once(']')?.0;
    let code = u32::from_str_radix(tag, 8).ok()?;
    let d1 = u64::from(code / 10).checked_mul(2)?;
    let d2 = u64::from(code % 10).checked_mul(2)?;
    if d1 == 0 || d2 == 0 { return None; }
    let half_up = |v: i128, d: u64| -> Option<u64> {
        u64::try_from((v.abs() + i128::from(d / 2)) / i128::from(d)).ok()
    };
    let mut rows = Vec::new();
    let mut has_words = false;
    for raw in content.lines() {
        let mut body = raw.trim();
        let mut stamps = Vec::new();
        while let Some((stamp, tail)) = body.strip_prefix('[').and_then(|s| s.split_once(']')) {
            let Some(t) = parse_time_tag(stamp) else { break; };
            stamps.push(t);
            body = tail;
        }
        if stamps.is_empty() { continue; }
        let mut rest = body.trim();
        let mut line_text = String::new();
        let mut pieces = Vec::new();
        while let Some(start) = rest.find('<') {
            line_text.push_str(&rest[..start]);
            let Some((tag, tail)) = rest[start+1..].split_once('>') else { return None; };
            let mut values = tag.split(',');
            let a: i64 = values.next()?.parse().ok()?;
            let b: i64 = values.next()?.parse().ok()?;
            if let Some(third) = values.next() {
                let _:i64 = third.parse().ok()?;
                if values.next().is_some() { return None; }
            }
            let offset = half_up(i128::from(a)+i128::from(b),d1)?;
            let duration = half_up(i128::from(a)-i128::from(b),d2)?;
            let end = tail.find('<').unwrap_or(tail.len());
            let word = &tail[..end];
            if !word.is_empty() {
                line_text.push_str(word);
                pieces.push((offset,duration,word));
            }
            rest = &tail[end..];
        }
        line_text.push_str(rest);
        for start in stamps {
            let mut words: Vec<LrcWord> = Vec::new();
            for &(offset,duration,text) in &pieces {
                let time_ms = start.checked_add(offset)?;
                time_ms.checked_add(duration)?;
                if let Some(previous) = words.last_mut() {
                    if time_ms < previous.time_ms { return None; }
                    previous.duration_ms = previous.duration_ms.min(time_ms - previous.time_ms);
                }
                words.push(LrcWord {time_ms,duration_ms:duration,text:text.into()});
            }
            has_words |= !words.is_empty();
            rows.push(LrcLine {time_ms:start,text:line_text.trim().into(),translation:None,romanization:None,words});
        }
    }
    // Do not misrepresent an empty or malformed encrypted file as karaoke.
    has_words.then(||focus_rows(rows))
}

/// Attach independent subtitle tracks at their exact original timestamp.
/// Missing translations/readings remain missing; no alignment guesses.
fn attach_secondary(lines: &mut [LrcLine], source: Option<&str>, romanization: bool) {
    let Some(aux) = source.and_then(parse_lrc) else { return };
    let mut index = 0;
    for line in lines {
        while index < aux.len() && aux[index].time_ms < line.time_ms { index += 1; }
        if let Some(found) = aux.get(index).filter(|a| a.time_ms == line.time_ms && !a.text.is_empty()) {
            if romanization { line.romanization = Some(found.text.clone()); }
            else { line.translation = Some(found.text.clone()); }
        }
    }
}

/// Downloads write centisecond LRC beside millisecond AWLRC. Only enrich
/// matching originals, never replace sidecar text or infer word durations.
pub(super) fn restore_matching_timing(rows: &mut [LrcLine], embedded: Vec<LrcLine>) {
    let mut tracks = embedded.into_iter().peekable();
    for row in rows {
        if row.text.is_empty() || !row.words.is_empty() { continue; }
        while tracks.peek().is_some_and(|other| other.time_ms < row.time_ms) {
            tracks.next();
        }
        let Some(other) = tracks.peek() else { break; };
        if other.time_ms / 10 * 10 != row.time_ms && other.time_ms != row.time_ms { continue; }
        if row.text.trim() != other.text.trim() || other.words.is_empty() { continue; }
        let matched = tracks.next().unwrap();
        row.words = matched.words;
        // The embedded bundle explicitly labels these fields. Preserve
        // an edited sidecar, including an intentionally removed translation.
        if matched.romanization.is_some() && matched.romanization == row.translation
            && row.romanization.is_none()
        {
            row.romanization = row.translation.take();
        }
    }
}

/// Original ListenFree src/online/kuwo_lyrics.h / lyric_matching.h, pinned
/// 09e69cfe: an AWLRC tag contains independent base64 lyric tracks. Existing
/// raw file/tag content is not changed. We intentionally avoid recursively
/// decoding nested untrusted bundles and bound the aggregate input.
pub(crate) fn parse_awlrc_bundle(content: &str) -> Option<Vec<LrcLine>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    const TRACK_LIMIT: usize = 2 * 1024 * 1024;
    const INPUT_LIMIT: usize = 12 * 1024 * 1024;
    if content.len() > INPUT_LIMIT { return None; }
    let start = content.find("[awlrc:")?;
    let rest = &content[start + "[awlrc:".len()..];
    let (tag, tail) = rest.split_once(']')?;
    let mut tracks: [Option<String>; 4] = [None, None, None, None];
    for part in tag.split(',') {
        let Some((name, encoded)) = part.split_once(':') else { continue; };
        let i = match name { "awlrc" => 0, "lrc" => 1, "tlrc" => 2, "rlrc" => 3, _ => continue };
        if encoded.len() > TRACK_LIMIT.div_ceil(3) * 4 { continue; }
        let Ok(bytes) = STANDARD.decode(encoded) else { continue; };
        if bytes.len() > TRACK_LIMIT { continue; }
        let Ok(text) = String::from_utf8(bytes) else { continue; };
        if text.contains("[awlrc:") { continue; }
        tracks[i] = Some(text);
    }
    let [words, plain, translation, romanization] = tracks;
    // Prefer actual timed words, then a valid independently supplied plain LRC,
    // then the original appended LRC. The format is backward compatible.
    let timed = words.as_deref().and_then(|text| parse_kuwo_timed(text).or_else(|| parse_lxlyric(text)));
    let ordinary = plain.as_deref().and_then(parse_lrc);
    let mut lines = match (timed, ordinary) {
        (Some(mut timed), Some(ordinary)) => {
            // The download writer omits untimed rows from the word track.
            // Keep the full millisecond LRC timeline, not the rounded tail.
            let mut i = 0;
            let mut missing = Vec::new();
            for row in ordinary {
                while i < timed.len() && timed[i].time_ms < row.time_ms { i += 1; }
                if i == timed.len() || timed[i].time_ms != row.time_ms { missing.push(row); }
            }
            if !missing.is_empty() {
                timed.extend(missing);
                timed.sort_unstable_by_key(|r| r.time_ms);
            }
            timed
        }
        (Some(rows), None) | (None, Some(rows)) => rows,
        (None, None) => parse_lrc(tail)?,
    };
    attach_secondary(&mut lines, translation.as_deref(), false);
    attach_secondary(&mut lines, romanization.as_deref(), true);
    Some(lines)
}

/// Attach the provider's independent LRC streams only at the exact original
/// timestamp. A missing translation/reading is not guessed or moved to a
/// different line. Explicit tracks take priority over flattened auxiliary rows.
#[cfg(feature = "online_sources")]
pub(crate) fn parse_authorized_lyrics(
    lyrics: &meliora_core::online_sources::lx_resolver::LxLyrics,
) -> Option<Vec<LrcLine>> {
    let mut lines = lyrics.word_timing.as_deref()
        .and_then(|text|parse_kuwo_timed(text).or_else(||parse_lxlyric(text)))
        .or_else(||parse_awlrc_bundle(&lyrics.lyric))
        .or_else(||parse_kuwo_timed(&lyrics.lyric))
        .or_else(||parse_lrc(&lyrics.lyric))?;
    attach_secondary(&mut lines, lyrics.translation.as_deref(), false);
    attach_secondary(&mut lines, lyrics.romanization.as_deref(), true);
    Some(lines)
}

#[cfg(test)]
mod awlrc_bundle_tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    fn pack(tracks: &[(&str, &str)], fallback: &str) -> String {
        let body = tracks.iter().map(|(k,v)| format!("{}:{}",k, STANDARD.encode(v))).collect::<Vec<_>>().join(",");
        format!("[awlrc:{body}]\n{fallback}")
    }
    #[test]
    fn original_multitrack_bundle_preserves_word_times_and_secondary_streams() {
        let lrc = "[00:01.000]原文甲乙\n[00:03.000]第二行";
        let document = pack(&[
            ("lrc", lrc),
            ("awlrc", "[00:01.000]<0,80>原文<80,120>甲乙\n[00:03.000]<9,30>第二行"),
            ("tlrc","[00:01.000]synthetic translation\n[00:02.000]unmatched"),
            ("rlrc","[00:03.000]di er hang"),
        ], lrc);
        let parsed = parse_awlrc_bundle(&document).unwrap();
        assert_eq!(parsed.len(),2);
        assert_eq!(parsed[0].text.as_str(),"原文甲乙");
        assert_eq!(parsed[0].words[1].time_ms,1080);
        assert_eq!(parsed[0].words[1].duration_ms,120);
        assert_eq!(parsed[0].translation.as_deref(),Some("synthetic translation"));
        assert!(parsed[1].translation.is_none());
        assert_eq!(parsed[1].romanization.as_deref(),Some("di er hang"));
        assert_eq!(parsed[1].words[0].time_ms,3009);
    }
    #[test]
    fn partial_word_track_keeps_the_ordinary_lines_and_their_translation() {
        let doc = pack(&[
            ("lrc", "[00:01.234]Sample A\n[00:03]Sample B"),
            ("awlrc", "[00:01.234]<0,140>Sample <140,90>A"),
            ("tlrc", "[00:03]样本乙"),
        ], "[00:01.23]Sample A");
        let rows = parse_awlrc_bundle(&doc).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].words[1].time_ms, 1374);
        assert_eq!(rows[1].text.as_str(), "Sample B");
        assert_eq!(rows[1].translation.as_deref(), Some("样本乙"));
        assert!(rows[1].words.is_empty());
    }
    #[test]
    fn original_kuwo_octal_tuple_timing_and_translation() {
        let document = "[kuwo:13]\n[00:01.000]<100,-100,0>甲<100,100>乙\n[00:01.000]synthetic translation";
        let parsed = parse_kuwo_timed(document).unwrap();
        assert_eq!(parsed[0].text.as_str(),"甲乙");
        assert_eq!(parsed[0].words[0].time_ms,1000);
        assert_eq!(parsed[0].words[0].duration_ms,100);
        assert_eq!(parsed[0].words[1].time_ms,1100);
        assert_eq!(parsed[0].words[1].duration_ms,0);
        assert_eq!(parsed[0].translation.as_deref(),Some("synthetic translation"));
        assert!(parse_kuwo_timed("[kuwo:0]\n[00:01.000]<10,2>甲").is_none());
    }
    #[test]
    fn damaged_words_do_not_fabricate_word_timing_and_nested_bundle_is_not_executed() {
        let d = pack(&[("awlrc","[00:01.000]<bad>oops"),("lrc","[00:01.000]fallback")], "");
        let lines = parse_awlrc_bundle(&d).unwrap();
        assert!(lines[0].words.is_empty());
        assert_eq!(lines[0].text.as_str(),"fallback");
        let nested = pack(&[("awlrc","[awlrc:abc]"),("lrc","[awlrc:nested]")], "[00:02.000]safe");
        assert_eq!(parse_awlrc_bundle(&nested).unwrap()[0].text.as_str(),"safe");
        let bad = "[awlrc:awlrc:!!!!,lrc:////]\n[00:03.000]safe";
        assert_eq!(parse_awlrc_bundle(bad).unwrap()[0].time_ms,3000);
    }
}
#[cfg(all(test, feature = "online_sources"))]
#[test]
fn authorized_lyric_streams_match_exact_timestamps_and_preserve_word_timing() {
    use meliora_core::online_sources::lx_resolver::LxLyrics;
    let mut input = LxLyrics {
        lyric: "[00:01.000]A\n[00:03.000]B".into(),
        word_timing: Some("[00:01.000]<0,70>A\n[00:03.000]<9,30>B".into()),
        translation: Some("[00:01.000]甲\n[00:02.000]不匹配".into()),
        romanization: Some("[00:03.000]b".into()),
    };
    let lines = parse_authorized_lyrics(&input).unwrap();
    assert_eq!(lines[0].words[0].time_ms, 1000);
    assert_eq!(lines[0].translation.as_deref(), Some("甲"));
    assert!(lines[0].romanization.is_none());
    assert!(lines[1].translation.is_none());
    assert_eq!(lines[1].romanization.as_deref(), Some("b"));
    input.word_timing = Some("invalid".into());
    let fallback = parse_authorized_lyrics(&input).unwrap();
    assert!(fallback.iter().all(|line| line.words.is_empty()));
    assert_eq!(fallback[0].translation.as_deref(), Some("甲"));
}

/// 判断字符是否为中日韩（CJK）统一表意文字或假名、韩文音节。
fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{4e00}'..='\u{9fff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{3040}'..='\u{309f}'
            | '\u{30a0}'..='\u{30ff}'
            | '\u{ac00}'..='\u{d7af}'
    )
}

/// 将单行歌词文本分词为拟合卡拉OK音节/词元。
/// 中文字符每个字符独立成词；英文/拉丁字母按连续单词聚拢；标点符号附着在上一个词尾。
fn tokenize_lyric_text(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current_word = String::new();

    for ch in text.chars() {
        if is_cjk_char(ch) {
            if !current_word.is_empty() {
                tokens.push(std::mem::take(&mut current_word));
            }
            tokens.push(ch.to_string());
        } else if ch.is_alphanumeric() {
            current_word.push(ch);
        } else if ch == ' ' {
            if !current_word.is_empty() {
                current_word.push(ch);
                tokens.push(std::mem::take(&mut current_word));
            } else if let Some(last) = tokens.last_mut() {
                last.push(ch);
            } else {
                tokens.push(ch.to_string());
            }
        } else if !current_word.is_empty() {
            current_word.push(ch);
            tokens.push(std::mem::take(&mut current_word));
        } else if let Some(last) = tokens.last_mut() {
            last.push(ch);
        } else {
            tokens.push(ch.to_string());
        }
    }

    if !current_word.is_empty() {
        tokens.push(current_word);
    }

    tokens
}

/// 为没有逐字时间的标准 LRC 歌词行，智能拟合生成平滑的卡拉OK逐字时间列表。
pub fn interpolate_missing_words(lines: &mut [LrcLine]) {
    let total_lines = lines.len();
    if total_lines == 0 {
        return;
    }

    for i in 0..total_lines {
        // 如果当前行已有逐字数据（例如来自 KRC），则保留原始精细数据
        if !lines[i].words.is_empty() || lines[i].text.trim().is_empty() {
            continue;
        }

        let start_ms = lines[i].time_ms;
        let tokens = tokenize_lyric_text(&lines[i].text);
        if tokens.is_empty() {
            continue;
        }

        // 估算行持续总时长
        let duration_ms = if i + 1 < total_lines {
            let next_start = lines[i + 1].time_ms;
            if next_start > start_ms {
                let delta = next_start - start_ms;
                if delta <= 8000 {
                    // 正常句间距：在下一句开始前留出约 250ms 的气口/呼吸位
                    delta.saturating_sub(250).clamp(800, 7500)
                } else {
                    // 超过 8 秒通常有长间奏或伴奏，按字数估算合理时长（每词/字约 280ms）
                    let est = (tokens.len() as u64 * 280).clamp(1500, 6000);
                    est.min(delta.saturating_sub(500))
                }
            } else {
                (tokens.len() as u64 * 280).clamp(1200, 5000)
            }
        } else {
            // 最后一行按字数估算
            (tokens.len() as u64 * 300).clamp(1500, 6000)
        };

        // 计算各词的相对权重
        let count = tokens.len();
        let weights: Vec<f32> = tokens
            .iter()
            .enumerate()
            .map(|(idx, t)| {
                let char_len = t.chars().count().max(1);
                let mut w = (char_len as f32).sqrt().clamp(1.0, 3.5);
                // 唱腔习惯：最后一个字/词通常有尾音拖长
                if idx + 1 == count {
                    w *= 1.35;
                }
                w
            })
            .collect();

        let total_weight: f32 = weights.iter().sum();
        let total_weight = if total_weight > 0.0 {
            total_weight
        } else {
            1.0
        };

        let mut current_offset = start_ms;
        let mut words = Vec::with_capacity(count);

        for (idx, token) in tokens.into_iter().enumerate() {
            let w = weights[idx];
            let raw_dur = (duration_ms as f32 * (w / total_weight)).round() as u64;
            let word_dur = raw_dur.max(60);

            words.push(LrcWord {
                time_ms: current_offset,
                duration_ms: word_dur,
                text: token.into(),
            });

            current_offset += word_dur;
        }

        lines[i].words = words;
    }
}

#[cfg(test)]
mod tests {
    use super::{interpolate_missing_words, parse_lrc, parse_lrc_line, parse_time_tag};

    #[test]
    fn lx_relative_word_times_keep_exact_utf8_and_overlap() {
        let lines = super::parse_lxlyric(
            "\u{feff}[ar:synthetic]\n[00:01.250]<100,200>星<250,150>海́<350,0>🌊",
        )
        .unwrap();
        let line = &lines[0];
        assert_eq!(line.time_ms, 1250);
        assert_eq!(line.text.as_ref(), "星海́🌊");
        let times: Vec<_> = line
            .words
            .iter()
            .map(|w| (w.time_ms, w.duration_ms, w.text.to_string()))
            .collect();
        assert_eq!(
            times,
            vec![
                (1350, 200, "星".into()),
                (1500, 150, "海́".into()),
                (1600, 0, "🌊".into())
            ]
        );
    }

    #[test]
    fn lx_mixed_untimed_lines_and_order_preserve_truthful_timing() {
        let lines =
            super::parse_lxlyric("[00:02.000]普通行\n[00:01.000]<7,19>合<33,41>成").unwrap();
        assert_eq!(lines[0].words[0].time_ms, 1007);
        assert_eq!(lines[1].text.as_ref(), "普通行");
        assert!(lines[1].words.is_empty());
    }

    #[test]
    fn lx_invalid_or_absent_word_timing_falls_back_to_source_plain() {
        for invalid in [
            "[00:01.0]<1,2,0>旧",
            "[00:01.0]<2,3>晚<1,3>早",
            "[00:01.0]<18446744073709551615,3>溢",
            "[00:01.0]<1,>坏",
            "[00:01.0]<1,2><4,5>坏",
            "[00:01.0]普通",
        ] {
            assert!(super::parse_lxlyric(invalid).is_none(), "{invalid}");
            let ordinary = super::parse_source_lyrics("[00:01.0]原歌词", Some(invalid)).unwrap();
            assert_eq!(ordinary[0].text.as_ref(), "原歌词");
            assert!(ordinary[0].words.is_empty());
        }
        assert!(
            super::parse_source_lyrics("[00:01]普通", None).unwrap()[0]
                .words
                .is_empty()
        );
    }

    fn line_tuples(lines: Vec<super::LrcLine>) -> Vec<(u64, String)> {
        lines
            .into_iter()
            .map(|line| (line.time_ms, line.text.to_string()))
            .collect()
    }

    #[test]
    fn parse_time_tag_supports_one_two_and_three_digit_fractions() {
        assert_eq!(parse_time_tag("01:02.3"), Some(62_300));
        assert_eq!(parse_time_tag("01:02.34"), Some(62_340));
        assert_eq!(parse_time_tag("01:02.345"), Some(62_345));
    }

    #[test]
    fn parse_lrc_strips_utf8_bom_from_first_line() {
        // Windows 记事本的 BOM 曾让首行 starts_with('[') 失败被当元数据丢弃
        let parsed = parse_lrc("\u{feff}[00:01.00]Hello\n[00:02.00]World").unwrap();
        assert_eq!(
            line_tuples(parsed),
            vec![(1_000, "Hello".to_string()), (2_000, "World".to_string())]
        );
    }

    #[test]
    fn parse_time_tag_accepts_missing_fraction() {
        // 旧版 LRC 常见无小数秒标签：曾整行被拒导致整首降级纯文本
        assert_eq!(parse_time_tag("01:02"), Some(62_000));
        assert_eq!(parse_time_tag("01:02."), Some(62_000));
    }

    #[test]
    fn parse_time_tag_rejects_invalid_tags() {
        assert_eq!(parse_time_tag("01.02.34"), None);
        assert_eq!(parse_time_tag("aa:02.34"), None);
        assert_eq!(parse_time_tag("01:bb.34"), None);
        assert_eq!(parse_time_tag("01:02.xx"), None);
        assert_eq!(parse_time_tag("01:02.1234"), None);
    }

    #[test]
    fn parse_lrc_line_expands_multiple_timestamps() {
        let parsed = parse_lrc_line("[00:01.00][00:02.50]Hello").unwrap();

        assert_eq!(
            line_tuples(parsed),
            vec![(1_000, "Hello".to_string()), (2_500, "Hello".to_string())]
        );
    }

    #[test]
    fn parse_lrc_ignores_metadata_tags() {
        let parsed = parse_lrc("[ar:Artist]\n[ti:Song]\n[00:01.00]Hello").unwrap();

        assert_eq!(line_tuples(parsed), vec![(1_000, "Hello".to_string())]);
    }

    #[test]
    fn untimed_blank_does_not_steal_focus_but_timed_pause_survives() {
        let parsed = parse_lrc("[00:01.00]Hello\n\n[00:01.50]\n[00:02.00]World").unwrap();

        assert_eq!(
            line_tuples(parsed),
            vec![
                (1_000, "Hello".to_string()),
                (1_500, String::new()),
                (2_000, "World".to_string()),
            ]
        );
    }

    #[test]
    fn exact_duplicate_rows_do_not_remove_later_repeats_or_same_time_translation() {
        let parsed = parse_lrc("[00:01]合成重复行\n[00:01]同一时刻译文\n[00:01]合成重复行\n[00:05]合成重复行\n[00:05][00:05]合成重复行\n\n[00:09]后续").unwrap();
        assert_eq!(parsed[0].translation.as_deref(), Some("同一时刻译文"));
        assert_eq!(
            line_tuples(parsed),
            vec![
                (1000, "合成重复行".into()),
                (5000, "合成重复行".into()),
                (9000, "后续".into())
            ]
        );
    }

    #[test]
    fn local_multilingual_rows_keep_original_focus_and_word_clock() {
        let raw = "[00:01.00]测试编号\n[00:01.00]<0,210>テスト<230,350>番号\n\
                   [00:02.50]<0,400>Sample <450,300>B\n[00:01.00]tesuto bangō\n\
                   [00:02.50]样本乙\n[00:02.50]\n";
        let rows = super::parse_source_lyrics(raw, Some(raw)).unwrap();
        assert_eq!(rows.len(), 2);
        for (time, expected, word_start) in [(1200,"テスト番号",1230), (2950,"Sample B",2950)] {
            let row = &rows[rows.partition_point(|r| r.time_ms <= time) - 1];
            assert_eq!(row.text.as_str(), expected);
            assert_eq!(row.words[1].time_ms, word_start);
        }
        assert_eq!(rows[0].translation.as_deref(), Some("测试编号"));
        assert_eq!(rows[0].romanization.as_deref(), Some("tesuto bangō"));
        assert_eq!(rows[1].translation.as_deref(), Some("样本乙"));
        assert_eq!(rows[1].romanization, None);
    }

    #[test]
    fn enhanced_lrc_boundaries_survive_sibling_lines_and_blank_separators() {
        let rows = parse_lrc("[00:02]<00:02.015>Sample <00:02.440>C<00:02.98>\n\n[00:02]样本丙\n[00:03]Sample D").unwrap();
        assert_eq!(rows[0].text.as_str(), "Sample C");
        assert_eq!(rows[0].words[0].duration_ms, 425);
        assert_eq!(rows[0].words[1].time_ms, 2440);
        assert_eq!(rows[0].words[1].duration_ms, 540);
        assert_eq!(rows[0].translation.as_deref(), Some("样本丙"));
        assert!(rows[1].words.is_empty());
    }

    #[test]
    fn flattened_sidecar_recovers_only_identical_embedded_timing() {
        let mut side = parse_lrc("[00:01.23]サンプル\n[00:01.23]样本\n[00:01.23]sanpuru\n[00:02]Edited\n[00:03]Later").unwrap();
        let full = super::parse_lxlyric("[00:01.239]<0,120>サン<120,240>プル\n[00:02]<0,30>Other\n[00:03.010]<0,40>Later").unwrap();
        super::restore_matching_timing(&mut side, full);
        assert_eq!(side[0].words[1].time_ms, 1359);
        assert_eq!(side[0].translation.as_deref(), Some("样本"));
        assert_eq!(side[0].romanization.as_deref(), Some("sanpuru"));
        assert!(side[1].words.is_empty() && side[2].words.is_empty());
    }

    #[test]
    fn parse_lrc_sorts_output_by_timestamp() {
        let parsed = parse_lrc("[00:03.00]Third\n[00:01.00]First\n[00:02.00]Second").unwrap();

        assert_eq!(
            line_tuples(parsed),
            vec![
                (1_000, "First".to_string()),
                (2_000, "Second".to_string()),
                (3_000, "Third".to_string()),
            ]
        );
    }

    #[test]
    fn interpolate_missing_words_generates_smooth_syllables() {
        let mut lines = parse_lrc("[00:01.00]我和我的祖国\n[00:04.00]一刻也不能分割").unwrap();
        interpolate_missing_words(&mut lines);

        let first = &lines[0];
        assert_eq!(first.words.len(), 6);
        assert_eq!(first.words[0].text.as_ref(), "我");
        assert_eq!(first.words[0].time_ms, 1_000);
        assert!(first.words.last().unwrap().time_ms > 1_000);
        assert!(first.words.last().unwrap().time_ms < 4_000);

        // 拼接后的字符必须还原原歌词
        let reconstructed: String = first.words.iter().map(|w| w.text.as_ref()).collect();
        assert_eq!(reconstructed, "我和我的祖国");
    }
}

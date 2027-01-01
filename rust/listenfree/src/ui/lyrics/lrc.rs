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
    /// 可选的译文，由 KRC / TTML / 副轨解析填充。
    pub translation: Option<SharedString>,
    pub romanization: Option<SharedString>,
    /// 逐字卡拉OK 时间；普通 LRC 行为空。
    pub words: Vec<LrcWord>,
    /// 对唱 / 双声部第二声部标志（Apple Music / AMLL `isDuet` / `ttm:agent="v2"` / `v2:`）。
    /// 当整首歌存在对唱行时，主声部居左、第二声部居右交替呈现。
    pub is_duet: bool,
    /// 和声 / 背景人声行（TTML `ttm:role="x-bg"`）。
    pub is_bg: bool,
}

/// Strip leading `v1:` / `v2:` Enhanced-LRC duet agent tags and infer explicit
/// 2-speaker duet lines (e.g. `男：`/`女：`, `A：`/`B：`, recurring `SingerA：`/`SingerB：`)
/// while ignoring metadata prefixes (`作词：`/`作曲：`/`编曲：` etc.).
fn apply_duet_annotations(lines: &mut [LrcLine]) {
    let mut explicit_agent = false;
    for line in lines.iter_mut() {
        let trimmed = line.text.trim_start();
        let prefix_info = if let Some(rest) = trimmed
            .strip_prefix("v2:")
            .or_else(|| trimmed.strip_prefix("V2:"))
            .or_else(|| trimmed.strip_prefix("v2："))
            .or_else(|| trimmed.strip_prefix("V2："))
        {
            Some((true, trimmed.len() - rest.trim_start().len(), rest.trim_start().to_owned()))
        } else if let Some(rest) = trimmed
            .strip_prefix("v1:")
            .or_else(|| trimmed.strip_prefix("V1:"))
            .or_else(|| trimmed.strip_prefix("v1："))
            .or_else(|| trimmed.strip_prefix("V1："))
        {
            Some((false, trimmed.len() - rest.trim_start().len(), rest.trim_start().to_owned()))
        } else {
            None
        };
        if let Some((is_v2, stripped_bytes, cleaned)) = prefix_info {
            explicit_agent = true;
            line.is_duet = is_v2;
            line.text = cleaned.into();
            if !line.words.is_empty() {
                let mut drop_bytes = stripped_bytes;
                let mut remove_count = 0usize;
                for w in &mut line.words {
                    if drop_bytes == 0 {
                        break;
                    }
                    if w.text.len() <= drop_bytes {
                        drop_bytes -= w.text.len();
                        remove_count += 1;
                    } else if w.text.is_char_boundary(drop_bytes) {
                        w.text = SharedString::from(w.text[drop_bytes..].to_owned());
                        drop_bytes = 0;
                    } else {
                        break;
                    }
                }
                if remove_count > 0 {
                    line.words.drain(0..remove_count);
                }
            }
        }
    }
    if explicit_agent || lines.iter().any(|l| l.is_duet) {
        return;
    }

    // Detect genuine 2-singer LRC speaker prefixes (e.g. `男：` / `女：` or `歌手A：` / `歌手B：`).
    const META_SPEAKERS: &[&str] = &[
        "词", "曲", "作词", "作曲", "编曲", "演唱", "制作", "制作人", "混音", "母带",
        "录音", "监制", "出品", "发行", "统筹", "和声", "合声", "吉他", "贝斯", "鼓",
        "钢琴", "弦乐", "策划", "文案", "美工", "题字", "封面", "合", "合唱", "齐",
        "齐唱", "众", "all", "chorus", "both",
    ];
    let extract_speaker = |text: &str| -> Option<String> {
        let t = text.trim();
        let (sep_idx, sep_len) = t
            .find('：')
            .map(|i| (i, '：'.len_utf8()))
            .or_else(|| t.find(':').map(|i| (i, 1)))?;
        let head = t[..sep_idx].trim();
        let body = t[sep_idx + sep_len..].trim();
        if head.is_empty() || body.is_empty() {
            return None;
        }
        let chars = head.chars().count();
        if chars == 0 || chars > 8 {
            return None;
        }
        let lower = head.to_ascii_lowercase();
        if META_SPEAKERS.iter().any(|&m| m == head || m == lower) {
            return None;
        }
        Some(head.to_owned())
    };

    let mut counts: Vec<(String, usize)> = Vec::new();
    for line in lines.iter() {
        if let Some(sp) = extract_speaker(&line.text) {
            if let Some(entry) = counts.iter_mut().find(|(k, _)| k == &sp) {
                entry.1 += 1;
            } else {
                counts.push((sp, 1));
            }
        }
    }
    let recurring: Vec<&str> = counts
        .iter()
        .filter(|(_, c)| *c >= 2)
        .map(|(k, _)| k.as_str())
        .collect();
    if recurring.len() == 2 {
        let secondary = recurring[1].to_owned();
        let primary = recurring[0].to_owned();
        let mut active_duet = false;
        for line in lines.iter_mut() {
            let trimmed = line.text.trim();
            if trimmed.starts_with("合：")
                || trimmed.starts_with("合:")
                || trimmed.starts_with("合唱：")
                || trimmed.starts_with("合唱:")
            {
                active_duet = false;
                line.is_duet = false;
                continue;
            }
            if let Some(sp) = extract_speaker(trimmed) {
                if sp == secondary {
                    active_duet = true;
                } else if sp == primary {
                    active_duet = false;
                }
            }
            line.is_duet = active_duet;
        }
    }
}

/// All playback cursors use the last row at or before the clock. As in
/// parseTimedLyrics (kuwo_lyrics.h), a timestamp has one focusable row.
/// A flattened .lrc can put translations/readings after the entire song.
pub(super) fn focus_rows(mut lines: Vec<LrcLine>) -> Vec<LrcLine> {
    // Stable sort keeps the author's order for equally informative rows.
    lines.sort_by_key(|row| (row.time_ms, row.text.trim().is_empty(), row.words.is_empty()));
    lines.dedup_by(|extra, main| {
        if main.time_ms != extra.time_ms || main.is_bg != extra.is_bg || main.is_duet != extra.is_duet {
            return false;
        }
        let text = extra.text.trim();
        if text.is_empty() || text == main.text.trim()
            || Some(text) == main.translation.as_deref()
            || Some(text) == main.romanization.as_deref()
        {
            return true;
        }
        if !main.words.is_empty() && !extra.words.is_empty() {
            return false; // Distinct simultaneously sung originals are not subtitles.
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
    apply_duet_annotations(&mut lines);
    lines
}

fn parse_enhanced_marker(tag: &str) -> Option<u64> {
    let (m, rest) = tag.split_once(':')?;
    let (s, _) = rest.split_once('.').unwrap_or((rest, ""));
    if m.is_empty() || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if s.parse::<u64>().ok()? >= 60 {
        return None;
    }
    parse_time_tag(tag)
}

fn parse_enhanced_tag(s: &str) -> Option<(u64, usize)> {
    let after_lt = s.strip_prefix('<')?;
    let close = after_lt.find('>')?;
    let time_ms = parse_enhanced_marker(&after_lt[..close])?;
    Some((time_ms, close + 2))
}

fn find_next_enhanced_tag(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let pos = offset + rel;
        if parse_enhanced_tag(&s[pos..]).is_some() {
            return Some(pos);
        }
        offset = pos + 1;
    }
    None
}

/// An enhanced LRC marker is an absolute media timestamp, not an LX
/// offset. Returns `(text, words, open_final)` where `open_final` is true
/// when the final word on the line had no trailing end marker.
fn enhanced_lrc(body: &str) -> Option<(SharedString, Vec<LrcWord>, bool)> {
    let mut rest = body;
    let mut text = String::new();
    let mut words = Vec::new();
    let mut open_final = false;
    while !rest.is_empty() {
        let (start, consumed) = parse_enhanced_tag(rest)?;
        let tail = &rest[consumed..];
        if tail.is_empty() {
            break;
        }
        let end = find_next_enhanced_tag(tail).unwrap_or(tail.len());
        let word = &tail[..end];
        rest = &tail[end..];
        let (duration_ms, is_open) = if rest.is_empty() {
            // Final word without an end marker: `parse_lrc` derives a bounded
            // positive duration against the next line so it sweeps smoothly.
            (0, true)
        } else {
            let (next_start, _) = parse_enhanced_tag(rest)?;
            (next_start.saturating_sub(start), false)
        };
        if !word.is_empty() {
            text.push_str(word);
            words.push(LrcWord {
                time_ms: start,
                duration_ms,
                text: word.into(),
            });
            open_final = is_open;
        }
    }
    (!words.is_empty()).then(|| (text.into(), words, open_final))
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
/// `Some((vec, open_final))`；这行没有有效时间标签时返回 `None`。
fn parse_lrc_line_inner(line: &str) -> Option<(Vec<LrcLine>, bool)> {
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

    let rest_start = rest.trim_start();
    if timestamps.len() == 1 && rest_start.starts_with('<') {
        if let Some((text, words, open_final)) = enhanced_lrc(rest_start) {
            return Some((
                vec![LrcLine {
                    time_ms: timestamps[0],
                    text,
                    words,
                    translation: None,
                    romanization: None,
                    is_duet: false,
                    is_bg: false,
                }],
                open_final,
            ));
        }
        // A malformed sibling or multi-stamp line must not discard the
        // valid LX timing in this line.
        if let Some(lines) = parse_lxlyric(line) {
            return Some((lines, false));
        }
    }
    let text: SharedString = rest.trim().into();
    Some((
        timestamps
            .into_iter()
            .map(|time_ms| LrcLine {
                time_ms,
                text: text.clone(),
                translation: None,
                romanization: None,
                words: Vec::new(),
                is_duet: false,
                is_bg: false,
            })
            .collect(),
        false,
    ))
}

#[cfg(test)]
fn parse_lrc_line(line: &str) -> Option<Vec<LrcLine>> {
    parse_lrc_line_inner(line).map(|(lines, _)| lines)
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
    let mut open_final_times: Vec<u64> = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']).trim_start();
        if let Some((parsed, open_final)) = parse_lrc_line_inner(line) {
            if open_final && let Some(first) = parsed.first() {
                open_final_times.push(first.time_ms);
            }
            lines.extend(parsed);
        }
    }

    if lines.is_empty() {
        return None;
    }

    let mut lines = focus_rows(lines);
    if !open_final_times.is_empty() {
        for i in 0..lines.len() {
            if !open_final_times.contains(&lines[i].time_ms) {
                continue;
            }
            let next_start = lines.get(i + 1).map(|next| next.time_ms);
            if let Some(last) = lines[i].words.last_mut()
                && last.duration_ms == 0
            {
                last.duration_ms = match next_start.and_then(|next| next.checked_sub(last.time_ms))
                {
                    Some(delta) if delta > 0 => delta.clamp(300, 3000),
                    _ => (last.text.chars().count().max(1) as u64 * 300).clamp(300, 3000),
                };
            }
        }
    }
    Some(lines)
}

/// Parses a leading `<offset,duration>` LX word tag (two ASCII non-negative
/// integers separated by `,`). Returns `(offset_ms, duration_ms, bytes_consumed)`.
fn parse_lx_word_tag(s: &str) -> Option<(u64, u64, usize)> {
    let after_lt = s.strip_prefix('<')?;
    let close = after_lt.find('>')?;
    let inside = &after_lt[..close];
    let (offset_str, dur_str) = inside.split_once(',')?;
    if offset_str.is_empty()
        || dur_str.is_empty()
        || !offset_str.bytes().all(|b| b.is_ascii_digit())
        || !dur_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let offset = offset_str.parse::<u64>().ok()?;
    let duration = dur_str.parse::<u64>().ok()?;
    Some((offset, duration, close + 2))
}

/// Finds the byte offset of the next valid `<digits,digits>` tag in `s`,
/// leaving literal `<` characters (e.g. `<3` or `a < b`) untouched.
fn find_next_lx_word_tag(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let pos = offset + rel;
        if parse_lx_word_tag(&s[pos..]).is_some() {
            return Some(pos);
        }
        offset = pos + 1;
    }
    None
}

fn strip_lx_word_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = find_next_lx_word_tag(rest) {
        out.push_str(&rest[..pos]);
        let (_, _, consumed) = parse_lx_word_tag(&rest[pos..]).expect("validated tag");
        rest = &rest[pos + consumed..];
    }
    out.push_str(rest);
    out
}

fn parse_lx_word_line(time_ms: u64, rest: &str) -> Option<(String, Vec<LrcWord>)> {
    let mut rest = rest.trim_start();
    if parse_lx_word_tag(rest).is_none() {
        return None;
    }
    let mut text = String::new();
    let mut words = Vec::new();
    let mut previous_offset = 0u64;
    while !rest.is_empty() {
        let (raw_offset, duration_ms, consumed) = parse_lx_word_tag(rest)?;
        let tail = &rest[consumed..];
        let end = find_next_lx_word_tag(tail).unwrap_or(tail.len());
        let word = &tail[..end];
        rest = &tail[end..];
        if word.is_empty() {
            // Skip empty placeholder tokens (common in NetEase YRC exports)
            // instead of aborting word-level timing for the whole song.
            continue;
        }
        let offset = raw_offset.max(previous_offset);
        let start = time_ms.checked_add(offset)?;
        start.checked_add(duration_ms)?;
        text.push_str(word);
        words.push(LrcWord {
            time_ms: start,
            duration_ms,
            text: word.into(),
        });
        previous_offset = offset;
    }
    (!words.is_empty()).then_some((text, words))
}

/// LX source word timing, distinct from KRC's three-number tags.
/// Each two-number tag is relative to the timestamp of its own line.
/// Resilient to real-world provider quirks (trailing whitespace syllables,
/// empty placeholder tags, slight offset jitter, literal `<` in lyrics, and
/// individual malformed lines) as long as at least one line carries valid word timing.
pub fn parse_lxlyric(content: &str) -> Option<Vec<LrcLine>> {
    if content.len() > 1024 * 1024 {
        return None;
    }
    let mut result = Vec::new();
    let mut has_timing = false;
    for raw_line in content.trim_start_matches('\u{feff}').lines() {
        // Only strip line terminators and leading whitespace before `[mm:ss]`;
        // trailing spaces can belong to the final `<offset,dur> ` syllable.
        let line = raw_line.trim_end_matches(['\r', '\n']).trim_start();
        let Some((tag, rest)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else {
            continue;
        };
        let Some(time_ms) = parse_time_tag(tag) else {
            continue; // LRC metadata, not a timed line.
        };
        if rest.starts_with('[') {
            // Multi-stamp ordinary LRC line: preserve as plain lines without
            // aborting word timing on the rest of the song.
            if let Some((plain_lines, _)) = parse_lrc_line_inner(line) {
                for mut plain in plain_lines {
                    plain.words.clear();
                    result.push(plain);
                }
            }
            continue;
        }
        if let Some((text, words)) = parse_lx_word_line(time_ms, rest) {
            has_timing = true;
            result.push(LrcLine {
                time_ms,
                text: text.into(),
                translation: None,
                romanization: None,
                words,
                is_duet: false,
                is_bg: false,
            });
        } else {
            result.push(LrcLine {
                time_ms,
                text: strip_lx_word_tags(rest).trim().into(),
                translation: None,
                romanization: None,
                words: Vec::new(),
                is_duet: false,
                is_bg: false,
            });
        }
    }
    if !has_timing {
        return None;
    }
    Some(focus_rows(result))
}

/// Parses a `[start_ms,dur_ms]` millisecond line header used by raw YRC and QRC.
fn parse_ms_line_header(line: &str) -> Option<(u64, u64, &str)> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let inside = &rest[..close];
    let (start_str, dur_str) = inside.split_once(',')?;
    let start: i64 = start_str.trim().parse().ok()?;
    let dur: i64 = dur_str.trim().parse().ok()?;
    Some((start.max(0) as u64, dur.max(0) as u64, &rest[close + 1..]))
}

/// Parses a leading `(wstart,wdur,third)` NetEase YRC word tag (three signed
/// integers). Returns `(start_ms, duration_ms, bytes_consumed)`.
fn parse_yrc_word_tag(s: &str) -> Option<(u64, u64, usize)> {
    let after_lp = s.strip_prefix('(')?;
    let close = after_lp.find(')')?;
    let inside = &after_lp[..close];
    let mut parts = inside.split(',');
    let start: i64 = parts.next()?.trim().parse().ok()?;
    let dur: i64 = parts.next()?.trim().parse().ok()?;
    let _third: i64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((start.max(0) as u64, dur.max(0) as u64, close + 2))
}

fn find_next_yrc_word_tag(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('(') {
        let pos = offset + rel;
        if parse_yrc_word_tag(&s[pos..]).is_some() {
            return Some(pos);
        }
        offset = pos + 1;
    }
    None
}

/// Parses raw NetEase YRC word-timed lyrics:
/// `[line_start,line_dur](wstart,wdur,third)word...`
pub fn parse_yrc(content: &str) -> Option<Vec<LrcLine>> {
    if content.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut lines = Vec::new();
    let mut has_words = false;
    for raw_line in content.trim_start_matches('\u{feff}').lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']).trim_start();
        let Some((line_start, _line_dur, body)) = parse_ms_line_header(line) else {
            continue;
        };
        let trimmed_start = body.trim_start();
        if parse_yrc_word_tag(trimmed_start).is_none() {
            lines.push(LrcLine {
                time_ms: line_start,
                text: body.trim().into(),
                translation: None,
                romanization: None,
                words: Vec::new(),
                is_duet: false,
                is_bg: false,
            });
            continue;
        }
        let mut rest = trimmed_start;
        let mut text = String::new();
        let mut words = Vec::new();
        let mut prev_start = 0u64;
        while !rest.is_empty() {
            let Some((raw_start, duration_ms, consumed)) = parse_yrc_word_tag(rest) else {
                break;
            };
            let tail = &rest[consumed..];
            let end = find_next_yrc_word_tag(tail).unwrap_or(tail.len());
            let word = &tail[..end];
            rest = &tail[end..];
            if word.is_empty() {
                continue;
            }
            let start = raw_start.max(prev_start);
            text.push_str(word);
            words.push(LrcWord {
                time_ms: start,
                duration_ms,
                text: word.into(),
            });
            prev_start = start;
        }
        if !words.is_empty() {
            has_words = true;
            lines.push(LrcLine {
                time_ms: line_start,
                text: text.into(),
                translation: None,
                romanization: None,
                words,
                is_duet: false,
                is_bg: false,
            });
        } else {
            lines.push(LrcLine {
                time_ms: line_start,
                text: String::new().into(),
                translation: None,
                romanization: None,
                words: Vec::new(),
                is_duet: false,
                is_bg: false,
            });
        }
    }
    has_words.then(|| focus_rows(lines))
}

fn unescape_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';').filter(|&i| i <= 16) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity.strip_prefix('#').and_then(|num| {
                let code = if let Some(hex) =
                    num.strip_prefix('x').or_else(|| num.strip_prefix('X'))
                {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    num.parse::<u32>().ok()?
                };
                char::from_u32(code)
            }),
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn extract_qrc_xml_lyric_content(content: &str) -> Option<String> {
    let (_, after) = content.split_once("LyricContent=\"")?;
    let (raw, _) = after.split_once('"')?;
    Some(unescape_xml_entities(raw))
}

/// Parses a leading `(wstart,wdur)` or `(wstart,wdur,third)` QRC word tag
/// following its syllable text.
fn parse_qrc_word_tag(s: &str) -> Option<(u64, u64, usize)> {
    let after_lp = s.strip_prefix('(')?;
    let close = after_lp.find(')')?;
    let inside = &after_lp[..close];
    let mut parts = inside.split(',');
    let start: i64 = parts.next()?.trim().parse().ok()?;
    let dur: i64 = parts.next()?.trim().parse().ok()?;
    if let Some(third) = parts.next() {
        let _: i64 = third.trim().parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
    }
    Some((start.max(0) as u64, dur.max(0) as u64, close + 2))
}

fn find_next_qrc_word_tag(s: &str) -> Option<(usize, u64, u64, usize)> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('(') {
        let pos = offset + rel;
        if let Some((start, dur, consumed)) = parse_qrc_word_tag(&s[pos..]) {
            return Some((pos, start, dur, consumed));
        }
        offset = pos + 1;
    }
    None
}

/// Parses raw QQ Music QRC word-timed lyrics (plain or XML-wrapped):
/// `[line_start,line_dur]word(wstart,wdur)...`
pub fn parse_qrc(content: &str) -> Option<Vec<LrcLine>> {
    if content.len() > 2 * 1024 * 1024 {
        return None;
    }
    let owned;
    let source = if let Some(unwrapped) = extract_qrc_xml_lyric_content(content) {
        owned = unwrapped;
        owned.as_str()
    } else {
        content
    };
    let mut lines = Vec::new();
    let mut has_words = false;
    for raw_line in source.trim_start_matches('\u{feff}').lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']).trim_start();
        let Some((line_start, _line_dur, body)) = parse_ms_line_header(line) else {
            continue;
        };
        // A line starting immediately with a 3-tuple `(a,b,c)` belongs to YRC, not QRC.
        if parse_yrc_word_tag(body.trim_start()).is_some() {
            return None;
        }
        let mut rest = body;
        let mut text = String::new();
        let mut words = Vec::new();
        let mut prev_start = 0u64;
        while let Some((pos, raw_start, duration_ms, consumed)) = find_next_qrc_word_tag(rest) {
            let word = &rest[..pos];
            rest = &rest[pos + consumed..];
            if word.is_empty() {
                continue;
            }
            let start = raw_start.max(prev_start);
            text.push_str(word);
            words.push(LrcWord {
                time_ms: start,
                duration_ms,
                text: word.into(),
            });
            prev_start = start;
        }
        if !words.is_empty() {
            if !rest.is_empty() {
                text.push_str(rest);
            }
            has_words = true;
            lines.push(LrcLine {
                time_ms: line_start,
                text: text.into(),
                translation: None,
                romanization: None,
                words,
                is_duet: false,
                is_bg: false,
            });
        } else {
            lines.push(LrcLine {
                time_ms: line_start,
                text: body.trim().into(),
                translation: None,
                romanization: None,
                words: Vec::new(),
                is_duet: false,
                is_bg: false,
            });
        }
    }
    has_words.then(|| focus_rows(lines))
}

/// Source-provider boundary: malformed or omitted LX timing falls back to
/// separate ordinary LRC. Translation and romanization are separate future
/// provider mappings, never timing substitutes.
pub fn parse_source_lyrics(lyric: &str, lxlyric: Option<&str>) -> Option<Vec<LrcLine>> {
    lxlyric
        .and_then(|text| parse_lxlyric(text).or_else(|| parse_yrc(text)).or_else(|| parse_qrc(text)))
        .or_else(|| parse_lrc(lyric))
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
            rows.push(LrcLine {time_ms:start,text:line_text.trim().into(),translation:None,romanization:None,words,is_duet:false,is_bg:false});
        }
    }
    // Do not misrepresent an empty or malformed encrypted file as karaoke.
    has_words.then(||focus_rows(rows))
}

/// LRC and karaoke clocks can differ by a few hundred milliseconds. Only
/// align identical originals, with a bounded window and one-to-one pairing.
/// Exact matches are reserved first, so genuine quick repeats are not lost.
const TRACK_CLOCK_DRIFT_MS: u64 = 750;

fn normalized_original(text: &str) -> String {
    let punctuation = |c: char| c.is_ascii_punctuation() || matches!(c,
        '　'..='〿' | '‐'..='‧' | '！'..='／' | '：'..='＠'
        | '［'..='｀' | '｛'..='･');
    let mut result = String::with_capacity(text.len());
    let mut previous = None;
    let mut whitespace = false;
    for c in text.chars() {
        if c.is_whitespace() { whitespace = true; continue; }
        if whitespace && previous.is_some_and(|p| !punctuation(p) && !punctuation(c)
            && !(is_cjk_char(p) && is_cjk_char(c))) {
            result.push(' ');
        }
        result.push(c);
        previous = Some(c);
        whitespace = false;
    }
    result
}

fn same_original(a: &LrcLine, b: &LrcLine) -> bool {
    !a.text.trim().is_empty() && a.is_bg == b.is_bg && a.is_duet == b.is_duet
        && (a.text == b.text || normalized_original(&a.text) == normalized_original(&b.text))
}

/// Return aliases mapping ordinary timestamps to canonical rows. Word times
/// remain untouched; unmatched ordinary rows remain available for partial YRC.
fn merge_original_tracks(mut timed: Vec<LrcLine>, ordinary: Vec<LrcLine>) -> (Vec<LrcLine>, Vec<(u64, u64)>) {
    timed.sort_by_key(|row| row.time_ms);
    let mut used = vec![false; timed.len()];
    let mut matched = vec![None; ordinary.len()];
    for exact in [true, false] {
        for (i, plain) in ordinary.iter().enumerate() {
            if matched[i].is_some() { continue; }
            let window = if exact { 0 } else { TRACK_CLOCK_DRIFT_MS };
            let first = timed.partition_point(|row| row.time_ms < plain.time_ms.saturating_sub(window));
            let last = timed.partition_point(|row| row.time_ms <= plain.time_ms.saturating_add(window));
            if let Some(j) = (first..last).filter(|&j| !used[j] && same_original(&timed[j], plain))
                .min_by_key(|&j| timed[j].time_ms.abs_diff(plain.time_ms))
            {
                used[j] = true;
                matched[i] = Some(j);
            }
        }
    }
    let mut aliases = Vec::new();
    for (plain, matched) in ordinary.into_iter().zip(matched) {
        if let Some(j) = matched {
            let row = &mut timed[j];
            aliases.push((plain.time_ms, row.time_ms));
            if row.translation.is_none() { row.translation = plain.translation; }
            if row.romanization.is_none() { row.romanization = plain.romanization; }
        } else if plain.text.trim().is_empty() && timed.iter().any(|r| r.time_ms == plain.time_ms) {
            continue;
        } else {
            timed.push(plain);
        }
    }
    timed.sort_by_key(|r| r.time_ms);
    (timed, aliases)
}

/// Exact subtitle timestamps take priority. If a subtitle uses the ordinary
/// LRC clock, only use the timestamp alias of an independently matched original.
fn attach_secondary(lines: &mut [LrcLine], source: Option<&str>, romanization: bool, aliases: &[(u64, u64)]) {
    let Some(aux) = source.and_then(parse_lrc) else { return };
    let mut assigned = vec![false; lines.len()];
    let mut used = vec![false; aux.len()];
    for exact in [true, false] {
        for (i, item) in aux.iter().enumerate() {
            if used[i] || item.text.trim().is_empty() { continue; }
            let alias = aliases.iter().find(|(plain, _)| *plain == item.time_ms).map(|&(_, timed)| timed);
            // If both clocks have an exact but DIFFERENT corresponding row,
            // the auxiliary stream alone cannot disambiguate the originals.
            // Do not attach a translation to the wrong repeated syllable.
            if alias.is_some_and(|mapped| mapped != item.time_ms)
                && lines.iter().any(|row| row.time_ms == item.time_ms && !row.is_bg && !row.text.trim().is_empty()) {
                continue;
            }
            let target = if exact { Some(item.time_ms) } else { alias };
            let Some(target) = target else { continue; };
            let first = lines.partition_point(|row| row.time_ms < target);
            let last = lines.partition_point(|row| row.time_ms <= target);
            // An ambiguous simultaneous original must not receive a guessed translation.
            let mut candidates = (first..last).filter(|&j| !lines[j].is_bg && !lines[j].text.trim().is_empty());
            let Some(j) = candidates.next() else { continue; };
            if candidates.next().is_some() || assigned[j] { continue; }
            if romanization { lines[j].romanization = Some(item.text.clone()); }
            else { lines[j].translation = Some(item.text.clone()); }
            assigned[j] = true;
            used[i] = true;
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
    let timed = words.as_deref().and_then(|text| {
        parse_kuwo_timed(text)
            .or_else(|| parse_lxlyric(text))
            .or_else(|| parse_yrc(text))
            .or_else(|| parse_qrc(text))
    });
    let ordinary = plain.as_deref().and_then(parse_lrc);
    let (mut lines, aliases) = match (timed, ordinary) {
        (Some(timed), Some(ordinary)) => merge_original_tracks(timed, ordinary),
        (Some(rows), None) | (None, Some(rows)) => (rows, Vec::new()),
        (None, None) => (parse_lrc(tail)?, Vec::new()),
    };
    attach_secondary(&mut lines, translation.as_deref(), false, &aliases);
    attach_secondary(&mut lines, romanization.as_deref(), true, &aliases);
    Some(lines)
}

/// Attach the provider's independent LRC streams only at the exact original
/// timestamp. A missing translation/reading is not guessed or moved to a
/// different line. Explicit tracks take priority over flattened auxiliary rows.
/// Parse a TTML timestamp (`HH:MM:SS.mmm`, `MM:SS.mmm`, `SS.mmm`, or `12.3s`) into ms.
fn parse_ttml_time_ms(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(sec_str) = s.strip_suffix('s') {
        let secs: f64 = sec_str.trim().parse().ok()?;
        return (secs.is_finite() && secs >= 0.0).then_some((secs * 1000.0).round() as u64);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let parse_sec_ms = |part: &str| -> Option<u64> {
        let (sec, frac) = part.split_once('.').unwrap_or((part, ""));
        let s_val: u64 = sec.trim().parse().ok()?;
        let ms = match frac.len() {
            0 => 0,
            1 => frac.parse::<u64>().ok()? * 100,
            2 => frac.parse::<u64>().ok()? * 10,
            _ => frac[..3].parse::<u64>().ok()?,
        };
        Some(s_val.saturating_mul(1000).saturating_add(ms))
    };
    match parts.as_slice() {
        [s_part] => parse_sec_ms(s_part),
        [m_part, s_part] => {
            let mins: u64 = m_part.trim().parse().ok()?;
            Some(mins.saturating_mul(60_000).saturating_add(parse_sec_ms(s_part)?))
        }
        [h_part, m_part, s_part] => {
            let hrs: u64 = h_part.trim().parse().ok()?;
            let mins: u64 = m_part.trim().parse().ok()?;
            Some(
                hrs.saturating_mul(3_600_000)
                    .saturating_add(mins.saturating_mul(60_000))
                    .saturating_add(parse_sec_ms(s_part)?),
            )
        }
        _ => None,
    }
}

fn extract_ttml_attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attrs;
    while let Some(pos) = rest.find(name) {
        let boundary_ok = pos == 0
            || rest[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace() || c == '<');
        let after = &rest[pos + name.len()..];
        let trimmed = after.trim_start();
        if boundary_ok && let Some(val_rest) = trimmed.strip_prefix('=') {
            let val_rest = val_rest.trim_start();
            let quote = val_rest.chars().next()?;
            if quote == '"' || quote == '\'' {
                let inner = &val_rest[1..];
                let end = inner.find(quote)?;
                return Some(&inner[..end]);
            }
        }
        rest = after;
    }
    None
}

fn strip_ttml_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    unescape_xml_entities(&out)
}

/// Native dependency-free parser for Apple Music / AMLL TTML synchronized lyrics:
/// supports `<p begin end ttm:agent="v2">` duet separation, syllable `<span>` word
/// timing, inline & header `<translations>` / `x-translation`, `x-roman`, and `x-bg`.
pub fn parse_ttml(content: &str) -> Option<Vec<LrcLine>> {
    if content.len() > 4 * 1024 * 1024 {
        return None;
    }
    let src = content.trim_start_matches('\u{feff}');
    let tt_open = src.find("<tt")?;
    let tt_gt = src[tt_open..].find('>')?;
    let tt_head = &src[tt_open..tt_open + tt_gt + 1];
    if extract_ttml_attr(tt_head, "itunes:timing")
        .is_some_and(|v| v.eq_ignore_ascii_case("none"))
    {
        return None;
    }

    // Collect optional header `<translations>...<text for="L1">...</text></translations>`.
    let mut header_translations: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    if let Some(tr_start) = src.find("<translations")
        && let Some(tr_end_rel) = src[tr_start..].find("</translations>")
    {
        let block = &src[tr_start..tr_start + tr_end_rel];
        let mut cursor = 0usize;
        while let Some(rel) = block[cursor..].find("<text") {
            let tag_start = cursor + rel;
            let Some(gt) = block[tag_start..].find('>') else { break; };
            let head = &block[tag_start..tag_start + gt + 1];
            let body_start = tag_start + gt + 1;
            let Some(close_rel) = block[body_start..].find("</text>") else { break; };
            let body = &block[body_start..body_start + close_rel];
            if let Some(key) = extract_ttml_attr(head, "for") {
                let text = strip_ttml_tags(body).trim().to_owned();
                if !key.is_empty() && !text.is_empty() {
                    header_translations.entry(key.to_owned()).or_insert(text);
                }
            }
            cursor = body_start + close_rel + "</text>".len();
        }
    }

    let mut primary_agent: Option<String> = None;
    let mut lines: Vec<LrcLine> = Vec::new();
    let mut cursor = 0usize;

    while let Some(rel_p) = src[cursor..].find("<p") {
        let p_start = cursor + rel_p;
        let next_ch = src[p_start + 2..].chars().next();
        if !matches!(next_ch, Some(c) if c.is_whitespace() || c == '>') {
            cursor = p_start + 2;
            continue;
        }
        let Some(p_gt) = src[p_start..].find('>') else { break; };
        let p_attrs = &src[p_start + 2..p_start + p_gt];
        let body_start = p_start + p_gt + 1;
        let Some(p_close_rel) = src[body_start..].find("</p>") else { break; };
        let p_body = &src[body_start..body_start + p_close_rel];
        cursor = body_start + p_close_rel + "</p>".len();

        let Some(p_begin) = extract_ttml_attr(p_attrs, "begin").and_then(parse_ttml_time_ms) else {
            continue;
        };
        let p_end = extract_ttml_attr(p_attrs, "end")
            .and_then(parse_ttml_time_ms)
            .or_else(|| {
                extract_ttml_attr(p_attrs, "dur")
                    .and_then(parse_ttml_time_ms)
                    .map(|d| p_begin.saturating_add(d))
            });
        let agent = extract_ttml_attr(p_attrs, "ttm:agent");
        let is_duet = if let Some(ag) = agent {
            if ag == "v2" || ag == "v2000" {
                true
            } else if let Some(prim) = &primary_agent {
                prim != ag
            } else {
                primary_agent = Some(ag.to_owned());
                false
            }
        } else {
            false
        };
        let itunes_key = extract_ttml_attr(p_attrs, "itunes:key");

        let mut words: Vec<LrcWord> = Vec::new();
        let mut main_text = String::new();
        let mut translation = itunes_key
            .and_then(|k| header_translations.get(k).cloned());
        let mut romanization: Option<String> = None;
        let mut bg_line: Option<LrcLine> = None;

        // Scan child `<span>` tags & literal whitespace/text between spans.
        let mut s_cur = 0usize;
        while s_cur < p_body.len() {
            let Some(rel_lt) = p_body[s_cur..].find("<span") else {
                let tail = strip_ttml_tags(&p_body[s_cur..]);
                if !tail.is_empty() {
                    if let Some(last) = words.last_mut() && tail.chars().all(char::is_whitespace) {
                        let mut owned = last.text.to_string();
                        owned.push_str(&tail);
                        last.text = owned.into();
                        main_text.push_str(&tail);
                    } else if words.is_empty() {
                        main_text.push_str(&tail);
                    }
                }
                break;
            };
            let span_start = s_cur + rel_lt;
            let between = strip_ttml_tags(&p_body[s_cur..span_start]);
            if !between.is_empty() {
                if let Some(last) = words.last_mut() && between.chars().all(char::is_whitespace) {
                    let mut owned = last.text.to_string();
                    owned.push_str(&between);
                    last.text = owned.into();
                    main_text.push_str(&between);
                } else if words.is_empty() {
                    main_text.push_str(&between);
                }
            }
            let Some(span_gt) = p_body[span_start..].find('>') else { break; };
            let span_head = &p_body[span_start..span_start + span_gt + 1];
            let span_attrs = &p_body[span_start + 5..span_start + span_gt];
            let inner_start = span_start + span_gt + 1;
            if span_head.trim_end().ends_with("/>") {
                s_cur = inner_start;
                continue;
            }
            let mut depth = 1i32;
            let mut scan = inner_start;
            let mut inner_end = p_body.len();
            while scan < p_body.len() {
                if let Some(lt_r) = p_body[scan..].find('<') {
                    let tag_pos = scan + lt_r;
                    let Some(gt_r) = p_body[tag_pos..].find('>') else { break; };
                    let tag = &p_body[tag_pos..tag_pos + gt_r + 1];
                    if tag.starts_with("<span") && !tag.trim_end().ends_with("/>") {
                        depth += 1;
                    } else if tag.starts_with("</span") {
                        depth -= 1;
                        if depth == 0 {
                            inner_end = tag_pos;
                            scan = tag_pos + gt_r + 1;
                            break;
                        }
                    }
                    scan = tag_pos + gt_r + 1;
                } else {
                    break;
                }
            }
            let inner = &p_body[inner_start..inner_end];
            s_cur = scan;

            let role = extract_ttml_attr(span_attrs, "ttm:role")
                .or_else(|| extract_ttml_attr(span_attrs, "role"))
                .unwrap_or("");
            match role {
                "x-translation" => {
                    let tr = strip_ttml_tags(inner).trim().to_owned();
                    if !tr.is_empty() {
                        translation = Some(tr);
                    }
                }
                "x-roman" => {
                    let rom = strip_ttml_tags(inner).trim().to_owned();
                    if !rom.is_empty() {
                        romanization = Some(rom);
                    }
                }
                "x-bg" => {
                    let bg_text = strip_ttml_tags(inner).trim().to_owned();
                    let bg_begin = extract_ttml_attr(span_attrs, "begin")
                        .and_then(parse_ttml_time_ms)
                        .unwrap_or(p_begin);
                    if !bg_text.is_empty() {
                        bg_line = Some(LrcLine {
                            time_ms: bg_begin,
                            text: bg_text.into(),
                            translation: None,
                            romanization: None,
                            words: Vec::new(),
                            is_duet,
                            is_bg: true,
                        });
                    }
                }
                _ => {
                    let w_text = strip_ttml_tags(inner);
                    if let Some(w_begin) =
                        extract_ttml_attr(span_attrs, "begin").and_then(parse_ttml_time_ms)
                    {
                        let w_end = extract_ttml_attr(span_attrs, "end")
                            .and_then(parse_ttml_time_ms)
                            .or(p_end)
                            .unwrap_or(w_begin.saturating_add(300));
                        if !w_text.is_empty() {
                            main_text.push_str(&w_text);
                            words.push(LrcWord {
                                time_ms: w_begin,
                                duration_ms: w_end.saturating_sub(w_begin),
                                text: w_text.into(),
                            });
                        }
                    } else if !w_text.is_empty() {
                        main_text.push_str(&w_text);
                    }
                }
            }
        }

        let clean_text = main_text.trim().to_owned();
        if !clean_text.is_empty() {
            lines.push(LrcLine {
                time_ms: p_begin,
                text: clean_text.into(),
                translation: translation.map(SharedString::from),
                romanization: romanization.map(SharedString::from),
                words,
                is_duet,
                is_bg: false,
            });
            if let Some(bg) = bg_line {
                lines.push(bg);
            }
        }
    }

    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|row| (row.time_ms, row.is_bg));
    Some(lines)
}

#[cfg(feature = "online_sources")]
pub(crate) fn parse_authorized_lyrics(
    lyrics: &meliora_core::online_sources::lx_resolver::LxLyrics,
) -> Option<Vec<LrcLine>> {
    let timed = lyrics
        .word_timing
        .as_deref()
        .and_then(|text| {
            parse_ttml(text)
                .or_else(|| parse_kuwo_timed(text))
                .or_else(|| parse_lxlyric(text))
                .or_else(|| parse_yrc(text))
                .or_else(|| parse_qrc(text))
                .or_else(|| super::krc::parse_krc(text))
        });
    let mut aliases = Vec::new();
    let mut lines = if let Some(timed) = timed {
        if let Some(ordinary) = parse_lrc(&lyrics.lyric) {
            let (merged, mapped) = merge_original_tracks(timed, ordinary);
            aliases = mapped;
            merged
        } else { timed }
    } else { parse_ttml(&lyrics.lyric)
        .or_else(|| parse_awlrc_bundle(&lyrics.lyric))
        .or_else(|| parse_kuwo_timed(&lyrics.lyric))
        .or_else(|| parse_lxlyric(&lyrics.lyric))
        .or_else(|| parse_yrc(&lyrics.lyric))
        .or_else(|| parse_qrc(&lyrics.lyric))
        .or_else(|| parse_lrc(&lyrics.lyric))
        .or_else(|| super::krc::parse_krc(&lyrics.lyric))? };
    attach_secondary(&mut lines, lyrics.translation.as_deref(), false, &aliases);
    attach_secondary(&mut lines, lyrics.romanization.as_deref(), true, &aliases);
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
    fn different_provider_clocks_merge_same_original_and_attach_subtitles() {
        let doc = pack(&[
            ("lrc", "[00:01.010]Sample A\n[00:01.490]Sample A\n[00:04.200]Sample A\n[00:06.000]Counter voice\n[00:08]Untimed"),
            ("awlrc", "[00:01.110]<0,140>Sample <140,90>A\n[00:01.490]<0,200>Sample A\n[00:04.420]<0,120>Sample A\n[00:06]<0,100>Main voice"),
            ("tlrc", "[00:01.010]样本甲\n[00:01.490]快速重复\n[00:04.420]后续重复\n[00:08]非逐字"),
            ("rlrc", "[00:04.200]reading"),
        ], "");
        let rows = parse_awlrc_bundle(&doc).unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].time_ms, 1110);
        assert_eq!(rows[0].words[1].time_ms, 1250);
        assert_eq!(rows[0].translation.as_deref(), Some("样本甲"));
        assert_eq!(rows[1].translation.as_deref(), Some("快速重复"));
        assert_eq!(rows[2].time_ms, 4420);
        assert_eq!(rows[2].translation.as_deref(), Some("后续重复"));
        assert_eq!(rows[2].romanization.as_deref(), Some("reading"));
        assert_eq!(rows[3].text.as_str(), "Main voice");
        assert_eq!(rows[4].text.as_str(), "Counter voice");
        assert_eq!(rows[5].translation.as_deref(), Some("非逐字"));
    }
    #[test]
    fn provider_spacing_around_punctuation_and_cjk_does_not_duplicate_originals() {
        let doc = pack(&[
            ("lrc", "[00:01.100]Sample, word\n[00:03.000]合 成！\n[00:05.000]ab c\n[00:09.000]x."),
            ("awlrc", "[00:01]<0,100>Sample,<100,100>word\n[00:03.100]<0,100>合成！\n[00:05.100]<0,100>a bc\n[00:09.100]<0,100>x!"),
        ], "");
        let rows = parse_awlrc_bundle(&doc).unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].text.as_str(), "Sample,word");
        assert_eq!(rows[1].text.as_str(), "合成！");
        assert_eq!(rows[2].text.as_str(), "ab c");
        assert_eq!(rows[3].text.as_str(), "a bc");
        assert_eq!(rows[4].text.as_str(), "x.");
        assert_eq!(rows[5].text.as_str(), "x!");
    }

    #[test]
    fn ambiguous_cross_clock_subtitle_is_not_assigned_to_another_original() {
        let doc = pack(&[
            ("lrc", "[00:01.100]A\n[00:01.300]B"),
            ("awlrc", "[00:01.000]<0,100>A\n[00:01.100]<0,100>B"),
            ("tlrc", "[00:01.100]ambiguous"),
        ], "");
        let rows = parse_awlrc_bundle(&doc).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.translation.is_none()));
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
    fn ttml_and_lrc_duet_annotations_split_left_and_right_voices() {
        let ttml = r#"<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
  <body><div>
    <p begin="00:01.000" end="00:03.000" ttm:agent="v1">
      <span begin="00:01.000" end="00:02.000">逃げる様に</span>
      <span begin="00:02.000" end="00:03.000">隠れる様に</span>
      <span ttm:role="x-translation">仿佛逃避般躲藏着</span>
    </p>
    <p begin="00:03.500" end="00:05.500" ttm:agent="v2">
      <span begin="00:03.500" end="00:05.500">どんな物語にでも出来る</span>
    </p>
  </div></body>
</tt>"#;
        let parsed = super::parse_ttml(ttml).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(!parsed[0].is_duet);
        assert!(parsed[1].is_duet);
        assert_eq!(parsed[0].words.len(), 2);
        assert_eq!(parsed[0].translation.as_deref(), Some("仿佛逃避般躲藏着"));

        let lrc_v = parse_lrc("[00:01.00]v1: Left voice\n[00:03.00]v2: Right voice").unwrap();
        assert!(!lrc_v[0].is_duet);
        assert_eq!(lrc_v[0].text.as_ref(), "Left voice");
        assert!(lrc_v[1].is_duet);
        assert_eq!(lrc_v[1].text.as_ref(), "Right voice");

        let lrc_duet = parse_lrc(
            "[00:01.00]作词：某某\n[00:02.00]男：第一句\n[00:04.00]女：第二句\n[00:06.00]男：第三句\n[00:08.00]女：第四句\n[00:10.00]合：一起唱",
        )
        .unwrap();
        assert!(!lrc_duet[1].is_duet);
        assert!(lrc_duet[2].is_duet);
        assert!(!lrc_duet[3].is_duet);
        assert!(lrc_duet[4].is_duet);
        assert!(!lrc_duet[5].is_duet);
    }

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
            "[00:01.0]<18446744073709551615,3>溢",
            "[00:01.0]<1,>坏",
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

    #[test]
    fn lx_tolerates_trailing_spaces_empty_tokens_jitter_literal_angles_and_partial_damage() {
        let doc = concat!(
            "[00:01.000]<0,100>Hello <100,80>world<180,40> \n",
            "[00:02.000]<0,0><50,120>Skip<170,0>\n",
            "[00:03.000]<200,100>Late<150,90>Jitter\n",
            "[00:04.000]<0,150>I <3 <150,200>a < b<350,100>!\n",
            "[00:05.000]<18446744073709551615,3>OverflowLine\n",
            "[00:06.000]<0,250>StillTimed",
        );
        let lines = super::parse_lxlyric(doc).unwrap();
        assert_eq!(lines.len(), 6);

        // Trailing space syllable preserved instead of aborting the song.
        assert_eq!(lines[0].words.len(), 3);
        assert_eq!(lines[0].words[2].text.as_ref(), " ");
        assert_eq!(lines[0].words[2].time_ms, 1180);

        // Empty placeholder tokens skipped.
        assert_eq!(lines[1].text.as_ref(), "Skip");
        assert_eq!(lines[1].words.len(), 1);
        assert_eq!(lines[1].words[0].time_ms, 2050);

        // Regressing offset clamped monotonically to previous offset.
        assert_eq!(lines[2].words.len(), 2);
        assert_eq!(lines[2].words[0].time_ms, 3200);
        assert_eq!(lines[2].words[1].time_ms, 3200);
        assert_eq!(lines[2].words[1].duration_ms, 90);

        // Literal `<` (`<3`, `a < b`) does not corrupt tag scanning.
        assert_eq!(lines[3].text.as_ref(), "I <3 a < b!");
        assert_eq!(lines[3].words.len(), 3);
        assert_eq!(lines[3].words[0].text.as_ref(), "I <3 ");
        assert_eq!(lines[3].words[1].text.as_ref(), "a < b");
        assert_eq!(lines[3].words[2].text.as_ref(), "!");

        // Malformed line degrades to plain text on that line only.
        assert_eq!(lines[4].text.as_ref(), "OverflowLine");
        assert!(lines[4].words.is_empty());

        // Subsequent valid lines keep full word timing.
        assert_eq!(lines[5].words.len(), 1);
        assert_eq!(lines[5].words[0].time_ms, 6000);
    }

    #[test]
    fn parse_yrc_handles_signed_tuples_trailing_spaces_empty_tokens_and_parens() {
        let raw = "\u{feff}{\"t\":0,\"c\":[{\"tx\":\"作词: 测试\"}]}\n\
[1000,2000](1000,0,0)(1000,300,0)你(1300,400,-1)好 (note) (1700,50,0) \n\
[3000,1500](3000,500,0)星(2980,400,-1)河\n";
        let lines = super::parse_yrc(raw).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 1000);
        assert_eq!(lines[0].words.len(), 3);
        assert_eq!(lines[0].words[0].text.as_ref(), "你");
        assert_eq!(lines[0].words[1].text.as_ref(), "好 (note) ");
        assert_eq!(lines[0].words[1].duration_ms, 400);
        assert_eq!(lines[0].words[2].text.as_ref(), " ");
        assert_eq!(lines[1].words[0].time_ms, 3000);
        assert_eq!(lines[1].words[1].time_ms, 3000);
        assert_eq!(lines[1].words[1].text.as_ref(), "河");
        // Non-YRC formats return None from parse_yrc.
        assert!(super::parse_yrc("[1000,2000]你(1000,500)好(1500,500)").is_none());
        assert!(super::parse_yrc("[1000,2000]<0,500,0>你<500,500,0>好").is_none());
    }

    #[test]
    fn parse_qrc_handles_raw_and_xml_wrapped_word_timings() {
        let raw = "[ti:Test]\n[1000,2000]Hello (live)(1000,600) world(1600,400)\n[3000,1200]星(3000,500)河(3500,700)";
        let lines = super::parse_qrc(raw).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text.as_ref(), "Hello (live) world");
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(lines[0].words[0].time_ms, 1000);
        assert_eq!(lines[0].words[0].duration_ms, 600);
        assert_eq!(lines[0].words[1].time_ms, 1600);
        assert_eq!(lines[0].words[1].duration_ms, 400);
        assert_eq!(lines[1].text.as_ref(), "星河");
        assert_eq!(lines[1].words[1].duration_ms, 700);

        let xml = r#"<?xml version="1.0"?><QrcInfos><LyricInfo><Lyric_1 LyricType="1" LyricContent="[1000,1500]I&apos;m (1000,500)here(1500,600)&#10;[3000,1000]end(3000,800)"/></LyricInfo></QrcInfos>"#;
        let xml_lines = super::parse_qrc(xml).unwrap();
        assert_eq!(xml_lines.len(), 2);
        assert_eq!(xml_lines[0].text.as_ref(), "I'm here");
        assert_eq!(xml_lines[0].words[0].text.as_ref(), "I'm ");
        assert_eq!(xml_lines[1].words[0].duration_ms, 800);

        // YRC / KRC must not be misclassified as QRC.
        assert!(super::parse_qrc("[1000,2000](1000,500,0)你(1500,500,0)好").is_none());
        assert!(super::parse_qrc("[1000,2000]<0,500,0>你<500,500,0>好").is_none());
    }

    #[test]
    fn enhanced_lrc_without_trailing_end_tag_gives_final_word_smooth_positive_duration() {
        let raw = "\
[00:01.00]<00:01.00>Hello <00:01.40>world
[00:02.50]<00:02.50>Next <00:02.90>line
[00:15.00]<00:15.00>Far";
        let rows = parse_lrc(raw).unwrap();
        assert_eq!(rows.len(), 3);
        // Line 0 final word bounded to next line start (2500 - 1400 = 1100ms).
        assert_eq!(rows[0].words[0].duration_ms, 400);
        assert_eq!(rows[0].words[1].duration_ms, 1100);
        // Line 1 final word clamped to 3000ms (15000 - 2900 > 3000).
        assert_eq!(rows[1].words[1].duration_ms, 3000);
        // Final line of song still receives a positive duration in 300..=3000ms.
        assert!((300..=3000).contains(&rows[2].words[0].duration_ms));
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

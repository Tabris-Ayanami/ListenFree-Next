//! Original SettingsPage.qml "中文转换": offline display only. Raw cached,
//! matching and tag-editing data are never changed. Timed token boundaries
//! stay attached to their original timestamps, even across phrase conversion.
use super::lrc::LrcLine;
use gpui::SharedString;
use meliora_settings::interface::LyricChineseConversion as Mode;
use opencc_fmmseg::{DictionaryMaxlength, OpenCC};
use std::sync::{Arc, Mutex, Weak, atomic::{AtomicBool, Ordering}};
use unicode_segmentation::UnicodeSegmentation;

static CONVERTER: Mutex<Weak<OpenCC>> = Mutex::new(Weak::new());

pub(super) fn converter() -> Result<Arc<OpenCC>, String> {
    let mut weak = CONVERTER.lock().map_err(|_| "dictionary lock poisoned".to_owned())?;
    if let Some(existing) = weak.upgrade() { return Ok(existing); }
    let full = DictionaryMaxlength::new().map_err(|e| e.to_string())?;
    let mut basic = DictionaryMaxlength::default();
    basic.st_characters = full.st_characters;
    basic.st_phrases = full.st_phrases;
    basic.ts_characters = full.ts_characters;
    basic.ts_phrases = full.ts_phrases;
    let mut cc = OpenCC::from_dictionary(basic.finish());
    cc.set_parallel(false); // Do not create a conversion worker pool.
    let cc = Arc::new(cc);
    *weak = Arc::downgrade(&cc);
    Ok(cc)
}

fn convert(cc: &OpenCC, mode: Mode, text: &str) -> String {
    match mode {
        Mode::Off => text.to_owned(),
        Mode::Simplified => cc.t2s(text, false),
        Mode::Traditional => cc.s2t(text, false),
    }
}

fn convert_line(cc: &OpenCC, mode: Mode, line: &LrcLine) -> LrcLine {
    let mut out = line.clone();
    let mapped = convert(cc, mode, line.text.as_ref());
    if !line.words.is_empty() {
        // Context-aware conversion, even when a phrase spans separate timed
        // characters. Only remap if the original word boundaries align with
        // whole graphemes, and the converted line has the same grapheme count.
        let joined: String = line.words.iter().map(|w| w.text.as_str()).collect();
        let mut source_boundaries = joined.grapheme_indices(true).map(|(offset,_)| offset).collect::<Vec<_>>();
        source_boundaries.push(joined.len());
        let mut byte_end = 0;
        let aligned = line.words.iter().all(|word| {
            byte_end += word.text.len();
            source_boundaries.binary_search(&byte_end).is_ok()
        });
        let target_graphemes = mapped.graphemes(true).collect::<Vec<_>>();
        let total: usize = line.words.iter().map(|w| w.text.graphemes(true).count()).sum();
        let can_align = joined == (line.text.as_str())
            && aligned
            && total == source_boundaries.len().saturating_sub(1)
            && total == target_graphemes.len();
        if can_align {
            let mut start = 0;
            for word in &mut out.words {
                let end = start + word.text.graphemes(true).count();
                word.text = SharedString::from(target_graphemes[start..end].concat());
                start = end;
            }
            out.text = mapped.into();
        } else {
            // Non-bijective lexical changes must not invent timing. Convert
            // existing word tokens individually, retaining every original span.
            for word in &mut out.words {
                word.text = convert(cc, mode, word.text.as_ref()).into();
            }
            out.text = if joined == (line.text.as_str()) {
                out.words.iter().map(|w| w.text.as_str()).collect::<String>().into()
            } else { mapped.into() };
        }
    } else {
        out.text = mapped.into();
    }
    out.translation = line.translation.as_ref().map(|s| convert(cc, mode, s.as_ref()).into());
    // Romanization is not Chinese display text, and must retain its source.
    out
}

pub(super) type DisplaySnapshot = (Option<SharedString>, Option<Arc<Vec<LrcLine>>>);

pub(super) fn convert_document(
    cc: &OpenCC, mode: Mode, original: &DisplaySnapshot, cancelled: &AtomicBool,
) -> Result<DisplaySnapshot, String> {
    let check = || if cancelled.load(Ordering::Relaxed) { Err("cancelled".to_owned()) } else { Ok(()) };
    check()?;
    let parsed = original.1.as_ref().map(|lines| {
        lines.iter().map(|line| { check()?; Ok(convert_line(cc, mode, line)) })
            .collect::<Result<Vec<_>, String>>().map(Arc::new)
    }).transpose()?;
    let content = original.0.as_ref().map(|text| {
        // Plain text can be long. Bound cooperative cancellation to a line,
        // preserving line separators exactly.
        let mut output = String::new();
        for line in text.split_inclusive('\n') { check()?; output.push_str(&convert(cc, mode, line)); }
        Ok::<_, String>(SharedString::from(output))
    }).transpose()?;
    check()?;
    Ok((content, parsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::lyrics::lrc::LrcWord;
    #[test]
    fn contextual_conversion_preserves_timing_and_original() {
        let cc = converter().unwrap();
        let line = LrcLine {
            time_ms: 100,
            text: "头发与发展".into(),
            translation: Some("汉字".into()), romanization: Some("tou fa".into()),
            words: ["头", "发", "与", "发", "展"].into_iter().enumerate().map(|(i,t)| LrcWord {
                time_ms: 100+i as u64*50, duration_ms: 50, text: t.into(),
            }).collect(),
            is_duet: false,
            is_bg: false,
        };
        let new = convert_line(&cc, Mode::Traditional, &line);
        assert_eq!(new.text.as_str(), "頭髮與發展");
        assert_eq!(new.words[1].text.as_str(), "髮");
        assert_eq!(new.words[3].text.as_str(), "發");
        assert_eq!(new.translation.as_ref().unwrap().as_str(), "漢字");
        assert_eq!(new.romanization.as_ref().unwrap().as_str(), "tou fa");
        assert_eq!(new.time_ms, line.time_ms);
        for (a,b) in new.words.iter().zip(&line.words) {
            assert_eq!((a.time_ms,a.duration_ms),(b.time_ms,b.duration_ms));
        }
        assert_eq!(line.text.as_str(), "头发与发展");
        assert_eq!(line.words[1].text.as_str(), "发");
    }
    #[test]
    fn mixed_unicode_plain_content_and_cancellation() {
        let cc = converter().unwrap();
        let source = (Some("漢字與資料庫\nA e\u{0301} 👩‍🎤".into()), None);
        let cancel = AtomicBool::new(false);
        let new = convert_document(&cc, Mode::Simplified, &source, &cancel).unwrap();
        assert_eq!(new.0.unwrap().as_str(), "汉字与资料库\nA e\u{0301} 👩‍🎤");
        cancel.store(true, Ordering::Relaxed);
        assert!(convert_document(&cc, Mode::Traditional, &source, &cancel).is_err());
    }
}

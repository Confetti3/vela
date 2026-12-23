//! Lyrics parsing (LRC and plain text) and playback lookup.
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line { pub at_ms: Option<u64>, pub text: String }

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lyrics { pub lines: Vec<Line>, pub synced: bool }

/// Parses LRC or plain text. Never panics, even on hostile input.
impl Lyrics {
    pub fn parse(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        // Normalize \r\n and lone \r to \n.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");

        // [offset:+500] applies to the whole file wherever it appears; positive
        // means lyrics appear earlier, so it is subtracted from every timestamp.
        let mut offset: i64 = 0;
        let text: String = text
            .lines()
            .map(|line| remove_offset_tags(line, &mut offset))
            .collect::<Vec<_>>()
            .join("\n");

        let mut timed: Vec<Line> = Vec::new();
        let mut any_time_tag = false;
        let mut plain: Vec<String> = Vec::new();

        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                plain.push(String::new());
                continue;
            }
            if is_metadata_only(line) {
                continue;
            }

            // Consume leading time tags; one Line per tag.
            let mut rest = line;
            let mut times: Vec<u64> = Vec::new();
            while let Some((ms, after)) = leading_time_tag(rest) {
                times.push(ms);
                rest = after;
            }
            if times.is_empty() {
                plain.push(clean_text(rest));
                continue;
            }
            any_time_tag = true;
            let body = clean_text(rest);
            for ms in times {
                let adj = if offset >= 0 {
                    ms.saturating_sub(offset as u64)
                } else {
                    ms.saturating_add(offset.unsigned_abs())
                };
                timed.push(Line { at_ms: Some(adj), text: body.clone() });
            }
        }

        if any_time_tag {
            // Stable sort keeps the order of equal timestamps.
            timed.sort_by_key(|l| l.at_ms.unwrap_or(u64::MAX));
            Lyrics { lines: timed, synced: true }
        } else {
            // Drop leading and trailing blank lines, keep blanks inside.
            let first = plain.iter().position(|l| !l.is_empty()).unwrap_or(plain.len());
            let last = plain.iter().rposition(|l| !l.is_empty()).map_or(first, |i| i + 1);
            Lyrics {
                lines: plain[first..last].iter()
                    .map(|t| Line { at_ms: None, text: t.clone() })
                    .collect(),
                synced: false,
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.text.is_empty())
    }

    /// Index of the line being sung at `position_ms`; None before the first
    /// line or when not synced.
    pub fn current(&self, position_ms: u64) -> Option<usize> {
        if !self.synced { return None; }
        let idx = self.lines.partition_point(|l| l.at_ms.is_none_or(|t| t <= position_ms));
        idx.checked_sub(1)
    }

    /// Serialise back to LRC (`[mm:ss.xx]text`) or plain text.
    pub fn to_text(&self) -> String {
        if self.synced {
            self.lines.iter().map(|l| {
                let tag = match l.at_ms {
                    Some(ms) => {
                        let total = ms / 1000;
                        format!("[{:02}:{:02}.{:02}]", total / 60, total % 60, (ms % 1000) / 10)
                    }
                    None => String::new(),
                };
                format!("{tag}{}\n", l.text)
            }).collect()
        } else {
            self.lines.iter().map(|l| format!("{}\n", l.text)).collect()
        }
    }
}

/// Strips every `[offset:±N]` tag (case-insensitive key) from a line and
/// accumulates the millisecond value. Only ASCII brackets are matched, so
/// slicing stays on char boundaries.
fn remove_offset_tags(line: &str, offset: &mut i64) -> String {
    let mut out = String::with_capacity(line.len());
    let mut copied = 0usize;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'[' {
            i += 1;
            continue;
        }
        if let Some((end, val)) = offset_tag_at(line, i) {
            *offset += val;
            out.push_str(&line[copied..i]);
            i = end;
            copied = end;
        } else {
            i += 1;
        }
    }
    out.push_str(&line[copied..]);
    out
}

/// If `line[start..]` begins with a valid `[offset:±N]` tag, returns the index
/// just past its ']' and the signed millisecond value.
fn offset_tag_at(line: &str, start: usize) -> Option<(usize, i64)> {
    let rest = &line[start..];
    let close = rest.find(']')?;
    let inner = &rest[1..close];
    let (key, value) = inner.split_once(':')?;
    if !key.eq_ignore_ascii_case("offset") { return None; }
    let val = value.trim().parse::<i64>().ok()?;
    Some((start + close + 1, val))
}

/// True when the line consists only of `[ar:] [ti:] [al:] [by:] [length:]
/// [re:] [ve:]` tags (case-insensitive, whitespace between allowed).
fn is_metadata_only(line: &str) -> bool {
    const KEYS: &[&str] = &["ar", "ti", "al", "by", "length", "re", "ve"];
    let mut rest = line;
    let mut count = 0;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() { return count > 0; }
        if !rest.starts_with('[') { return false; }
        let Some(close) = rest.find(']') else { return false };
        let inner = &rest[1..close];
        let Some((key, _)) = inner.split_once(':') else { return false };
        if !KEYS.contains(&key.to_ascii_lowercase().as_str()) { return false; }
        rest = &rest[close + 1..];
        count += 1;
    }
}

/// Parses `[mm:ss]`, `[mm:ss.x]`, `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss:xx]` at
/// the start of `rest`. Minutes: 1-3 digits; seconds: < 60. Returns the
/// timestamp in ms and the remaining string.
fn leading_time_tag(rest: &str) -> Option<(u64, &str)> {
    let rest = rest.strip_prefix('[')?;
    let close = rest.find(']')?;
    let inner = &rest[..close];
    let (min_s, sec_s) = inner.split_once(':')?;
    if min_s.is_empty() || min_s.len() > 3 || !min_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (sec_digits, frac) = match sec_s.split_once(['.', ':']) {
        Some((s, f)) => (s, Some(f)),
        None => (sec_s, None),
    };
    if sec_digits.is_empty() || sec_digits.len() > 2
        || !sec_digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = min_s.parse().ok()?;
    let seconds: u64 = sec_digits.parse().ok()?;
    if seconds >= 60 { return None; }
    let mut ms = minutes * 60_000 + seconds * 1_000;
    if let Some(frac) = frac {
        if frac.is_empty() || frac.len() > 3
            || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        ms += frac.parse::<u64>().ok()? * 10u64.pow(3 - frac.len() as u32);
    }
    Some((ms, &rest[close + 1..]))
}

/// Trims, drops enhanced word tags `<mm:ss...>`, and trims again. Only cuts on
/// char boundaries.
fn clean_text(text: &str) -> String {
    let text = text.trim();
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '<'
            && let Some(end) = word_tag_end(&chars, i) {
                out.push_str(&text[copied..byte_index(&chars, i)]);
                i = end;
                copied = byte_index(&chars, end);
                continue;
            }
        i += 1;
    }
    out.push_str(&text[copied..]);
    out.trim().to_string()
}

/// Byte offset of the start of `chars[i]` within the original string.
fn byte_index(chars: &[char], i: usize) -> usize {
    chars[..i].iter().map(|c| c.len_utf8()).sum()
}

/// If `chars[start..]` is a `<time>` word tag (`<` 1-3 digits `:` 1-2 digits,
/// optional `.` + 1-3 digits `>`), returns the index just past '>'. Other
/// angle-bracket text such as `<3` or `<é` stays.
fn word_tag_end(chars: &[char], start: usize) -> Option<usize> {
    debug_assert_eq!(chars[start], '<');
    let mut i = start + 1;
    let digit_run = |i: &usize, chars: &[char]| {
        let mut n = *i;
        while n < chars.len() && chars[n].is_ascii_digit() { n += 1; }
        n
    };
    let before = i;
    let n = digit_run(&i, chars);
    if n == before || n - before > 3 { return None; }
    i = n;
    if chars.get(i) != Some(&':') { return None; }
    i += 1;
    let before = i;
    let n = digit_run(&i, chars);
    if n == before || n - before > 2 { return None; }
    i = n;
    if chars.get(i) == Some(&'.') {
        i += 1;
        let before = i;
        let n = digit_run(&i, chars);
        if n == before || n - before > 3 { return None; }
        i = n;
    }
    if chars.get(i) != Some(&'>') { return None; }
    Some(i + 1)
}

/// Sidecar candidates for an audio file, best first: same stem with .lrc, then
/// .txt, in the same folder.
pub fn sidecar_paths(audio: &Path) -> Vec<PathBuf> {
    vec![audio.with_extension("lrc"), audio.with_extension("txt")]
}

/// First sidecar that exists and parses to non-empty lyrics. UTF-8 with or
/// without BOM, UTF-16 LE/BE with BOM, else Latin-1. Files over 1 MiB ignored.
pub fn load_sidecar(audio: &Path) -> Option<Lyrics> {
    const MAX: u64 = 1024 * 1024;
    for path in sidecar_paths(audio) {
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if !meta.is_file() || meta.len() > MAX { continue; }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let lyrics = Lyrics::parse(&decode(&bytes));
        if !lyrics.is_empty() { return Some(lyrics); }
    }
    None
}

pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(), // Latin-1
    }
}

fn utf16(bytes: &[u8], le: bool) -> String {
    bytes.chunks(2).map(|pair| {
        let mut buf = [0u8; 2];
        buf[..pair.len()].copy_from_slice(pair);
        let v = if le { u16::from_le_bytes(buf) } else { u16::from_be_bytes(buf) };
        char::from_u32(v as u32).unwrap_or('\u{FFFD}')
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_lrc() {
        let l = Lyrics::parse("[00:12.00]Hello\n[00:15.00]World");
        assert!(l.synced);
        assert_eq!(l.lines, vec![
            Line { at_ms: Some(12_000), text: "Hello".into() },
            Line { at_ms: Some(15_000), text: "World".into() },
        ]);
        assert!(!l.is_empty());
    }

    #[test]
    fn multi_tag_chorus_sorted() {
        let l = Lyrics::parse("[00:20.00]Verse\n[00:10.00][00:30.00]Chorus");
        assert_eq!(l.lines.iter().map(|x| x.at_ms).collect::<Vec<_>>(),
                   vec![Some(10_000), Some(20_000), Some(30_000)]);
        assert_eq!(l.lines[0].text, "Chorus");
        assert_eq!(l.lines[1].text, "Verse");
    }

    #[test]
    fn offset_positive_and_negative_with_saturation() {
        // Positive offset: lyrics appear earlier, so times shrink; 300-500
        // saturates at 0.
        let l = Lyrics::parse("[offset:+500]\n[00:00.30]Early\n[00:01.00]Late");
        assert_eq!(l.lines[0].at_ms, Some(0));
        assert_eq!(l.lines[1].at_ms, Some(500));
        // Negative offsets shift later and apply wherever they appear.
        let l = Lyrics::parse("[00:01.00]X [offset:-250]\n[OFFSET:100]\n[00:02.00]Y");
        // Net offset is -150: 1000+150 and 2000+150.
        assert_eq!(l.lines[0].at_ms, Some(1_150));
        assert_eq!(l.lines[1].at_ms, Some(2_150));
    }

    #[test]
    fn all_fraction_formats() {
        let l = Lyrics::parse(
            "[01:02]a\n[01:02.3]b\n[01:02.34]c\n[01:02.345]d\n[01:02:34]e\n[123:00.00]f");
        assert_eq!(l.lines.iter().map(|x| x.at_ms).collect::<Vec<_>>(), vec![
            Some(62_000), Some(62_300), Some(62_340), Some(62_340),
            Some(62_345), Some(123 * 60_000),
        ]);
        // c and e tie at 62340 ms; stable sort keeps input order (c before e).
        assert_eq!(l.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
                   vec!["a", "b", "c", "e", "d", "f"]);
    }

    #[test]
    fn metadata_dropped_chorus_kept() {
        let l = Lyrics::parse(
            "[ar:Someone]\n[TI:Title]\n[AL: Album ]\n[BY:x]\n[LENGTH:03:00]\n[RE:1999]\n[VE:ripper]\n[00:05.00][Chorus]Sing");
        assert!(l.synced);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].text, "[Chorus]Sing");
        // Metadata alone on a line, mixed with whitespace, is still dropped.
        assert!(Lyrics::parse("  [ar:x]  [ti:y]  ").is_empty());
        // Untimed text survives in plain mode.
        let l = Lyrics::parse("[ar:x]\nReal lyric");
        assert!(!l.synced);
        assert_eq!(l.lines, vec![Line { at_ms: None, text: "Real lyric".into() }]);
    }

    #[test]
    fn enhanced_word_tags() {
        let l = Lyrics::parse("[00:01.00]<00:01.00>Hel<00:01.50>lo <3 you");
        assert_eq!(l.lines[0].text, "Hello <3 you");
    }

    #[test]
    fn plain_text() {
        let l = Lyrics::parse("\n\n  Hello\r\nWorld  \r\n\nGoodbye\n");
        assert!(!l.synced);
        assert_eq!(l.lines, vec![
            Line { at_ms: None, text: "Hello".into() },
            Line { at_ms: None, text: "World".into() },
            Line { at_ms: None, text: String::new() },
            Line { at_ms: None, text: "Goodbye".into() },
        ]);
        assert!(Lyrics::parse("   \n \n ").is_empty());
    }

    #[test]
    fn current_lookup() {
        let l = Lyrics::parse("[00:10.00]a\n[00:20.00]b\n[00:30.00]c");
        assert_eq!(l.current(0), None);            // before the first line
        assert_eq!(l.current(9_999), None);
        assert_eq!(l.current(10_000), Some(0));    // exactly on a line
        assert_eq!(l.current(19_999), Some(0));    // between lines
        assert_eq!(l.current(25_000), Some(1));
        assert_eq!(l.current(999_999), Some(2));   // after the last
        assert_eq!(Lyrics::parse("plain").current(5), None); // not synced
    }

    #[test]
    fn decode_encodings() {
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, b'H', b'i']), "Hi");
        let mut le = vec![0xFF, 0xFE];
        for u in "Hello".encode_utf16() { le.extend_from_slice(&u.to_le_bytes()); }
        assert_eq!(decode(&le), "Hello");
        let mut be = vec![0xFE, 0xFF];
        for u in "Hello".encode_utf16() { be.extend_from_slice(&u.to_be_bytes()); }
        assert_eq!(decode(&be), "Hello");
        assert_eq!(decode("plain utf-8".as_bytes()), "plain utf-8");
        // Latin-1 fallback: 0xE9 is "é" in Latin-1, invalid as lone UTF-8.
        assert_eq!(decode(b"caf\xE9"), "caf\u{e9}");
    }

    #[test]
    fn hostile_inputs_do_not_panic() {
        for input in [
            "[", "[::]", "[99999999999:00]", "[é", "<é", "", "[00:",
            "[offset:+]", "[offset:]", "[offset:999999999999999999999]",
            "[00:60.00]x", "<<>>", "\u{feff}[00:01.00]é", "[00:01.00]<0>",
            "[é:00]x", "<00:01.0", "[offset:é]",
        ] {
            let l = Lyrics::parse(input);
            let _ = l.to_text();
            let _ = l.current(1234);
            let _ = l.is_empty();
        }
    }

    #[test]
    fn round_trip_synced() {
        let original = "[00:10.00]First\n[00:12.34]Second\n[01:00.00]Third";
        let text = Lyrics::parse(original).to_text();
        let again = Lyrics::parse(&text);
        assert_eq!(again.lines, Lyrics::parse(original).lines);
        assert!(again.synced);
        // Instrumental breaks survive with empty text.
        let l = Lyrics::parse("[00:05.00]\n[00:10.00]Word");
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].text, "");
        assert_eq!(Lyrics::parse(&l.to_text()).lines, l.lines);
    }

    #[test]
    fn load_sidecar_prefers_lrc() {
        use std::time::UNIX_EPOCH;
        let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH)
            .unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("vela_lyrics_test_{}_{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("song.mp3");
        std::fs::write(&audio, b"fake audio").unwrap();

        // No sidecars yet.
        assert_eq!(sidecar_paths(&audio), vec![dir.join("song.lrc"), dir.join("song.txt")]);
        assert!(load_sidecar(&audio).is_none());

        // .txt is used when there is no .lrc.
        std::fs::write(dir.join("song.txt"), "plain words").unwrap();
        let l = load_sidecar(&audio).unwrap();
        assert!(!l.synced);
        assert_eq!(l.lines[0].text, "plain words");

        // .lrc wins over .txt.
        std::fs::write(dir.join("song.lrc"), "\u{feff}[00:01.00]Synced line").unwrap();
        let l = load_sidecar(&audio).unwrap();
        assert!(l.synced);
        assert_eq!(l.lines[0].text, "Synced line");

        // An empty sidecar is skipped in favour of the next one.
        std::fs::write(dir.join("song.lrc"), "\n   \n").unwrap();
        let l = load_sidecar(&audio).unwrap();
        assert!(!l.synced);
        assert_eq!(l.lines[0].text, "plain words");

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
//! Raw-byte scanning over opaque/non-UTF-8 slices (ARCH-0069: secrets inside files the engine
//! cannot rewrite, such as compiled programs or unknown binaries, are located by exact raw byte
//! interval rather than lossy-UTF-8 text offsets).

use super::on_put::{SCAN_WINDOW_BYTES, SCAN_WINDOW_OVERLAP_BYTES};
use super::{
    Found, PRIVATE_KEY_BLOCK, RECOVERY_PHRASE, RULES, SENSITIVE_ASSIGNMENT, assignment, key_len,
    recovery_phrase, token_byte,
};
use core_base::register::Name;
use std::collections::BTreeMap;

/// Segment breaks for raw-byte assignment scanning: text breaks plus NUL (the C/binary string
/// terminator in compiled programs).
const RAW_SEGMENT_BREAKS: [char; 10] = ['\0', '\n', '\r', ',', ';', '{', '}', '&', '[', ']'];

fn is_raw_segment_break_byte(byte: u8) -> bool {
    matches!(
        byte,
        b'\0' | b'\n' | b'\r' | b',' | b';' | b'{' | b'}' | b'&' | b'[' | b']'
    )
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let limit = haystack.len().checked_sub(needle.len())?;
    let first = needle[0];
    let mut i = 0;
    while i <= limit {
        let rel = haystack[i..=limit].iter().position(|&byte| byte == first)?;
        let at = i + rel;
        if &haystack[at..at + needle.len()] == needle {
            return Some(at);
        }
        i = at + 1;
    }
    None
}

fn is_base64_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'-' | b'_' | b'=')
}

fn is_armored_byte(byte: u8) -> bool {
    is_base64_byte(byte) || byte.is_ascii_whitespace() || matches!(byte, b':' | b'-' | b',')
}

/// Every closed PEM private key block in raw `bytes`, by exact raw byte offsets, in linear time.
///
/// Works directly on `&[u8]` (no UTF-8 lossy replacement) and never truncates blocks that cross a
/// window boundary.
pub(super) fn private_key_blocks_raw(bytes: &[u8]) -> Vec<Found> {
    const BEGIN: &[u8] = b"-----BEGIN ";
    const END: &[u8] = b"-----END ";
    const DASHES: &[u8] = b"-----";
    const NEED: &[u8] = b"PRIVATE KEY";

    let mut ends_by_label: BTreeMap<&[u8], Vec<usize>> = BTreeMap::new();
    let mut end_from = 0;
    while let Some(rel) = find_subslice(&bytes[end_from..], END) {
        let start = end_from + rel;
        let label_at = start + END.len();
        end_from = label_at;
        let Some(label_len) = find_subslice(&bytes[label_at..], DASHES) else {
            break;
        };
        let label = &bytes[label_at..label_at + label_len];
        if label.contains(&b'\n') || label.contains(&b'\r') || find_subslice(label, NEED).is_none()
        {
            continue;
        }
        ends_by_label.entry(label).or_default().push(start);
    }
    if ends_by_label.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut from = 0;
    let mut armored_end = 0;
    let mut next_base64 = 0;
    while let Some(rel) = find_subslice(&bytes[from..], BEGIN) {
        let start = from + rel;
        let label_at = start + BEGIN.len();
        from = label_at;
        let Some(label_len) = find_subslice(&bytes[label_at..], DASHES) else {
            break;
        };
        let label = &bytes[label_at..label_at + label_len];
        if label.contains(&b'\n') || label.contains(&b'\r') || find_subslice(label, NEED).is_none()
        {
            continue;
        }
        let body_at = label_at + label_len + DASHES.len();
        let Some(ends) = ends_by_label.get(label) else {
            continue;
        };
        let idx = ends.partition_point(|&end_start| end_start < body_at);
        let Some(&end_start) = ends.get(idx) else {
            continue;
        };
        if armored_end < body_at {
            armored_end = body_at;
            while armored_end < bytes.len() && is_armored_byte(bytes[armored_end]) {
                armored_end += 1;
            }
        }
        if next_base64 < body_at {
            next_base64 = body_at;
            while next_base64 < bytes.len() && !is_base64_byte(bytes[next_base64]) {
                next_base64 += 1;
            }
        }
        if end_start <= armored_end && next_base64 < end_start {
            let block_end = end_start + END.len() + label.len() + DASHES.len();
            from = block_end;
            out.push(Found {
                start,
                end: block_end,
                pattern: PRIVATE_KEY_BLOCK,
            });
        }
    }
    out
}

fn provider_spans_in_window(
    bytes: &[u8],
    win_start: usize,
    win_end: usize,
    extended_token: &mut (usize, usize),
    out: &mut Vec<Found>,
) {
    let win = &bytes[win_start..win_end];
    let mut i = 0;
    while i < win.len() {
        if !token_byte(win[i]) {
            i += 1;
            continue;
        }
        let token_start = i;
        let mut token_end = i;
        while token_end < win.len() && token_byte(win[token_end]) {
            token_end += 1;
        }
        let cut_left = token_start == 0 && win_start > 0 && token_byte(bytes[win_start - 1]);
        let full_token_end =
            if token_end == win.len() && win_end < bytes.len() && token_byte(bytes[win_end]) {
                if extended_token.0 <= win_end && win_end < extended_token.1 {
                    extended_token.1
                } else {
                    let mut end = win_end;
                    while end < bytes.len() && token_byte(bytes[end]) {
                        end += 1;
                    }
                    *extended_token = (win_end, end);
                    end
                }
            } else {
                win_start + token_end
            };
        let mut at = token_start;
        while at < token_end {
            let abs_at = win_start + at;
            let rest = &bytes[abs_at..full_token_end];
            let at_token_start = at == token_start && !cut_left;
            if let Some((pattern, len)) = RULES
                .iter()
                .find_map(|r| key_len(r, rest, at_token_start).map(|len| (r.pattern.clone(), len)))
            {
                out.push(Found {
                    start: abs_at,
                    end: abs_at + len,
                    pattern,
                });
            }
            at += 1;
        }
        i = token_end;
    }
}

/// If `bytes[start..]` starts with a valid UTF-8 character, its byte length (1..=4).
fn utf8_char_len_at(bytes: &[u8], start: usize) -> Option<usize> {
    let &first = bytes.get(start)?;
    let expected = match first {
        0x00..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let end = start.checked_add(expected)?;
    let slice = bytes.get(start..end)?;
    std::str::from_utf8(slice).ok().map(|_| expected)
}

/// Steps `pos` back by at most 3 bytes if it lands inside a valid multi-byte UTF-8 character.
fn align_utf8_start(bytes: &[u8], pos: usize) -> usize {
    if pos == 0 || pos >= bytes.len() || (bytes[pos] & 0xC0) != 0x80 {
        return pos;
    }
    for back in 1..=3.min(pos) {
        let start = pos - back;
        if let Some(len) = utf8_char_len_at(bytes, start)
            && start + len > pos
        {
            return start;
        }
    }
    pos
}

/// Steps `pos` forward by at most 3 bytes if it lands inside a valid multi-byte UTF-8 character.
fn align_utf8_end(bytes: &[u8], pos: usize) -> usize {
    if pos == 0 || pos >= bytes.len() || (bytes[pos] & 0xC0) != 0x80 {
        return pos;
    }
    for back in 1..=3.min(pos) {
        let start = pos - back;
        if let Some(len) = utf8_char_len_at(bytes, start)
            && start + len > pos
        {
            return start + len;
        }
    }
    pos
}

/// True when `pos` (aligned off the middle of any valid UTF-8 character) starts a raw assignment
/// segment: at offset 0, after a segment break, or after an invalid UTF-8 byte.
fn raw_segment_boundary_before(bytes: &[u8], pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let prev = bytes[pos - 1];
    if is_raw_segment_break_byte(prev) {
        return true;
    }
    if prev < 0x80 {
        return false;
    }
    for len in 2..=4.min(pos) {
        if utf8_char_len_at(bytes, pos - len) == Some(len) {
            return false;
        }
    }
    true
}

/// True when `pos` (aligned off the middle of any valid UTF-8 character) ends a raw assignment
/// segment: at EOF, at a segment break, or at an invalid UTF-8 byte.
fn raw_segment_boundary_after(bytes: &[u8], pos: usize) -> bool {
    if pos >= bytes.len() {
        return true;
    }
    let next = bytes[pos];
    if is_raw_segment_break_byte(next) {
        return true;
    }
    utf8_char_len_at(bytes, pos).is_none()
}

/// Extends a raw segment from `from` (aligned off the middle of any valid UTF-8 character) to the
/// next raw segment break, invalid UTF-8 byte, or EOF, caching monotonic runs across windows.
fn extend_raw_segment_end(bytes: &[u8], from: usize, extended_seg: &mut (usize, usize)) -> usize {
    if extended_seg.0 <= from && from < extended_seg.1 {
        return extended_seg.1;
    }
    let mut end = from;
    if let Some(chunk) = bytes[from..].utf8_chunks().next() {
        let valid = chunk.valid();
        match valid.find(RAW_SEGMENT_BREAKS) {
            Some(rel) => end += rel,
            None => end += valid.len(),
        }
    }
    *extended_seg = (from, end);
    end
}

fn assignment_spans_in_window(
    bytes: &[u8],
    win_start: usize,
    win_end: usize,
    extended_seg: &mut (usize, usize),
    out: &mut Vec<Found>,
) {
    let adj_start = align_utf8_start(bytes, win_start);
    let adj_end = align_utf8_end(bytes, win_end);
    let mut offset = adj_start;
    for chunk in bytes[adj_start..adj_end].utf8_chunks() {
        let valid = chunk.valid();
        if !valid.is_empty() {
            let base = valid.as_ptr() as usize;
            for seg in valid.split(RAW_SEGMENT_BREAKS) {
                let seg_abs_start = offset + (seg.as_ptr() as usize - base);
                let seg_abs_end = seg_abs_start + seg.len();
                if seg_abs_start == adj_end {
                    continue;
                }
                if seg_abs_start == adj_start
                    && adj_start > 0
                    && !raw_segment_boundary_before(bytes, adj_start)
                {
                    continue;
                }
                let full_end = if seg_abs_end == adj_end
                    && adj_end < bytes.len()
                    && !raw_segment_boundary_after(bytes, adj_end)
                {
                    extend_raw_segment_end(bytes, adj_end, extended_seg)
                } else {
                    seg_abs_end
                };
                let full_seg = std::str::from_utf8(&bytes[seg_abs_start..full_end])
                    .expect("raw assignment segment is valid UTF-8");
                if !assignment::is_secret_handle_segment(bytes, seg_abs_start, full_end)
                    && let Some((rel_start, rel_end)) =
                        assignment::assignment_span_in_segment(full_seg)
                {
                    out.push(Found {
                        start: seg_abs_start + rel_start,
                        end: seg_abs_start + rel_end,
                        pattern: SENSITIVE_ASSIGNMENT,
                    });
                }
            }
        }
        offset += valid.len() + chunk.invalid().len();
    }
}

/// Precedence order at equal `start`, matching [`super::find`]: private key blocks first, then
/// provider tokens, then sensitive assignments, then recovery phrases.
fn pattern_rank(pattern: &Name) -> u8 {
    if *pattern == PRIVATE_KEY_BLOCK {
        0
    } else if *pattern == SENSITIVE_ASSIGNMENT {
        2
    } else if *pattern == RECOVERY_PHRASE {
        3
    } else {
        1
    }
}

/// Every non-overlapping span of raw `bytes` that holds a secret by [`super::PATTERNS`], scanned
/// across windows of [`SCAN_WINDOW_BYTES`] sharing [`SCAN_WINDOW_OVERLAP_BYTES`], with exact raw
/// byte offsets and deduplicated matches.
pub(super) fn find_raw_spans(bytes: &[u8]) -> Vec<Found> {
    find_raw_spans_windowed(bytes, SCAN_WINDOW_BYTES, SCAN_WINDOW_OVERLAP_BYTES)
}

pub(super) fn find_raw_spans_windowed(
    bytes: &[u8],
    window_bytes: usize,
    overlap_bytes: usize,
) -> Vec<Found> {
    assert!(
        window_bytes > overlap_bytes,
        "scan window must advance past its overlap"
    );
    if bytes.is_empty() {
        return Vec::new();
    }
    let step = window_bytes - overlap_bytes;
    let mut all = private_key_blocks_raw(bytes);
    let mut extended_token = (0, 0);
    let mut extended_seg = (0, 0);
    let mut win_start = 0;
    loop {
        let win_end = bytes.len().min(win_start + window_bytes);
        provider_spans_in_window(bytes, win_start, win_end, &mut extended_token, &mut all);
        assignment_spans_in_window(bytes, win_start, win_end, &mut extended_seg, &mut all);
        if win_end == bytes.len() {
            break;
        }
        win_start += step;
    }
    all.extend(
        recovery_phrase::phrase_spans(bytes.iter().copied())
            .into_iter()
            .map(|(start, end)| Found {
                start,
                end,
                pattern: RECOVERY_PHRASE,
            }),
    );
    all.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| pattern_rank(&a.pattern).cmp(&pattern_rank(&b.pattern)))
            .then_with(|| b.end.cmp(&a.end))
    });
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        if out.last().is_some_and(|last| f.start < last.end) {
            continue;
        }
        out.push(f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keystore;
    use crate::broker::Placement;
    use crate::custody::{Handle, PutAsk, PutBy, SecretValue, put};
    use crate::scan::recovery_phrase::phrase_of;
    use crate::scan::{PATTERNS, find, find_bytes, find_bytes_with_handles, private_key_blocks};
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::scope::{Moment, Place};

    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, limit: usize) -> usize {
            (self.next_u64() % limit as u64) as usize
        }

        fn byte(&mut self) -> u8 {
            (self.next_u64() & 0xff) as u8
        }

        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            &items[self.below(items.len())]
        }
    }

    fn synth_aws(tag: char) -> String {
        format!("AKIA{}", format!("{tag}7B9").repeat(4))
    }

    fn synth_ghp(tag: char) -> String {
        format!("ghp_{}", format!("{tag}2xY").repeat(9))
    }

    fn synth_github_pat(tag: char) -> String {
        format!("github_pat_{}", format!("{tag}5mN9_").repeat(12))
    }

    fn synth_google(tag: char) -> String {
        format!("AIza{}", format!("{tag}1aB-").repeat(7))
    }

    fn synth_openai_proj(tag: char) -> String {
        format!("sk-proj-{}", format!("{tag}9zQ_").repeat(8))
    }

    fn synth_openai(tag: char) -> String {
        format!("sk-{}", format!("{tag}4kP").repeat(12))
    }

    fn synth_slack(tag: char) -> String {
        format!("xoxb-{}", format!("{tag}8rT-").repeat(6))
    }

    fn synth_stripe(tag: char) -> String {
        format!("sk_live_{}", format!("{tag}3wV").repeat(6))
    }

    fn synth_pem(label: &str, body_chunks: usize) -> String {
        let body = "MIIBVQIBADANBgkqhkiG9w0BAQEFAASCAT8wggE7\n".repeat(body_chunks.max(1));
        format!("-----{} {label}-----\n{body}-----END {label}-----", "BEGIN")
    }

    fn synth_assign_value(tag: char) -> String {
        format!("Sec{tag}8192{tag}val")
    }

    #[test]
    fn private_key_blocks_raw_matches_text_reader_on_random_inputs() {
        let pieces = [
            "-----".to_owned(),
            format!("-----{} ", "BEGIN"),
            "-----END ".to_owned(),
            "PRIVATE KEY".to_owned(),
            "RSA PRIVATE KEY".to_owned(),
            "X! PRIVATE KEY".to_owned(),
            "PUBLIC KEY".to_owned(),
            "\n".to_owned(),
            "\r".to_owned(),
            "   ".to_owned(),
            "AAAA+/==".to_owned(),
            "!".to_owned(),
            "é".to_owned(),
            "abc".to_owned(),
        ];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for case in 0..500 {
            let count = rng.below(28);
            let mut text = String::new();
            for _ in 0..count {
                text.push_str(rng.pick(&pieces));
            }
            assert_eq!(
                private_key_blocks_raw(text.as_bytes()),
                private_key_blocks(&text, false),
                "case {case}"
            );
        }
    }

    #[test]
    fn find_raw_spans_windowed_is_invariant_to_window_size_on_non_utf8_bytes() {
        let pieces = [
            vec![0xff],
            vec![0xfe, 0x80],
            vec![0xc3, 0x28],
            vec![0xe2, 0x80],
            vec![0x00],
            b"\n".to_vec(),
            b" ".to_vec(),
            b",".to_vec(),
            "é".as_bytes().to_vec(),
            "€".as_bytes().to_vec(),
            "😀".as_bytes().to_vec(),
            synth_aws('A').into_bytes(),
            synth_ghp('G').into_bytes(),
            synth_github_pat('P').into_bytes(),
            synth_google('K').into_bytes(),
            synth_openai_proj('O').into_bytes(),
            synth_openai('S').into_bytes(),
            synth_slack('L').into_bytes(),
            synth_stripe('R').into_bytes(),
            synth_pem("PRIVATE KEY", 2).into_bytes(),
            format!("api_key={}", synth_assign_value('Q')).into_bytes(),
            format!("password = Bearer {}", synth_assign_value('W')).into_bytes(),
            format!("api_key={}", synth_ghp('H')).into_bytes(),
            format!("notakey_sk-proj-{}", "a".repeat(36)).into_bytes(),
            format!("épassword={}", synth_assign_value('Z')).into_bytes(),
            format!("-----{} RSA PRIVATE KEY-----\nAAAA", "BEGIN").into_bytes(),
            phrase_of(&[0; 16]).into_bytes(),
        ];
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        for case in 0..500 {
            let count = rng.below(24);
            let mut bytes = Vec::new();
            for _ in 0..count {
                if rng.below(10) == 0 {
                    let len = 1 + rng.below(12);
                    for _ in 0..len {
                        bytes.push(rng.byte());
                    }
                } else {
                    bytes.extend_from_slice(rng.pick(&pieces));
                }
            }
            let whole = find_raw_spans_windowed(&bytes, bytes.len().max(1), 0);
            for (win, overlap) in [(64, 16), (97, 19), (128, 32)] {
                let windowed = find_raw_spans_windowed(&bytes, win, overlap);
                assert_eq!(windowed, whole, "case {case}, window=({win}, {overlap})");
            }
            for pair in whole.windows(2) {
                assert!(
                    pair[0].end <= pair[1].start,
                    "case {case}: spans must be ordered and non-overlapping"
                );
            }
            for found in &whole {
                assert!(
                    found.start < found.end && found.end <= bytes.len(),
                    "case {case}: invalid span bounds"
                );
                assert!(PATTERNS.iter().any(|p| p.name == found.pattern));
            }
        }
    }

    #[test]
    fn find_bytes_agrees_with_find_on_valid_utf8_without_nul() {
        let pieces = [
            " ".to_owned(),
            "\n".to_owned(),
            ",".to_owned(),
            ";".to_owned(),
            "é".to_owned(),
            "€".to_owned(),
            "😀".to_owned(),
            "plain prose here".to_owned(),
            synth_aws('A'),
            synth_ghp('G'),
            synth_github_pat('P'),
            synth_google('K'),
            synth_openai_proj('O'),
            synth_openai('S'),
            synth_slack('L'),
            synth_stripe('R'),
            synth_pem("EC PRIVATE KEY", 2),
            format!("api_key={}", synth_assign_value('Q')),
            format!("password: \"{}\"", synth_assign_value('W')),
            format!("api_key={}", synth_aws('M')),
            format!("notakey_sk-proj-{}", "a".repeat(36)),
            format!("épassword={}", synth_assign_value('Z')),
            phrase_of(&[0; 16]),
        ];
        let mut rng = Rng(0xd1b5_4a32_d192_ed03);
        for case in 0..500 {
            let count = rng.below(20);
            let mut text = String::new();
            for _ in 0..count {
                text.push_str(rng.pick(&pieces));
            }
            assert_eq!(find_bytes(text.as_bytes()), find(&text), "case {case}");
        }
    }

    #[test]
    fn find_bytes_with_handles_matches_known_secret_of_without_mutating_keystore() {
        let mut ks = Keystore::in_memory();
        let known = synth_aws('K');
        let unknown = synth_openai('U');
        let place = Place::whole_world(Id::of(Purpose::new("test.raw.prop"), &[b"world"]));
        let ask = PutAsk {
            place,
            bindings: Vec::new(),
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(Id::of(Purpose::new("test.raw.prop"), &[b"owner"])),
            now: Moment(1),
        };
        let kept = put(&mut ks, SecretValue::from_text(&known), ask).unwrap();
        let mut rng = Rng(0x94d0_49bb_1331_11eb);

        for case in 0..500 {
            let flip_order = rng.below(2) == 1;
            let mut bytes = Vec::new();
            for _ in 0..rng.below(32) {
                bytes.push(rng.byte());
            }
            bytes.extend_from_slice(&[0xff, 0x00]);
            let (first, second) = if flip_order {
                (&unknown, &known)
            } else {
                (&known, &unknown)
            };
            let first_start = bytes.len();
            bytes.extend_from_slice(first.as_bytes());
            let first_end = bytes.len();
            bytes.extend_from_slice(&[0xfe, 0x80]);
            for _ in 0..(1 + rng.below(32)) {
                bytes.push(rng.byte());
            }
            bytes.extend_from_slice(&[0xc3, 0x28]);
            let second_start = bytes.len();
            bytes.extend_from_slice(second.as_bytes());
            let second_end = bytes.len();
            bytes.extend_from_slice(&[0xff]);
            for _ in 0..rng.below(32) {
                bytes.push(rng.byte());
            }

            let located = find_bytes_with_handles(&ks, &bytes);
            for item in &located {
                assert!(
                    item.start < item.end && item.end <= bytes.len(),
                    "case {case}"
                );
                assert_eq!(item.range(), item.start..item.end, "case {case}");
                assert_eq!(
                    item.handle,
                    ks.known_secret_of(&bytes[item.start..item.end]).map(Handle),
                    "case {case}"
                );
                let dbg = format!("{item:?}");
                assert!(
                    !dbg.contains(&known) && !dbg.contains(&unknown),
                    "case {case}"
                );
            }
            let known_span = if flip_order {
                second_start..second_end
            } else {
                first_start..first_end
            };
            let unknown_span = if flip_order {
                first_start..first_end
            } else {
                second_start..second_end
            };
            let known_hit = located.iter().find(|item| item.range() == known_span);
            let unknown_hit = located.iter().find(|item| item.range() == unknown_span);
            assert_eq!(
                known_hit.and_then(|item| item.handle),
                Some(kept.handle),
                "case {case}"
            );
            assert_eq!(
                unknown_hit.and_then(|item| item.handle),
                None,
                "case {case}"
            );
            assert!(
                ks.known_secret_of(unknown.as_bytes()).is_none(),
                "case {case}"
            );
        }
    }

    #[test]
    fn scan_raw_and_session_evidence_catch_urlsafe_b64_query_breaks_and_invalid_utf8() {
        use crate::session_evidence::locate_spans;

        // 1. URL-safe base64 (`-`, `_`) inside PEM private key blocks.
        let urlsafe_pem = format!(
            "-----{} RSA PRIVATE KEY-----\nMIIBVQ-IBAD_ANBgkqhkiG9w0BAQEFAASCAT8wggE7==\n-----END RSA PRIVATE KEY-----",
            "BEGIN"
        );
        let pem_hits = find_bytes(urlsafe_pem.as_bytes());
        assert_eq!(pem_hits.len(), 1, "URL-safe base64 PEM block must be found");
        assert_eq!(pem_hits[0].pattern, PRIVATE_KEY_BLOCK);
        assert_eq!((pem_hits[0].start, pem_hits[0].end), (0, urlsafe_pem.len()));

        // Legitimate control: URL-safe base64 PUBLIC KEY block is not a private key.
        let public_pem = format!(
            "-----{} PUBLIC KEY-----\nMIIBVQ-IBAD_ANBgkqhkiG9w0==\n-----END PUBLIC KEY-----",
            "BEGIN"
        );
        assert!(
            find_bytes(public_pem.as_bytes()).is_empty(),
            "public key PEM must not match"
        );

        // 2. Expanded segment breaks (`&`, `[`, `]`) in both text and raw-byte assignment scans.
        let val = synth_assign_value('Q');
        for sample in [
            format!("page=1&api_key={val}&sort=asc"),
            format!("[token={val}]"),
            format!(r#"["password={val}"]"#),
            format!("[secret:{val}]"),
        ] {
            let text_hits = find(&sample);
            assert_eq!(
                text_hits.len(),
                1,
                "text scan must catch secret in {sample}"
            );
            assert_eq!(text_hits[0].pattern, SENSITIVE_ASSIGNMENT);
            assert_eq!(&sample[text_hits[0].start..text_hits[0].end], val);

            let raw_hits = find_bytes(sample.as_bytes());
            assert_eq!(raw_hits.len(), 1, "raw scan must catch secret in {sample}");
            assert_eq!(raw_hits[0].pattern, SENSITIVE_ASSIGNMENT);
            assert_eq!(&sample[raw_hits[0].start..raw_hits[0].end], val);
        }

        // Legitimate controls: secret handle `[secret:<12 hex>]` and placeholder query values.
        let handle_text = format!(
            "password: [secret:{}]",
            "ab".repeat(2) + &"12".repeat(3) + "ab"
        );
        for clean in [
            handle_text.as_str(),
            "page=1&token=example-token-1234&sort=asc",
            "[note=hello-world-42]",
        ] {
            assert!(find(clean).is_empty(), "clean text must not match: {clean}");
            assert!(
                find_bytes(clean.as_bytes()).is_empty(),
                "clean raw bytes must not match: {clean}"
            );
        }

        // 3. Invalid UTF-8 in `session_evidence::locate_spans` invokes `find_bytes(raw)` so
        // secrets straddling or accompanied by invalid UTF-8 are caught.
        let phrase = phrase_of(&[0x42; 16]);
        let mut straddled_phrase = Vec::new();
        for (idx, word) in phrase.split_whitespace().enumerate() {
            if idx > 0 {
                straddled_phrase.push(0xff);
            }
            straddled_phrase.extend_from_slice(word.as_bytes());
        }
        let phrase_spans = locate_spans(&straddled_phrase);
        assert_eq!(
            phrase_spans.len(),
            1,
            "recovery phrase separated by invalid UTF-8 bytes must be caught"
        );
        assert_eq!(
            (phrase_spans[0].start, phrase_spans[0].end),
            (0, straddled_phrase.len())
        );

        let mut pem_with_invalid = Vec::new();
        pem_with_invalid.push(0xff);
        pem_with_invalid.extend_from_slice(urlsafe_pem.as_bytes());
        pem_with_invalid.push(0xfe);
        let pem_spans = locate_spans(&pem_with_invalid);
        assert_eq!(
            pem_spans.len(),
            1,
            "URL-safe base64 PEM alongside invalid UTF-8 must be caught"
        );
        assert_eq!(
            (pem_spans[0].start, pem_spans[0].end),
            (1, 1 + urlsafe_pem.len())
        );

        let mut nul_assign_with_invalid = b"bin\x00api_key=".to_vec();
        let val_start = nul_assign_with_invalid.len();
        nul_assign_with_invalid.extend_from_slice(val.as_bytes());
        let val_end = nul_assign_with_invalid.len();
        nul_assign_with_invalid.push(0xff);
        let assign_spans = locate_spans(&nul_assign_with_invalid);
        assert_eq!(
            assign_spans.len(),
            1,
            "NUL-delimited assignment alongside invalid UTF-8 must be caught"
        );
        assert_eq!(
            (assign_spans[0].start, assign_spans[0].end),
            (val_start, val_end)
        );

        // Legitimate control: non-UTF-8 binary payload without secrets yields no spans.
        assert!(
            locate_spans(b"plain\xffbinary\xfeheader\x00payload=ok").is_empty(),
            "clean non-UTF-8 payload must produce no secret spans"
        );
    }
}

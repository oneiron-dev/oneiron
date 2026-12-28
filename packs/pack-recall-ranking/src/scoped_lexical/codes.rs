//! Scanners for ASCII identifiers. Codes fold case and separators; required keys are literal.

use std::collections::BTreeSet;

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn starts(text: &str) -> impl Iterator<Item = &str> {
    let mut inside = false;
    text.char_indices().filter_map(move |(at, c)| {
        let first = !inside && word(c);
        inside = word(c);
        first.then_some(&text[at..])
    })
}

fn prefix(text: &str, accept: impl Fn(char) -> bool) -> &str {
    &text[..text.find(|c| !accept(c)).unwrap_or(text.len())]
}

fn letters(text: &str) -> &str {
    prefix(text, |c| c.is_ascii_alphabetic())
}

fn digits(text: &str) -> &str {
    prefix(text, |c| c.is_ascii_digit())
}

fn code(text: &str) -> Option<&str> {
    let family = letters(text);
    if family.is_empty() {
        return None;
    }
    let tail = &text[family.len()..];
    if let Some(rest) = tail.strip_prefix(['-', '_']) {
        let number = digits(rest);
        let suffix = &rest[number.len()..];
        let end = number.len() + usize::from(suffix.starts_with(|c: char| c.is_ascii_alphabetic()));
        if number.is_empty() || rest[end..].starts_with(word) {
            return None;
        }
        return Some(&text[..family.len() + 1 + end]);
    }
    let number = digits(tail);
    if number.is_empty() {
        return None;
    }
    let rest = &tail[number.len()..];
    let joined = &rest[letters(rest).len()..];
    if let Some(last) = joined.strip_prefix(['-', '_']) {
        let part = prefix(last, word);
        if !part.is_empty() {
            return Some(&text[..text.len() - last.len() + part.len()]);
        }
    }
    (!rest.starts_with(word)).then_some(&text[..family.len() + number.len()])
}

fn scan(mut text: &str, parse: fn(&str) -> Option<&str>) -> impl Iterator<Item = (usize, &str)> {
    let len = text.len();
    std::iter::from_fn(move || {
        let (suffix, hit) = starts(text).find_map(|s| parse(s).map(|hit| (s, hit)))?;
        text = &suffix[hit.len()..];
        Some((len - suffix.len(), hit))
    })
}

fn scanned_codes(text: &str) -> impl Iterator<Item = (usize, String, usize)> {
    scan(text, code).map(|(from, id)| {
        let normalized = id.to_ascii_lowercase().replace('_', "-");
        (from, normalized, from + id.len())
    })
}

pub(super) fn code_spans(text: &str) -> Vec<(usize, String, usize)> {
    scanned_codes(text).collect()
}

pub(super) fn codes(text: &str) -> BTreeSet<String> {
    scanned_codes(text).map(|(_, id, _)| id).collect()
}

/// Read only a repeated family or a bare right endpoint. A different family never supplies digits.
fn range(text: &str) -> Option<(&str, &str, &str)> {
    let family = letters(text);
    let first = text[family.len()..].strip_prefix('-')?;
    let a = digits(first);
    if family.is_empty() || a.is_empty() {
        return None;
    }
    let rest = first[a.len()..].trim_start();
    let after = ["to", "through", "-", "–", "—", "...", ".."]
        .into_iter()
        .find_map(|separator| rest.strip_prefix(separator))?
        .trim_start();
    let last = after
        .strip_prefix(family)
        .and_then(|s| s.strip_prefix('-'))
        .unwrap_or(after);
    let b = digits(last);
    (!b.is_empty() && !last[b.len()..].starts_with(word)).then_some((family, a, b))
}

/// Increment in decimal to preserve padding without limiting IDs to machine integers.
fn advance(number: &mut String) {
    let keep = number.trim_end_matches('9').len();
    let zeros = number.len() - keep;
    number.truncate(keep);
    let digit = number.pop().unwrap_or('0');
    number.push(char::from(digit as u8 + 1));
    number.extend(std::iter::repeat_n('0', zeros));
}

pub(super) fn referenced_codes(text: &str, max: usize) -> BTreeSet<String> {
    let mut found = codes(text);
    let lower = text.to_ascii_lowercase();
    for (family, left, right) in starts(&lower).filter_map(range) {
        let right = right.trim_start_matches('0');
        let mut next = left.to_owned();
        let mut range = Vec::new();
        for _ in 0..max {
            advance(&mut next);
            range.push(format!("{family}-{next}"));
            if next.trim_start_matches('0') == right {
                found.extend(range);
                break;
            }
        }
    }
    found
}

fn upper(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit()
}

fn required(text: &str) -> Option<&str> {
    let first = prefix(text, word);
    if let Some(hex) = first.strip_prefix("oir11_") {
        return (hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .then_some(first);
    }
    if first.len() < 2 || !first.chars().all(upper) {
        return None;
    }
    let mut end = first.len();
    let mut parts = 1;
    while let Some(rest) = text[end..].strip_prefix('-') {
        let part = prefix(rest, word);
        if part.is_empty() || !part.chars().all(upper) {
            break;
        }
        end += 1 + part.len();
        parts += 1;
    }
    if parts >= 3 {
        return Some(&text[..end]);
    }
    let last = text[first.len()..end].strip_prefix('-')?;
    (first.len() >= 4
        && first.as_bytes()[0].is_ascii_uppercase()
        && first[1..].bytes().all(|b| b.is_ascii_digit())
        && last.len() >= 3
        && last.bytes().all(|b| b.is_ascii_uppercase()))
    .then_some(&text[..end])
}

pub(super) fn required_keys(text: &str) -> Vec<&str> {
    scan(text, required).map(|(_, key)| key).collect()
}

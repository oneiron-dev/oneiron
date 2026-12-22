//! A copy of a stored session with its secrets taken out: what `oneiron session-messages` may
//! print.
//!
//! The scan is the one every write passes ([`find`]), run over decoded text: each string of the
//! copy by itself, the chunks of one text joined, a payload's string behind its field's name, and
//! each of these once more with the JSON escapes in it undone. What the scan names once is a known
//! secret of this export, and a known secret is replaced by [`REDACTED`] wherever the copy holds
//! it. The caller hands in a copy; nothing here reads or writes the store.

use core_secret::scan::find;
use serde_json::Value;
use std::collections::BTreeSet;
use std::ops::Range;

/// What stands where a secret stood.
pub const REDACTED: &str = "[redacted]";

/// The labels that say whose text an array's item holds: neighbours that agree in all of them are
/// chunks of one text.
const VOICE: [&str; 3] = ["role", "kind", "type"];

/// The secrets one export knows so far.
#[derive(Default)]
pub struct Redactor {
    known: BTreeSet<String>,
}

/// One JSON text the scan was run over last: it names nothing in any string of it. Only
/// [`Redactor::finish`] makes one, so a command that prints nothing else cannot print past the
/// check.
pub struct Clean(String);

impl std::fmt::Display for Clean {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Redactor {
    /// Takes every secret out of `copy`: each one the scan names in it, and each one known before.
    pub fn redact(&mut self, copy: &mut Value) {
        let mut strings = Strings::default();
        strings.gather(copy);
        for (name, _) in &strings.names {
            self.learn(name);
        }
        // A secret taken out can bare another beside it, so what changed is read again.
        let mut unread = vec![true; strings.each.len()];
        while unread.contains(&true) {
            self.learn_from(&strings, &unread);
            unread = self.hide(&mut strings);
        }
        self.rename(copy);
    }

    /// The final check: the finished history, read again as a whole and written as one JSON text.
    /// A structured result is a text by now, and what the scan names in that text goes too.
    pub fn finish(mut self, mut history: Value) -> Clean {
        self.redact(&mut history);
        Clean(history.to_string())
    }

    /// Learns each secret the scan names in `text`, as it stands and with its escapes undone.
    fn learn(&mut self, text: &str) {
        let plain = unescaped(text).map(|(plain, _)| plain);
        for text in [Some(text), plain.as_deref()].into_iter().flatten() {
            let secrets = find(text).into_iter().map(|at| &text[at.start..at.end]);
            // The mark is no secret, whatever a later pattern says of its letters.
            let secrets = secrets.filter(|secret| !REDACTED.contains(secret));
            self.known.extend(secrets.map(str::to_owned));
        }
    }

    /// Learns from every reading that holds a string marked in `unread`.
    fn learn_from(&mut self, strings: &Strings<'_>, unread: &[bool]) {
        for (text, _) in strings
            .each
            .iter()
            .zip(unread)
            .filter(|(_, unread)| **unread)
        {
            self.learn(text);
        }
        for (run, between) in &strings.runs {
            if run.iter().any(|&at| unread[at]) {
                self.learn(&strings.joined(run, between));
            }
        }
        for (name, at) in &strings.names {
            // A credential's name speaks for the first words after it and no further.
            if let Some(at) = at.filter(|&at| unread[at]) {
                let value = strings.each[at].lines().next().unwrap_or_default();
                self.learn(&format!("{name}:{value}"));
            }
        }
    }

    /// Replaces each known secret in the strings; which of them that changed.
    fn hide(&self, strings: &mut Strings<'_>) -> Vec<bool> {
        let mut spans: Vec<_> = strings.each.iter().map(|text| self.spans(text)).collect();
        for (run, between) in &strings.runs {
            for span in self.spans(&strings.joined(run, between)) {
                let mut start = 0;
                for &at in run {
                    let end = start + strings.each[at].len();
                    let (from, to) = (span.start.max(start), span.end.min(end));
                    if from < to {
                        spans[at].push(from - start..to - start);
                    }
                    start = end + between.len();
                }
            }
        }
        let changed = spans.iter().map(|spans| !spans.is_empty()).collect();
        for (text, spans) in strings.each.iter_mut().zip(spans) {
            if !spans.is_empty() {
                **text = replaced(text, spans);
            }
        }
        changed
    }

    /// Replaces each known secret in the names of fields; two names stay two.
    fn rename(&self, value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(|item| self.rename(item)),
            Value::Object(fields) => {
                fields.values_mut().for_each(|field| self.rename(field));
                if fields.keys().any(|name| !self.spans(name).is_empty()) {
                    for (name, field) in std::mem::take(fields) {
                        let shown = replaced(&name, self.spans(&name));
                        let shown = distinct(shown, |name| fields.contains_key(name));
                        fields.insert(shown, field);
                    }
                }
            }
            _ => {}
        }
    }

    /// Where `text` holds a known secret, as it stands or behind escapes. An escape is covered
    /// whole or not at all, so a text that is itself JSON stays JSON.
    fn spans(&self, text: &str) -> Vec<Range<usize>> {
        if self.known.is_empty() {
            return Vec::new();
        }
        let Some((plain, from)) = unescaped(text) else {
            return self.places(text).collect();
        };
        let whole = |span: Range<usize>| {
            let start = from.partition_point(|&at| at <= span.start) - 1;
            let end = from.partition_point(|&at| at < span.end);
            from[start]..from[end]
        };
        let behind = self
            .places(&plain)
            .map(|span| from[span.start]..from[span.end]);
        self.places(text).map(whole).chain(behind).collect()
    }

    fn places<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let known = self.known.iter();
        known
            .flat_map(|secret| text.match_indices(secret.as_str()))
            .map(|(at, secret)| at..at + secret.len())
    }
}

/// `name`, or the first of `name-2`, `name-3` and on that is not taken.
pub fn distinct(name: String, taken: impl Fn(&str) -> bool) -> String {
    let mut shown = name.clone();
    let mut count = 1_u64;
    while taken(&shown) {
        count += 1;
        shown = format!("{name}-{count}");
    }
    shown
}

/// The strings of a JSON value and the ways a reader takes them.
#[derive(Default)]
struct Strings<'a> {
    each: Vec<&'a mut String>,
    /// Strings read as one text, by their places in `each`, and what stands between them.
    runs: Vec<(Vec<usize>, &'static str)>,
    /// The names of fields, each with the place in `each` of a string under it.
    names: Vec<(&'a str, Option<usize>)>,
}

impl<'a> Strings<'a> {
    /// Takes in the strings of `value`; the place of the one it speaks through: itself, or its
    /// `text`.
    fn gather(&mut self, value: &'a mut Value) -> Option<usize> {
        match value {
            Value::String(text) => {
                self.each.push(text);
                Some(self.each.len() - 1)
            }
            Value::Array(items) => {
                let list = items.iter().all(Value::is_string);
                let (mut run, mut voice) = (Vec::new(), None);
                for item in items {
                    let label = |name| item.get(name).and_then(Value::as_str).map(str::to_owned);
                    let speaks = Some(VOICE.map(label));
                    let said = self.gather(item);
                    if said.is_none() || voice != speaks {
                        self.run(std::mem::take(&mut run), list);
                    }
                    run.extend(said);
                    voice = speaks;
                }
                self.run(run, list);
                None
            }
            Value::Object(fields) => {
                let mut spoken = None;
                for (name, field) in fields.iter_mut() {
                    let string = field.is_string();
                    let at = self.gather(field).filter(|_| string);
                    self.names.push((name, at));
                    if name == "text" {
                        spoken = at;
                    }
                }
                spoken
            }
            _ => None,
        }
    }

    /// Notes strings that follow each other: chunks of one text, and in a plain list words too.
    fn run(&mut self, run: Vec<usize>, list: bool) {
        if run.len() > 1 {
            if list {
                self.runs.push((run.clone(), " "));
            }
            self.runs.push((run, ""));
        }
    }

    fn joined(&self, run: &[usize], between: &str) -> String {
        let texts: Vec<&str> = run.iter().map(|&at| self.each[at].as_str()).collect();
        texts.join(between)
    }
}

/// `text` with each of the `spans` replaced by the mark; spans that overlap are one.
fn replaced(text: &str, mut spans: Vec<Range<usize>>) -> String {
    spans.sort_by_key(|span| (span.start, span.end));
    let mut out = String::with_capacity(text.len());
    let mut read = 0;
    for span in spans {
        if span.start >= read {
            out.push_str(&text[read..span.start]);
            out.push_str(REDACTED);
        }
        read = read.max(span.end);
    }
    out.push_str(&text[read..]);
    out
}

/// `text` with its JSON escapes undone, however many times it was escaped, and where each byte of
/// that came from (with the end of `text` last). `None` when it holds no escape.
fn unescaped(text: &str) -> Option<(String, Vec<usize>)> {
    if !text.contains('\\') {
        return None;
    }
    let (mut plain, mut from) = (String::with_capacity(text.len()), Vec::new());
    let mut read = 0;
    while let Some(ahead) = text[read..].find('\\') {
        let escape = read + ahead;
        plain.push_str(&text[read..escape]);
        from.extend(read..escape);
        let (character, end) = undone(text, escape);
        plain.push(character);
        from.resize(plain.len(), escape);
        read = end;
    }
    plain.push_str(&text[read..]);
    from.extend(read..=text.len());
    // An escape is longer than what it stands for: the same length is the same text.
    (plain.len() < text.len()).then_some((plain, from))
}

/// The character that the escape at `at` stands for, and where the escape ends.
fn undone(text: &str, at: usize) -> (char, usize) {
    let letters = text[at..].trim_start_matches('\\');
    let letter = text.len() - letters.len();
    let character = match letters.as_bytes().first() {
        Some(b'n') => '\n',
        Some(b'r') => '\r',
        Some(b't') => '\t',
        Some(b'b') => '\u{8}',
        Some(b'f') => '\u{c}',
        Some(b'"') => '"',
        Some(b'/') => '/',
        Some(b'u') => {
            let code = letters
                .get(1..5)
                .and_then(|code| u32::from_str_radix(code, 16).ok());
            return match code {
                // Half of a pair stands for no character by itself.
                Some(code) => (char::from_u32(code).unwrap_or('\u{fffd}'), letter + 5),
                None => ('\\', letter),
            };
        }
        _ => return ('\\', letter),
    };
    (character, letter + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::collection::{btree_map, vec};
    use proptest::prelude::*;
    use serde_json::json;

    /// A key of a provider's shape. Every secret here is made when the test runs, so the source
    /// holds none: none is or was anyone's.
    fn key(letters: &str) -> String {
        format!("sk-{}", letters.repeat(48 / letters.len()))
    }

    /// A private key block with a line ending of the test's choice.
    fn block(line: &str) -> String {
        let label = ["PRIVATE", "KEY"].join(" ");
        let body = "MIIEvAbc09+/".repeat(5);
        format!("-----BEGIN {label}-----{line}{body}{line}{body}{line}-----END {label}-----")
    }

    fn shown(history: Value) -> Value {
        let text = Redactor::default().finish(history).to_string();
        serde_json::from_str(&text).expect("the checked text is JSON")
    }

    /// Every string of `value`, the names of its fields too.
    fn strings(value: &Value) -> Vec<&str> {
        match value {
            Value::String(text) => vec![text],
            Value::Array(items) => items.iter().flat_map(strings).collect(),
            Value::Object(fields) => {
                let name = |(name, field)| [vec![String::as_str(name)], strings(field)].concat();
                fields.iter().flat_map(name).collect()
            }
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_secret_is_replaced_and_what_stands_beside_it_stays() {
        let key = key("Ab37");
        let said =
            json!({"text": format!("Use {key}, then rest."), "also": ["plain", 7, null, true]});
        let kept = json!({"text": "Use [redacted], then rest.", "also": ["plain", 7, null, true]});
        assert_eq!(shown(said), kept);
        assert_eq!(shown(kept.clone()), kept, "a second run changes nothing");
    }

    #[test]
    fn a_secret_that_another_one_hid_is_replaced_too() {
        // Glued to a key before it, small letters after `sk-` read as part of a word; once that
        // key is out they stand at the start of a token, and there the scan names them.
        let glued = format!("AKIA{}{}", "AB12".repeat(4), key("abcdef"));
        assert_eq!(find(&glued).len(), 1, "the scan names the first alone");
        assert_eq!(shown(json!([glued])), json!([REDACTED.repeat(2)]));
    }

    #[test]
    fn a_secret_known_by_its_fields_name_is_replaced_wherever_it_stands() {
        let word = "hunter".repeat(2) + "42";
        let said = json!([
            {"env": {"DB_PASSWORD": word, "user": "ann"}},
            {"output": format!("ann signed in with {word}!")},
        ]);
        let kept = json!([
            {"env": {"DB_PASSWORD": REDACTED, "user": "ann"}},
            {"output": "ann signed in with [redacted]!"},
        ]);
        assert_eq!(shown(said), kept);
    }

    #[test]
    fn a_secret_cut_across_chunks_is_replaced_in_each_of_them() {
        let key = key("Ab37");
        let part = |role: &str, text: &str| json!({"role": role, "kind": "text", "text": text});
        for cut in 1..key.len() {
            let (head, tail) = key.split_at(cut);
            let (first, second) = (format!("Use {head}"), format!("{tail} and rest"));
            let said = json!([part("assistant", &first), part("assistant", &second)]);
            let first = part("assistant", "Use [redacted]");
            assert_eq!(
                shown(said),
                json!([first, part("assistant", "[redacted] and rest")])
            );
        }
        // What two speakers say one after the other is not one text.
        let said = json!([
            part("user", "password="),
            part("assistant", "abcd1234 is the ticket")
        ]);
        assert_eq!(shown(said.clone()), said);
    }

    #[test]
    fn a_secret_behind_json_escapes_is_replaced_and_the_text_stays_json() {
        let mut inner = json!({"file": "a\\b\n\"c\"", "private_key": block("\n"), "id": 7});
        for level in 1..4 {
            let text = inner.to_string();
            let left = shown(json!({"output": text}));
            let mut left = left["output"].as_str().expect("a string").to_owned();
            for _ in 1..level {
                left = serde_json::from_str(&left).expect("each level is still JSON");
            }
            let left: Value = serde_json::from_str(&left).expect("the payload is still JSON");
            assert_eq!(
                left,
                json!({"file": "a\\b\n\"c\"", "private_key": REDACTED, "id": 7})
            );
            inner = Value::String(text);
        }
        // A quoted value in a line of shell, inside JSON: the escape before its last quote goes
        // with it, or the text would no longer be JSON.
        let word = "abcd".to_owned() + "1234";
        let text = json!({"code": 0, "out": format!("ok, TOKEN=\"{word}\"")}).to_string();
        let left = shown(json!([text]));
        let left: Value = serde_json::from_str(left[0].as_str().expect("a string")).expect("JSON");
        assert_eq!(
            (&left["code"], &left["out"]),
            (&json!(0), &json!("ok, TOKEN=[redacted]"))
        );
    }

    #[test]
    fn a_recovery_phrase_in_a_list_of_words_is_replaced_word_by_word() {
        // The public test phrase of BIP39 (entropy all zero).
        let mut words = vec!["abandon"; 11];
        words.push("about");
        let list = json!({"words": words, "after": ["abandon", "about"]});
        let kept = json!({"words": vec![REDACTED; 12], "after": ["abandon", "about"]});
        assert_eq!(shown(list), kept);
        words.pop();
        let list = json!({ "words": words });
        assert_eq!(shown(list.clone()), list, "eleven words are a list");
    }

    #[test]
    fn fields_named_by_secrets_stay_apart() {
        let said = json!({key("Ab37"): 1, key("Cd46"): 2, "plain": 3});
        assert_eq!(
            shown(said),
            json!({REDACTED: 1, "[redacted]-2": 2, "plain": 3})
        );
    }

    /// A payload of any shape, with the names and signs the scan looks for among its words.
    fn payload() -> impl Strategy<Value = Value> {
        let word = prop_oneof![
            Just("password".to_owned()),
            Just("api_key=".to_owned()),
            Just("token: ".to_owned()),
            Just("abcd".to_owned() + "1234"),
            Just(key("Ab37")),
            Just(key("Ab37")[..20].to_owned()),
            Just(key("Ab37")[20..].to_owned()),
            Just(block("\n")),
            Just(block("\\n")),
            Just(REDACTED.to_owned()),
            "[a-z0-9 =:,\\\\\"\n\u{e9}]{0,6}",
        ];
        let text = vec(word, 0..4).prop_map(|words| words.concat());
        let name = prop_oneof![
            Just("text".to_owned()),
            Just("kind".to_owned()),
            Just("password".to_owned()),
            "[a-c]{1,2}",
        ];
        let leaf = prop_oneof![
            text.prop_map(Value::String),
            any::<i32>().prop_map(Value::from)
        ];
        leaf.prop_recursive(4, 24, 4, move |inner| {
            prop_oneof![
                vec(inner.clone(), 0..4).prop_map(Value::Array),
                btree_map(name.clone(), inner.clone(), 0..4)
                    .prop_map(|fields| Value::Object(fields.into_iter().collect())),
                inner.prop_map(|inner| Value::String(inner.to_string())),
            ]
        })
    }

    proptest! {
        /// The law of this module: in what [`Redactor::finish`] lets out, the scan names nothing,
        /// and what the scan names nothing in goes out as it came.
        #[test]
        fn the_scan_names_nothing_in_a_checked_text(history in payload()) {
            let mut redactor = Redactor::default();
            let mut copy = history.clone();
            redactor.redact(&mut copy);
            if redactor.known.is_empty() {
                prop_assert_eq!(&copy, &history);
            }
            let known = redactor.known.clone();
            let left: Value = serde_json::from_str(&redactor.finish(copy).to_string())?;
            for text in strings(&left) {
                prop_assert!(find(text).is_empty(), "{text}");
                prop_assert!(known.iter().all(|secret| !text.contains(secret)), "{text}");
            }
        }

        /// The words on either side of a secret stay, however it is escaped and cut.
        #[test]
        fn the_words_beside_a_secret_stay(
            before in "[a-z \n\"]{0,20}",
            after in "[a-z \n\"]{0,20}",
            levels in 0..4,
            cut in any::<prop::sample::Index>(),
        ) {
            let before = format!("{before} ");
            let after = format!(" {after}");
            let mut text = format!("{before}{}{after}", key("Ab37"));
            let mut kept = format!("{before}{REDACTED}{after}");
            for _ in 0..levels {
                text = Value::String(text).to_string();
                kept = Value::String(kept).to_string();
            }
            let cut = cut.index(text.len() + 1);
            let part = |text: &str| json!({"type": "text", "text": text});
            let left = shown(json!([part(&text[..cut]), part(&text[cut..])]));
            let joined = [&left[0], &left[1]].map(|part| part["text"].as_str().unwrap_or_default());
            let joined = joined.concat().replace(&REDACTED.repeat(2), REDACTED);
            prop_assert_eq!(joined, kept);
        }
    }
}

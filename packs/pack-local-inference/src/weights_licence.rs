// PORTED FROM crates/oneiron-server/src/model_artifacts/licence.rs (lines 23-107 the classes and the table,
// 186-231 the admission) @ fc850abbb26
//! THE LICENCE LINE. Which licence asks the person's yes before a want is taken. The class of a licence comes from
//! the table alone, compared without ASCII case after trimming; an id not in it is `Unknown` (so is the card's
//! catch-all `other`). The id classed is the one the hub's model card declares AT THE PINNED COMMIT (`license:` in
//! its front matter, the card fetched by the declared GET `weights_pin::card_path`), never the id the caller put in
//! the pin: a pin cannot call its own licence anything. A card that names no licence is `Unknown`: asked, never taken
//! as permissive. The old build read no card at run time: its catalogue (`model_artifacts/catalog.rs`, lines 11-13)
//! pinned the licence file, "or its model card where the card is the only place the licence is declared", and its
//! manifests named "the id its model card declares" (`licence.rs` line 8); this reads that same declaration.
//!
//! Ruling (b) of the brief changes the old outcome, not the table: a licence is a third party's term, so nothing is
//! REFUSED for it. Where the old code refused (non-commercial and unknown without the owner's key; conditional
//! without a named decision), the want is answered `local.licence_shown` with the licence's line, and the same want
//! with the person's yes is taken. The person's yes is the "decision" the old conditional class asked a manifest
//! to name. `local.licences.noncommercial` true takes a non-commercial or unknown licence without the yes, as the
//! old `models.install.allow_noncommercial_licences` admitted it; it never stood for a conditional one.
//! Not kept: the vault handle the old policy was read through (the Setting comes in the act's values), the log line.

use crate::forms::Licence;

/// How a licence id is treated (old `LicenceClass`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenceClass {
    /// Commercial use and redistribution with notices: taken with no yes.
    Permissive,
    /// Usable on terms that need an individual decision: the person's yes.
    Conditional,
    /// No use for money.
    NonCommercial,
    /// Not in the table.
    Unknown,
}

impl LicenceClass {
    /// The old words of each class.
    pub fn as_str(self) -> &'static str {
        match self {
            LicenceClass::Permissive => "permissive",
            LicenceClass::Conditional => "conditional",
            LicenceClass::NonCommercial => "non-commercial",
            LicenceClass::Unknown => "unknown",
        }
    }
}

/// Every licence id the old build classified, as model cards declare them (`license:`). Kept row for row.
pub const LICENCE_CLASSES: &[(&str, LicenceClass)] = &[
    ("apache-2.0", LicenceClass::Permissive),
    ("mit", LicenceClass::Permissive),
    ("bsd-2-clause", LicenceClass::Permissive),
    ("bsd-3-clause", LicenceClass::Permissive),
    ("isc", LicenceClass::Permissive),
    ("cc0-1.0", LicenceClass::Permissive),
    ("cc-by-4.0", LicenceClass::Permissive),
    ("unlicense", LicenceClass::Permissive),
    ("openrail", LicenceClass::Conditional),
    ("openrail++", LicenceClass::Conditional),
    ("creativeml-openrail-m", LicenceClass::Conditional),
    ("bigscience-openrail-m", LicenceClass::Conditional),
    ("llama2", LicenceClass::Conditional),
    ("llama3", LicenceClass::Conditional),
    ("llama3.1", LicenceClass::Conditional),
    ("llama3.2", LicenceClass::Conditional),
    ("llama3.3", LicenceClass::Conditional),
    ("llama4", LicenceClass::Conditional),
    ("gemma", LicenceClass::Conditional),
    ("cc-by-sa-4.0", LicenceClass::Conditional),
    ("mpl-2.0", LicenceClass::Conditional),
    ("lgpl-3.0", LicenceClass::Conditional),
    ("gpl-3.0", LicenceClass::Conditional),
    ("agpl-3.0", LicenceClass::Conditional),
    ("cc-by-nc-2.0", LicenceClass::NonCommercial),
    ("cc-by-nc-3.0", LicenceClass::NonCommercial),
    ("cc-by-nc-4.0", LicenceClass::NonCommercial),
    ("cc-by-nc-nd-3.0", LicenceClass::NonCommercial),
    ("cc-by-nc-nd-4.0", LicenceClass::NonCommercial),
    ("cc-by-nc-sa-2.0", LicenceClass::NonCommercial),
    ("cc-by-nc-sa-3.0", LicenceClass::NonCommercial),
    ("cc-by-nc-sa-4.0", LicenceClass::NonCommercial),
];

/// The class of a licence id; `Unknown` when the table does not name it.
pub fn classify(id: &str) -> LicenceClass {
    let id = id.trim();
    LICENCE_CLASSES.iter().find(|(known, _)| known.eq_ignore_ascii_case(id)).map_or(LicenceClass::Unknown, |(_, class)| *class)
}

/// The model card's file at the root of a repository of the hub.
pub const CARD_FILE: &str = "README.md";
/// The longest card read: a card longer is read as naming no licence (asked).
pub const CARD_BYTES_AT_MOST: usize = 1 << 20;

/// The licence id a model card declares: the top-level `license:` of the YAML front matter that opens the card (a
/// line `---`, the keys, a line `---`), ONE matched pair of the same quote taken off: an unmatched quote, or a quote
/// left inside after that pair, stays in the id, which is then no table id (asked). `None` (the unclear case: asked)
/// when the card opens with no front matter or never closes it, names no `license:` at the top level or names two,
/// names it as a list or empty, or is longer than [`CARD_BYTES_AT_MOST`].
pub fn card_licence(card: &[u8]) -> Option<String> {
    if card.len() > CARD_BYTES_AT_MOST {
        return None;
    }
    let text = std::str::from_utf8(card).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let front: Vec<&str> = lines.by_ref().take_while(|line| line.trim_end() != "---").collect();
    let closed = text.lines().nth(1 + front.len()).is_some_and(|line| line.trim_end() == "---");
    let (at, None) = ({ let mut keys = (0..front.len()).filter(|&at| may_be_the_license_key(front[at])); (keys.next()?, keys.next()) }) else { return None };
    let value = front[at].strip_prefix("license:")?.trim();
    let continued = front[at + 1..].iter().find(|line| !line.trim().is_empty()).is_some_and(|line| line.starts_with([' ', '\t']));
    let document_ended = front[..at].iter().any(|line| line.trim_end() == "..." || line.starts_with('%'));
    if !closed || continued || document_ended || leaves_a_value_open(&front[..at]) {
        return None;
    }
    let id = one_quote_pair(value).unwrap_or(value).trim();
    (!id.is_empty() && !id.starts_with('[') && !id.chars().any(char::is_control)).then(|| id.to_string())
}

/// `value` inside ONE matched pair of the same quote, or `None`.
fn one_quote_pair(value: &str) -> Option<&str> {
    ['"', '\''].into_iter().find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
}

/// Whether a YAML reader may read this top-level line's key as `license`: plain, with spaces before the colon, in one
/// pair of quotes, double-quoted with an escape this reader does not decode, or an explicit (`?`), aliased (`*`),
/// anchored (`&`) or tagged (`!`) key, which this reader does not resolve. Two such lines: the id is unclear.
fn may_be_the_license_key(line: &str) -> bool {
    if line.starts_with(['?', '*', '&', '!']) {
        return true;
    }
    let Some((key, _)) = line.split_once(':') else { return false };
    let key = key.trim_end();
    one_quote_pair(key).map_or(key == "license", |inner| inner == "license" || (key.starts_with('"') && inner.contains('\\')))
}

/// Whether these front lines leave a quoted or flow (`[`, `{`) value open at their end, so that a YAML reader may read
/// the next line as part of that value. A quote or bracket opens a value only where one starts: after the indentation,
/// `: ` or `- `, and inside a flow value after `[`, `{` or `,`; a `#` there or after a space starts a comment.
fn leaves_a_value_open(lines: &[&str]) -> bool {
    let (mut quote, mut depth) = (None, 0usize);
    for line in lines {
        let (mut chars, mut start, mut previous) = (line.chars().peekable(), quote.is_none(), ' ');
        while let Some(c) = chars.next() {
            match (quote, c) {
                (Some('"'), '\\') => _ = chars.next(),
                (Some('\''), '\'') if chars.peek() == Some(&'\'') => _ = chars.next(),
                (Some(open), _) if c == open => (quote, start) = (None, false),
                (Some(_), _) => {}
                (None, ' ' | '\t') => start |= previous == ':',
                (None, '-') if start => {}
                (None, '"' | '\'') if start => quote = Some(c),
                (None, '#') if start || previous.is_whitespace() => break,
                (None, '[' | '{') if start => depth += 1,
                (None, ']' | '}') if depth > 0 => (depth, start) = (depth - 1, false),
                (None, ',') if depth > 0 => start = true,
                _ => start = false,
            }
            previous = c;
        }
    }
    quote.is_some() || depth > 0
}

/// The one plain line shown to the person: the model, the card's licence (or that it names none), its class, the
/// pinned licence file and the reason in words.
pub fn licence_line(model: &str, card_id: Option<&str>, licence: &Licence) -> String {
    let class = classify(card_id.unwrap_or(""));
    let reason = match class {
        LicenceClass::Permissive => "it allows use for money and sharing with its notices",
        LicenceClass::Conditional => "its terms ask a decision of yours; read them in the pinned file",
        LicenceClass::NonCommercial => "its terms allow no use for money",
        LicenceClass::Unknown => "this build does not know its terms; read them in the pinned file",
    };
    let named = card_id.map_or_else(|| "none named on the card".to_string(), |id| id.trim().to_string());
    format!("{model}: licence {named} ({}), file {}: {reason}", class.as_str(), licence.file)
}

/// What a want is answered for its licence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LicenceAnswer {
    /// The want is taken; `yes_given` says that the person's yes after the line was what took it.
    Taken { class: LicenceClass, yes_given: bool },
    /// Answer `local.licence_shown` with this line; the same want with the person's yes is taken.
    ShowFirst { line: String },
}

/// The admission of a want's licence (old `admit_terms`), under ruling (b): never a refusal. `card_id` is what the
/// card at the pinned commit declares ([`card_licence`]); the pin's own id is not read.
pub fn admit_want(model: &str, card_id: Option<&str>, licence: &Licence, noncommercial_without_yes: bool, yes: bool) -> LicenceAnswer {
    let class = classify(card_id.unwrap_or(""));
    let needs_yes = match class {
        LicenceClass::Permissive => false,
        LicenceClass::Conditional => true,
        LicenceClass::NonCommercial | LicenceClass::Unknown => !noncommercial_without_yes,
    };
    match (needs_yes, yes) {
        (false, _) => LicenceAnswer::Taken { class, yes_given: false },
        (true, true) => LicenceAnswer::Taken { class, yes_given: true },
        (true, false) => LicenceAnswer::ShowFirst { line: licence_line(model, card_id, licence) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn licence(id: &str) -> Licence {
        Licence { id: id.into(), file: "LICENSE".into() }
    }

    #[test]
    fn the_class_comes_from_the_table_alone_without_case_and_with_trimming() {
        assert_eq!(classify("Apache-2.0"), LicenceClass::Permissive);
        assert_eq!(classify("  mit "), LicenceClass::Permissive);
        assert_eq!(classify("LLAMA3.1"), LicenceClass::Conditional);
        assert_eq!(classify("cc-by-nc-4.0"), LicenceClass::NonCommercial);
        assert_eq!(classify("other"), LicenceClass::Unknown);
        assert_eq!(classify(""), LicenceClass::Unknown);
    }

    #[test]
    fn a_permissive_licence_is_taken_with_no_yes() {
        assert_eq!(admit_want("m", Some("apache-2.0"), &licence("apache-2.0"), false, false), LicenceAnswer::Taken { class: LicenceClass::Permissive, yes_given: false });
    }

    #[test]
    fn a_conditional_licence_is_shown_and_taken_on_the_yes_whatever_the_setting() {
        for setting in [false, true] {
            assert!(matches!(admit_want("m", Some("gemma"), &licence("gemma"), setting, false), LicenceAnswer::ShowFirst { .. }));
            assert_eq!(admit_want("m", Some("gemma"), &licence("gemma"), setting, true), LicenceAnswer::Taken { class: LicenceClass::Conditional, yes_given: true });
        }
    }

    #[test]
    fn the_setting_takes_a_noncommercial_or_unknown_licence_without_the_yes() {
        for id in ["cc-by-nc-4.0", "other"] {
            assert!(matches!(admit_want("m", Some(id), &licence(id), false, false), LicenceAnswer::ShowFirst { .. }));
            assert!(matches!(admit_want("m", Some(id), &licence(id), true, false), LicenceAnswer::Taken { yes_given: false, .. }));
        }
    }

    #[test]
    fn the_card_declares_its_licence_in_its_front_matter_only() {
        assert_eq!(card_licence(b"---\nlicense: apache-2.0\ntags:\n- x\n---\n# body\n").as_deref(), Some("apache-2.0"));
        assert_eq!(card_licence(b"---\r\nlanguage: en\r\nlicense: \"cc-by-nc-4.0\"\r\n---\r\n").as_deref(), Some("cc-by-nc-4.0"));
        for none in [&b"# no front matter\nlicense: mit\n"[..], b"---\ntags: []\n---\nlicense: mit\n", b"---\n  license: mit\n---\n", b"---\nlicense:\n- mit\n---\n", b"---\nlicense: [mit]\n---\n", b"---\nlicense: \n---\n", b"\xff---\n"] {
            assert_eq!(card_licence(none), None, "{}", String::from_utf8_lossy(none));
        }
        let long = [b"---\nlicense: mit\n---\n".to_vec(), vec![b' '; CARD_BYTES_AT_MOST]].concat();
        assert_eq!(card_licence(&long), None);
    }

    /// A quote is taken off only as ONE matched pair of the same quote. An unmatched quote, or a quote left inside
    /// after one pair, stays in the id: it is no table id, so the line is asked (a YAML read of it is no table id).
    #[test]
    fn a_quote_is_taken_off_only_as_one_matched_pair_of_the_same_quote() {
        for (card, id) in [
            (&b"---\nlicense: apache-2.0\"\n---\n"[..], "apache-2.0\""),
            (b"---\nlicense: '\"apache-2.0\"'\n---\n", "\"apache-2.0\""),
            (b"---\nlicense: \"apache-2.0'\n---\n", "\"apache-2.0'"),
            (b"---\nlicense: 'apache-2.0\n---\n", "'apache-2.0"),
            (b"---\nlicense: \"\n---\n", "\""),
        ] {
            assert_eq!(card_licence(card).as_deref(), Some(id));
            assert!(matches!(admit_want("m", Some(id), &licence("apache-2.0"), false, false), LicenceAnswer::ShowFirst { .. }), "{id}");
        }
        for card in [&b"---\nlicense: apache-2.0\n---\n"[..], b"---\nlicense: 'apache-2.0'\n---\n", b"---\nlicense: \"apache-2.0\"\n---\n"] {
            assert_eq!(card_licence(card).as_deref(), Some("apache-2.0"));
        }
        assert_eq!(card_licence(b"---\nlicense: \"\"\n---\n"), None, "an empty pair names none");
    }

    /// The same fault in other forms: the line read must not take an id that a YAML reader reads otherwise. A second
    /// key a YAML reader reads as `license` (spaced, quoted, escaped, explicit, aliased), a value continued on the next
    /// line, a `license:` line inside a value an earlier line left open, or one after a document end (`...`) or a
    /// directive (`%`): the id is unclear, so the line is asked.
    #[test]
    fn a_licence_line_that_a_yaml_reader_reads_otherwise_names_none() {
        for card in [
            &b"---\nlicense: apache-2.0\nlicense : cc-by-nc-4.0\n---\n"[..],
            b"---\nlicense: apache-2.0\n\"license\": cc-by-nc-4.0\n---\n",
            b"---\nlicense: apache-2.0\n'license': cc-by-nc-4.0\n---\n",
            b"---\nlicense: apache-2.0\n\"licens\\u0065\": cc-by-nc-4.0\n---\n",
            b"---\nlicense: apache-2.0\n? license\n: cc-by-nc-4.0\n---\n",
            b"---\nname: &n license\nlicense: apache-2.0\n*n : cc-by-nc-4.0\n---\n",
            b"---\nlicense: apache-2.0\n  -nc\n---\n",
            b"---\nlicense: apache-2.0\n\n\t-nc\n---\n",
            b"---\ndescription: \"a card\nlicense: apache-2.0\nends\"\n---\n",
            b"---\ndescription: 'it''s\nlicense: apache-2.0\n'\n---\n",
            b"---\ndescription: \"a \\\" quote\nlicense: apache-2.0\n\"\n---\n",
            b"---\ntags: [a, \"]\nlicense: apache-2.0\n\"]\n---\n",
            b"---\ntags: [a,\nlicense: apache-2.0]\n---\n",
            b"---\nwidget:\n- text: {a: b,\nlicense: apache-2.0}\n---\n",
            b"---\ntags: x\n...\nlicense: apache-2.0\n---\n",
            b"---\n%TAG ! tag:example.com,2026:\nlicense: apache-2.0\n---\n",
        ] {
            assert_eq!(card_licence(card), None, "{}", String::from_utf8_lossy(card));
        }
        let plain = b"---\nlanguage: en\ntags:\n- \"text\"\n- 'it''s'\ndescription: It's \"plain\" text # a comment \"\nwidget: [{text: \"a, b\"}, 'c']\nlicense: apache-2.0\nlicense_name: x\nlanguage_bcp47:\n  - en\n---\n";
        assert_eq!(card_licence(plain).as_deref(), Some("apache-2.0"), "closed quotes, flow values and comments before it");
    }

    #[test]
    fn a_card_whose_front_matter_never_closes_or_names_two_licences_names_none() {
        assert_eq!(card_licence(b"---\n\nA model card.\nlicense: mit\n"), None, "a rule line opens no front matter");
        assert_eq!(card_licence(b"---\nlicense: mit\nlicense: cc-by-nc-4.0\n---\n"), None, "two ids: which one holds is unclear");
    }

    #[test]
    fn a_card_that_names_no_licence_is_asked_never_taken_as_permissive() {
        assert!(matches!(admit_want("m", None, &licence("mit"), false, false), LicenceAnswer::ShowFirst { line } if line.contains("none named on the card")));
        assert_eq!(admit_want("m", None, &licence("mit"), false, true), LicenceAnswer::Taken { class: LicenceClass::Unknown, yes_given: true });
    }

    proptest! {
        /// Ruling (b): no licence, class or Setting ends in a refusal: a want with the yes is always taken.
        #[test]
        fn a_want_with_the_yes_is_always_taken(id in "\\PC{0,40}", setting: bool) {
            let taken = matches!(admit_want("m", Some(&id), &licence(&id), setting, true), LicenceAnswer::Taken { .. });
            prop_assert!(taken);
        }

        /// The line names the model, the id and the class, and it is one line.
        #[test]
        fn the_line_is_one_line_naming_the_licence(id in "[a-z0-9.+-]{1,30}") {
            let line = licence_line("org-model", Some(&id), &licence(&id));
            prop_assert!(!line.contains('\n'));
            prop_assert!(line.contains("org-model") && line.contains(&id) && line.contains(classify(&id).as_str()));
        }

        /// One matched pair of quotes around a table id reads as that id; any other quotes leave it no table id.
        #[test]
        fn only_one_matched_pair_of_quotes_is_taken_off(index in 0..LICENCE_CLASSES.len(), open in "['\"]{0,2}", close in "['\"]{0,2}") {
            let (id, class) = LICENCE_CLASSES[index];
            let read = card_licence(format!("---\nlicense: {open}{id}{close}\n---\n").as_bytes());
            let bare_or_one_pair = (open.is_empty() && close.is_empty()) || (open.len() == 1 && open == close);
            prop_assert_eq!(classify(read.as_deref().unwrap_or("")), if bare_or_one_pair { class } else { LicenceClass::Unknown });
        }

        /// Case never changes the class (the old `eq_ignore_ascii_case`).
        #[test]
        fn case_never_changes_the_class(index in 0..LICENCE_CLASSES.len()) {
            let (id, class) = LICENCE_CLASSES[index];
            prop_assert_eq!(classify(&id.to_ascii_uppercase()), class);
        }
    }
}

//! The tests of the recovery phrase's contract (c-gate-18e): the table of every layout the readings of c-gate-18,
//! 18b, 18c and 18d named, the false refusals of ordinary lists and the bytes the reader reads. Every phrase is made
//! from entropy (`phrase_of`), so none stands in this text.

use super::on_put::{decoded_runs, first_pattern_in, first_pattern_in_stored};
use super::recovery_phrase::phrase_of;
use super::wordlist::WORDS;
use super::RECOVERY_PHRASE;
use sha2::{Digest, Sha256};

fn pc<T: serde::Serialize + ?Sized>(row: &T) -> Vec<u8> {
    postcard::to_allocvec(row).expect("a row encodes")
}
fn form<T: serde::Serialize>(row: &T) -> Vec<u8> {
    core_rows::form::encode(row).expect("a row encodes")
}
fn capital(word: &str) -> String {
    format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..])
}

/// A 12-word phrase whose length byte is a letter that, glued to its first word, makes another list word (H + old):
/// the reading of c-gate-18d, HIGH 3. `upper`: the letter is a capital (12 words, 65 to 90 bytes); else lowercase
/// (15 words, 97 to 122 bytes).
fn glued_phrase(upper: bool) -> String {
    let lengths = if upper { 65..=90 } else { 97..=122 };
    (0..=255u8)
        .flat_map(|a| (0..=255u8).map(move |b| Sha256::digest([a, b])))
        .map(|digest| phrase_of(&digest[..if upper { 16 } else { 20 }]))
        .find(|p| {
            let first = p.split(' ').next().unwrap_or("");
            lengths.contains(&p.len()) && WORDS.binary_search(&format!("{}{first}", char::from(p.len() as u8).to_ascii_lowercase()).as_str()).is_ok()
        })
        .expect("such a phrase")
}

/// THE TABLE: every layout a reading of c-gate-18, 18b, 18c or 18d names (as missed, or as named by a pass) and the
/// doors of those passes, each a row with the answer it must get: named, or not named (an ordinary list). A row's
/// body is a positional body (postcard, `Draft::of`), the stored form, or plain bytes.
#[test]
fn a_recovery_phrase_is_named_in_every_named_layout_of_a_stored_body() {
    let (p75, p12, p24) = (phrase_of(&[0x7f; 16]), phrase_of(&[0x3c; 16]), phrase_of(&[0x5a; 32]));
    assert_eq!(p75.len(), 75, "its length byte is the letter K");
    let words: Vec<&str> = p12.split(' ').collect();
    let w24: Vec<&str> = p24.split(' ').collect();
    let title_case: Vec<String> = words.iter().map(|w| capital(w)).collect();
    let first_capital = format!("{}{}", capital(words[0]), &p12[words[0].len()..]);
    let numbered: String = words.iter().enumerate().map(|(i, w)| format!("{}. {w}\n", i + 1)).collect();
    let json = format!("{{\"seed\":[\"{}\"]}}", words.join("\", \""));
    let runs_on = "a note that runs on ".repeat(5);
    let long = format!("{runs_on}\n{p12}");
    assert!(long.len() >= 128, "a two-byte length");
    let lettered = (0..=255u8).map(|n| phrase_of(&[n; 20])).find(|p| (97..=122).contains(&p.len())).expect("a phrase of 97 to 122 bytes");
    let (glued_upper, glued_lower) = (glued_phrase(true), glued_phrase(false));
    let id = (1u8, [b'k'; 32]); // a stored id's 33 bytes, its last one printable
    let (y100, y120) = ("y".repeat(100), "y".repeat(120));
    let mut swapped = words.clone();
    swapped.swap(0, 1);
    let thirty: Vec<&str> = w24[..9].iter().chain(&words).chain(&w24[9..18]).copied().collect();
    let named = true;
    let rows: Vec<(&str, Vec<u8>, bool)> = vec![
        // The reading of c-gate-18 and its door: a printable byte before the length byte.
        ("18: after a text field", pc(&("a title", &p75)), named),
        ("18b door: after an id whose last byte is printable", pc(&(id, &p75, b'z')), named),
        ("18b door: after a number", pc(&(65u32, &p75, "x")), named),
        // The reading of c-gate-18b: a two-byte length, two printable bytes after; a list of words.
        ("18b: a text of 128 bytes or more closed by the phrase, two printable bytes after", pc(&(&long, &y120)), named),
        ("18b: a 24-word phrase, two printable bytes after", pc(&(7u8, &p24, &y120)), named),
        ("18b: after a letter length byte with a letter before it", pc(&("a title", &lettered, "x")), named),
        ("18b: a list of words, positional", pc(&("a title", &words, 3u8)), named),
        ("18b: a list of words in the stored form", form(&("a title", &words)), named),
        // The reading of c-gate-18c: capitals, numbered lines, JSON, a sentence that runs into the phrase.
        ("18c: a capital first letter", pc(&("a title", &first_capital, "a plain line")), named),
        ("18c: Title Case", pc(&("a title", title_case.join(" "), "a plain line")), named),
        ("18c: UPPER CASE", pc(&(7u8, p12.to_ascii_uppercase(), "a plain line")), named),
        ("18c: numbered lines, a field after", pc(&(7u8, &numbered, "a plain line")), named),
        ("18c: a JSON array inside a text", pc(&("a title", &json, 3u8)), named),
        ("18c: a JSON object as the whole body", json.clone().into_bytes(), named),
        ("18c: a positional list in Title Case", pc(&("a title", &title_case, "zz")), named),
        ("18c: a positional list of 24 words", pc(&(7u8, &w24)), named),
        ("18c door: a sentence that runs into the phrase, a long text after", pc(&(format!("{runs_on}{p12}"), &y120)), named),
        ("18c: words joined by ' - '", pc(&("a title", words.join(" - "), "a plain line")), named),
        // The reading of c-gate-18d: labels, bullets, signs between words, the phrase's own length letter.
        ("18d: Wallet: w1, .. w12", pc(&("a title", format!("Wallet: {}", words.join(", ")), "a plain line")), named),
        ("18d: recovery phrase: P, a 100-byte text after", pc(&("a title", format!("recovery phrase: {p12}"), &y100)), named),
        ("18d: backup of 3 May: P, a 100-byte text after", pc(&("a title", format!("backup of 3 May: {p12}"), &y100)), named),
        ("18d: mnemonic: P24, a 120-byte text after", pc(&(7u8, format!("mnemonic: {p24}"), &y120)), named),
        ("18d: w1, .. w12 (ledger)", pc(&("a title", format!("{} (ledger)", words.join(", ")), "a plain line")), named),
        ("18d: a bullet list of '- w' lines", pc(&("a title", format!("- {}\n", words.join("\n- ")), "a plain line")), named),
        ("18d: a bullet list of '* w' lines", pc(&("a title", format!("* {}\n", words.join("\n* ")), "a plain line")), named),
        ("18d: words joined by ' / '", pc(&("a title", words.join(" / "), "a plain line")), named),
        ("18d: its length letter (a capital) and first word make a list word", pc(&(7u8, &glued_upper, "a plain line")), named),
        ("18d: the same, alone", pc(&(7u8, &glued_upper)), named),
        ("18d: the same after 'note 1'", pc(&("note 1", &glued_upper, "a plain line")), named),
        ("18d: the same, a number after", pc(&(&glued_upper, 7u8)), named),
        ("18d: its length letter (lowercase) and first word make a list word", pc(&(7u8, &glued_lower, "a plain line")), named),
        ("18d: a positional list, then a text of two list words", pc(&(&words, "seed phrase")), named),
        ("18d: a positional list, then 'main account'", pc(&(&words, "main account")), named),
        ("18d: one line 'secret phrase P' as the whole body", format!("secret phrase {p12}").into_bytes(), named),
        ("18d: a long one-line note ending 'label: P'", pc(&(format!("{runs_on}its words: {p12}"), &y120)), named),
        ("18d: a hook's work bytes, a list joined by ', '", pc(&("a title", words.join(", "), "a plain line")), named),
        // The doors of the text reader and of the field reader.
        ("door: the phrase alone", p12.clone().into_bytes(), named),
        ("door: 'seed: P24' on its line", format!("seed: {p24}\n").into_bytes(), named),
        ("door: a list word as a label on the edge of a run", format!("seed, {}", words.join(", ")).into_bytes(), named),
        ("door: a text field of the stored form", form(&(&p12, "a plain line")), named),
        ("door: the stored form, the phrase on the line after a label", form(&(format!("the start:\n{p12}"), "a plain line")), named),
        ("door: the stored form, a line after the phrase", form(&(format!("{p12}\nthe rest"), "a plain line")), named),
        ("door: a full stop after the phrase, positional", pc(&(format!("{p12}."), 0u8, "a plain line")), named),
        // Ordinary lists and prose: not named.
        ("prose of list words whose checksum fails", pc(&(format!("we said {} to them", swapped.join(" ")), 7u8)), !named),
        ("eleven words of a phrase", pc(&("a title", words[..11].join(" "), "a plain line")), !named),
        ("a phrase inside a list of 30 list words", pc(&("tags", thirty.join(", "))), !named),
        ("a phrase inside a list of 30 list words, stored form", form(&("tags", &thirty)), !named),
        ("a phrase inside 30 lines of a bullet list", pc(&("tags", format!("- {}\n", thirty.join("\n- ")))), !named),
    ];
    let wrong: Vec<String> = rows
        .iter()
        .filter(|(_, body, must)| (first_pattern_in_stored(body, None) == Some(RECOVERY_PHRASE)) != *must)
        .map(|(name, _, must)| format!("{name} (must be {})", if *must { "named" } else { "not named" }))
        .collect();
    assert!(wrong.is_empty(), "rows answered wrong: {wrong:#?}");
    // The Gate's line for a hook's work bytes reads them whole: the one reader needs no framing.
    assert_eq!(first_pattern_in(&pc(&("a title", words.join(", "), "a plain line")), None), Some(RECOVERY_PHRASE));
}

/// The reading of c-gate-18e, HIGH: at a run's edge the glued letters (a length byte, a field before or after) may
/// end or start a longer list word than the phrase's own first or last word (`title` + `G` + `host` reads `ghost`).
/// Each layout the table names with letters glued at an edge, drawn over 3,000 phrases of each length (12, 15, 18
/// and 24 words) made from a counter (no random source): every phrase is named. The second reading of piece 00 adds
/// a letter byte after the phrase that makes its last word a longer list word ('sea' + 't'), and a lowercase length
/// letter that makes its first word one ('a' + 'void').
#[test]
fn a_phrase_with_letters_glued_at_its_edges_is_named_for_every_drawn_phrase() {
    let id = (1u8, [b'k'; 32]);
    let y100 = "y".repeat(100);
    let layouts: [(&str, fn(&str, &[&str], &(u8, [u8; 32]), &str) -> Vec<u8>); 15] = [
        ("the phrase alone, positional", |p, _, _, _| pc(&(p,))),
        ("note 1, P, a plain line", |p, _, _, _| pc(&("note 1", p, "a plain line"))),
        ("P, then the number 100", |p, _, _, _| pc(&("a title", p, 100u32))),
        ("P, then a 100-byte text that starts with a digit", |p, _, _, y| pc(&("a title", p, format!("1{}", &y[1..])))),
        ("after a text field", |p, _, _, _| pc(&("a title", p))),
        ("after an id whose last byte is printable", |p, _, id, _| pc(&(id, p, b'z'))),
        ("after a number", |p, _, _, _| pc(&(65u32, p, "x"))),
        ("a capital first letter", |p, w, _, _| pc(&("a title", format!("{}{}", capital(w[0]), &p[w[0].len()..]), "a plain line"))),
        ("Title Case", |_, w, _, _| pc(&("a title", w.iter().map(|w| capital(w)).collect::<Vec<_>>().join(" "), "a plain line"))),
        ("words joined by ' - '", |_, w, _, _| pc(&("a title", w.join(" - "), "a plain line"))),
        ("words joined by ' / '", |_, w, _, _| pc(&("a title", w.join(" / "), "a plain line"))),
        ("a hook's work bytes, a list joined by ', '", |_, w, _, _| pc(&("a title", w.join(", "), "a plain line"))),
        ("w1, .. w12 (ledger)", |_, w, _, _| pc(&("a title", format!("{} (ledger)", w.join(", ")), "a plain line"))),
        ("recovery phrase: P, a 100-byte text after", |p, _, _, y| pc(&("a title", format!("recovery phrase: {p}"), y))),
        ("backup of 3 May: P, a 100-byte text after", |p, _, _, y| pc(&("a title", format!("backup of 3 May: {p}"), y))),
    ];
    let phrases: Vec<String> = [16, 20, 24, 32].into_iter().flat_map(|bytes| (0..3_000u32).map(move |n| phrase_of(&Sha256::digest(n.to_be_bytes())[..bytes]))).collect();
    let missed: Vec<String> = layouts
        .iter()
        .filter_map(|(name, body)| {
            let missed: Vec<&String> = phrases.iter().filter(|p| first_pattern_in_stored(&body(p, &p.split(' ').collect::<Vec<_>>(), &id, &y100), None) != Some(RECOVERY_PHRASE)).collect();
            (!missed.is_empty()).then(|| format!("{name}: {} of 12000, the first: {}", missed.len(), missed[0]))
        })
        .collect();
    assert!(missed.is_empty(), "phrases not named: {missed:#?}");
}

/// The draw of a list word for row `row` of a rate: from a digest, so the rows are the same on every run.
fn drawn(seed: [u16; 4]) -> &'static str {
    let digest = Sha256::digest(seed.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>());
    WORDS[usize::from(u16::from_be_bytes([digest[0], digest[1]]) & 0x7ff)]
}

/// The false refusals of ordinary lists, counted: a row `("tags", N list words, "a plain line")`, the words drawn at
/// random and joined by `", "`, `" "` or `"\n- "`, 400 rows each. A 12-word list is a phrase when its checksum holds
/// (1 in 16 by BIP39): every such row is refused. The reader reads each EDGE of a run as the whole word and as each
/// shorter list word that ends (the first word) or starts (the last word) its letters, at most six readings, and the
/// checksum chooses among them ([`edge_readings`]); a window's inner edge is read whole. So a list is refused at the
/// rate of its windows with those readings: N = 12, one window of `a·b` readings (`a` and `b`: the readings of its
/// first and last word) at 1 in 16 each; N = 13 or 14, two windows of 12 with `a + b` readings in all; N = 20, two of
/// 18 (1 in 64 each); N = 24, the whole run, `a·b` at 1 in 256; N = 30 or 60, none. The rate is that, averaged over
/// every pair of list words (c-gate-21: 7.6 in 100 for N = 12, 13.3 for 13 and 14, 3.4 for 20, 0.5 for 24; before the
/// edge readings 6.3, 12.1, 3.1 and 0.4); the bound is the rate and three standard deviations of 400 draws.
#[test]
fn a_row_of_list_words_as_tags_is_refused_no_more_often_than_the_checksum_allows() {
    let mut over = Vec::new();
    for (kind, joint) in [(0u16, ", "), (1, " "), (2, "\n- ")] {
        for n in [12u16, 13, 14, 20, 24, 30, 60] {
            let mut refused = 0;
            for row in 0..400u16 {
                let tags: Vec<&str> = (0..n).map(|i| drawn([kind, n, row, i])).collect();
                let named = first_pattern_in_stored(&pc(&("tags", tags.join(joint), "a plain line")), None) == Some(RECOVERY_PHRASE);
                let is_a_phrase = n == 12 && first_pattern_in(tags.join(" ").as_bytes(), None) == Some(RECOVERY_PHRASE);
                assert!(named || !is_a_phrase, "tags joined by {joint:?}, N = 12, row {row}: a phrase that is not refused");
                refused += usize::from(named);
            }
            let rate = refusal_rate(n);
            let bound = 400.0 * rate + 3.0 * (400.0 * rate * (1.0 - rate)).sqrt();
            eprintln!("false refusals, tags joined by {joint:?}, N = {n}: {refused} in 400 (the rate with the edge readings: {:.1})", 400.0 * rate);
            if refused as f64 > bound {
                over.push(format!("{joint:?} N = {n}: {refused} in 400 (bound {bound:.1})"));
            }
        }
    }
    assert!(over.is_empty(), "over the bound: {over:?}");
}

/// The readings of a list word at a run's first edge (`ends`) or its last: the word and each shorter list word that
/// ends or starts it, at most six (`recovery_phrase`'s `Run::word`).
fn edge_readings(word: &str, ends: bool) -> usize {
    let inside = WORDS.iter().filter(|other| other.len() < word.len() && if ends { word.ends_with(*other) } else { word.starts_with(*other) }).count();
    (1 + inside).min(6)
}

/// The chance that a row of `n` drawn list words is refused, averaged over every first and last word: the windows of
/// the contract (the doc of the test below) with the edge readings.
fn refusal_rate(n: u16) -> f64 {
    let (pass_one, sum) = match n {
        12 => (1.0 - 0.5_f64.powi(4), false),
        13 | 14 => (1.0 - 0.5_f64.powi(4), true),
        20 => (1.0 - 0.5_f64.powi(6), true),
        24 => (1.0 - 0.5_f64.powi(8), false),
        _ => return 0.0,
    };
    let count = |ends: bool| WORDS.iter().fold([0.0_f64; 7], |mut seen, word| {
        seen[edge_readings(word, ends)] += 1.0 / WORDS.len() as f64;
        seen
    });
    let (firsts, lasts) = (count(true), count(false));
    let mut rate = 0.0;
    for (a, pa) in firsts.iter().enumerate().filter(|(_, p)| **p > 0.0) {
        for (b, pb) in lasts.iter().enumerate().filter(|(_, p)| **p > 0.0) {
            let readings = if sum { a + b } else { a * b };
            rate += pa * pb * (1.0 - pass_one.powi(readings as i32));
        }
    }
    rate
}

/// The bytes the one reader reads, counted and not timed: for a row of 64 KiB of prose, ASCII and with a non-ASCII
/// letter in every sentence, in a positional body and in the stored form, the reader takes the body and each decoded
/// string once, at most 3 times the body in all; it reads each byte it takes a bounded number of times (once, and a
/// gap of at most 7 bytes once more). Nothing is named.
#[test]
fn the_one_reader_reads_a_64_kib_body_at_most_three_times() {
    for sentence in ["the quick note of the day, filed at 10:42 by the clerk; ", "la note rapide du jour, déposée à 10:42 par le greffier; "] {
        let text = sentence.repeat(64 * 1024 / sentence.len() + 1);
        for body in [pc(&(text.as_str(), 7u8)), form(&(text.as_str(), 7u8))] {
            assert!(body.len() >= 64 * 1024);
            let read = body.len() + decoded_runs(&body).iter().map(Vec::len).sum::<usize>();
            assert!(read <= 3 * body.len(), "{read} bytes read for a body of {}", body.len());
            assert_eq!(first_pattern_in_stored(&body, None), None);
        }
    }
}

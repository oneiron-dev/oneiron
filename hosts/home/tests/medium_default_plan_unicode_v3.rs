//! The shipped plan `unicode_v3`, in a vault the program serves under this machine's default Settings. It was tested as a
//! program in JavaScript and is shipped as a plan that calls a block with the numbers and the words of that program: it
//! decides and answers as the program does, and whoever owns the vault reads it, changes it and keeps it changed. An ask at
//! medium that names no plan and reads by no vector runs by it, within the fuel and the time such an ask may take; one that
//! reads by a vector runs by the effort's own plan.

use pack_recall_ranking::blocks;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::plan::{
    self, BlockStep, Decision, Found, Operation, Plan, Process, ProgramAsked, RowAsked, Span,
};
use proofs_host::kit::sha256;
use proofs_host::program::{Home, output, read, text, wait_for, with};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// The program that was tested, to the letter, for a budget of 4,000 tokens; for another its first line says another.
const TESTED: &str = include_str!("fixtures/unicode_v3_b4000.js");
const FIRST_LINE: &str = "const BUDGET_TOKENS = 4000;";

/// The two files that were tested: the budget of each, the SHA-256 of its bytes, and the variable that may name it.
const FILES: [(u32, &str, &str); 2] = [
    (
        4_000,
        "aacda8e16428afb1e03850e766e46a87e05d6e4cde1dda78baca1b636e2b335c",
        "UNICODE_V3_B4000_JS",
    ),
    (
        8_192,
        "58f0133fffc4634be77f285041c91d18dab020907f832e6fbb2aa9b345dda1ec",
        "UNICODE_V3_B8192_JS",
    ),
];

/// What an ask says of its reader's budget, and the budget of the tested program that answers as `unicode_v3` does then.
const BUDGETS: [(Option<u32>, u32); 4] = [
    (None, 4_000),
    (Some(0), 4_000),
    (Some(4_000), 4_000),
    (Some(8_192), 8_192),
];

const V3: &str = "unicode_v3";
/// How much longer than one by the effort's own plan the middle ask by `unicode_v3` may take in release.
const BAR_MS: f64 = 10.0;

/// What questions and rows are put together of, a space between two pieces: of ASCII letters, of others that set words
/// apart, and of what needs no spaces. Words, stop words, names and numbers, and signs that a word, a case, a space or the
/// edge of a part is told by.
const PIECES: [&str; 3] = [
    "heron Heron weir the What is no and Mr Kyoto USB-C X-ray Elena's O'Brien a_b Foo-bar-- Ab- -dash \
     'quoted' _ 50% 12.5% 3.14abc v2.0 2024 7 3. .5 % . , ? - ' \n \t",
    "café École Ñandú STRAẞE straße Čapek für para Привет мир была ΔΗΜΟΣ δήμος İstanbul ǅ \u{212a}elvin \
     한국어 나라 हिन्दी مرحبا שלום e\u{301} \u{a0} \u{85} \u{feff} \u{2028} 🦆 👩\u{200d}👧",
    "水 車 水車 京都の旅館 東京都庁舎前駅 \u{f9dc} カ サーバー サー いつ について ひらがな ですか お茶 \
     。 、 \u{3000} ・ Ａ ｶﾞ",
];

/// What a person talked about over some months, eight subjects in English and eight others in Japanese, a paragraph each,
/// and what is asked of it later, in the two languages by turns.
#[derive(Deserialize)]
struct Talk {
    english: Vec<String>,
    japanese: Vec<String>,
    questions: Vec<String>,
}

static TALK: LazyLock<Talk> = LazyLock::new(|| {
    serde_json::from_str(include_str!("fixtures/unicode_v3_talk.json")).expect("the talk reads")
});

/// The rows of that talk, English and Japanese by turns: 120 of 600 to 1,800 characters and 120 of 1,200 and more. Each is
/// of another day, begins with another subject or another sentence of it, and goes on to the next subjects until it is long
/// enough. Every third holds several turns, of the person and of the assistant.
fn turns() -> Vec<String> {
    let turn = |n: usize| {
        let (month, day, of) = (n / 28 + 1, n % 28 + 1, n / 2);
        let (subjects, end, long, speakers, opening) = if n % 2 == 1 {
            let opening = format!("{month}月{day}日の話です。");
            (
                &TALK.japanese,
                "。",
                1_200,
                ["ユーザー", "アシスタント"],
                opening,
            )
        } else {
            let opening = format!("This was on {day}/{month}. ");
            let long = 600 + of * 353 % 1_200;
            (&TALK.english, ". ", long, ["User", "Assistant"], opening)
        };
        let sentences = (0..subjects.len()).flat_map(|next| {
            let subject = &subjects[(of + next * 3) % subjects.len()];
            let sentences: Vec<&str> = subject.split_inclusive(end).collect();
            let (before, from) = sentences.split_at(of / subjects.len() % sentences.len());
            [from, before].concat()
        });
        let mut text = opening;
        for (said, sentence) in sentences.enumerate() {
            if text.chars().count() >= long {
                break;
            }
            if n % 3 == 2 && said % 3 == 0 {
                text = format!("{}\n{}: ", text.trim_end(), speakers[said / 3 % 2]);
            }
            text += sentence;
            if !sentence.ends_with(end) {
                text.push(' ');
            }
        }
        assert!(text.chars().count() >= long, "{text}");
        text
    };
    (0..240).map(turn).collect()
}

/// A served vault that holds the turns. The tests of this file go one after another, so that none works beside the one that
/// measures.
struct Filled {
    home: Home,
    _alone: MutexGuard<'static, ()>,
}

impl Filled {
    fn with(env: &[(&str, &str)]) -> Filled {
        static ALONE: Mutex<()> = Mutex::new(());
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let home = Home::with_env(&["codemode", "recall"], env);
        home.never_ask();
        let put = |(n, text): (usize, &String)| {
            let args = json!({
                "kind": "memory.record", "text": text, "fields": {}, "source": "Observed",
                "level": 0, "written_from": [], "origin": format!("turn {n}").into_bytes()
            });
            json!({"verb": "memory.put_record", "place": home.place, "args": args})
        };
        let calls: Vec<Value> = turns().iter().enumerate().map(put).collect();
        for some in calls.chunks(60) {
            let mut said = home.ask("calls", json!({ "calls": some }));
            let answers = said["result"]["answers"].as_array_mut();
            let answers = answers.expect("an answer for each");
            assert_eq!(answers.len(), some.len());
            answers
                .iter_mut()
                .for_each(|answer| drop(output(answer.take())));
        }
        Filled {
            home,
            _alone: alone,
        }
    }

    /// One `recall.ask`: its reply, and the bytes of it in hex.
    fn ask(&self, ask: &Value) -> (Value, Value) {
        let place = &self.home.place;
        let mut done = self.home.owner_act(place, "recall.ask", ask.clone());
        (done["output"].take(), done["output_raw"].take())
    }

    /// The replies to these asks of one moment. One by the plan of an effort is of the second it was made in, for a row's
    /// age counts in it: so they are asked until the first, asked once more after the others, is answered as before.
    fn at_one_time<const N: usize>(&self, asks: [Value; N]) -> [(Value, Value); N] {
        wait_for("a second in which all are answered", || {
            let replies = asks.each_ref().map(|ask| self.ask(ask));
            (self.ask(&asks[0]) == replies[0]).then_some(replies)
        })
    }

    /// What the tested program of each of these budgets decides of what it is told, run as a step of a plan is run.
    fn decided(&self, asked: &[(u32, &ProgramAsked)]) -> Vec<Decision> {
        let source = |(budget, told): &(u32, &ProgramAsked)| {
            let input = serde_json::to_vec(told).expect("plain data");
            json!({"Code": {
                "handle": "process", "code": tested(*budget), "input": input, "imports": [],
                "source": "Vault", "language": "javascript"
            }})
        };
        let ran = asked.chunks(4).flat_map(|some| {
            let sources: Vec<Value> = some.iter().map(source).collect();
            let viewed = self
                .home
                .owner("codemode.view", json!({ "sources": sources }));
            let answers = viewed["sources"].as_array().expect("an answer for each");
            assert_eq!(answers.len(), some.len());
            answers.clone()
        });
        let decision = |answer: Value| {
            let ran = &answer["state"]["Ran"];
            assert_eq!(ran["state"], "Finished", "{answer}");
            serde_json::from_str(text(&ran["output"])).expect("a decision")
        };
        ran.map(decision).collect()
    }
}

/// `question` at medium, by `plan` where one is named.
fn asked(question: &str, plan: Value) -> Value {
    json!({"question": question, "kinds": [], "seeds": [], "effort": "medium", "plan": plan})
}

fn shipped(name: &str) -> Value {
    json!({"Shipped": {"name": name}})
}

/// The tested program with this budget.
fn tested(budget: u32) -> String {
    let first = format!("const BUDGET_TOKENS = {budget};");
    TESTED.replacen(FIRST_LINE, &first, 1)
}

/// The plan that was tested, with this program in it.
fn tested_plan(code: &str) -> Plan {
    let plan = json!({"name": V3, "rounds": [{
        "gather": [
            {"named": "w", "read": "recall.arm.words", "rows": 80},
            {"named": "t", "read": "recall.arm.time", "rows": 20}
        ],
        "process": {"ProgramShown": {"characters": 1200, "program": {"code": code}}}
    }]});
    serde_json::from_value(plan).expect("the plan reads")
}

/// A row as a step is told of it: found by the words, and by the reader's own vector where `v` says a score.
fn row(n: usize, place: &Value, text: String, w: f32, v: Option<f32>) -> RowAsked {
    let n = u32::try_from(n).expect("a few rows");
    let found = |score| Found {
        rank: n,
        score,
        span: None,
    };
    let legs = [("w", Some(w)), ("v", v)].into_iter();
    let legs = legs.filter_map(|(leg, score)| Some((leg.to_owned(), found(score?))));
    RowAsked {
        n,
        kind: read(&json!("memory.record")),
        place: read(place),
        text,
        fields: BTreeMap::new(),
        occurred: None,
        learned: 1_790_000_000_000,
        legs: legs.collect(),
    }
}

fn is_cjk(letter: char) -> bool {
    matches!(
        letter,
        '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
    )
}

fn is_letter_past_ascii(letter: char) -> bool {
    matches!(
        letter,
        '\u{C0}'..='\u{24F}'
            | '\u{370}'..='\u{52F}'
            | '\u{590}'..='\u{6FF}'
            | '\u{900}'..='\u{97F}'
            | '\u{AC00}'..='\u{D7AF}'
    )
}

/// Extract non-CJK query terms as `packs/pack-recall-ranking/src/blocks.rs` (`Terms::terms_of` /
/// `words_of`) and `unicode_v3_b4000.js` do, returned as UTF-16 code-unit sequences.
fn non_cjk_query_terms_utf16(block: &BlockStep, question: &str) -> Vec<Vec<u16>> {
    const JOINS: [char; 3] = ['\'', '_', '-'];
    let most: usize = block.values["terms"].parse().expect("terms count");
    let stop_ascii: HashSet<&str> = block.values["stop_ascii"].split_whitespace().collect();
    let stop_other: HashSet<&str> = block.values["stop_other"].split_whitespace().collect();
    let past_ascii = question.contains(is_letter_past_ascii);
    let asked = question.to_lowercase();
    let of_a_word = |letter: char| {
        let past = past_ascii && is_letter_past_ascii(letter);
        matches!(letter, 'a'..='z' | '0'..='9') || past || JOINS.contains(&letter)
    };
    let mut terms: Vec<String> = Vec::new();
    for raw in asked.split(|letter| !of_a_word(letter)) {
        let word = raw.trim_start_matches(JOINS);
        let keep = if word.is_ascii() {
            word.len() >= 3 && !stop_ascii.contains(word)
        } else {
            word.chars().nth(1).is_some() && !stop_other.contains(word)
        };
        if keep && terms.len() < most && !terms.iter().any(|seen| seen == word) {
            terms.push(word.to_owned());
        }
    }
    terms
        .into_iter()
        .map(|term| term.encode_utf16().collect())
        .collect()
}

/// First UTF-16 code-unit index of `needle` in `haystack`, if present.
fn find_first_utf16(haystack: &[u16], needle: &[u16]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Map a UTF-16 offset in `text.to_lowercase()` back to the UTF-16 offset of the corresponding
/// original character in `text`, matching `packs/pack-recall-ranking/src/blocks.rs::original_positions`.
fn lower_utf16_to_original_utf16(text: &str, lower_offset: usize) -> usize {
    let (mut original, mut lower) = (0, 0);
    for letter in text.chars() {
        lower += letter.to_lowercase().map(char::len_utf16).sum::<usize>();
        if lower_offset < lower {
            return original;
        }
        original += letter.len_utf16();
    }
    original
}

/// UTF-8 byte offset of the character at UTF-16 code-unit index `unit` (backing up to the start of a
/// surrogate pair if `unit` lands on its trailing unit), matching `blocks.rs::byte_at`.
fn utf16_unit_to_byte(text: &str, unit: usize) -> u32 {
    let mut units = 0;
    let byte = text
        .char_indices()
        .find(|(_, letter)| {
            units += letter.len_utf16();
            units > unit
        })
        .map_or(text.len(), |(byte, _)| byte);
    u32::try_from(byte).expect("row text fits in u32 bytes")
}

/// Independently compute the span window for a non-CJK query over `row_index` in `told.rows`,
/// returning `(corrected_original_utf16_span, legacy_lowercased_utf16_span)`:
/// - The first maps lowercased UTF-16 first-hit offsets back to original-text UTF-16 coordinates
///   (`blocks.rs::original_positions`), chooses the highest-BM25-rarity `[from, from + part)` UTF-16
///   window, and converts those UTF-16 bounds to UTF-8 byte offsets (`blocks.rs::byte_at`).
/// - The second leaves hit offsets in `text.to_lowercase()` UTF-16 coordinates before clamping and
///   converting to UTF-8 byte offsets, matching frozen `unicode_v3_b4000.js:137,258-279`.
fn expected_expanding_row_spans(
    block: &BlockStep,
    told: &ProgramAsked,
    row_index: usize,
) -> (Option<Span>, Option<Span>) {
    let text = &told.rows[row_index].text;
    let part: usize = block.values["part"].parse().expect("part");
    let before: usize = block.values["part_before"].parse().expect("part_before");
    let text_utf16 = text.encode_utf16().count();
    let Some(last) = text_utf16
        .checked_sub(part)
        .filter(|last| part > 0 && *last > 0)
    else {
        return (None, None);
    };

    let terms = non_cjk_query_terms_utf16(block, &told.question);
    let all = told.rows.len() as f64;
    let mut rarity = Vec::with_capacity(terms.len());
    let mut lower_hits = Vec::with_capacity(terms.len());
    let row_lower: Vec<u16> = text.to_lowercase().encode_utf16().collect();
    let all_rows_lower: Vec<Vec<u16>> = told
        .rows
        .iter()
        .map(|row| row.text.to_lowercase().encode_utf16().collect())
        .collect();
    for term in &terms {
        let hold = all_rows_lower
            .iter()
            .filter(|hay| find_first_utf16(hay, term).is_some())
            .count() as f64;
        rarity.push(((all - hold + 0.5) / (hold + 0.5) + 1.0).ln());
        lower_hits.push(find_first_utf16(&row_lower, term));
    }
    let original_hits: Vec<Option<usize>> = lower_hits
        .iter()
        .map(|hit| hit.map(|pos| lower_utf16_to_original_utf16(text, pos)))
        .collect();

    let pick_span = |hits: &[Option<usize>]| -> Option<Span> {
        let mut best = (0.0_f64, None);
        for pos in hits.iter().flatten() {
            let from = pos.saturating_sub(before).min(last);
            let window = from..from + part;
            let weighs: f64 = hits
                .iter()
                .zip(&rarity)
                .filter_map(|(hit, rare)| hit.filter(|pos| window.contains(pos)).map(|_| *rare))
                .sum();
            if weighs > best.0 {
                best = (weighs, Some(from));
            }
        }
        let from_u16 = best.1?;
        let from = utf16_unit_to_byte(text, from_u16);
        let to = utf16_unit_to_byte(text, from_u16 + part);
        (to > from).then_some(Span { from, to })
    };

    (pick_span(&original_hits), pick_span(&lower_hits))
}

/// Compare a block `Decision` (`ours`) against the frozen JavaScript fixture `unicode_v3_b4000.js`
/// (`theirs`, SHA-256 `aacda8e1...`).
///
/// Intentional single divergence (Nyx Option A / `BUG-059`, commit `0ada4776a`):
/// `unicode_v3_b4000.js:137` computes `low = txt.toLowerCase()` and indexes `low` directly when
/// choosing a `Span` window, which shifts UTF-16 offsets whenever `.toLowerCase()` expands UTF-16
/// length (e.g., Turkish `'İ'` U+0130 -> `'i' + '\u{0307}'`). `packs/pack-recall-ranking/src/blocks.rs`
/// (`original_positions`) maps lowercased UTF-16 first-hit offsets back into the original row's
/// UTF-16 coordinates before forming the window and converting to UTF-8 byte offsets (`byte_at`),
/// while splitting off `pairs`/`names`/`trigrams` beforehand so ranking order and scores stay
/// bit-for-bit identical.
///
/// Note on `Span` coordinates: `Span { from, to }` stores UTF-8 byte offsets into `text`
/// (`packs/forms-recall-ranking/src/lib.rs`, produced by `blocks.rs::byte_at`), so byte bounds are
/// `from < to <= text.len()` (enforced via `Span::of(text)`), while the corresponding original-text
/// UTF-16 window offsets satisfy `from_utf16 < to_utf16 <= text.encode_utf16().count()`.
fn assert_matches_tested_decision(
    block: &BlockStep,
    told: &ProgramAsked,
    ours: &Decision,
    theirs: &Decision,
    expanding_divergences: &mut usize,
) {
    assert_eq!(ours.next, theirs.next, "{told:?}");
    assert_eq!(ours.operations.len(), theirs.operations.len(), "{told:?}");
    for (our_op, their_op) in ours.operations.iter().zip(&theirs.operations) {
        match (our_op, their_op) {
            (Operation::Order { rows: our_rows }, Operation::Order { rows: their_rows }) => {
                assert_eq!(our_rows.len(), their_rows.len(), "{told:?}");
                for (our_row, their_row) in our_rows.iter().zip(their_rows) {
                    assert_eq!(our_row.row, their_row.row, "{told:?}");
                    assert_eq!(
                        our_row.score.to_bits(),
                        their_row.score.to_bits(),
                        "row {} score mismatch: {told:?}",
                        our_row.row
                    );
                    assert_eq!(our_row.at, their_row.at, "{told:?}");
                    assert_eq!(our_row.span.is_some(), their_row.span.is_some(), "{told:?}");

                    let row_idx = our_row.row as usize;
                    assert_eq!(told.rows[row_idx].n, our_row.row, "{told:?}");
                    let text = &told.rows[row_idx].text;
                    let text_utf16 = text.encode_utf16().count();
                    let expands_utf16 = text.to_lowercase().encode_utf16().count() != text_utf16;
                    if !expands_utf16 {
                        assert_eq!(
                            our_row.span, their_row.span,
                            "non-expanding row {} span mismatch: {told:?}",
                            our_row.row
                        );
                    } else if let (Some(our_span), Some(their_span)) =
                        (our_row.span, their_row.span)
                    {
                        assert!(
                            our_span.from < our_span.to && (our_span.to as usize) <= text.len(),
                            "expanding row {} byte span {our_span:?} out of bounds 0..={}: {told:?}",
                            our_row.row,
                            text.len()
                        );
                        assert!(
                            our_span.of(text).is_some(),
                            "expanding row {} byte span {our_span:?} is not a valid UTF-8 slice: {told:?}",
                            our_row.row
                        );
                        let our_from_utf16 = text[..our_span.from as usize].encode_utf16().count();
                        let our_to_utf16 = text[..our_span.to as usize].encode_utf16().count();
                        assert!(
                            our_from_utf16 < our_to_utf16 && our_to_utf16 <= text_utf16,
                            "expanding row {} UTF-16 span [{our_from_utf16}..{our_to_utf16}) out of bounds 0..={text_utf16}: {told:?}",
                            our_row.row
                        );
                        if told.question.contains(is_cjk) {
                            assert_eq!(
                                our_span, their_span,
                                "CJK query does not lowercase row {}: {told:?}",
                                our_row.row
                            );
                        } else {
                            let (expected_ours, expected_theirs) =
                                expected_expanding_row_spans(block, told, row_idx);
                            assert_eq!(
                                Some(our_span),
                                expected_ours,
                                "expanding row {} span must match original-text UTF-16 coordinate mapping: {told:?}",
                                our_row.row
                            );
                            assert_eq!(
                                Some(their_span),
                                expected_theirs,
                                "expanding row {} JS fixture span must match un-remapped lowercased UTF-16 indexing: {told:?}",
                                our_row.row
                            );
                        }
                        if our_span != their_span {
                            *expanding_divergences += 1;
                        }
                    }
                }
            }
            (other_ours, other_theirs) => assert_eq!(other_ours, other_theirs, "{told:?}"),
        }
    }
}

/// The question a step is told, and the rows.
fn told(question: String, rows: Vec<RowAsked>) -> ProgramAsked {
    ProgramAsked {
        question,
        round: 1,
        now_ms: 1_790_000_000_000,
        values: BTreeMap::new(),
        rows,
        reader_tokens: None,
    }
}

/// `unicode_v3` has the legs that were tested, and its block does what the tested program does, in the same order and to
/// the last bit of a score, whatever budget it is told: of the talk's own questions, and of questions and rows put
/// together at random of pieces of many scripts. The whole reply is the same, too.
#[test]
fn unicode_v3_decides_and_answers_as_the_program_that_was_tested() {
    for (budget, sum, file) in FILES {
        assert_eq!(sha256(tested(budget).as_bytes()), sum, "{budget}");
        // A variable may name a file that is not on this machine: the sum above stands without it.
        let at_hand = std::env::var_os(file).and_then(|path| std::fs::read_to_string(path).ok());
        if let Some(text) = at_hand {
            assert_eq!(text, tested(budget), "{file}");
        }
    }
    let plan = plan::shipped(V3).expect("it is shipped");
    let program = tested_plan(TESTED);
    assert_eq!(plan.rounds.len(), 1);
    assert_eq!(plan.rounds[0].gather, program.rounds[0].gather);
    let Process::Block(block) = &plan.rounds[0].process else {
        panic!("a block that is shown a part of each row: {plan:?}")
    };

    let filled = Filled::with(&[]);
    let place = &filled.home.place;
    let shown = |text: String| -> String { text.chars().take(1_200).collect() };
    let of_the_talk = |question: &String| {
        let rows = turns().into_iter().take(60).enumerate();
        let rows = rows.map(|(n, text)| row(n, place, shown(text), 30.0 - n as f32 / 8.0, None));
        told(question.clone(), rows.collect())
    };
    let mut asked_of: Vec<ProgramAsked> = TALK.questions.iter().map(of_the_talk).collect();
    let mut seed = 7_u64;
    let mut any = |sorts: usize, pieces: usize| -> String {
        let among = PIECES[..=sorts].join(" ");
        let among: Vec<&str> = among.split(' ').collect();
        let piece = |_| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let drawn = (seed >> 33) as usize;
            let space = [" ", ""][drawn % 2];
            [among[drawn / 2 % among.len()], space].concat()
        };
        (0..pieces).map(piece).collect()
    };
    for case in 0..150 {
        let question = any(case % 3, 1 + case % 8);
        let rows = (0..12).map(|n| {
            let text = any(2, [0, 1, 6, 60, 120, 200][(n + case) % 6]);
            let w = [2.5, 0.5, 0.5, 0.0, 7.1, -1.0, 0.3][(n * 3 + case) % 7];
            let v = [None, Some(0.71), Some(0.2), Some(0.71), Some(0.0)][(n + case) % 5];
            row(n, place, shown(text), w, v)
        });
        asked_of.push(told(question, rows.collect()));
    }
    let both = asked_of
        .iter()
        .flat_map(|told| FILES.map(|(budget, ..)| (budget, told)));
    let theirs = filled.decided(&both.collect::<Vec<_>>());
    let talk_cases = TALK.questions.len();
    let mut expanding_divergences = 0_usize;
    for (case_idx, (told, theirs)) in asked_of.iter().zip(theirs.chunks(2)).enumerate() {
        for (said, budget) in BUDGETS {
            let told = ProgramAsked {
                reader_tokens: said,
                ..told.clone()
            };
            let ours = blocks::decide(block, &told).expect("the plan holds together");
            assert_matches_tested_decision(
                block,
                &told,
                &ours,
                &theirs[usize::from(budget != 4_000)],
                &mut expanding_divergences,
            );
        }
        if case_idx + 1 == talk_cases {
            assert_eq!(
                expanding_divergences, 0,
                "all TALK rows are non-expanding and must match frozen JS bit-for-bit"
            );
        }
    }
    assert!(
        expanding_divergences > 0,
        "expected at least one UTF-16-expanding row span divergence across the 150 synthetic cases"
    );

    for question in &TALK.questions[..4] {
        for (said, budget) in BUDGETS {
            let written = json!({"Written": tested_plan(&tested(budget))});
            let asks = [shipped(V3), written]
                .map(|plan| with(&asked(question, plan), json!({ "reader_tokens": said })));
            let [ours, theirs] = filled.at_one_time(asks);
            assert_eq!(ours, theirs, "{said:?}: {question}");
            assert_eq!(
                (&ours.0["mark"], &ours.0["plan"]["name"]),
                (&json!("Full"), &json!(V3))
            );
        }
    }
}

/// The plan is data: whoever owns the vault reads it at the door with every number and word it goes by, changes one and
/// saves it, and an ask by the saved one goes by the change.
#[test]
fn the_owner_reads_unicode_v3_changes_it_and_keeps_it() {
    let filled = Filled::with(&[]);
    let mut seen = filled
        .home
        .owner("recall.plan.get", json!({ "Effort": V3 }));
    let mut plan = seen["plans"][0]["plan"].take();
    assert_eq!(Some(&read::<Plan>(&plan)), plan::shipped(V3));
    plan["rounds"][0]["process"]["Block"]["values"]["rows_cjk"] = json!("2");
    let kept = json!({ "id": null, "plan": plan });
    let kept = filled.home.owner("recall.plan.save", kept);
    let kept = json!({"Saved": {"plan": kept["saved"]["plan"], "version": null}});
    let [shipped, changed] = [shipped(V3), kept].map(|plan| {
        let (mut reply, _) = filled.ask(&asked(&TALK.questions[1], plan));
        assert_eq!(reply["plan"]["not_run"], json!([]), "{reply}");
        reply["rows"].take()
    });
    let shipped = shipped.as_array().expect("rows");
    assert!(shipped.len() > 2, "{shipped:?}");
    assert_eq!(changed.as_array().map(Vec::as_slice), shipped.get(..2));
}

/// Where nobody names a plan and no vector is at hand an ask at medium answers to the byte as `unicode_v3` by its name.
/// With a vector of the caller's it answers as `medium` by its name does but for the word on the plan, which stands at the
/// end of its bytes: the effort's own is not named. And `medium` by its name answers to the byte what its plan written out
/// does.
#[test]
fn an_ask_at_medium_by_no_plan_runs_by_unicode_v3_and_with_a_vector_by_the_efforts_own() {
    let filled = Filled::with(&[]);
    for question in &TALK.questions[..6] {
        let written = json!({"Written": plan::of_effort(Effort::Medium)});
        let plans = [Value::Null, shipped("medium"), shipped(V3), written];
        let [none, medium, v3, written] = plans.map(|plan| asked(question, plan));
        let by_vector = [&none, &medium].map(|ask| with(ask, json!({ "vector": [1.0, 0.0] })));
        let [own, by_name] = by_vector;
        let asks = [own, by_name, none, v3, medium, written];
        let [own, by_name, none, v3, medium, written] = filled.at_one_time(asks);
        assert_eq!(none, v3, "{question}");
        assert_eq!(medium, written, "{question}");
        for (reply, name) in [(&none.0, V3), (&medium.0, "medium")] {
            assert_eq!(
                (&reply["mark"], &reply["plan"]["name"]),
                (&json!("Full"), &json!(name))
            );
        }
        let ((mut own, own_bytes), (named, bytes)) = (own, by_name);
        assert_eq!(
            (&own["effort"], &own["plan"]),
            (&json!("medium"), &Value::Null)
        );
        own["plan"] = named["plan"].clone();
        assert_eq!(own, named, "{question}");
        let [own_bytes, bytes] = [&own_bytes, &bytes].map(|hex| hex.as_str().expect("hex"));
        assert!(bytes.starts_with(own_bytes), "{question}");
    }
}

/// Eighty Japanese rows of 1,200 characters and more, as many as the leg by the words hands on, are ranked within the fuel
/// a step has by default. No English row holds a word of these questions.
#[test]
fn a_long_japanese_history_is_answered_within_the_default_fuel() {
    let filled = Filled::with(&[]);
    let fuel = filled.home.setting("machine.code_guest.budget");
    assert_eq!(fuel, 2_000_000_000);
    for question in TALK.questions.iter().skip(1).step_by(2) {
        let (reply, _) = filled.ask(&asked(question, shipped(V3)));
        assert_eq!(
            (&reply["mark"], &reply["plan"]["not_run"]),
            (&json!("Full"), &json!([]))
        );
        let words = json!({"round": 1, "leg": "w", "hits": 80});
        assert_eq!(reply["plan"]["legs"][0], words, "{question}");
        let rows = reply["rows"].as_array().expect("rows");
        let japanese = |row: &Value| row["text"].as_str().is_some_and(|text| text.contains('。'));
        assert!(
            !rows.is_empty() && rows.iter().all(japanese),
            "{question}: {reply}"
        );
    }
}

/// The middle one of these times, and the one that 95 of 100 do not pass.
fn p50_p95(mut ms: Vec<f64>) -> (f64, f64) {
    ms.sort_by(f64::total_cmp);
    (ms[ms.len() / 2], ms[(ms.len() * 95).div_ceil(100) - 1])
}

/// The middle and the 95th of 100 of each step these records of the host's log tell, in ms and in their order.
fn steps_of<'a>(records: impl Iterator<Item = &'a str>) -> String {
    let mut steps: Vec<(&str, Vec<f64>)> = Vec::new();
    for step in records.flat_map(str::split_whitespace) {
        let (name, us) = step.split_once('=').expect("a step and its time");
        let ms = us.parse::<f64>().expect("microseconds") / 1_000.0;
        match steps.iter_mut().find(|(step, _)| *step == name) {
            Some((_, times)) => times.push(ms),
            None => steps.push((name, vec![ms])),
        }
    }
    assert!(!steps.is_empty(), "the log tells of the steps");
    let told = steps.into_iter().map(|(name, times)| {
        let (p50, p95) = p50_p95(times);
        format!("{name} {p50:.2} / {p95:.2}")
    });
    told.collect::<Vec<_>>().join(", ")
}

/// The bar: in release the middle ask by `unicode_v3` takes at most 10 ms longer than one by the effort's own plan. Each
/// question is asked by both, each first as often as the other, and timed as a caller at the door waits for it; then by
/// the tested program, which runs in Code Mode's guest: the block runs in none.
#[test]
fn an_ask_by_unicode_v3_is_within_the_speed_bar() {
    const WARMUP: usize = 8;
    let questions = &TALK.questions;
    let asks = 2 * questions.len();
    let mut filled = Filled::with(&[("ONEIRON_STEP_PROFILE", "1")]);
    let written = json!({"Written": tested_plan(TESTED)});
    let plans = [shipped("medium"), shipped(V3), written];
    let of_two = (0..WARMUP + asks).flat_map(|n| [(n, n / 2 % 2), (n, 1 - n / 2 % 2)]);
    let order: Vec<(usize, usize)> = of_two.chain((0..WARMUP + asks).map(|n| (n, 2))).collect();
    let mut took = [Vec::new(), Vec::new(), Vec::new()];
    for (n, which) in &order {
        let question = &questions[n % questions.len()];
        let ask = asked(question, plans[*which].clone());
        let began = Instant::now();
        let (reply, _) = filled.ask(&ask);
        let ms = began.elapsed().as_secs_f64() * 1_000.0;
        assert_eq!(reply["mark"], "Full", "{question}: {reply}");
        if *n >= WARMUP {
            took[*which].push(ms);
        }
    }
    let (default, _) = filled.ask(&asked(&questions[0], Value::Null));
    filled.home.stop();

    let [(today, today_95), (v3, v3_95), (guest, guest_95)] = took.map(p50_p95);
    let build = if cfg!(debug_assertions) {
        "test profile"
    } else {
        "release"
    };
    println!("recall.ask at medium, no vector, {build}, 240 turns, {asks} asks of each plan:");
    println!("  medium     p50 {today:.2} ms, p95 {today_95:.2} ms");
    println!("  unicode_v3 p50 {v3:.2} ms, p95 {v3_95:.2} ms");
    let log = std::fs::read_to_string(filled.home.file("host.log")).expect("host.log");
    let told = |record: &str| -> Vec<&str> {
        let lines = log.lines().filter_map(|line| line.strip_prefix(record));
        lines.collect()
    };
    let steps = told("host.steps: recall.ask ");
    assert_eq!(steps.len(), order.len() + 1, "one of each ask");
    for (which, name) in ["medium", V3].into_iter().enumerate() {
        let its = order.iter().zip(&steps);
        let its = its.filter(|((n, of), _)| *n >= WARMUP && *of == which);
        // The reads of a call are a count, and stand at the end.
        let its = its.map(|(_, record)| record.split(" reads=").next().unwrap());
        println!(
            "  {name:<10} p50 / p95 of its host.steps in ms: {}",
            steps_of(its)
        );
    }
    let guests = told("host.guest: recall.ask runs=1 ");
    assert_eq!(
        guests.len(),
        WARMUP + asks,
        "a guest runs the tested program alone"
    );
    let its = steps_of(guests.into_iter().skip(WARMUP));
    println!("  the tested program {guest:.2} / {guest_95:.2} ms, its host.guest: {its}");

    assert_eq!(default["plan"]["name"], V3, "{default}");
    // Another profile's times say nothing of the bar.
    assert!(
        cfg!(debug_assertions) || v3 <= today + BAR_MS,
        "OVER_SPEED_BAR: unicode_v3 {v3:.2} ms, medium {today:.2} ms, and the bar is {BAR_MS} ms more"
    );
}

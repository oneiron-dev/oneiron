//! A row too long to serve whole is served as the passage of it that bears on the question, with the whole one step
//! away; and on the caller's word the rows of an answer are spread over time.

use crate::set_up::*;
use core_gate::types::CallAnswer;
use core_memory::shapes::KIND_CLAIM;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, hex};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_recall_ranking::forms::{
    AskArgs, Clock, Cut, CutWhy, Empty, Mark, Read, ReadMade, Reply, Served, ServedText, Step,
    StepArgs, TimeWindow, Why,
};
use pack_recall_ranking::{keys, verbs};
use proofs_host::{Vault, decode};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

const TODAY: u64 = 1_797_984_000_000;
const DAY: u64 = 86_400_000;

fn tokens(text: &str) -> usize {
    tiktoken_rs::o200k_base_singleton().count_ordinary(text)
}

/// About `tokens` tokens of talk that begin with `head`, hold `words` in their middle and speak of no bird besides.
fn talk(head: &str, words: &str, tokens: usize) -> String {
    let field = " Water stood in the lower field and nothing was sown there.".repeat(tokens / 26);
    format!("{head}{field} We saw {words}.{field}")
}

/// The output of an ask by the Owner, as it is.
fn output(vault: &mut Vault, asked: &AskArgs) -> Vec<u8> {
    match ask_answer(vault, None, asked, home()) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("the ask was not answered: {other:?}"),
    }
}

/// The output of a step by the Owner (`None`) or a person on the device, at `place`.
fn step_output(
    vault: &mut Vault,
    (who, place): (Option<KeyHandle>, Place),
    handle: Option<Vec<u8>>,
    step: Step,
) -> Vec<u8> {
    let args = postcard::to_allocvec(&StepArgs { handle, step }).expect("plain data");
    let frame = ActInput {
        place: Some(place),
        args,
        ..ActInput::default()
    };
    match vault.call(who, verbs::STEP, frame, place) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("the step was not answered: {other:?}"),
    }
}

fn step(vault: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> Reply {
    decode(&step_output(vault, (None, home()), handle, step))
}

fn keys_of(reply: &Reply) -> Vec<RowKey> {
    reply.rows.iter().map(|row| row.key.clone()).collect()
}

#[test]
fn recall_step_expand_returns_document_ladder_sections_and_text() {
    use core_gate::core_body::part_a::memory::{
        DocumentEdited, EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput,
    };
    use core_pack_api::rows::memory::{EntityId, Source};
    use core_pack_api::rows::scope::level;
    use pack_recall_ranking::{body, declaration};
    use proofs_host::Build;

    // The brief of a task is a Memory text document, separate from its label.
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&pack_tasks::declaration());
    let task = PutEntityInput {
        kind: pack_tasks::kinds::TASK,
        origin: b"survey".to_vec(),
        label: "Survey".into(),
        fields: Default::default(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    let key: RowKey = vault.owner_at(PUT_ENTITY, &task, home());
    let id = Id::from_stored(&key.key).expect("the task's id");
    let section = "# Birds\n\nA heron\n\nTwo gulls";
    let text = format!("May\n\n{section}\n\n# Fish\n\nOne pike");
    let edit = EditDocumentInput {
        entity: EntityId(id),
        offset: 0,
        remove: 0,
        insert: text.clone(),
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let _: DocumentEdited = vault.owner_at(EDIT_DOCUMENT, &edit, home());

    let search = step(&mut vault, None, Step::Search(light("survey")));
    let reference = format!("doc-section:{}:1", id.to_hex());
    let open = |reference: &str| Step::Expand {
        reference: reference.into(),
    };
    let part = step(&mut vault, search.handle.clone(), open(&reference));
    assert_eq!(part.handle, search.handle);
    assert_eq!(part.rows[0].text, section);
    let Some(ServedText::Passage { whole }) = part.served_as.as_ref().map(|s| &s.texts[0]) else {
        panic!("the section must name its document");
    };
    assert_eq!(whole, &format!("doc-text:{}", id.to_hex()));
    let full = step(&mut vault, part.handle.clone(), open(whole));
    assert_eq!(full.rows[0].text, text);
    for reply in [&part, &full] {
        assert_eq!(reply.mark, Mark::Full);
        assert!(reply.why.is_empty());
        assert_eq!(keys_of(reply), [key.clone()]);
        assert_eq!(
            reply.reads,
            [ReadMade {
                read: Read::Ladder,
                hits: 1
            }]
        );
    }

    // The owner can read both places, but this search stays within one of them.
    let restricted = AskArgs {
        inside: vec![elsewhere()],
        ..light("survey")
    };
    let other = step(&mut vault, None, Step::Search(restricted));
    let outside = step(&mut vault, other.handle, open(whole));
    assert!(outside.rows.is_empty() && outside.empty.is_some());

    // Even the owner's handle and exact references give a different reader no access.
    let member = vault.let_in("birder", Some(elsewhere()));
    let reader = (Some(member.key), elsewhere());
    let missing = format!("doc-section:{}:9", id.to_hex());
    let empty = step(&mut vault, search.handle.clone(), open(&missing));
    assert!(empty.rows.is_empty() && empty.empty.is_some());
    assert_eq!(
        empty.reads,
        [ReadMade {
            read: Read::Ladder,
            hits: 0
        }]
    );
    for name in [&reference, whole] {
        let hidden = step_output(&mut vault, reader, search.handle.clone(), open(name));
        assert_eq!(decode::<Reply>(&hidden), empty);
    }
}

/// A row longer than the passage length is served as the piece of it that speaks of what was asked, not as its head, and
/// the reply says so and what opens the whole; a short one is whole. The rows, their order and their scores are those of
/// whole rows. A passage is of the row as the reader is given it at that moment: one who is not given the row is served
/// and opens nothing, no row anywhere holds a copy of it, and an erased row leaves none; the answer does not tell an
/// erased row from a withheld one.
#[test]
fn long_row_serves_matching_middle_passage_and_steps_to_whole() {
    let mut vault = opened();
    vault.machine.at(TODAY - DAY);
    let middle = "a grey heron by the weir";
    let words = talk("What did we say that day?", middle, 2_000);
    let long = record(&mut vault, "long", &words);
    let short = record(&mut vault, "short", "a heron by the river");
    let rows_that_hold_it = vault.tables_holding(middle.as_bytes());
    vault.reopen();

    // The two asks in one second: recency counts seconds.
    vault.machine.at(TODAY);
    let asked = light("what did we say about the heron?");
    vault.put_setting(keys::PASSAGE_TOKENS, Value::Int(0));
    let whole = ask(&mut vault, &asked);
    vault.clear_setting(keys::PASSAGE_TOKENS);
    let reply = ask(&mut vault, &asked);
    let ranking = |reply: &Reply| -> Vec<_> {
        let rows = reply.rows.iter();
        rows.map(|row| (row.key.clone(), row.score, row.parts.clone()))
            .collect()
    };
    assert_eq!(ranking(&reply), ranking(&whole));
    assert_eq!(reply.rows.len(), 2);

    let at = keys_of(&reply)
        .iter()
        .position(|key| *key == long)
        .expect("the long row is served");
    let passage = &reply.rows[at].text;
    assert!(
        passage.contains(middle) && words.contains(passage),
        "{passage}"
    );
    assert!(!passage.contains("that day"), "not its head: {passage}");
    assert!((200..=256).contains(&tokens(passage)), "{passage}");
    let texts = reply.served_as.expect("a passage is told").texts;
    let ServedText::Passage { whole: reference } = &texts[at] else {
        panic!("{texts:?}")
    };
    let other = (&texts[1 - at], reply.rows[1 - at].text.as_str());
    assert_eq!(other, (&ServedText::Whole, "a heron by the river"));
    let mut written = |form: &str| {
        let asked = AskArgs {
            form: Some(form.into()),
            ..asked.clone()
        };
        ask(&mut vault, &asked).text.expect("the rows as text")
    };
    let text = written("txt");
    assert!(
        text.contains(&format!("[memory.record, passage] {passage}\n")),
        "{text}"
    );
    assert!(
        text.contains("[memory.record] a heron by the river\n"),
        "{text}"
    );
    let json: serde_json::Value = serde_json::from_str(&written("json")).expect("json");
    assert_eq!(json["memory.record"][at]["whole"], reference.as_str());

    let open = || Step::Expand {
        reference: reference.clone(),
    };
    let whole = step(&mut vault, None, open());
    assert_eq!(
        (keys_of(&whole), whole.mark),
        (vec![long.clone()], Mark::Full)
    );
    assert_eq!(whole.rows[0].text, words);
    let member = vault.let_in("member-c", Some(elsewhere()));
    let her = (Some(member.key), elsewhere());
    let hers: Reply = decode(&step_output(
        &mut vault,
        her,
        None,
        Step::Search(asked.clone()),
    ));
    assert!(hers.rows.is_empty() && hers.served_as.is_none(), "{hers:?}");
    let withheld: Reply = decode(&step_output(&mut vault, her, None, open()));
    assert!(
        withheld.rows.is_empty() && withheld.empty.is_some(),
        "{withheld:?}"
    );
    assert_eq!(vault.tables_holding(middle.as_bytes()), rows_that_hold_it);
    vault.reopen();

    vault.erase(&long, home());
    let reply = ask(&mut vault, &asked);
    assert_eq!((keys_of(&reply), &reply.served_as), (vec![short], &None));
    assert_eq!(step(&mut vault, None, open()), withheld);

    // A claim withdrawn since it was served is named, not opened.
    let subject = person(&mut vault, "member-a");
    let key = claim(&mut vault, subject, "preference.bird", "herons", "c1");
    withdraw(&mut vault, &key);
    let reference = format!("{}/{}", key.table, hex::encode(&key.key));
    let withdrawn = step(&mut vault, None, Step::Expand { reference });
    let cut = Cut {
        key,
        why: CutWhy::Withdrawn,
    };
    assert_eq!((withdrawn.rows, withdrawn.cut), (Vec::new(), vec![cut]));
}

/// The budget counts what is served: of twenty turns of about 2,000 tokens, four fit 8,192 tokens whole and all twenty as
/// passages. A budget shorter than a passage, and than every row, cuts none of them for good: over the steps each is
/// served once, as a passage which that budget holds. Prints the time of an ask of the twenty, whole and as passages.
#[test]
fn twenty_long_turns_all_fit_reader_budget_as_passages() {
    let mut vault = opened();
    for n in 0..20 {
        let words = talk("We met again.", &format!("a heron at post {n}"), 2_000);
        assert!(
            (1_700..2_048).contains(&tokens(&words)),
            "{}",
            tokens(&words)
        );
        record(&mut vault, &format!("t{n}"), &words);
    }
    let asked = AskArgs {
        rows: Some(20),
        reader_tokens: Some(8_192),
        ..light("heron")
    };
    let mut timed = |whole_rows: bool| {
        if whole_rows {
            vault.put_setting(keys::PASSAGE_TOKENS, Value::Int(0));
        }
        let mut answers = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            let reply = ask(&mut vault, &asked);
            answers.push((start.elapsed(), reply));
        }
        let fastest = answers.iter().map(|(took, _)| *took).min();
        (fastest.unwrap_or(Duration::MAX), answers.remove(0).1)
    };
    let (after, reply) = timed(false);
    let (before, whole) = timed(true);
    vault.clear_setting(keys::PASSAGE_TOKENS);
    println!("one ask of 20 turns of about 2,000 tokens: whole {before:?}, passages {after:?}");
    assert_eq!((whole.rows.len(), whole.cut.len()), (4, 16));
    assert_eq!((reply.rows.len(), reply.cut.len()), (20, 0));
    let spent = |reply: &Reply| -> usize { reply.rows.iter().map(|row| tokens(&row.text)).sum() };
    assert!(spent(&reply) <= 8_192);
    assert!(
        reply
            .rows
            .iter()
            .all(|row| row.text.contains("a heron at post"))
    );
    let texts = reply.served_as.expect("each is told").texts;
    assert!(
        texts
            .iter()
            .all(|text| matches!(text, ServedText::Passage { .. })),
        "{texts:?}"
    );

    let brief = record(&mut vault, "brief", &talk("Later.", "the heron again", 150));
    let few = AskArgs {
        reader_tokens: Some(100),
        ..asked
    };
    let mut reply = step(&mut vault, None, Step::Search(few));
    let mut served = BTreeSet::new();
    while !reply.rows.is_empty() {
        assert!(spent(&reply) <= 100, "{:?}", reply.rows);
        assert!(
            reply.rows.iter().all(|row| row.text.contains("heron")),
            "{:?}",
            reply.rows
        );
        assert!(
            keys_of(&reply).into_iter().all(|key| served.insert(key)),
            "each row once"
        );
        reply = step(&mut vault, reply.handle, Step::Continue);
    }
    assert!(served.len() == 21 && served.contains(&brief), "{served:?}");
}

/// With no number of rows said an ask serves its best rows until the reader's budget is full, to within one passage, and
/// names that budget and no ceiling. Twenty rows are twenty still, whether the caller says so or the Setting: one reply to
/// the byte. A Widen of an ask the budget cut serves more, where a number of rows was said and where none was.
#[test]
fn an_ask_that_says_no_rows_fills_the_readers_budget_and_a_widen_serves_more() {
    let mut vault = opened();
    vault.machine.at(TODAY - DAY);
    for n in 0..60 {
        let words = talk("We met again.", &format!("a heron at post {n}"), 2_000);
        record(&mut vault, &format!("t{n}"), &words);
    }
    // The two asks in one second: recency counts seconds.
    vault.machine.at(TODAY);
    let asked = |rows| AskArgs {
        rows,
        reader_tokens: Some(8_192),
        ..light("heron")
    };
    let twenty = output(&mut vault, &asked(Some(20)));
    vault.put_setting(keys::ROWS_DEFAULT, Value::Int(20));
    assert_eq!(output(&mut vault, &asked(None)), twenty);
    vault.clear_setting(keys::ROWS_DEFAULT);
    assert_eq!(decode::<Reply>(&twenty).rows.len(), 20);

    for rows in [None, Some(60)] {
        let first = step(&mut vault, None, Step::Search(asked(rows)));
        let spent: usize = first.rows.iter().map(|row| tokens(&row.text)).sum();
        assert!((8_192 - 256..=8_192).contains(&spent), "{rows:?}: {spent}");
        let cut = &first.cut;
        assert_eq!((first.rows.len() + cut.len(), &first.why), (60, &vec![]));
        assert!(cut.iter().all(|cut| cut.why == CutWhy::ReaderBudget));
        let wider = step(&mut vault, first.handle, Step::Widen);
        assert!(wider.rows.len() > first.rows.len(), "{rows:?}: {wider:?}");
    }
}

/// The budget a vault's own Setting holds cuts an ask that says 0 rows as it cuts one that says none: one reply to the
/// byte, for which nothing past the rows that fill it was read.
#[test]
fn an_ask_that_says_0_rows_is_cut_by_the_vaults_budget_as_one_that_says_none() {
    let mut vault = opened();
    vault.machine.at(TODAY - DAY);
    for n in 0..20 {
        let words = talk("We met again.", &format!("a heron at post {n}"), 2_000);
        record(&mut vault, &format!("t{n}"), &words);
    }
    // The two asks in one second: recency counts seconds.
    vault.machine.at(TODAY);
    let [none, zero] = [None, Some(0)].map(|rows| {
        let asked = AskArgs {
            rows,
            ..light("heron")
        };
        output(&mut vault, &asked)
    });
    assert_eq!(none, zero);
    let reply: Reply = decode(&zero);
    let read: Vec<Read> = reply.reads.iter().map(|made| made.read).collect();
    assert_eq!((reply.rows.len(), read), (15, vec![Read::Words]));
}

/// A reply as its callers spelt it before a row could be served as a passage, and the ask and the rows passed over that
/// a step's handle held then.
type ReplyOfElevenFields = (
    Mark,
    Vec<Why>,
    String,
    Vec<Served>,
    Vec<Cut>,
    u32,
    Option<Empty>,
    Vec<ReadMade>,
    Option<Id>,
    Option<String>,
    Option<Vec<u8>>,
);
type HandleOfTwelveFieldsAndASet = (
    (
        String,
        Option<Vec<f32>>,
        Option<Id>,
        Vec<Name>,
        Vec<RowKey>,
        Option<TimeWindow>,
    ),
    (
        Option<String>,
        Option<u32>,
        Option<String>,
        Option<u64>,
        Option<u64>,
        Option<String>,
    ),
    BTreeSet<RowKey>,
);

/// `bytes` read as a `T`, with nothing left over.
fn exactly<T: DeserializeOwned>(bytes: &[u8]) -> T {
    let (read, rest) = postcard::take_from_bytes(bytes).expect("the form of before");
    assert!(
        rest.is_empty(),
        "{} bytes more than the form of before",
        rest.len()
    );
    read
}

/// With whole rows selected a reply is what it was, byte for byte: every text whole, the budget spent on whole rows, a row
/// longer than all of it cut for good, and the form and the handle of a step with nothing after their fields. So is the
/// default's reply where no row is longer than a passage.
#[test]
fn passage_setting_whole_rows_matches_today_byte_for_byte() {
    let mut vault = opened();
    vault.machine.at(TODAY - DAY);
    let short = record(&mut vault, "short", "a heron by the river");
    // The two asks in one second: recency counts seconds.
    vault.machine.at(TODAY);
    let form = Some("txt".to_string());
    let asked = AskArgs {
        form,
        reader_tokens: Some(3_000),
        ..light("heron")
    };
    let by_default = output(&mut vault, &asked);
    assert_eq!(exactly::<ReplyOfElevenFields>(&by_default).3.len(), 1);
    vault.put_setting(keys::PASSAGE_TOKENS, Value::Int(0));
    assert_eq!(output(&mut vault, &asked), by_default);

    let texts = [("One.", 2_000), ("Two.", 2_000), ("Three.", 4_000)];
    let texts = texts.map(|(head, tokens)| talk(head, "a heron", tokens));
    let [one, two, three] = texts
        .each_ref()
        .map(|text| record(&mut vault, &text[..6], text));
    let owner = (None, home());
    let first = step_output(&mut vault, owner, None, Step::Search(asked));
    let (_, _, _, rows, cut, _, _, _, _, text, handle) = exactly::<ReplyOfElevenFields>(&first);
    let whole = |row: &Served| row.key == short || texts.contains(&row.text);
    assert!(rows.len() == 2 && rows.iter().all(whole), "{rows:?}");
    assert!(
        cut.len() == 2 && cut.iter().all(|cut| cut.why == CutWhy::ReaderBudget),
        "{cut:?}"
    );
    let lines = rows.iter().enumerate();
    let lines = lines.map(|(n, row)| format!("{}. [memory.record] {}\n", n + 1, row.text));
    assert_eq!(text, Some(lines.collect()));
    let handle = handle.expect("a step's handle");
    let (_, _, passed_over) = exactly::<HandleOfTwelveFieldsAndASet>(&handle);
    assert!(
        passed_over.len() == 3 && passed_over.contains(&three),
        "{passed_over:?}"
    );

    let next = step_output(&mut vault, owner, Some(handle), Step::Continue);
    let (_, _, _, rows, cut, ..) = exactly::<ReplyOfElevenFields>(&next);
    let left = [one, two]
        .into_iter()
        .filter(|key| !passed_over.contains(key));
    assert!(
        left.eq(rows.into_iter().map(|row| row.key)) && cut.is_empty(),
        "{cut:?}"
    );
}

/// Five sessions on five days, the last of thirty rows that match and the others of two each. The best ten rows are all
/// of the last; spread over five stretches, each session is among the ten, its best rows first, and the reply says so. A
/// step goes on from there.
#[test]
fn caller_spread_across_five_days_includes_all_sessions() {
    let mut vault = opened();
    let mut day_of = BTreeMap::new();
    for day in 0..5 {
        vault.machine.at(TODAY + day * DAY);
        for n in 0..if day == 4 { 30 } else { 2 } {
            let text = match day {
                4 => format!("heron {n}"),
                _ => format!("early that morning we saw a heron far off in the reeds, {n}"),
            };
            day_of.insert(record(&mut vault, &format!("d{day} n{n}"), &text), day);
        }
    }
    let asked = |rows, spread_stretches| AskArgs {
        rows: Some(rows),
        spread_stretches,
        ..light("heron")
    };
    let of_day = |reply: &Reply, day: u64| -> Vec<RowKey> {
        keys_of(reply)
            .into_iter()
            .filter(|key| day_of[key] == day)
            .collect()
    };
    let best_first = ask(&mut vault, &asked(38, None));
    let ten = ask(&mut vault, &asked(10, None));
    assert_eq!(
        keys_of(&ten),
        of_day(&best_first, 4)[..10],
        "the best ten are all of one day"
    );
    assert_eq!(ten.served_as, None);

    let spread = step(&mut vault, None, Step::Search(asked(10, Some(5))));
    for day in 0..5 {
        assert_eq!(
            of_day(&spread, day),
            of_day(&best_first, day)[..2],
            "day {day}"
        );
    }
    let first_turns: BTreeSet<u64> = keys_of(&spread)[..5]
        .iter()
        .map(|key| day_of[key])
        .collect();
    assert_eq!(
        first_turns.len(),
        5,
        "each day has its turn before any has a second"
    );
    let said = spread
        .served_as
        .expect("the reply says that the rows are spread");
    assert_eq!(
        (said.spread_stretches, said.texts),
        (Some(5), vec![ServedText::Whole; 10])
    );

    let next = step(&mut vault, spread.handle, Step::Continue);
    assert_eq!(
        keys_of(&next),
        of_day(&best_first, 4)[2..12],
        "the other days are served out"
    );
    assert_eq!(
        next.served_as.and_then(|said| said.spread_stretches),
        Some(5)
    );
}

/// The time of a row is when what it says occurred: claims all learned today, which hold from five different days, are
/// spread over those days. A window is cut into equal stretches, and one that holds no row takes no turn.
#[test]
fn a_spread_goes_by_the_time_a_claim_holds_and_cuts_a_window_into_equal_parts() {
    let mut vault = opened();
    vault.machine.at(TODAY);
    let subject = person(&mut vault, "member-a");
    let from = TODAY - 100 * DAY;
    let mut day_of = BTreeMap::new();
    for day in 0..5 {
        let at = Some(Moment(from + day * DAY + DAY / 3));
        let holds = Window {
            from: at,
            until: None,
        };
        for n in 0..if day == 4 { 12 } else { 2 } {
            let value = match day {
                4 => format!("heron {n}"),
                _ => format!("a heron far off in the reeds early in the morning, {n}"),
            };
            let origin = format!("d{day} n{n}");
            let key = claim_that_holds(&mut vault, subject, "seen.bird", &value, &origin, holds);
            day_of.insert(key, day);
        }
    }
    let (from_ms, until_ms) = (Some(from), Some(from + 5 * DAY));
    let window = Some(TimeWindow {
        from_ms,
        until_ms,
        clock: Clock::Occurred,
    });
    for (window, stretches) in [(None, 5), (window, 5), (window, 15)] {
        let asked = AskArgs {
            kinds: vec![KIND_CLAIM],
            rows: Some(10),
            window,
            spread_stretches: Some(stretches),
            ..light("heron")
        };
        let reply = ask(&mut vault, &asked);
        let mut days: Vec<u64> = keys_of(&reply).iter().map(|key| day_of[key]).collect();
        days.sort_unstable();
        assert_eq!(
            days,
            [0, 0, 1, 1, 2, 2, 3, 3, 4, 4],
            "{window:?} {stretches}"
        );
        assert_eq!(
            reply.served_as.and_then(|said| said.spread_stretches),
            Some(5)
        );
    }
}

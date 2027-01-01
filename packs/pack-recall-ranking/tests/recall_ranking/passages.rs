use crate::legacy::{LegacyReply, LegacyServed};
use crate::set_up::*;
use core_memory::shapes::KIND_CLAIM;
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{
    AskArgs, Clock, Cut, CutWhy, Mark, Read, ReadMade, Reply, ServedText, Step, StepArgs,
    TimeWindow,
};
use pack_recall_ranking::{keys, verbs};
use proofs_host::{LetIn, Vault, decode, done};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

fn tokens(text: &str) -> usize {
    tiktoken_rs::o200k_base_singleton().count_ordinary(text)
}

fn talk(head: &str, words: &str, tokens: usize) -> String {
    let field = " Water stood in the lower field and nothing was sown there.".repeat(tokens / 26);
    format!("{head}{field} We saw {words}.{field}")
}

fn output(vault: &mut Vault, asked: &AskArgs) -> Vec<u8> {
    done(ask_answer(vault, None, asked, home()), &verbs::ASK).0
}

fn step_output(
    vault: &mut Vault,
    (who, place): (Option<LetIn>, Place),
    handle: Option<Vec<u8>>,
    step: Step,
) -> Vec<u8> {
    let call = vault.call_at(who, verbs::STEP, &StepArgs { handle, step }, place);
    done(call, &verbs::STEP).0
}

#[test]
fn recall_step_expand_returns_document_ladder_sections_and_text() {
    use core_gate::core_body::part_a::memory::{DocumentEdited, EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::Source;

    let (mut vault, key, entity) = task();
    let id = entity.0.to_hex();
    let section = "# Birds\n\nA heron\n\nTwo gulls";
    let text = format!("May\n\n{section}\n\n# Fish\n\nOne pike");
    let edit = EditDocumentInput {
        entity,
        offset: 0,
        remove: 0,
        insert: text.clone(),
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let _: DocumentEdited = vault.owner_at(EDIT_DOCUMENT, &edit, home());

    let search = step(&mut vault, None, Step::Search(light("survey")));
    let reference = format!("doc-section:{id}:1");
    let open = |reference: &str| Step::Expand {
        reference: reference.into(),
    };
    let part = step(&mut vault, search.handle.clone(), open(&reference));
    assert_eq!(part.handle, search.handle);
    assert_eq!(part.rows[0].text, section);
    let Some(ServedText::Passage { whole }) = part.served_as.as_ref().map(|s| &s.texts[0]) else {
        panic!("the section must name its document");
    };
    assert_eq!(whole, &format!("doc-text:{id}"));
    let full = step(&mut vault, part.handle.clone(), open(whole));
    assert_eq!(full.rows[0].text, text);
    let ladder = |hits| {
        [ReadMade {
            read: Read::Ladder,
            hits,
        }]
    };
    for reply in [&part, &full] {
        assert_eq!(reply.mark, Mark::Full);
        assert!(reply.why.is_empty());
        assert_eq!(served(reply), [&key]);
        assert_eq!(reply.reads, ladder(1));
    }

    let restricted = AskArgs {
        inside: vec![elsewhere()],
        ..light("survey")
    };
    let other = step(&mut vault, None, Step::Search(restricted));
    let outside = step(&mut vault, other.handle, open(whole));
    assert!(outside.rows.is_empty() && outside.empty.is_some());

    let member = vault.let_in("birder", Some(elsewhere()));
    let reader = (Some(member), elsewhere());
    let missing = format!("doc-section:{id}:9");
    let empty = step(&mut vault, search.handle.clone(), open(&missing));
    assert!(empty.rows.is_empty() && empty.empty.is_some());
    assert_eq!(empty.reads, ladder(0));
    for name in [&reference, whole] {
        let hidden = step_output(&mut vault, reader, search.handle.clone(), open(name));
        assert_eq!(decode::<Reply>(&hidden), empty);
    }
}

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

    let at = reply
        .rows
        .iter()
        .position(|row| row.key == long)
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
    assert_eq!((served(&whole), whole.mark), (vec![&long], Mark::Full));
    assert_eq!(whole.rows[0].text, words);
    let member = vault.let_in("member-c", Some(elsewhere()));
    let her = (Some(member), elsewhere());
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
    assert_eq!((served(&reply), &reply.served_as), (vec![&short], &None));
    assert_eq!(step(&mut vault, None, open()), withheld);

    let subject = person(&mut vault, "member-a");
    let key = claim(&mut vault, subject, "preference.bird", "herons", "c1");
    withdraw(&mut vault, &key);
    let withdrawn = step(&mut vault, None, expand(&key));
    let cut = Cut {
        key,
        why: CutWhy::Withdrawn,
    };
    assert_eq!((withdrawn.rows, withdrawn.cut), (Vec::new(), vec![cut]));
}

fn long_turns(vault: &mut Vault, count: usize) -> BTreeSet<RowKey> {
    (0..count)
        .map(|n| {
            let words = talk("We met again.", &format!("a heron at post {n}"), 2_000);
            assert!((1_700..2_048).contains(&tokens(&words)));
            record(vault, &format!("t{n}"), &words)
        })
        .collect()
}

fn spent(reply: &Reply) -> usize {
    reply.rows.iter().map(|row| tokens(&row.text)).sum()
}

#[test]
fn twenty_long_turns_all_fit_reader_budget_as_passages() {
    let mut v = opened();
    let mut expected = long_turns(&mut v, 20);
    let asked = AskArgs {
        rows: Some(20),
        reader_tokens: Some(8192),
        ..light("heron")
    };
    for (limit, rows) in [(None, 20), (Some(0), 4)] {
        if let Some(n) = limit {
            v.put_setting(keys::PASSAGE_TOKENS, Value::Int(n));
        }
        let reply = ask(&mut v, &asked);
        for _ in 1..7 {
            assert_eq!(ask(&mut v, &asked), reply);
        }
        assert_eq!((reply.rows.len(), reply.cut.len()), (rows, 20 - rows));
        assert!(spent(&reply) <= 8192);
        assert!(
            reply
                .rows
                .iter()
                .all(|row| row.text.contains("a heron at post"))
        );
        if limit.is_none() {
            let texts = reply.served_as.unwrap().texts;
            assert_eq!(texts.len(), 20);
            assert!(
                texts
                    .iter()
                    .all(|text| matches!(text, ServedText::Passage { .. }))
            );
        }
    }
    v.clear_setting(keys::PASSAGE_TOKENS);
    expected.insert(record(
        &mut v,
        "brief",
        &talk("Later.", "the heron again", 150),
    ));
    let few = AskArgs {
        reader_tokens: Some(100),
        ..asked
    };
    let mut reply = step(&mut v, None, Step::Search(few));
    while !reply.rows.is_empty() {
        assert!(spent(&reply) <= 100);
        for row in reply.rows {
            assert!(row.text.contains("heron"));
            assert!(
                expected.remove(&row.key),
                "unexpected or repeated row {:?}",
                row.key
            );
        }
        reply = step(&mut v, reply.handle, Step::Continue);
    }
    assert!(expected.is_empty(), "missing {expected:?}");
}

fn yesterday(count: usize) -> Vault {
    let mut v = opened();
    v.machine.at(TODAY - DAY);
    long_turns(&mut v, count);
    v.machine.at(TODAY);
    v
}

#[test]
fn an_ask_that_says_no_rows_fills_the_readers_budget_and_a_widen_serves_more() {
    let mut vault = yesterday(60);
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
        let spent = spent(&first);
        assert!((8_192 - 256..=8_192).contains(&spent), "{rows:?}: {spent}");
        let cut = &first.cut;
        assert_eq!((first.rows.len() + cut.len(), &first.why), (60, &vec![]));
        assert!(cut.iter().all(|cut| cut.why == CutWhy::ReaderBudget));
        let wider = step(&mut vault, first.handle, Step::Widen);
        assert!(wider.rows.len() > first.rows.len(), "{rows:?}: {wider:?}");
    }
}

#[test]
fn an_ask_that_says_0_rows_is_cut_by_the_vaults_budget_as_one_that_says_none() {
    let mut vault = yesterday(20);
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

type LegacyHandle = (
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

fn exactly<T: DeserializeOwned>(bytes: &[u8]) -> T {
    let (read, rest) = postcard::take_from_bytes(bytes).expect("the form of before");
    assert!(
        rest.is_empty(),
        "{} bytes more than the form of before",
        rest.len()
    );
    read
}

#[test]
fn passage_setting_whole_rows_matches_today_byte_for_byte() {
    let mut vault = opened();
    vault.machine.at(TODAY - DAY);
    let short = record(&mut vault, "short", "a heron by the river");
    vault.machine.at(TODAY);
    let form = Some("txt".to_string());
    let asked = AskArgs {
        form,
        reader_tokens: Some(3_000),
        ..light("heron")
    };
    let by_default = output(&mut vault, &asked);
    assert_eq!(exactly::<LegacyReply>(&by_default).3.len(), 1);
    vault.put_setting(keys::PASSAGE_TOKENS, Value::Int(0));
    assert_eq!(output(&mut vault, &asked), by_default);

    let texts = [("One.", 2_000), ("Two.", 2_000), ("Three.", 4_000)];
    let texts = texts.map(|(head, tokens)| talk(head, "a heron", tokens));
    let [one, two, three] = texts
        .each_ref()
        .map(|text| record(&mut vault, &text[..6], text));
    let owner = (None, home());
    let first = step_output(&mut vault, owner, None, Step::Search(asked));
    let (_, _, _, rows, cut, _, _, _, _, text, handle) = exactly::<LegacyReply>(&first);
    let whole = |row: &LegacyServed| row.key == short || texts.contains(&row.text);
    assert!(rows.len() == 2 && rows.iter().all(whole), "{rows:?}");
    assert!(
        cut.len() == 2 && cut.iter().all(|cut| cut.why == CutWhy::ReaderBudget),
        "{cut:?}"
    );
    let lines = rows.iter().enumerate();
    let lines = lines.map(|(n, row)| format!("{}. [memory.record] {}\n", n + 1, row.text));
    assert_eq!(text, Some(lines.collect()));
    let handle = handle.expect("a step's handle");
    let (_, _, passed_over) = exactly::<LegacyHandle>(&handle);
    assert!(
        passed_over.len() == 3 && passed_over.contains(&three),
        "{passed_over:?}"
    );

    let next = step_output(&mut vault, owner, Some(handle), Step::Continue);
    let (_, _, _, rows, cut, ..) = exactly::<LegacyReply>(&next);
    let left = [one, two]
        .into_iter()
        .filter(|key| !passed_over.contains(key));
    assert!(
        left.eq(rows.into_iter().map(|row| row.key)) && cut.is_empty(),
        "{cut:?}"
    );
}

#[test]
fn caller_spread_across_five_days_includes_all_sessions() {
    let mut vault = opened();
    // The latest day alone fills the ordinary 80-row read.
    let mut day_of = BTreeMap::new();
    for day in 0..5 {
        vault.machine.at(TODAY + day * DAY);
        for n in 0..if day == 4 { 90 } else { 2 } {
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
    let best_first = ask(&mut vault, &asked(98, None));
    let mut expected = [const { Vec::new() }; 5];
    for key in served(&best_first) {
        expected[day_of[key] as usize].push(key);
    }
    let ten = ask(&mut vault, &asked(10, None));
    assert_eq!(served(&ten), expected[4][..10]);
    assert_eq!(ten.served_as, None);

    let spread = step(&mut vault, None, Step::Search(asked(10, Some(5))));
    let keys = served(&spread);
    let first: BTreeSet<_> = keys[..5].iter().map(|key| day_of[*key]).collect();
    assert_eq!(first.len(), 5);
    for (day, ordered) in expected.iter().enumerate() {
        let hits = keys
            .iter()
            .copied()
            .filter(|key| day_of[*key] as usize == day);
        assert!(hits.eq(ordered[..2].iter().copied()), "day {day}");
    }
    let said = spread.served_as.unwrap();
    assert_eq!(said.spread_stretches, Some(5));
    assert_eq!(said.texts, vec![ServedText::Whole; 10]);
    let next = step(&mut vault, spread.handle, Step::Continue);
    assert_eq!(served(&next), expected[4][2..12]);
    assert_eq!(next.served_as.unwrap().spread_stretches, Some(5));
}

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
        let mut days: Vec<u64> = served(&reply).iter().map(|key| day_of[*key]).collect();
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

//! The sentences of the brief's section 6, with the run lifecycle in `telemetry`.

use crate::set_up::*;
use core_pack_api::decls::setting::Value;
use pack_recall_ranking::forms::{
    AskArgs, Clock, Mark, Read, Reply, RunRow, Step, StepArgs, TimeWindow, Why,
};
use pack_recall_ranking::{floor_pair, keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

#[test]
fn s4_a_deadline_of_1_ms_returns_partial_and_a_reader_budget_of_none_returns_skipped_with_no_run() {
    let mut vault = timed_vault();
    let heron = record(&mut vault, "r10", "a heron by the river");
    capture_runs(&mut vault);
    let window = TimeWindow {
        from_ms: None,
        until_ms: None,
        clock: Clock::Learned,
    };
    let asked = |deadline_ms| AskArgs {
        vector: Some(vec![1.0, 0.0]),
        window: Some(window),
        deadline_ms: Some(deadline_ms),
        ..light("heron")
    };
    let answer = |vault: &mut Vault, args: &AskArgs| {
        let (bytes, receipt) = done(ask_answer(vault, None, args, home()), &verbs::ASK);
        (decode::<Reply>(&bytes), receipt)
    };
    let reads = |reply: &Reply| reply.reads.iter().map(|made| made.read).collect::<Vec<_>>();

    let (cut, receipt) = answer(&mut vault, &asked(1));
    assert_eq!(cut.why, [Why::Deadline { deadline_ms: 1 }]);
    assert_eq!(
        (cut.mark, reads(&cut), cut.rows.len()),
        (Mark::Partial, vec![Read::Words], 0)
    );
    assert_eq!(
        (receipt.word, receipt.partial),
        (Some(words::PARTIAL), true)
    );

    let (whole, receipt) = answer(&mut vault, &asked(3_600_000));
    assert_eq!((whole.mark, receipt.partial), (Mark::Full, false));
    assert!(whole.rows.iter().any(|row| row.key == heron));
    assert_eq!(
        reads(&whole),
        [Read::Words, Read::Vector, Read::Time],
        "every read is made"
    );

    let none = Value::Map([("default".to_string(), Value::Text("none".into()))].into());
    set(&mut vault, keys::READER_BUDGET, none);
    let (skipped, receipt) = answer(&mut vault, &asked(1));
    assert_eq!(skipped.why, [Why::SkippedByProfile]);
    assert_eq!(
        (skipped.mark, skipped.rows.len(), reads(&skipped)),
        (Mark::Skipped, 0, vec![])
    );
    assert_eq!((receipt.word, skipped.run), (Some(words::SKIPPED), None));

    runs_after_reopen(&mut vault, [&cut, &whole]);
}

#[test]
fn s5_first_half_after_close_reopen_and_tick_one_run_row_stands_for_each_ask_and_holds_no_word() {
    let mut vault = opened();
    record(&mut vault, "r11", "a kingfisher by the weir");
    record(&mut vault, "r12", "a kingfisher on the river");
    capture_runs(&mut vault);
    let query = light("kingfisher");
    let first = ask(&mut vault, &query);
    let second = ask(&mut vault, &light("weir"));
    runs_after_reopen(&mut vault, [&first, &second]);
    for word in [b"kingfisher".as_slice(), b"weir"] {
        let holding = vault.tables_holding(word);
        assert!(!holding.is_empty(), "the word is stored in its record");
        assert!(
            !holding
                .iter()
                .any(|table| table.starts_with(&format!("{} ", kinds::TABLE_RUN))),
            "no run row holds {:?}: {holding:?}",
            String::from_utf8_lossy(word)
        );
    }
    vault.reopen();
    vault.ticks(3);
    assert_eq!(
        run_rows(&mut vault).len(),
        2,
        "later ticks write no run row again"
    );
    let again = ask(&mut vault, &query);
    let versions = |r: &Reply| {
        r.rows
            .iter()
            .map(|row| (row.key.clone(), row.version))
            .collect::<Vec<_>>()
    };
    assert_eq!(first.rows.len(), 2);
    assert_eq!(versions(&first), versions(&again));
    assert_ne!(first.run.unwrap(), again.run.unwrap());
}

fn runs_after_reopen(v: &mut Vault, asked: [&Reply; 2]) {
    v.close();
    v.reopen();
    v.tick_after(1_000);
    v.ticks(3);
    let mut actual: Vec<_> = run_rows(v).into_iter().map(|r| r.run).collect();
    let mut expected = asked.map(|r| r.run.expect("captured run"));
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

fn run_rows(v: &mut Vault) -> Vec<RunRow> {
    v.rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::TABLE_RUN)
        .map(|(_, row)| row.read_in_form::<RunRow>().unwrap())
        .collect()
}

#[test]
fn readers_need_both_search_power_and_access_to_the_place() {
    let mut v = opened();
    let row = record(&mut v, "r4", "a heron by the river");
    let stranger = v.let_in("member-b", None);
    let member = v.let_in("member-c", Some(elsewhere()));
    let query = light("heron");
    for reader in [stranger, member] {
        refused(v.call_at(Some(reader), verbs::ASK, &query, home()));
    }
    let outside = v.call_at(Some(member), verbs::ASK, &query, elsewhere());
    assert!(
        decode::<Reply>(&done(outside, &verbs::ASK).0)
            .rows
            .is_empty()
    );
    assert_eq!(served(&ask(&mut v, &query)), [&row]);
}

fn step_answer(v: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> core_gate::types::CallAnswer {
    v.call_at(None, verbs::STEP, &StepArgs { handle, step }, home())
}

#[test]
fn malformed_requests_and_unsupported_ladders_have_distinct_reasons() {
    let mut v = opened();
    let text = "a heron by the river";
    record(&mut v, "r1", text);
    for (handle, action) in [
        (Some(b"not a handle".to_vec()), Step::Continue),
        (None, Step::Widen),
    ] {
        let no = refused(step_answer(&mut v, handle, action));
        assert_eq!(no.word, words::NO_SUCH_HANDLE);
    }
    let mut query = light("heron");
    for (effort, form, deadline_ms, reason) in [
        ("hard", None, None, words::UNKNOWN_EFFORT),
        ("light", Some("html"), None, words::UNKNOWN_FORM),
        ("light", None, Some(0), words::INPUT_REFUSED),
    ] {
        query.effort = Some(effort.into());
        query.form = form.map(str::to_owned);
        query.deadline_ms = deadline_ms;
        let no = refused(v.call_at(None, verbs::ASK, &query, home()));
        assert_eq!(no.word, reason);
    }
    let [yaml, txt, json] = ["yaml", "txt", "json"].map(|form| {
        let mut query = light("heron");
        query.form = Some(form.into());
        ask(&mut v, &query).text.unwrap()
    });
    assert!(yaml.contains(text));
    assert_eq!(txt, format!("1. [memory.record] {text}\n"));
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["memory.record"][0]["text"], text);
    let first = step(&mut v, None, Step::Search(light("heron")));
    let expand = Step::Expand {
        reference: "ladder:summary".into(),
    };
    let next = step(&mut v, first.handle, expand);
    assert_eq!(
        next.why,
        [Why::ReadNotMade {
            read: Read::Ladder,
            need: "NEW".into()
        }]
    );
}

#[test]
fn a_nested_floor_refuses_both_search_doors_until_repaired() {
    let mut v = opened();
    let row = record(&mut v, "r1", "a heron by the river");
    let query = light("heron");
    let floors = |entry| Value::Map([("5f".into(), entry)].into());
    let pair = floor_pair(30, 50);
    let nested = Value::Map([("memory.record".into(), pair.clone())].into());
    v.put_setting(keys::FLOOR, floors(nested));
    for answer in [
        v.call_at(None, verbs::ASK, &query, home()),
        step_answer(&mut v, None, Step::Search(query.clone())),
    ] {
        let no = refused(answer);
        assert_eq!(no.word, words::INPUT_REFUSED);
        assert!(
            no.why.contains("recall.floor") && no.why.contains("\"5f\""),
            "{no}"
        );
    }
    v.put_setting(keys::FLOOR, floors(pair));
    assert_eq!(served(&ask(&mut v, &query)), [&row]);
    assert_eq!(served(&step(&mut v, None, Step::Search(query))), [&row]);
}

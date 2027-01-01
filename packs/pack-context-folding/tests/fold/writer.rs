use crate::set_up::{compact, entities, home, list, log, mark, open, run, window};
use crate::test_model::{model, offer, provider, put, served, slot};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, RowKey};
use pack_context_folding::forms::Marked;
use pack_context_folding::{body, declaration, keys, kinds, verbs};
use pack_model_routing::forms::{
    CallKind, InputUsage, OutputUsage, Part, RowsChanged, Season, Usage,
};
use pack_model_routing::verbs as hub;
use proofs_host::{Build, Vault, models::id};
use std::sync::{Arc, Mutex};

const SUMMARY: &str = "Planned the heirloom tomato beds from the catalogue and the soil test.";
pub const NOTE: &str = "keep the variety list";
pub const TEXTS: [&str; 5] = [
    "read the heirloom seed catalogue page by page and listed the tomato varieties to sow this spring",
    "ran the soil test of the three raised beds and noted acidity, nitrogen and drainage for each",
    "planned which variety goes in which bed by sun hours",
    "water the beds",
    "check the seedlings",
];
const MORE: [&str; 5] = [
    "sowed the first tray of heirloom tomato seeds under the grow light and labelled each cell by its variety name",
    "moved the seedlings of the first tray to the cold frame for an afternoon to harden them before the beds",
    "staked the tallest of the hardened seedlings in the first raised bed and watered them in with the rain barrel",
    "check the cold frame",
    "close the cold frame",
];
pub const LOCAL: &str = "offer-local";
pub const CLOUD: &str = "offer-cloud";

#[derive(Default)]
pub struct Writer {
    pub requests: Vec<String>,
    pub offers: Vec<&'static str>,
    models: Vec<String>,
    summary: Option<&'static str>,
}

pub fn writers(primary: &'static str) -> (Vault, Arc<Mutex<Writer>>) {
    let writer = Arc::new(Mutex::new(Writer::default()));
    let mut build = Build::default().with_pack(
        pack_model_routing::declaration(),
        pack_model_routing::body(),
    );
    let model = model("family/writer", CallKind::Generate);
    let mut catalogue = Vec::new();
    for (name, pack, host) in [
        (LOCAL, "local-writer", None),
        (CLOUD, "cloud-writer", Some("cloud-writer.example.com")),
    ] {
        let recorder = writer.clone();
        let filler = slot(
            pack,
            CallKind::Generate,
            &["writer-model", "custom-writer-model"],
            false,
            move |_, _, request| {
                let text = request
                    .messages
                    .last()
                    .unwrap()
                    .parts
                    .iter()
                    .find_map(|part| match part {
                        Part::Text { text, .. } => Some(text),
                        _ => None,
                    })
                    .unwrap();
                let asked: serde_json::Value = serde_json::from_str(text).unwrap();
                let mut log = recorder.lock().unwrap();
                log.requests.push(asked.to_string());
                log.offers.push(name);
                log.models.push(request.model);
                let summary = match log.summary {
                    Some(summary) => summary.to_owned(),
                    None => {
                        let pins = asked["pins"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|pin| pin.as_str().unwrap());
                        std::iter::once(SUMMARY)
                            .chain(pins)
                            .collect::<Vec<_>>()
                            .join("\n")
                    }
                };
                let answer = serde_json::json!({"from": asked["from"], "through": asked["through"], "summary": summary});
                let usage = Usage {
                    input: InputUsage {
                        total: 12,
                        cache_read: 0,
                        cache_write: 0,
                    },
                    output: OutputUsage {
                        total: 5,
                        text: 5,
                        reasoning: 0,
                    },
                };
                (served(answer.to_string(), Some(usage)), Batch::new())
            },
        );
        build = build.with_pack(filler.declaration.clone(), filler);
        catalogue.push((
            provider(pack, host),
            offer(name, pack, &model, "writer-model"),
        ));
    }
    let mut v = open(build, declaration(), body());
    put(&mut v, home(), hub::MODEL_PUT, &model);
    for (provider, offer) in catalogue {
        put(&mut v, home(), hub::PROVIDER_PUT, &provider);
        put(&mut v, home(), hub::OFFER_PUT, &offer);
    }
    let custom = offer(
        "offer-custom",
        "cloud-writer",
        &model,
        "custom-writer-model",
    );
    put(&mut v, home(), hub::OFFER_PUT, &custom);
    let season = Season {
        name: "latest".into(),
        roles: [
            ("compaction".into(), vec![primary.into()]),
            ("summary-custom".into(), vec![custom.name]),
        ]
        .into(),
        replaced: None,
    };
    put(&mut v, home(), hub::SEASON_PUT, &season);
    let _: RowsChanged = v.owner(hub::HERE_REPORT, &(), home());
    v.never_ask_for_reversible_work();
    (v, writer)
}

fn epoch_spans(v: &mut Vault) -> Vec<(u64, u64, u64)> {
    list(v, run())
        .folds
        .into_iter()
        .filter_map(|line| line.epoch.map(|e| (e.number, e.from, e.through)))
        .collect()
}

#[test]
fn with_an_earlier_epoch_erased_and_a_later_one_standing_the_window_holds_the_holes_raw_turns_and_the_later_epoch()
 {
    let (mut v, _) = writers(CLOUD);
    let mut turns = Vec::new();
    for lines in [&TEXTS, &MORE] {
        turns.extend(log(&mut v, lines, home()));
        compact(&mut v, run(), &turns, Some(NOTE));
        v.ticks(6);
    }
    assert_eq!(epoch_spans(&mut v), [(1, 0, 2), (2, 3, 7)]);
    v.erase(&turns[1], home());
    let after = window(&mut v, &turns, 5).window;
    let epoch = after.epoch.unwrap();
    assert_eq!((epoch.number, epoch.from, epoch.through), (2, 3, 7));
    assert_eq!(after.raw, [0, 2, 8, 9]);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_fold_window_names_the_same_epoch_and_no_second_epoch_stands_for_the_span()
 {
    let (mut v, writer) = writers(CLOUD);
    let turns = log(&mut v, &TEXTS, home());
    let fold = |v: &mut Vault| {
        compact(v, run(), &turns, Some(NOTE));
        v.ticks(6);
        window(v, &turns, 5).window.epoch.unwrap()
    };
    let first = fold(&mut v);
    v.reopen();
    v.ticks(3);
    assert_eq!(fold(&mut v), first);
    assert_eq!(entities(&mut v, kinds::EPOCH), 1);
    assert_eq!(writer.lock().unwrap().requests.len(), 1);
}

#[test]
fn a_board_step_that_finds_no_epoch_ends_the_work_and_folds_no_frame_past_the_cut() {
    use pack_context_board::forms as board;
    let (mut v, _) = writers(CLOUD);
    let silent = (1..=60)
        .map(|n| format!("probe{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    let failed = format!(
        "{}\nHost bridge call failed: no answer from {silent}\nretried the reading by hand and wrote the moisture down",
        TEXTS[2]
    );
    let texts = [
        TEXTS[0], TEXTS[1], TEXTS[2], MORE[0], MORE[1], &failed, MORE[2], MORE[3], MORE[4],
        TEXTS[4],
    ];
    let turns = log(&mut v, &texts, home());
    let mut newest = mark(&turns, 9, None, "the newest turn");
    newest.step = 10;
    let _: Marked = v.owner(verbs::MARK, &newest, home());
    let kept = super::gate::frame(&mut v, &turns[6], board::Part::State);
    let frame = board::FrameRef {
        run: run(),
        frame: kept.frame.unwrap(),
    };
    compact(&mut v, run(), &turns, Some(NOTE));
    // Erase between landing the shortened span and folding the board.
    let landed = (0..6).any(|_| {
        v.ticks(1)
            .iter()
            .any(|r| r.verb == verbs::WRITE && r.actor.kind == HolderKind::Pack)
    });
    assert!(landed);
    assert!(
        epoch_spans(&mut v)
            .iter()
            .any(|&(_, from, through)| (from, through) == (0, 4))
    );
    v.erase(&turns[1], home());
    let _ = v.ticks_and_refusals(6);
    assert!(epoch_spans(&mut v).iter().all(|(_, from, _)| *from != 0));
    let read: board::Frame = v.owner(pack_context_board::verbs::FRAME_READ, &frame, home());
    assert_eq!(read, kept);
}

#[test]
fn owed_fold_honors_fold_writer_and_fold_check_settings() {
    let (mut v, writer) = writers(CLOUD);
    v.put_setting(keys::TRIES, Value::Int(1));
    let fold = |v: &mut Vault, label, turns: &[RowKey]| {
        let run = id(label);
        compact(v, run, turns, None);
        v.ticks(6);
        list(v, run)
            .folds
            .iter()
            .filter(|f| f.epoch.is_some())
            .count()
    };
    let mut turns = Vec::new();
    let mut models = Vec::new();
    for (role, wire_model, lines) in [
        ("summary-custom", "custom-writer-model", &TEXTS),
        ("", "writer-model", &MORE),
        ("auto", "writer-model", &MORE),
    ] {
        turns.extend(log(&mut v, lines, home()));
        v.put_setting(keys::WRITER, Value::Text(role.into()));
        models.push(wire_model);
        assert_eq!(fold(&mut v, "writer-role", &turns), models.len());
        assert_eq!(writer.lock().unwrap().models, models);
    }

    type Policy = &'static [(&'static str, i64)];
    let checks: [(&str, Option<Policy>, Policy); 4] = [
        ("short ok", None, &[("min_tokens", 4)]),
        (
            "line alpha\nline alpha\nline beta\nline gamma",
            Some(&[("max_repeated_line_percent", 25)]),
            &[],
        ),
        (
            "echo echo echo foxtrot golf hotel india",
            Some(&[("max_consecutive_repeats", 3)]),
            &[("max_consecutive_repeats", 4)],
        ),
        (
            "one two three one two three one four five one",
            Some(&[("distinct_min_words", 8), ("min_distinct_word_percent", 60)]),
            &[
                ("distinct_min_words", 12),
                ("min_distinct_word_percent", 60),
            ],
        ),
    ];
    let turns = log(&mut v, &TEXTS, home());
    for (summary, reject, accept) in checks {
        writer.lock().unwrap().summary = Some(summary);
        for (settings, expected) in [(reject, 0), (Some(accept), 1)] {
            match settings {
                None => {}
                Some([]) => v.clear_setting(keys::CHECK),
                Some(pairs) => {
                    let map = pairs
                        .iter()
                        .map(|(k, n)| ((*k).to_owned(), Value::Int(*n)))
                        .collect();
                    v.put_setting(keys::CHECK, Value::Map(map));
                }
            }
            assert_eq!(
                fold(&mut v, summary, &turns),
                expected,
                "{summary}: {settings:?}"
            );
        }
    }
}

//! The local run lifecycle through real Gate calls. Only the future erase hook's
//! seal and a missing parent are seeded in the closed store.

use crate::set_up::{ask, capture_runs, elsewhere, home, light, opened, record};
use core_gate::core_body::part_a::setting::SET;
use core_gate::kinds as gate;
use core_pack_api::base::Id;
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Change, Draft, Row, RowKey, View};
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{
    ExplainArgs, ExplainReply, OutcomeKind, OutcomePutArgs, OutcomePutDone, PlanSaveArgs,
    PlanSaved, PruneArgs, PruneDone, QuestionKept, QuestionPutArgs, RunDropArgs, RunDropDone,
    RunExplained, RunRow,
};
use pack_recall_ranking::kinds::{TABLE_OUTCOME, TABLE_RUN};
use pack_recall_ranking::{declaration, keys, kinds, plan, run_of, verbs, words};
use proofs_host::{Vault, done, refused};
use std::collections::BTreeMap;

fn captured(vault: &mut Vault, question: &str) -> Id {
    let reply = ask(vault, &light(question));
    assert!(!reply.rows.is_empty());
    let run = reply.run.expect("a run after opting in");
    vault.ticks(4);
    run
}

fn report(run: Id, kind: OutcomeKind) -> OutcomePutArgs {
    OutcomePutArgs {
        run,
        kind,
        used: vec![],
        ignored: vec![],
        target_outcome: None,
    }
}

fn put(vault: &mut Vault, args: &OutcomePutArgs) -> Id {
    let done: OutcomePutDone = vault.owner_at(verbs::OUTCOME_PUT, args, home());
    assert_eq!((done.run, done.kind), (args.run, args.kind));
    done.outcome
}

fn explain(vault: &mut Vault, run: Id, place: Place) -> Option<RunExplained> {
    let reply: ExplainReply = vault.owner_at(verbs::EXPLAIN, &ExplainArgs { run }, place);
    reply.shown
}

fn drop_run(vault: &mut Vault, run: Id, place: Place) -> RunDropDone {
    vault.owner_at(verbs::RUN_DROP, &RunDropArgs { run }, place)
}

fn prune(vault: &mut Vault, keep_for: Option<u32>, place: Place) -> PruneDone {
    vault.owner_at(verbs::PRUNE, &PruneArgs { keep_for }, place)
}

fn telemetry(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == TABLE_RUN || key.table == TABLE_OUTCOME)
        .collect()
}

#[test]
fn b11_s5_capture_runs_opt_in_and_prune_drops_only_old_runs_and_their_outcomes() {
    let mut vault = opened();
    capture_runs(&mut vault);
    let key = record(&mut vault, "pond", "kingfisher millpond");
    let t0 = vault.now();
    let question = "kingfisher damselfly";
    let old = captured(&mut vault, question);
    let used = OutcomePutArgs {
        used: vec![key.clone()],
        ..report(old, OutcomeKind::Used)
    };
    put(&mut vault, &used);
    vault.machine.at(t0 + 25 * DAY_MS);
    let new = captured(&mut vault, question);
    let ignored = OutcomePutArgs {
        ignored: vec![key],
        ..report(new, OutcomeKind::Ignored)
    };
    let id = put(&mut vault, &ignored);
    let kept = explain(&mut vault, new, home()).unwrap();
    assert_eq!((kept.run, run_of(kept.act)), (new, new));
    assert_eq!(kept.outcomes.len(), 1);
    assert_eq!(kept.outcomes[0].outcome, id);
    assert_eq!(kept.outcomes[0].ignored, ignored.ignored);
    let mut before = telemetry(&mut vault);
    assert_eq!(before.len(), 4);
    for (key, row) in &before {
        assert_eq!(row.place, home());
        for word in ["kingfisher", "millpond", "damselfly"] {
            for bytes in [&key.key, &row.to_stored()] {
                assert!(
                    !bytes.windows(word.len()).any(|w| w == word.as_bytes()),
                    "{word} in {key:?}"
                );
            }
        }
    }
    vault.machine.at(t0 + 35 * DAY_MS);
    let done = prune(&mut vault, None, home());
    assert_eq!((done.runs_dropped, done.outcomes_dropped), (1, 1));
    assert!(explain(&mut vault, old, home()).is_none());
    assert_eq!(explain(&mut vault, new, home()), Some(kept));
    before.retain(|key, _| key.key.starts_with(&new.to_stored()));
    assert_eq!(before.len(), 2);
    assert_eq!(telemetry(&mut vault), before);
}

/// Compare complete stored rows, including their stamps. Only the Gate's own
/// call, receipt and measurement rows are outside the comparison.
fn other_rows(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, row)| {
            !gate::is_receipt_kind(&row.kind)
                && !gate::is_run_measure_kind(&row.kind)
                && ![
                    TABLE_RUN,
                    TABLE_OUTCOME,
                    gate::TABLE_CALL,
                    gate::TABLE_MEASUREMENT,
                ]
                .contains(&key.table)
        })
        .collect()
}

#[test]
fn b11_s9_run_drop_retract_and_prune_change_only_run_and_outcome_tables() {
    let mut vault = opened();
    capture_runs(&mut vault);
    let key = record(&mut vault, "weir", "kingfisher by the weir");
    let question = QuestionPutArgs {
        question: "kingfisher".into(),
        rows: vec![key.clone()],
    };
    let _: QuestionKept = vault.owner_at(verbs::QUESTION_PUT, &question, home());
    let plan = PlanSaveArgs {
        id: None,
        plan: plan::of_effort(Effort::Light).clone(),
    };
    let _: PlanSaved = vault.owner_at(verbs::PLAN_SAVE, &plan, home());
    done(vault.set(None, keys::RUNS_KEEP_FOR, Value::Int(0)), &SET);
    let run = captured(&mut vault, "kingfisher");
    let other = captured(&mut vault, "weir");
    let before = other_rows(&mut vault);
    let used = OutcomePutArgs {
        used: vec![key],
        ..report(run, OutcomeKind::Used)
    };
    let first = put(&mut vault, &used);
    let retract = OutcomePutArgs {
        target_outcome: Some(first),
        ..report(run, OutcomeKind::Retracted)
    };
    let second = put(&mut vault, &retract);
    let history = explain(&mut vault, run, home()).unwrap().outcomes;
    assert_eq!(history.len(), 2);
    assert!(history[0].outcome < history[1].outcome);
    let retracted = history.iter().find(|o| o.outcome == second).unwrap();
    assert_eq!(retracted.kind, OutcomeKind::Retracted);
    assert_eq!(retracted.target_outcome, Some(first));
    let dropped = drop_run(&mut vault, run, home());
    assert_eq!((dropped.dropped, dropped.outcomes_dropped), (true, 2));
    assert!(explain(&mut vault, run, home()).is_none());
    assert_eq!(drop_run(&mut vault, run, home()), RunDropDone::default());
    assert!(explain(&mut vault, other, home()).is_some());
    let left = telemetry(&mut vault);
    assert_eq!(left.len(), 1);
    assert!(left.contains_key(&RowKey::by_id(TABLE_RUN, other)));
    let pruned = prune(&mut vault, None, home());
    assert_eq!((pruned.runs_dropped, pruned.outcomes_dropped), (1, 0));
    assert!(telemetry(&mut vault).is_empty());
    let after = other_rows(&mut vault);
    // The Gate spends a fresh proof nonce for a signed call. No existing nonce
    // may change or disappear (core-grant/src/replay.rs).
    let additions = after.keys().filter(|k| k.table.as_str() != "grant.nonce");
    let changed: Vec<_> = before
        .keys()
        .chain(additions)
        .filter(|k| before.get(*k) != after.get(*k))
        .collect();
    assert!(changed.is_empty(), "unexpected changes: {changed:?}");
}

/// Model the states that have no public writer: the seal from RANK-N4, or a
/// missing parent with outcomes still on disk. Preserve the original stamp.
fn seed(vault: &mut Vault, sealed: &[Id], missing: Option<Id>) {
    vault.close();
    {
        let (store, mut writer) = vault.machine.closed_store_with_writer();
        for &run in sealed.iter().chain(&missing) {
            let key = RowKey::by_id(TABLE_RUN, run);
            let row = store.snapshot().get(&key).expect("captured run");
            let batch = if Some(run) == missing {
                Batch::new().delete(key)
            } else {
                let mut data = row.read_in_form::<RunRow>().unwrap();
                data.sealed = true;
                Batch::new().put(Draft::in_form(key, row.kind, row.place, &data).unwrap())
            };
            writer.apply(Change::from_batch(batch, &row.stamp)).unwrap();
        }
    }
    vault.reopen();
}

fn hidden(vault: &mut Vault, run: Id, place: Place) {
    assert!(explain(vault, run, place).is_none());
    let args = report(run, OutcomeKind::Used);
    let refusal = refused(vault.call_at(None, verbs::OUTCOME_PUT, &args, place));
    assert_eq!(refusal.word, words::NO_SUCH_RUN);
}

#[test]
fn b11_explain_and_outcome_put_enforce_place_isolation_and_hide_sealed_runs() {
    let mut vault = opened();
    capture_runs(&mut vault);
    record(&mut vault, "river", "kingfisher by the weir");
    let one = captured(&mut vault, "kingfisher");
    let two = captured(&mut vault, "weir");
    for run in [one, two] {
        put(&mut vault, &report(run, OutcomeKind::Corrected));
    }
    let before = telemetry(&mut vault);
    hidden(&mut vault, one, elsewhere());
    assert_eq!(
        drop_run(&mut vault, one, elsewhere()),
        RunDropDone::default()
    );
    assert_eq!(
        prune(&mut vault, Some(0), elsewhere()),
        PruneDone::default()
    );
    assert_eq!(telemetry(&mut vault), before);
    assert!(explain(&mut vault, one, home()).is_some());
    seed(&mut vault, &[one, two], None);
    hidden(&mut vault, one, home());
    hidden(&mut vault, two, home());
    let drop = drop_run(&mut vault, one, home());
    assert_eq!((drop.dropped, drop.outcomes_dropped), (true, 1));
    hidden(&mut vault, one, home());
    let done = prune(&mut vault, Some(0), home());
    assert_eq!((done.runs_dropped, done.outcomes_dropped), (1, 1));
    assert!(telemetry(&mut vault).is_empty());
}

#[test]
fn b11_outcome_put_rejects_oversized_or_duplicate_or_overlapping_keys() {
    let mut vault = opened();
    capture_runs(&mut vault);
    let key = record(&mut vault, "river", "kingfisher by the weir");
    let run = captured(&mut vault, "kingfisher");
    let other = captured(&mut vault, "weir");
    let wrong_run = put(&mut vault, &report(other, OutcomeKind::Used));
    let keys: Vec<_> = (0..=128u8)
        .map(|n| RowKey::new(key.table.clone(), vec![n]))
        .collect();
    let duplicate = vec![key.clone(), key.clone()];
    let single = vec![key];
    let args = report(run, OutcomeKind::Used);
    let before = telemetry(&mut vault);
    for bad in [
        OutcomePutArgs {
            used: keys.clone(),
            ..args.clone()
        },
        OutcomePutArgs {
            ignored: keys.clone(),
            ..args.clone()
        },
        OutcomePutArgs {
            used: duplicate.clone(),
            ..args.clone()
        },
        OutcomePutArgs {
            ignored: duplicate,
            ..args.clone()
        },
        OutcomePutArgs {
            used: single.clone(),
            ignored: single,
            ..args.clone()
        },
        OutcomePutArgs {
            target_outcome: Some(wrong_run),
            ..report(run, OutcomeKind::Retracted)
        },
        OutcomePutArgs {
            target_outcome: Some(run),
            ..report(run, OutcomeKind::Retracted)
        },
    ] {
        let refusal = refused(vault.call_at(None, verbs::OUTCOME_PUT, &bad, home()));
        assert_eq!(refusal.word, words::INPUT_REFUSED);
    }
    assert_eq!(telemetry(&mut vault), before);
    let valid = OutcomePutArgs {
        used: keys[..128].to_vec(),
        ignored: (0..128u8)
            .map(|n| RowKey::new(keys[0].table.clone(), vec![n, 0]))
            .collect(),
        ..args
    };
    put(&mut vault, &valid);
    assert_eq!(
        explain(&mut vault, run, home()).unwrap().outcomes[0].used,
        valid.used
    );
}

#[test]
fn b11_capture_runs_default_off_and_opt_in_controls_run_capture() {
    let d = declaration();
    let capture = keys::CAPTURE_RUNS;
    let key = d.keys.iter().find(|k| k.name == capture).unwrap();
    assert_eq!(key.default, Value::Bool(false));
    for name in [kinds::RUN, kinds::OUTCOME] {
        let kind = d.kinds.iter().find(|kind| kind.name == name).unwrap();
        assert!(!kind.travels());
        assert!(kind.readers.is_undeclared());
    }

    let mut vault = opened();
    record(&mut vault, "river", "kingfisher by the weir");
    let reply = ask(&mut vault, &light("kingfisher"));
    assert!(!reply.rows.is_empty());
    assert_eq!(reply.run, None);
    vault.ticks(4);
    assert!(telemetry(&mut vault).is_empty());

    capture_runs(&mut vault);
    let first = captured(&mut vault, "kingfisher");
    let second = captured(&mut vault, "weir");
    assert_ne!(first, second);
    let runs = telemetry(&mut vault);
    assert_eq!(runs.len(), 2);
    for run in [first, second] {
        assert!(runs.contains_key(&RowKey::by_id(TABLE_RUN, run)));
    }

    done(
        vault.set(None, keys::CAPTURE_RUNS, Value::Bool(false)),
        &SET,
    );
    let reply = ask(&mut vault, &light("kingfisher"));
    assert!(!reply.rows.is_empty());
    assert_eq!(reply.run, None);
    vault.ticks(4);
    assert_eq!(telemetry(&mut vault), runs);
}

#[test]
fn b11_prune_removes_orphans_and_keeps_the_exact_boundary() {
    let mut vault = opened();
    capture_runs(&mut vault);
    record(&mut vault, "river", "kingfisher by the weir");
    let orphan = captured(&mut vault, "kingfisher");
    put(&mut vault, &report(orphan, OutcomeKind::Used));
    let run = captured(&mut vault, "weir");
    let kept = explain(&mut vault, run, home()).unwrap();
    seed(&mut vault, &[], Some(orphan));
    done(vault.set(None, keys::PRUNE_EVERY, Value::Int(0)), &SET);
    let invalid = vault.call_at(None, verbs::PRUNE, &PruneArgs::default(), home());
    assert_eq!(refused(invalid).word, words::INPUT_REFUSED);
    done(vault.set(None, keys::PRUNE_EVERY, Value::Int(1)), &SET);
    done(vault.set(None, keys::RUNS_KEEP_FOR, Value::Int(-1)), &SET);
    let invalid = vault.call_at(None, verbs::PRUNE, &PruneArgs::default(), home());
    assert_eq!(refused(invalid).word, words::INPUT_REFUSED);
    // The shared vault moves its clock forward 10 ms at the start of each call.
    vault.machine.at(kept.at.0 + DAY_MS - 10);
    let done = prune(&mut vault, Some(1), home());
    assert_eq!((done.runs_dropped, done.outcomes_dropped), (0, 1));
    assert_eq!(prune(&mut vault, Some(1), home()).runs_dropped, 1);
    assert!(telemetry(&mut vault).is_empty());
}

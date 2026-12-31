//! Exercise opt-in fusion through the same Gate and reader grants as a normal ask.

use crate::set_up::{
    ask, ask_answer, ask_by, by_leg, elsewhere, home, light, opened, record, record_at,
};
use core_memory::index::{IndexDoc, Upkeep};
use core_memory::shapes::KIND_RECORD;
use core_memory::{record_id, record_key};
use core_pack_api::CompiledBody;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, Source, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, Change, Draft, Indexed, RowKey, Stamp};
use pack_recall_graph as graph;
use pack_recall_physics as physics;
use pack_recall_ranking::forms::AskArgs;
use pack_recall_ranking::plan::PlanAsked;
use pack_recall_ranking::{body, declaration, keys, words};
use proofs_host::openings::overlaid;
use proofs_host::{Build, Vault, models, refused};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const PLAN: &str = "program_synth_v4";

fn with_arms() -> Vault {
    with_physics(physics::body())
}

fn with_physics(physics_body: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(physics::declaration(), physics_body)
        .with_pack(graph::declaration(), graph::body());
    let mut vault = Vault::open(build);
    for pack in [declaration(), physics::declaration(), graph::declaration()] {
        vault.install(&pack);
    }
    vault
}

fn query(question: &str) -> AskArgs {
    AskArgs {
        plan: Some(PlanAsked::Shipped { name: PLAN.into() }),
        ..light(question)
    }
}

#[test]
fn a_confident_match_uses_all_three_packs_and_finishes_in_one_round() {
    let mut vault = with_arms();
    let best = record(&mut vault, "rule", "harbor quartz tariff");
    record(&mut vault, "note", "harbor ferry schedule");
    let reply = ask(&mut vault, &query("harbor quartz tariff"));
    assert_eq!(reply.rows[0].key, best);
    let ran = reply.plan.unwrap();
    assert_eq!(ran.name, PLAN);
    assert!(ran.not_run.is_empty(), "{:?}", ran.not_run);
    assert!(ran.legs.iter().all(|leg| leg.round == 1));
    for name in ["words", "phys_embed", "exact_lemma_fuzzy"] {
        assert!(
            ran.legs.iter().any(|leg| leg.leg == name && leg.hits > 0),
            "{name}: {:?}",
            ran.legs
        );
    }
}

#[test]
fn comparing_sessions_gathers_the_five_expansion_legs_once() {
    let mut vault = with_arms();
    record(&mut vault, "first", "tariff for a harbor ferry");
    record(&mut vault, "second", "tariff for a harbor launch");
    let reply = ask(
        &mut vault,
        &query("compare all harbor tariffs across sessions"),
    );
    assert!(reply.rows.len() >= 2);
    let ran = reply.plan.unwrap();
    assert!(ran.not_run.is_empty(), "{:?}", ran.not_run);
    assert!(ran.legs.iter().all(|leg| leg.round <= 2));
    let expansion: Vec<_> = ran
        .legs
        .iter()
        .filter(|leg| leg.round == 2)
        .map(|leg| leg.leg.as_str())
        .collect();
    assert_eq!(
        expansion,
        [
            "rm3_lexical_r2",
            "gar_corpus_graph",
            "phys_prf_r2",
            "exchange_session_ppr",
            "span_proximity"
        ]
    );
}

#[test]
fn without_optional_packs_words_rank_the_match_and_the_missing_reads_are_named() {
    let mut vault = opened();
    let best = record(&mut vault, "rule", "quartz tariff at the harbor");
    record(&mut vault, "other", "harbor ferry");
    let reply = ask(&mut vault, &query("harbor quartz tariff"));
    assert_eq!(reply.rows[0].key, best);
    let ran = reply.plan.unwrap();
    assert!(ran.legs.iter().any(|l| l.leg == "words" && l.hits == 2));
    for name in ["phys_embed", "graph_ppr"] {
        assert!(
            ran.not_run
                .iter()
                .any(|missing| missing.step == name && missing.round == 1)
        );
    }
}

#[test]
fn a_members_keys_and_scores_in_both_rounds_ignore_hidden_matches() {
    let mut vault = with_arms();
    record(&mut vault, "rule", "harbor quartz tariff");
    record(&mut vault, "note", "harbor ferry schedule");
    let member = vault.let_in("reader", Some(home()));
    let visible = |vault: &mut Vault| {
        [
            ("harbor quartz tariff", 1),
            ("summarize all harbor tariffs", 2),
        ]
        .map(|(question, rounds)| {
            let reply = ask_by(vault, Some(member.key), &query(question));
            let ran = reply.plan.unwrap();
            assert!(ran.not_run.is_empty(), "{:?}", ran.not_run);
            assert_eq!(ran.legs.iter().map(|l| l.round).max(), Some(rounds));
            assert!(reply.rows.len() >= 2);
            reply
                .rows
                .into_iter()
                .map(|r| (r.key, r.score.to_bits()))
                .collect::<Vec<_>>()
        })
    };
    let before = visible(&mut vault);
    for i in 0..5 {
        record_at(
            &mut vault,
            &format!("hidden-{i}"),
            "harbor quartz tariff harbor quartz tariff summarize all harbor tariffs",
            elsewhere(),
        );
    }
    assert_eq!(visible(&mut vault), before);
}

#[test]
fn the_effort_setting_opts_in_without_code_mode() {
    let mut vault = opened();
    let best = record(&mut vault, "rule", "harbor quartz tariff");
    let args = AskArgs {
        effort: Some("medium".into()),
        ..light("quartz")
    };
    let default = ask(&mut vault, &args);
    assert_eq!(default.effort, "medium");
    assert!(default.plan.is_none());
    let entry = Value::Text(format!("shipped:{PLAN}"));
    vault.put_setting(
        keys::EFFORT_PLANS,
        Value::Map([("medium".into(), entry)].into()),
    );
    let reply = ask(&mut vault, &args);
    assert_eq!(reply.plan.unwrap().name, PLAN);
    assert_eq!(reply.rows[0].key, best);
}

// Assign the texts in fingerprint order, not insertion order. Give every record real word
// postings: recall.arm.words must compete over the entire scope, not just the needles.
fn indexed_records(
    vault: &mut Vault,
    count: u32,
    text: impl Fn(usize) -> &'static str,
) -> Vec<RowKey> {
    let mut keys: Vec<_> = (0..count)
        .map(|i| record_key(record_id(&KIND_RECORD, &i.to_be_bytes())))
        .collect();
    keys.sort_unstable();
    let stamp = Stamp {
        who: vault.owner_person().0,
        when: Moment(vault.now()),
        ..models::stamp("recall scope")
    };
    let place = home();
    let indexed = Indexed {
        words: true,
        ..Default::default()
    };
    vault.close();
    {
        let (store, mut writer) = vault.machine.closed_store_with_writer();
        for start in (0..keys.len()).step_by(4096) {
            let view = store.snapshot();
            let mut index = Upkeep::new(&view);
            let mut batch = Batch::new();
            for (i, key) in keys.iter().enumerate().skip(start).take(4096) {
                let record = RecordBody {
                    text: text(i).into(),
                    fields: Default::default(),
                    writer: Writer {
                        id: stamp.who,
                        class: WriterClass::Human,
                    },
                    source: Source::UserStated,
                    level: level::PRIVATE,
                    occurred: None,
                };
                batch = batch.put(Draft::of(key.clone(), KIND_RECORD, place, &record));
                let mut doc = IndexDoc::new(key.clone(), place, stamp.when, record.level);
                doc.text = Some(record.text);
                index.index(&doc, &indexed);
            }
            writer
                .apply(Change::from_batch(batch.and(index.finish()), &stamp))
                .unwrap();
        }
    }
    vault.reopen();
    keys
}

#[test]
fn causal_chol_ridge_runs_once_and_a_short_capped_page_is_not_retried() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let observed = overlaid(
        &physics::declaration(),
        physics::body(),
        move |_, name, _, _, _, _| {
            if *name == physics::arms::CAUSAL_CHOL_RIDGE {
                count.fetch_add(1, Ordering::Relaxed);
            }
            None
        },
    );
    let mut vault = with_physics(observed);
    let question = "harbor quartz tariff";
    indexed_records(&mut vault, 80, |_| question);
    let reply = ask(&mut vault, &query(question));
    let ran = reply.plan.unwrap();
    assert_eq!(ran.name, PLAN);
    assert!(ran.not_run.is_empty(), "{:?}", ran.not_run);
    assert!(
        ran.legs
            .iter()
            .any(|leg| leg.leg == "causal_chol_ridge" && leg.hits == 48)
    );
    assert_eq!(calls.swap(0, Ordering::Relaxed), 1);

    // Outside v4 the corpus can still be cut. This arm really sets stopped_at_limit,
    // but the 32 hits it hands in cannot grow to the requested 60.
    let leg = serde_json::json!({
        "read": "recall_physics.arm.causal_chol_ridge",
        "rows": 60,
        "with": {"max_corpus": "32"}
    });
    let reply = ask(&mut vault, &by_leg(question, leg));
    assert_eq!(reply.plan.unwrap().legs[0].hits, 32);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn a_short_graph_page_refuses_v4_only_past_that_legs_scoped_cap() {
    let mut vault = with_arms();
    let question = "harbor access";
    let project = vault.start_project("port", home().world);
    let args = |rows| {
        let mut plan = pack_recall_ranking::plan::shipped(PLAN).unwrap().clone();
        let graph = plan.rounds[0]
            .gather
            .iter_mut()
            .find(|leg| leg.read == graph::arms::EXACT_LEMMA_FUZZY)
            .unwrap();
        graph.rows = Some(rows);
        graph.with.insert("max_corpus".into(), "2".into());
        AskArgs {
            inside: vec![home(), project],
            kinds: vec![KIND_RECORD],
            plan: Some(PlanAsked::Written(plan)),
            ..light(question)
        }
    };
    record_at(&mut vault, "outside", question, elsewhere());
    record_at(&mut vault, "one", question, project);
    record(&mut vault, "two", question);
    // A full page can stop without a corpus cut. The project also belongs to home.
    assert_eq!(ask(&mut vault, &args(1)).rows.len(), 2);
    assert_eq!(ask(&mut vault, &args(60)).rows.len(), 2);
    record(&mut vault, "three", question);
    let refusal = refused(ask_answer(&mut vault, None, &args(60), home()));
    assert_eq!(refusal.word, words::PLAN_UNFIT);
    assert!(refusal.why.contains("max_corpus"));
}

#[test]
fn recall_ask_20k_scope_unicode_v3_finds_tail_and_program_synth_v4_refuses_over_cap() {
    let mut vault = with_arms();
    let needles = [(15_001, "harbor chrysoprase"), (19_999, "harbor peridot")];
    let keys = indexed_records(&mut vault, 20_000, |i| {
        needles
            .iter()
            .find(|&&(at, _)| at == i)
            .map_or("harbor schedule", |&(_, text)| text)
    });
    for (at, question) in needles {
        let mut args = AskArgs {
            inside: vec![home()],
            kinds: vec![KIND_RECORD],
            plan: Some(PlanAsked::Shipped {
                name: "unicode_v3".into(),
            }),
            ..light(question)
        };
        let start = Instant::now();
        let reply = ask(&mut vault, &args);
        let elapsed = start.elapsed();
        let rank = reply
            .rows
            .iter()
            .position(|row| row.key == keys[at])
            .map(|i| i + 1);
        eprintln!(
            "recall.ask 20k unicode_v3 key #{}: rank={rank:?} recall@1={} latency={elapsed:?}",
            at + 1,
            u8::from(rank == Some(1)),
        );
        assert_eq!(rank, Some(1));
        let ran = reply.plan.unwrap();
        assert_eq!(ran.name, "unicode_v3");
        assert!(ran.not_run.is_empty(), "{:?}", ran.not_run);

        args.plan = Some(PlanAsked::Shipped { name: PLAN.into() });
        let start = Instant::now();
        let refusal = refused(ask_answer(&mut vault, None, &args, home()));
        eprintln!(
            "recall.ask 20k {PLAN}: {} latency={:?}",
            refusal.why,
            start.elapsed()
        );
        assert_eq!(refusal.word, words::PLAN_UNFIT);
        for reason in [PLAN, "max_corpus", "unicode_v3"] {
            assert!(refusal.why.contains(reason), "{refusal:?}");
        }
    }
}

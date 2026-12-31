//! Exercise opt-in fusion through the same Gate and reader grants as a normal ask.

use crate::set_up::{ask, ask_by, elsewhere, home, light, opened, record, record_at};
use core_pack_api::decls::setting::Value;
use pack_recall_graph as graph;
use pack_recall_physics as physics;
use pack_recall_ranking::forms::AskArgs;
use pack_recall_ranking::plan::PlanAsked;
use pack_recall_ranking::{body, declaration, keys};
use proofs_host::{Build, Vault};

const PLAN: &str = "program_synth_v4";

fn with_arms() -> Vault {
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(physics::declaration(), physics::body())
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

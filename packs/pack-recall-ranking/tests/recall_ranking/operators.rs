use crate::set_up::{
    elsewhere, home, indexed_records, node_path, opened, opened_with_links, record, record_at,
};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{
    OpCandidate, OpDiffuseArgs, OpDiversifyArgs, OpExpandArgs, OpExpandReply, OpItemsReply,
    OpRerankArgs,
};
use pack_recall_ranking::verbs::{OP_DIFFUSE, OP_DIVERSIFY, OP_EXPAND, OP_RERANK};
use proofs_host::linking_pack::{held_node, link, node};
use proofs_host::{LetIn, Vault, decode, done};

fn call(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &impl serde::Serialize,
) -> Vec<u8> {
    let (output, receipt) = done(vault.call_at(who, verb.clone(), args, home()), &verb);
    assert!(receipt.changed.is_empty());
    output
}

fn candidate(key: &RowKey, score_ppm: u32) -> OpCandidate {
    OpCandidate {
        key: key.clone(),
        score_ppm,
    }
}

fn keys(reply: &OpItemsReply) -> Vec<&RowKey> {
    reply.items.iter().map(|item| &item.key).collect()
}

#[test]
fn op_rerank_reorders_candidates_by_query_and_drops_out_of_grant_keys() {
    let mut vault = opened();
    let high = record(&mut vault, "high", "the stables closed early");
    let near = record(&mut vault, "near", "a heron in the blue sky");
    let hit = record(&mut vault, "hit", "A Blue Heron at the weir");
    let who = Some(vault.let_in("reader", Some(home())));
    let mut args = OpRerankArgs {
        query: "blue heron".into(),
        candidates: vec![
            candidate(&high, 1_000_000),
            candidate(&near, 900_000),
            candidate(&hit, 0),
        ],
        limit: None,
    };
    let plain: OpItemsReply = decode(&call(&mut vault, who, OP_RERANK, &args));
    assert_eq!(keys(&plain), [&hit, &near, &high]);
    assert!(plain.items.is_sorted_by(|a, b| a.score_ppm > b.score_ppm));
    let private = record_at(
        &mut vault,
        "secret",
        "blue heron private notes",
        elsewhere(),
    );
    args.candidates.insert(0, candidate(&private, 1_000_000));
    let hidden = call(&mut vault, who, OP_RERANK, &args);
    let filtered: OpItemsReply = decode(&hidden);
    assert_eq!(filtered.items, plain.items);
    assert_eq!(filtered.dropped_unreadable, 1);
    args.candidates[0].key.key.clear();
    assert_eq!(hidden, call(&mut vault, who, OP_RERANK, &args));
}

#[test]
fn op_diffuse_propagates_mass_across_visible_edges_and_blocks_private_neighbors() {
    let mut vault = opened_with_links();
    let [a, b, c] = node_path(&mut vault, [("a", "mill"), ("b", "stream"), ("c", "lake")]);
    let who = Some(vault.let_in("reader", Some(home())));
    let mut args = OpDiffuseArgs {
        seeds: vec![candidate(&a, 1_000_000)],
        steps: Some(1),
        ..Default::default()
    };
    let one: OpItemsReply = decode(&call(&mut vault, who, OP_DIFFUSE, &args));
    assert_eq!(keys(&one), [&a, &b]);
    args.steps = None;
    let two: OpItemsReply = decode(&call(&mut vault, who, OP_DIFFUSE, &args));
    assert_eq!(keys(&two), [&a, &b, &c]);
    assert!(two.items[2].score_ppm > 0);

    let hidden = node(&mut vault, "hidden", "secret", elsewhere());
    let held = held_node(&mut vault, "held", "locked", home());
    let beyond = node(
        &mut vault,
        "beyond",
        "visible only by a private route",
        home(),
    );
    link(&mut vault, &a, &hidden, home());
    link(&mut vault, &a, &held, home());
    link(&mut vault, &hidden, &beyond, home());
    link(&mut vault, &a, &beyond, elsewhere());
    let owner: OpItemsReply = decode(&call(&mut vault, None, OP_DIFFUSE, &args));
    assert_eq!(owner.items.len(), 6);
    let after: OpItemsReply = decode(&call(&mut vault, who, OP_DIFFUSE, &args));
    assert_eq!(
        after, two,
        "private links must not even dilute visible mass"
    );
    args.seeds.push(candidate(&hidden, 1_000_000));
    let filtered: OpItemsReply = decode(&call(&mut vault, who, OP_DIFFUSE, &args));
    assert_eq!(filtered.items, two.items);
    assert_eq!(filtered.dropped_unreadable, 1);
}

#[test]
fn op_diversify_reduces_near_duplicate_redundancy_via_mmr() {
    let mut vault = opened();
    let first = record(&mut vault, "a", "the blue heron on the river");
    let near = record(&mut vault, "b", "The blue heron on the river bank");
    let other = record(&mut vault, "c", "wetland birds feeding habits");
    let hidden = record_at(&mut vault, "d", "wetland birds feeding habits", elsewhere());
    let who = Some(vault.let_in("reader", Some(home())));
    let mut args = OpDiversifyArgs {
        candidates: vec![
            candidate(&hidden, 1_000_000),
            candidate(&first, 950_000),
            candidate(&near, 940_000),
            candidate(&other, 750_000),
        ],
        lambda_milli: Some(500),
        limit: None,
    };
    let mixed: OpItemsReply = decode(&call(&mut vault, who, OP_DIVERSIFY, &args));
    assert_eq!(keys(&mixed), [&first, &other, &near]);
    assert_eq!(mixed.dropped_unreadable, 1);
    args.lambda_milli = Some(1000);
    let pure: OpItemsReply = decode(&call(&mut vault, who, OP_DIVERSIFY, &args));
    assert_eq!(keys(&pure), [&first, &near, &other]);
    args.candidates[3].score_ppm = 950_000;
    args.limit = Some(2);
    let tied: OpItemsReply = decode(&call(&mut vault, who, OP_DIVERSIFY, &args));
    assert_eq!(keys(&tied), [&first, &other]);
}

#[test]
fn op_expand_returns_full_text_respects_token_budget_and_skips_unreadable() {
    let mut vault = opened_with_links();
    let full = "A long record about the heron. ".repeat(80);
    let note = record(&mut vault, "note", &full);
    let [a, b, _] = node_path(
        &mut vault,
        [("a", "river"), ("b", "mill pond"), ("c", "weir")],
    );
    let hidden = node(&mut vault, "private", "secret", elsewhere());
    link(&mut vault, &a, &hidden, home());
    let who = Some(vault.let_in("reader", Some(home())));
    let mut args = OpExpandArgs {
        keys: vec![hidden, a.clone(), note.clone()],
        ..Default::default()
    };
    let plain: OpExpandReply = decode(&call(&mut vault, who, OP_EXPAND, &args));
    assert_eq!(plain.items.len(), 2);
    assert_eq!(plain.items[0].key, a);
    assert!(plain.items[0].neighbors.is_empty());
    assert_eq!(plain.items[1].key, note);
    assert_eq!(plain.items[1].text, full);
    assert!(!plain.truncated);
    args.include_neighbors = Some(true);
    let more: OpExpandReply = decode(&call(&mut vault, who, OP_EXPAND, &args));
    assert_eq!(more.items[0].neighbors, [(b, "mill pond".into())]);
    assert_eq!(more.items.len(), 2);
    let count = |s: &str| tiktoken_rs::o200k_base_singleton().count_ordinary(s) as u32;
    let first = count("river") + count("mill pond");
    assert_eq!(more.total_tokens, first + count(&full));
    for (budget, expected) in [(first, more), (count("river"), plain)] {
        args.max_tokens = Some(budget);
        let reply: OpExpandReply = decode(&call(&mut vault, who, OP_EXPAND, &args));
        assert_eq!(reply.items, expected.items[..1]);
        assert!(reply.truncated);
        assert_eq!(reply.total_tokens, budget);
    }
}

#[test]
fn op_pipeline_composition_diffuse_rerank_diversify_expand_is_deterministic() {
    let mut vault = opened_with_links();
    let a = node(&mut vault, "a", "the mill", home());
    let b = node(&mut vault, "b", "blue heron", home());
    let c = node(&mut vault, "c", "blue water", home());
    link(&mut vault, &a, &c, home());
    link(&mut vault, &a, &b, home());
    let candidates = |bytes: &[u8]| {
        let rows = decode::<OpItemsReply>(bytes).items;
        rows.into_iter()
            .map(|i| OpCandidate {
                key: i.key,
                score_ppm: i.score_ppm,
            })
            .collect()
    };
    let mut run = || {
        let seeds = OpDiffuseArgs {
            seeds: vec![candidate(&a, 0)],
            ..Default::default()
        };
        let heat = call(&mut vault, None, OP_DIFFUSE, &seeds);
        let args = OpRerankArgs {
            candidates: candidates(&heat),
            query: "blue heron".into(),
            limit: None,
        };
        let ranked = call(&mut vault, None, OP_RERANK, &args);
        let args = OpDiversifyArgs {
            candidates: candidates(&ranked),
            limit: Some(2),
            lambda_milli: None,
        };
        let diverse = call(&mut vault, None, OP_DIVERSIFY, &args);
        let selected: OpItemsReply = decode(&diverse);
        let args = OpExpandArgs {
            keys: selected.items.into_iter().map(|i| i.key).collect(),
            ..Default::default()
        };
        let expanded = call(&mut vault, None, OP_EXPAND, &args);
        [heat, ranked, diverse, expanded]
    };
    let first = run();
    assert_eq!(first, run());
    let heat: OpItemsReply = decode(&first[0]);
    assert_eq!(heat.items.len(), 3);
    assert_eq!(heat.items[1].score_ppm, heat.items[2].score_ppm);
    assert!(heat.items[1].key < heat.items[2].key);
    let expanded: OpExpandReply = decode(&first[3]);
    assert_eq!(expanded.items.len(), 2);
    assert_eq!(expanded.items[0].key, b);
}

#[test]
fn item_limits_keep_the_requested_prefix_in_all_three_operators() {
    let mut vault = opened();
    let rows = indexed_records(&mut vault, 257, |_| "heron");
    let candidates: Vec<_> = rows.iter().rev().map(|key| candidate(key, 1)).collect();
    let mut ranked = OpRerankArgs {
        candidates: candidates.clone(),
        ..Default::default()
    };
    let mut heated = OpDiffuseArgs {
        seeds: candidates.clone(),
        ..Default::default()
    };
    let mut diverse = OpDiversifyArgs {
        candidates,
        lambda_milli: Some(1000),
        limit: None,
    };
    let by_key: Vec<_> = rows.iter().collect();
    let by_input: Vec<_> = rows.iter().rev().collect();
    for (limit, n) in [
        (None, 20),
        (Some(0), 0),
        (Some(255), 255),
        (Some(256), 256),
        (Some(u32::MAX), 256),
    ] {
        (ranked.limit, heated.limit, diverse.limit) = (limit, limit, limit);
        for (bytes, order) in [
            (call(&mut vault, None, OP_RERANK, &ranked), &by_key),
            (call(&mut vault, None, OP_DIFFUSE, &heated), &by_key),
            (call(&mut vault, None, OP_DIVERSIFY, &diverse), &by_input),
        ] {
            assert_eq!(keys(&decode(&bytes)), order[..n], "{limit:?}");
        }
    }
}

#[test]
fn op_bounds_clamp_excessive_steps_and_empty_inputs_cleanly() {
    let mut vault = opened_with_links();
    for empty in [
        call(&mut vault, None, OP_RERANK, &OpRerankArgs::default()),
        call(&mut vault, None, OP_DIFFUSE, &OpDiffuseArgs::default()),
        call(&mut vault, None, OP_DIVERSIFY, &OpDiversifyArgs::default()),
    ] {
        assert_eq!(decode::<OpItemsReply>(&empty), OpItemsReply::default());
    }
    let empty = call(&mut vault, None, OP_EXPAND, &OpExpandArgs::default());
    assert_eq!(decode::<OpExpandReply>(&empty), OpExpandReply::default());
    let [a, b] = node_path(&mut vault, [("a", "start"), ("b", "end")]);
    link(&mut vault, &b, &a, home());
    let mut args = OpDiffuseArgs {
        seeds: vec![candidate(&a, u32::MAX)],
        steps: Some(999),
        damping_milli: Some(5000),
        limit: Some(u32::MAX),
    };
    let large = call(&mut vault, None, OP_DIFFUSE, &args);
    let clamped: OpItemsReply = decode(&large);
    assert_eq!(keys(&clamped), [&a, &b]);
    args.steps = Some(6);
    args.damping_milli = Some(1000);
    args.limit = Some(256);
    assert_eq!(large, call(&mut vault, None, OP_DIFFUSE, &args));
    args.limit = Some(0);
    let none: OpItemsReply = decode(&call(&mut vault, None, OP_DIFFUSE, &args));
    assert!(none.items.is_empty());

    let mut candidates = vec![candidate(&a, 0); 512];
    candidates.push(candidate(&b, 1_000_000));
    let rerank = OpRerankArgs {
        candidates,
        query: "end".into(),
        limit: None,
    };
    let capped: OpItemsReply = decode(&call(&mut vault, None, OP_RERANK, &rerank));
    assert_eq!(keys(&capped), [&a]);
}

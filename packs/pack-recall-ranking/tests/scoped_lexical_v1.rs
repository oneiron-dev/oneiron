//! The shipped plan through the Gate, including the time leg so even rows with no word hit
//! must earn their place. The vault and reader calls are the same as the other recall tests.

#[path = "recall_ranking/set_up.rs"]
#[allow(dead_code)]
mod set_up;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{
    AskArgs, Clock, Mark, PlanGetArgs, Plans, Reply, ServedText, TimeWindow, Why,
};
use pack_recall_ranking::plan::{self, PlanAsked, Process, Span};
use pack_recall_ranking::{arms, blocks, verbs};
use proofs_host::openings::at;
use proofs_host::{Vault, decode, done};
use set_up::{ask, ask_by, elsewhere, home, opened, record, record_at};

const PLAN: &str = "scoped_lexical_v1";

fn query(question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        window: Some(TimeWindow {
            from_ms: Some(0),
            until_ms: None,
            clock: Clock::Learned,
        }),
        kinds: vec![KIND_RECORD],
        plan: Some(PlanAsked::Shipped { name: PLAN.into() }),
        ..AskArgs::default()
    }
}

fn document(
    vault: &mut Vault,
    place: Place,
    slot: u32,
    id: &str,
    text: &str,
    fields: &[(&str, &str)],
) -> RowKey {
    let fields = fields
        .iter()
        .copied()
        .chain([("doc_id", id)])
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let input = PutRecordInput {
        origin: slot.to_le_bytes().to_vec(),
        kind: KIND_RECORD,
        text: text.into(),
        fields,
        level: level::PRIVATE,
        occurred: None,
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let answer = vault.call(None, PUT_RECORD, at(place, &input), place);
    decode(&done(answer, &PUT_RECORD).0)
}

#[track_caller]
fn score(reply: &Reply, key: &RowKey) -> f32 {
    reply
        .rows
        .iter()
        .find(|r| r.key == *key)
        .expect("a ranked row")
        .score
}

#[track_caller]
fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} vs {expected}");
}

#[test]
fn scoped_lexical_v1_is_shipped_opt_in_and_leaves_defaults_unchanged() {
    let plan = plan::shipped(PLAN).unwrap();
    assert_eq!(plan.check(), Ok(()));
    let [round] = plan.rounds.as_slice() else {
        panic!("one round")
    };
    let legs: Vec<_> = round
        .gather
        .iter()
        .map(|l| (l.name(), l.read.clone(), l.rows))
        .collect();
    assert_eq!(
        legs,
        [("w", arms::WORDS, Some(200)), ("t", arms::TIME, Some(20))]
    );
    let Process::Block(step) = &round.process else {
        panic!("a block")
    };
    assert_eq!((step.characters, blocks::check(step)), (65536, Ok(())));

    let mut vault = opened();
    let get = at(home(), &PlanGetArgs::Effort(PLAN.into()));
    let answer = vault.call(None, verbs::PLAN_GET, get, home());
    let got: Plans = decode(&done(answer, &verbs::PLAN_GET).0);
    let [seen] = got.plans.as_slice() else {
        panic!("one plan")
    };
    assert_eq!(&seen.plan, plan);
    assert_eq!((seen.price.programs, seen.price.model_calls), (0, 0));
    for effort in Effort::ALL {
        assert_eq!(plan::of_effort(effort).name, effort.name());
        let default = plan::without_vectors(effort).map(|p| p.name.as_str());
        assert_eq!(default, (effort == Effort::Medium).then_some("unicode_v3"));
    }
    assert!(plan::shipped("exact").is_some());
}

#[test]
fn scoped_lexical_v1_strict_view_non_interference_ignores_unreadable_rows() {
    let read = |private: bool| {
        let mut vault = opened();
        let body = format!("{}\n## Harbor\nquartz tariff", "preface ".repeat(300));
        document(&mut vault, home(), 1, "rule", &body, &[("links", "secret")]);
        record(&mut vault, "note", "tariff notes");
        if private {
            document(
                &mut vault,
                elsewhere(),
                2,
                "secret",
                "harbor quartz tariff",
                &[("references", "rule"), ("supersedes", "rule")],
            );
        }
        let reader = vault.let_in("member-a", Some(home()));
        ask_by(&mut vault, Some(reader.key), &query("harbor quartz tariff"))
    };
    let (alone, beside) = (read(false), read(true));
    assert_eq!((alone.mark, alone.rows.len()), (Mark::Full, 2));
    assert_eq!(alone.mark, beside.mark);
    assert_eq!(alone.empty, beside.empty);
    assert_eq!(alone.served_as, beside.served_as);
    assert_eq!(alone.rows.len(), beside.rows.len());
    for (a, b) in alone.rows.iter().zip(&beside.rows) {
        assert_eq!(
            (&a.key, a.score.to_bits(), &a.text),
            (&b.key, b.score.to_bits(), &b.text)
        );
    }
}

#[test]
fn scoped_lexical_v1_visible_corpus_idf_end_to_end_and_view_non_interference() {
    let mut vault = opened();
    // Only two word hits plus at most twenty time hits enter the candidate pool.
    for i in 0..34 {
        record(&mut vault, &format!("filler-{i}"), "routine notes");
    }
    let body = format!("# Cobalt\n{}dispatch", "background ".repeat(100));
    let rare = record(&mut vault, "rule", &body);
    let other = record(&mut vault, "note", "Notes\nsilver");
    let reader = vault.let_in("member-c", Some(home()));
    let args = query("cobalt silver copper zinc nickel");
    let before = ask_by(&mut vault, Some(reader.key), &args);
    assert_eq!(before.mark, Mark::Full);
    assert_eq!(before.rows.len(), 2);
    assert_eq!(before.rows[0].key, rare);
    assert_eq!(before.rows[1].key, other);
    assert!(matches!(
        before.served_as.as_ref().unwrap().texts[0],
        ServedText::Passage { .. }
    ));

    for i in 0..5 {
        record_at(&mut vault, &format!("hidden-{i}"), "Cobalt", elsewhere());
    }
    let after = ask_by(&mut vault, Some(reader.key), &args);
    assert_eq!(before.mark, after.mark);
    assert_eq!(before.empty, after.empty);
    assert_eq!(before.served_as, after.served_as);
    assert_eq!(before.rows.len(), after.rows.len());
    for (a, b) in before.rows.iter().zip(&after.rows) {
        assert_eq!(
            (&a.key, a.score.to_bits(), &a.text),
            (&b.key, b.score.to_bits(), &b.text)
        );
    }
}

#[test]
fn scoped_lexical_v1_ranks_doc_id_codes_bounded_ranges_and_project_identity() {
    let mut vault = opened();
    let title = "Specification ADR-0042";
    let exact = document(&mut vault, home(), 1, "ADR-0042", title, &[]);
    let mention = document(&mut vault, home(), 2, "mention", title, &[]);
    let middle = document(
        &mut vault,
        home(),
        3,
        "ADR-0041",
        "Specification ADR-0041",
        &[],
    );
    let get = |vault: &mut Vault, question: &str| ask(vault, &query(question));
    let one = get(&mut vault, "ADR-0042");
    assert_eq!(one.rows[0].key, exact);
    close(score(&one, &exact) - score(&one, &mention), 48.0);
    let small = get(&mut vault, "ADR-0040 to ADR-0043");
    let large = get(&mut vault, "ADR-0040 to ADR-0057");
    let mixed = get(&mut vault, "ADR-0040 to RFC-0043");
    for key in [&exact, &middle] {
        assert!(score(&small, key) > 48.0);
        assert!(score(&large, key) < 48.0);
        assert!(score(&mixed, key) < 48.0);
    }
    for (slot, code) in (4..).zip(["H2", "S1", "P10-auth"]) {
        let key = document(
            &mut vault,
            home(),
            slot,
            code,
            &format!("catalogue {code}"),
            &[],
        );
        let reply = get(&mut vault, &code.replace('-', "_"));
        assert_eq!(reply.rows[0].key, key);
        assert!(reply.rows[0].score >= 60.0);
    }
    let prose = "Redwood Atlas project north";
    let noise = document(
        &mut vault,
        home(),
        7,
        "notes",
        &format!("{prose} ").repeat(20),
        &[("title", prose)],
    );
    let project = document(
        &mut vault,
        home(),
        8,
        "project-card",
        prose,
        &[
            ("doc_kind", "Project"),
            ("project", "Redwood Atlas"),
            ("world", "North"),
            ("title", "other"),
        ],
    );
    // The same title and one copy of the text without a typed identity isolate the primary bonus.
    let plain = document(&mut vault, home(), 9, "entry", prose, &[("title", prose)]);
    let reply = get(&mut vault, prose);
    close(score(&reply, &project) - score(&reply, &plain), 32.0);
    assert_eq!(reply.rows[0].key, project);
    assert!(score(&reply, &project) > score(&reply, &noise) + 20.0);
}

#[test]
fn scoped_lexical_v1_scores_markdown_heading_windows_and_serves_verbatim_span() {
    let mut vault = opened();
    let preface = "préface 水 ".repeat(250);
    let padding = "résumé ".repeat(360);
    let make = |before: &str, after: &str| {
        format!("# Journal\n{preface}\n## {before}\n{padding}cobalt harbor 水\n## {after}\nfooter")
    };
    let same = make("Quartz", "Appendix");
    let other = make("Appendix", "Quartz");
    let together = record(&mut vault, "together", &same);
    let apart = record(&mut vault, "apart", &other);
    let reply = ask(&mut vault, &query("quartz cobalt harbor"));
    let first = &reply.rows[0];
    assert_eq!(first.key, together);
    // Equal BM25, title and body pair. Only this window also has its heading's IDF.
    close(
        first.score - score(&reply, &apart),
        (1.0_f32 + 0.5 / 2.5).ln(),
    );
    assert!(matches!(
        reply.served_as.unwrap().texts[0],
        ServedText::Passage { .. }
    ));
    assert!(first.text.contains("cobalt harbor") && first.text.len() <= 1024);
    let from = same.find(&first.text).expect("one verbatim passage");
    let span = Span {
        from: from as u32,
        to: (from + first.text.len()) as u32,
    };
    assert_eq!(span.of(&same), Some(first.text.as_str()));
    assert!(from > preface.len() && !first.text.contains("Appendix"));
}

#[test]
fn scoped_lexical_v1_passage_retains_highest_evidence_when_window_matches_exceed_part() {
    let padding = "background ".repeat(100);
    let answer = "Refund window is 30 days for quartz orders.";
    for (question, text, expected) in [
        (
            "refund window quartz",
            format!("{answer} {padding}Contact us for a refund"),
            answer,
        ),
        (
            "quartz cobalt harbor",
            format!("## Quartz\n{padding}cobalt harbor"),
            "cobalt harbor",
        ),
        (
            "quartz",
            format!("Notes: quartz at the inlet. {padding}quartz"),
            "quartz at the inlet.",
        ),
    ] {
        let mut vault = opened();
        let key = record(&mut vault, "rule", &text);
        let reply = ask(&mut vault, &query(question));
        let first = &reply.rows[0];
        assert_eq!(first.key, key);
        assert!(matches!(
            reply.served_as.unwrap().texts[0],
            ServedText::Passage { .. }
        ));
        assert!(first.text.len() <= 1024 && text.contains(&first.text));
        assert!(first.text.starts_with(expected), "{question}");
    }
}

#[test]
fn scoped_lexical_v1_boosts_simultaneous_one_hop_reciprocal_links_without_chaining() {
    let mut vault = opened();
    let a = document(
        &mut vault,
        home(),
        1,
        "H2",
        "quartz H2",
        &[("links", "bridge; zero")],
    );
    let b = document(
        &mut vault,
        home(),
        2,
        "bridge",
        "quartz cites TOWER",
        &[("backlinks", "h2")],
    );
    let c = document(&mut vault, home(), 3, "tower", "quartz cites Bridge", &[]);
    let one_way = document(
        &mut vault,
        home(),
        4,
        "single",
        "quartz",
        &[("links_to", "H2")],
    );
    let zero = document(
        &mut vault,
        home(),
        5,
        "zero",
        "unrelated",
        &[("references", "H2")],
    );

    let args = query("quartz H2");
    let mut unlinked = plan::shipped(PLAN).unwrap().clone();
    let Process::Block(block) = &mut unlinked.rounds[0].process else {
        panic!("a block")
    };
    block.values.insert("link_boost".into(), "0".into());
    let base = ask(
        &mut vault,
        &AskArgs {
            plan: Some(PlanAsked::Written(unlinked)),
            ..args.clone()
        },
    );
    let linked = ask(&mut vault, &args);
    let fused = |key| score(&base, key);
    assert!(fused(&a) > fused(&c));
    close(score(&linked, &a), fused(&a) + 0.92 * fused(&b));
    close(score(&linked, &b), fused(&b) + 0.92 * fused(&a));
    close(score(&linked, &c), fused(&c) + 0.92 * fused(&b));
    assert_eq!(score(&linked, &one_way), fused(&one_way));
    assert!(!linked.rows.iter().any(|r| r.key == zero));
}

#[test]
fn scoped_lexical_v1_downweights_superseded_and_pending_except_on_historical_queries() {
    let mut vault = opened();
    let mut decision = |slot, id, title, replaces| {
        document(
            &mut vault,
            home(),
            slot,
            id,
            "quartz",
            &[
                ("type", "Decision"),
                ("title", title),
                ("supersedes", replaces),
            ],
        )
    };
    let old = decision(1, "old", "Ruling: quartz", "none");
    let active = decision(2, "current", "Ruling: quartz", "OLD");
    let pending = decision(3, "draft", "Proposal: quartz", "none");
    let reply = ask(&mut vault, &query("quartz"));
    assert_eq!(reply.rows[0].key, active);
    close(score(&reply, &old), 0.8 * score(&reply, &active));
    close(score(&reply, &pending), 0.55 * score(&reply, &active));
    for question in ["originally quartz", "superseded quartz"] {
        let reply = ask(&mut vault, &query(question));
        assert_eq!(score(&reply, &active), score(&reply, &old));
        assert_eq!(score(&reply, &active), score(&reply, &pending));
    }
}

#[test]
fn scoped_lexical_v1_abstains_uniformly_for_absent_keys_and_unauthorized_probes() {
    let mut vault = opened();
    let public = record(
        &mut vault,
        "notice",
        "quartz freight REQ 2026 ALPHA 99 oir11 A123 XYZ",
    );
    let reader = vault.let_in("member-b", Some(home()));
    let ask = |v: &mut Vault, text| ask_by(v, Some(reader.key), &query(text));
    let probe = "quartz freight REQ-2026-ALPHA-99";
    let absent = ask(&mut vault, probe);
    record_at(&mut vault, "hidden", probe, elsewhere());
    for reply in [
        absent,
        ask(&mut vault, probe),
        ask(&mut vault, "freight oir11_0123456789abcdef0123456789abcdef"),
        ask(&mut vault, "freight A123-XYZ"),
        ask(&mut vault, "the freight in distant amber island routes"),
        ask(&mut vault, "where is the"),
        ask(&mut vault, "walrus"),
    ] {
        assert_eq!(reply.mark, Mark::Abstained);
        assert_eq!(reply.why, [Why::NoEvidence]);
        assert_eq!(reply.empty.unwrap().reason, "below_threshold");
        assert!(reply.rows.is_empty());
    }
    let supported = ask(&mut vault, "quartz freight");
    assert_eq!(supported.mark, Mark::Full);
    assert_eq!(supported.rows[0].key, public);
}

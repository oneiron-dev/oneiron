use super::set_up::*;
use crate::memory::record_input;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::{memory::Source, scope::Place, store::RowKey};
use core_secret::KeyHandle;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{
    AskArgs, Clock, Mark, PlanGetArgs, Plans, Read, Reply, ServedText, TimeWindow, Why,
};
use pack_recall_ranking::plan::{self, PlanAsked, Process};
use pack_recall_ranking::{arms, blocks, keys, verbs};
use proofs_host::Vault;

const V1: &str = "scoped_lexical_v1";
const V2: &str = "scoped_lexical_v2";

fn query(plan: &str, question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        window: Some(TimeWindow {
            from_ms: Some(0),
            until_ms: None,
            clock: Clock::Learned,
        }),
        kinds: vec![KIND_RECORD],
        plan: Some(PlanAsked::Shipped { name: plan.into() }),
        ..AskArgs::default()
    }
}

fn document(slot: u32, id: &str, text: &str, fields: &[(&str, &str)]) -> PutRecordInput {
    let mut input = record_input(slot.to_le_bytes(), text);
    input.fields.extend(
        fields
            .iter()
            .copied()
            .chain([("doc_id", id)])
            .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    input
}

fn doc(v: &mut Vault, slot: u32, id: &str, text: &str, fields: &[(&str, &str)]) -> RowKey {
    v.owner_at(PUT_RECORD, &document(slot, id, text, fields), home())
}

fn linked_and_plain(
    v: &mut Vault,
    who: Option<KeyHandle>,
    name: &str,
    question: &str,
) -> (Reply, Reply) {
    let mut args = query(name, question);
    let linked = ask_by(v, who, &args);
    let mut plan = plan::shipped(name).unwrap().clone();
    let Process::Block(block) = &mut plan.rounds[0].process else {
        panic!("expected a block")
    };
    block.values.insert("link_boost".into(), "0".into());
    args.plan = Some(PlanAsked::Written(plan));
    (linked, ask_by(v, who, &args))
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

fn same_scores(a: &Reply, b: &Reply, keys: &[&RowKey]) {
    for k in keys {
        assert_eq!(score(a, k).to_bits(), score(b, k).to_bits(), "{k:?}");
    }
}

fn same_view(a: &Reply, b: &Reply) {
    assert_eq!(
        (a.mark, &a.empty, &a.served_as),
        (b.mark, &b.empty, &b.served_as)
    );
    assert_eq!(a.rows.len(), b.rows.len());
    for (l, r) in a.rows.iter().zip(&b.rows) {
        assert_eq!(
            (&l.key, l.score.to_bits(), &l.text),
            (&r.key, r.score.to_bits(), &r.text)
        );
    }
}

fn hits(reply: &Reply, round: u32, leg: &str) -> Option<u32> {
    reply
        .plan
        .as_ref()
        .unwrap()
        .legs
        .iter()
        .find(|l| l.round == round && l.leg == leg)
        .map(|l| l.hits)
}

#[test]
fn v1_is_shipped_opt_in_and_leaves_defaults_unchanged() {
    let plan = plan::shipped(V1).unwrap();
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
    let got: Plans = vault.owner_at(verbs::PLAN_GET, &PlanGetArgs::Effort(V1.into()), home());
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
fn lexical_plans_ignore_unreadable_matches_and_cross_place_links() {
    for (link, reference) in [("secret", "rule"), ("elsewhere/secret", "home/rule")] {
        let mut v = opened();
        let question = "harbor quartz tariff";
        let body = format!("{}\n## Harbor\nquartz tariff", "preface ".repeat(300));
        doc(
            &mut v,
            1,
            "rule",
            &body,
            &[("qualified_id", "home/rule"), ("links", link)],
        );
        doc(
            &mut v,
            2,
            "note",
            "tariff notes",
            &[("qualified_id", "home/note")],
        );
        let member = v.let_in("member-a", Some(home()));
        let read = |v: &mut Vault| {
            [V1, V2].map(|plan| ask_by(v, Some(member.key), &query(plan, question)))
        };
        let visible = read(&mut v);
        let hidden = document(
            3,
            "secret",
            question,
            &[
                ("qualified_id", "elsewhere/secret"),
                ("links", reference),
                ("references", reference),
                ("backlinks", reference),
                ("supersedes", reference),
            ],
        );
        let _: RowKey = v.owner_at(PUT_RECORD, &hidden, elsewhere());
        for i in 0..5 {
            record_at(&mut v, &format!("private-{i}"), question, elsewhere());
        }
        v.reopen();
        for (a, b) in visible.iter().zip(read(&mut v)) {
            assert_eq!((a.mark, a.rows.len()), (Mark::Full, 2));
            same_view(a, &b);
        }
    }
}

#[test]
fn v1_visible_corpus_idf_end_to_end_and_view_non_interference() {
    let mut v = opened();
    // Only two word hits plus at most twenty time hits enter the candidate pool.
    for i in 0..34 {
        record(&mut v, &format!("filler-{i}"), "routine notes");
    }
    let body = format!("# Cobalt\n{}dispatch", "background ".repeat(100));
    let rare = record(&mut v, "rule", &body);
    let other = record(&mut v, "note", "Notes\nsilver");
    let reader = v.let_in("member-c", Some(home()));
    let args = query(V1, "cobalt silver copper zinc nickel");
    let before = ask_by(&mut v, Some(reader.key), &args);
    assert_eq!(before.mark, Mark::Full);
    assert_eq!(before.rows.len(), 2);
    assert_eq!(before.rows[0].key, rare);
    assert_eq!(before.rows[1].key, other);
    assert!(matches!(
        before.served_as.as_ref().unwrap().texts[0],
        ServedText::Passage { .. }
    ));

    for i in 0..5 {
        record_at(&mut v, &format!("hidden-{i}"), "Cobalt", elsewhere());
    }
    let after = ask_by(&mut v, Some(reader.key), &args);

    same_view(&before, &after);
}

#[test]
fn v1_ranks_doc_id_codes_bounded_ranges_and_project_identity() {
    let mut v = opened();
    let title = "Specification ADR-0042";
    let exact = doc(&mut v, 1, "ADR-0042", title, &[]);
    let mention = doc(&mut v, 2, "mention", title, &[]);
    let middle = doc(&mut v, 3, "ADR-0041", "Specification ADR-0041", &[]);
    let get = |v: &mut Vault, question: &str| ask(v, &query(V1, question));
    let one = get(&mut v, "ADR-0042");
    assert_eq!(one.rows[0].key, exact);
    close(score(&one, &exact) - score(&one, &mention), 48.0);
    let small = get(&mut v, "ADR-0040 to ADR-0043");
    let large = get(&mut v, "ADR-0040 to ADR-0057");
    let mixed = get(&mut v, "ADR-0040 to RFC-0043");
    for key in [&exact, &middle] {
        assert!(score(&small, key) > 48.0);
        assert!(score(&large, key) < 48.0);
        assert!(score(&mixed, key) < 48.0);
    }
    for (slot, code) in (4..).zip(["H2", "S1", "P10-auth"]) {
        let key = doc(&mut v, slot, code, &format!("catalogue {code}"), &[]);
        let reply = get(&mut v, &code.replace('-', "_"));
        assert_eq!(reply.rows[0].key, key);
        assert!(reply.rows[0].score >= 60.0);
    }
    let prose = "Redwood Atlas project north";
    let noise = doc(
        &mut v,
        7,
        "notes",
        &format!("{prose} ").repeat(20),
        &[("title", prose)],
    );
    let project = doc(
        &mut v,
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
    let plain = doc(&mut v, 9, "entry", prose, &[("title", prose)]);
    let reply = get(&mut v, prose);
    close(score(&reply, &project) - score(&reply, &plain), 32.0);
    assert_eq!(reply.rows[0].key, project);
    assert!(score(&reply, &project) > score(&reply, &noise) + 20.0);
}

#[test]
fn v1_scores_markdown_heading_windows_and_serves_verbatim_span() {
    let mut v = opened();
    let preface = "préface 水 ".repeat(250);
    let padding = "résumé ".repeat(360);
    let make = |before: &str, after: &str| {
        format!("# Journal\n{preface}\n## {before}\n{padding}cobalt harbor 水\n## {after}\nfooter")
    };
    let same = make("Quartz", "Appendix");
    let other = make("Appendix", "Quartz");
    let together = record(&mut v, "together", &same);
    let apart = record(&mut v, "apart", &other);
    let reply = ask(&mut v, &query(V1, "quartz cobalt harbor"));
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
    assert!(from > preface.len() && !first.text.contains("Appendix"));
}

#[test]
fn v1_passage_retains_highest_evidence_when_window_matches_exceed_part() {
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
        let mut v = opened();
        let key = record(&mut v, "rule", &text);
        let reply = ask(&mut v, &query(V1, question));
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
fn v1_boosts_simultaneous_one_hop_reciprocal_links_without_chaining() {
    let mut v = opened();
    let a = doc(&mut v, 1, "H2", "quartz H2", &[("links", "bridge; zero")]);
    let b = doc(
        &mut v,
        2,
        "bridge",
        "quartz cites TOWER",
        &[("backlinks", "h2")],
    );
    let c = doc(&mut v, 3, "tower", "quartz cites Bridge", &[]);
    let one_way = doc(&mut v, 4, "single", "quartz", &[("links_to", "H2")]);
    let zero = doc(&mut v, 5, "zero", "unrelated", &[("references", "H2")]);

    let (linked, base) = linked_and_plain(&mut v, None, V1, "quartz H2");
    let fused = |key| score(&base, key);
    assert!(fused(&a) > fused(&c));
    close(score(&linked, &a), fused(&a) + 0.92 * fused(&b));
    close(score(&linked, &b), fused(&b) + 0.92 * fused(&a));
    close(score(&linked, &c), fused(&c) + 0.92 * fused(&b));
    assert_eq!(score(&linked, &one_way), fused(&one_way));
    assert!(!linked.rows.iter().any(|r| r.key == zero));
}

#[test]
fn v1_downweights_superseded_and_pending_except_on_historical_queries() {
    let mut v = opened();
    let mut decision = |slot, id, title, replaces| {
        doc(
            &mut v,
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
    let reply = ask(&mut v, &query(V1, "quartz"));
    assert_eq!(reply.rows[0].key, active);
    close(score(&reply, &old), 0.8 * score(&reply, &active));
    close(score(&reply, &pending), 0.55 * score(&reply, &active));
    for question in ["originally quartz", "superseded quartz"] {
        let reply = ask(&mut v, &query(V1, question));
        assert_eq!(score(&reply, &active), score(&reply, &old));
        assert_eq!(score(&reply, &active), score(&reply, &pending));
    }
}

#[test]
fn v1_abstains_uniformly_for_absent_keys_and_unauthorized_probes() {
    let mut v = opened();
    let public = record(
        &mut v,
        "notice",
        "quartz freight REQ 2026 ALPHA 99 oir11 A123 XYZ",
    );
    let reader = v.let_in("member-b", Some(home()));
    let ask = |v: &mut Vault, text| ask_by(v, Some(reader.key), &query(V1, text));
    let probe = "quartz freight REQ-2026-ALPHA-99";
    let absent = ask(&mut v, probe);
    record_at(&mut v, "hidden", probe, elsewhere());
    for reply in [
        absent,
        ask(&mut v, probe),
        ask(&mut v, "freight oir11_0123456789abcdef0123456789abcdef"),
        ask(&mut v, "freight A123-XYZ"),
        ask(&mut v, "the freight in distant amber island routes"),
        ask(&mut v, "where is the"),
        ask(&mut v, "walrus"),
    ] {
        assert_eq!(reply.mark, Mark::Abstained);
        assert_eq!(reply.why, [Why::NoEvidence]);
        assert_eq!(reply.empty.unwrap().reason, "below_threshold");
        assert!(reply.rows.is_empty());
    }
    let supported = ask(&mut v, "quartz freight");
    assert_eq!(supported.mark, Mark::Full);
    assert_eq!(supported.rows[0].key, public);
}

// More than the first round's 200 word and 20 time hits.
fn distractors(v: &mut Vault, text: &str) {
    for slot in 10..220 {
        doc(v, slot, &format!("d-{slot}"), text, &[]);
    }
}

#[test]
fn v2_fetches_reciprocal_links_and_provenance_past_round_one() {
    for leg in ["s", "h"] {
        let mut v = opened();
        let (source, seed, q) = if leg == "s" {
            let body = format!("summary {}", "background ".repeat(120));
            let src = doc(&mut v, 1, "ADR-0041", &body, &[]);
            distractors(&mut v, "cobalt ADR-0099 cobalt ADR-0099");
            let mut input = document(
                221,
                "ADR-0040",
                "cobalt ADR-0040 ADR-0043 cobalt ADR-0040 ADR-0043 cobalt ADR-0040 ADR-0043",
                &[],
            );
            input.source = Source::Inferred;
            input.written_from.push(src.clone());
            let seed: RowKey = v.owner_at(PUT_RECORD, &input, home());
            (src, seed, "cobalt ADR-0040 to ADR-0043")
        } else {
            let body = format!("protocol {}", "background ".repeat(120));
            let src = doc(
                &mut v,
                1,
                "companion-b",
                &body,
                &[
                    ("qualified_id", "south/companion-b"),
                    ("links", "north/study-a"),
                ],
            );
            distractors(&mut v, "cobalt harbor protocol cobalt harbor protocol");
            let seed = doc(
                &mut v,
                221,
                "ADR-0042",
                "cobalt harbor protocol ADR-0042 cobalt harbor protocol",
                &[
                    ("qualified_id", "north/study-a"),
                    ("title", "Cobalt Harbor Protocol ADR-0042"),
                    ("links", "south/companion-b"),
                ],
            );
            (src, seed, "cobalt harbor protocol ADR-0042")
        };
        let v1 = ask(&mut v, &query(V1, q));
        assert!(!v1.rows.iter().any(|r| r.key == source));
        let (v2, plain) = linked_and_plain(&mut v, None, V2, q);
        assert_eq!(v2.mark, Mark::Full);
        assert_eq!((&v2.rows[0].key, &v2.rows[1].key), (&seed, &source));
        assert!(v2.plan.as_ref().unwrap().not_run.is_empty());
        assert_eq!(hits(&v2, 2, leg), Some(1));
        if leg == "s" {
            assert_eq!(hits(&v2, 2, "h"), None);
        } else {
            assert!(v2.rows[1].score > v2.rows[2].score);
            assert!(!plain.rows.iter().any(|r| r.key == source));
        }
    }
}

#[test]
fn v2_blocks_hidden_intermediate_traversal() {
    let mut v = opened();
    let hidden = ("links", "vault/hidden-h");
    let body = format!("quartz {}", "background ".repeat(120));
    let outside = doc(
        &mut v,
        1,
        "doc-c-out",
        &body,
        &[("qualified_id", "west/doc-c-out"), hidden],
    );
    distractors(&mut v, "quartz lantern quartz lantern");
    let visible = doc(
        &mut v,
        221,
        "doc-c-vis",
        "quartz lantern beacon",
        &[
            ("qualified_id", "east/doc-c-vis"),
            ("title", "Quartz Lantern Beacon"),
            hidden,
        ],
    );
    let a = doc(
        &mut v,
        222,
        "ADR-0099",
        "quartz lantern ADR-0099 quartz lantern",
        &[
            ("qualified_id", "north/doc-a"),
            ("title", "Quartz Lantern ADR-0099"),
            hidden,
        ],
    );
    let question = "quartz lantern beacon ADR-0099";
    let bridge = document(
        223,
        "hidden-h",
        question,
        &[
            ("qualified_id", "vault/hidden-h"),
            ("links", "west/doc-c-out; east/doc-c-vis"),
            ("backlinks", "north/doc-a; west/doc-c-out; east/doc-c-vis"),
        ],
    );
    let _: RowKey = v.owner_at(PUT_RECORD, &bridge, elsewhere());
    let reader = v.let_in("member-h", Some(home()));
    let (reply, plain) = linked_and_plain(&mut v, Some(reader.key), V2, question);
    assert_eq!(reply.mark, Mark::Full);
    assert_eq!(reply.rows[0].key, a);
    assert!(!reply.rows.iter().any(|r| r.key == outside));
    same_scores(&reply, &plain, &[&a, &visible]);
    assert_eq!(hits(&reply, 2, "h"), Some(0));
}

#[test]
fn only_v1_boosts_bare_mentions() {
    let mut v = opened();
    let x = doc(&mut v, 1, "bridge", "quartz cites TOWER", &[]);
    let y = doc(&mut v, 2, "tower", "quartz cites Bridge", &[]);
    let (v2, plain) = linked_and_plain(&mut v, None, V2, "quartz");
    same_scores(&v2, &plain, &[&x, &y]);
    let v1 = ask(&mut v, &query(V1, "quartz"));
    assert!(score(&v1, &x) > score(&v2, &x));
}

#[test]
fn v2_requires_a_qualified_name_to_disambiguate_places() {
    let third = Place::whole_world(Id::of(Purpose::new("recall.v2_test"), &[b"third world"]));
    for (id, target, back) in [
        ("hub-a", "notes", "hub-a"),
        ("hub-q", "b/notes", "a/hub-q; notes"),
    ] {
        let mut v = opened();
        let hub = doc(
            &mut v,
            1,
            id,
            "quartz H2",
            &[("qualified_id", &format!("a/{id}")), ("links", target)],
        );
        let [b, c] =
            [(elsewhere(), 2, "b/notes"), (third, 3, "c/notes")].map(|(place, slot, qualified)| {
                let input = document(
                    slot,
                    "notes",
                    "quartz",
                    &[("qualified_id", qualified), ("links", back)],
                );
                v.owner_at(PUT_RECORD, &input, place)
            });
        let (linked, plain) = linked_and_plain(&mut v, None, V2, "quartz H2");
        same_scores(&linked, &plain, &[&c]);
        if target == "notes" {
            same_scores(&linked, &plain, &[&hub, &b]);
        } else {
            for (from, to) in [(&hub, &b), (&b, &hub)] {
                let expected = score(&plain, to) + 0.92 * score(&plain, from);
                assert!((score(&linked, to) - expected).abs() < 0.001);
            }
        }
    }
}

#[test]
fn v2_gathers_but_does_not_serve_zero_evidence_neighbors() {
    for setting in [false, true] {
        let mut v = opened();
        let (text, query_text, mate, body) = if setting {
            ("a heron by the weir", "heron", "mate-b", "companion note")
        } else {
            (
                "quartz harbor",
                "quartz harbor",
                "zero-b",
                "completely unrelated maple cedar",
            )
        };
        let qualified = format!("south/{mate}");
        let seed = doc(
            &mut v,
            1,
            "seed-a",
            text,
            &[("qualified_id", "north/seed-a"), ("links", &qualified)],
        );
        let mut fields = vec![
            ("qualified_id", qualified.as_str()),
            ("backlinks", "north/seed-a"),
        ];
        if !setting {
            fields.push(("links", "north/seed-a"));
        }
        doc(&mut v, 2, mate, body, &fields);
        let args = if setting {
            let entry = Value::Text(format!("shipped:{V2}"));
            v.put_setting(
                keys::EFFORT_PLANS,
                Value::Map([("light".into(), entry)].into()),
            );
            light(query_text)
        } else {
            AskArgs {
                window: None,
                ..query(V2, query_text)
            }
        };
        let reply = ask(&mut v, &args);
        assert_eq!((reply.mark, reply.rows.len()), (Mark::Full, 1));
        assert_eq!(reply.rows[0].key, seed);
        let ran = reply.plan.as_ref().unwrap();
        assert!(ran.not_run.is_empty());
        assert_eq!(ran.name, V2);
        assert_eq!((&ran.version, &reply.plan_version), (&None, &None));
        assert_eq!(hits(&reply, 2, "h"), Some(1));
        if setting {
            for leg in ["s", "g"] {
                assert!(hits(&reply, 2, leg).is_some());
            }
        } else {
            assert_eq!(hits(&reply, 1, "w"), Some(1));
        }
    }
}

#[test]
fn abstention_counts_only_visible_rows_and_never_masks_expiry() {
    use pack_recall_ranking::evidence_floors::ANOMALOUS_REPEAT_RUN;
    let mut v = timed_vault();
    let reader = v.let_in("member-b", Some(home()));
    v.keep_record("quartz freight", home());
    v.keep_record("river survey", home());
    v.keep_record("walrus", elsewhere());
    let mut args = query(V1, "walrus");
    let reply = ask_by(&mut v, Some(reader.key), &args);
    assert_eq!(
        reply
            .reads
            .iter()
            .find(|r| r.read == Read::Time)
            .unwrap()
            .hits,
        2
    );
    assert_eq!(reply.mark, Mark::Abstained);
    assert_eq!(reply.why, [Why::NoEvidence]);
    assert!(reply.rows.is_empty());
    assert_eq!(reply.empty.unwrap().reason, "below_threshold");
    assert_eq!(reply.withheld_by_floor, 2);
    args.question = "h".repeat(ANOMALOUS_REPEAT_RUN);
    args.deadline_ms = Some(1);
    let late = ask_by(&mut v, Some(reader.key), &args);
    assert_eq!(late.mark, Mark::Partial);
    assert_ne!(late.empty.unwrap().reason, "below_threshold");
}

//! End-to-end acceptance tests for the opt-in 2-round visibility-checked lexical plan
//! `scoped_lexical_v2`, exercised through the Gate over a real vault.

#[path = "recall_ranking/set_up.rs"]
#[allow(dead_code)]
mod set_up;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{AskArgs, Clock, Mark, Reply, TimeWindow};
use pack_recall_ranking::keys;
use pack_recall_ranking::plan::{self, PlanAsked, Process};
use proofs_host::openings::at;
use proofs_host::{Vault, decode, done};
use set_up::{ask, ask_by, elsewhere, home, light, opened, record_at};

const PLAN_V1: &str = "scoped_lexical_v1";
const PLAN_V2: &str = "scoped_lexical_v2";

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

fn query_no_window(plan: &str, question: &str) -> AskArgs {
    AskArgs {
        window: None,
        ..query(plan, question)
    }
}

fn unlinked_v2(args: &AskArgs) -> AskArgs {
    let mut plan = plan::shipped(PLAN_V2).unwrap().clone();
    let Process::Block(block) = &mut plan.rounds[0].process else {
        panic!("a block")
    };
    block.values.insert("link_boost".into(), "0".into());
    AskArgs {
        plan: Some(PlanAsked::Written(plan)),
        ..args.clone()
    }
}

fn document_from(
    vault: &mut Vault,
    place: Place,
    slot: u32,
    id: &str,
    text: &str,
    fields: &[(&str, &str)],
    written_from: Vec<RowKey>,
) -> RowKey {
    let fields = fields
        .iter()
        .copied()
        .chain([("doc_id", id)])
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let source = if written_from.is_empty() {
        Source::UserStated
    } else {
        Source::Inferred
    };
    let input = PutRecordInput {
        origin: slot.to_le_bytes().to_vec(),
        kind: KIND_RECORD,
        text: text.into(),
        fields,
        level: level::PRIVATE,
        occurred: None,
        source,
        written_from,
    };
    let answer = vault.call(None, PUT_RECORD, at(place, &input), place);
    decode(&done(answer, &PUT_RECORD).0)
}

fn document(
    vault: &mut Vault,
    place: Place,
    slot: u32,
    id: &str,
    text: &str,
    fields: &[(&str, &str)],
) -> RowKey {
    document_from(vault, place, slot, id, text, fields, Vec::new())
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
    assert!((actual - expected).abs() < 0.001, "{actual} vs {expected}");
}

#[test]
fn scoped_lexical_v2_fetches_visible_reciprocal_companion_outside_round1_top_k() {
    // Part A: explicit qualified_id link fetches a reciprocal companion past the round-1 words:200
    // and time:20 cutoffs, boosts it reciprocally, and ranks it in the top 2.
    {
        let mut vault = opened();
        let companion = document(
            &mut vault,
            home(),
            1,
            "companion-b",
            &format!("protocol {}", "background ".repeat(120)),
            &[
                ("qualified_id", "south/companion-b"),
                ("links", "north/study-a"),
            ],
        );
        for slot in 10..220 {
            document(
                &mut vault,
                home(),
                slot,
                &format!("d-{slot}"),
                "cobalt harbor protocol cobalt harbor protocol",
                &[],
            );
        }
        let seed = document(
            &mut vault,
            home(),
            221,
            "ADR-0042",
            "cobalt harbor protocol ADR-0042 cobalt harbor protocol",
            &[
                ("qualified_id", "north/study-a"),
                ("title", "Cobalt Harbor Protocol ADR-0042"),
                ("links", "south/companion-b"),
            ],
        );

        let question = "cobalt harbor protocol ADR-0042";
        let v1 = ask(&mut vault, &query(PLAN_V1, question));
        assert!(
            !v1.rows.iter().any(|r| r.key == companion),
            "companion must fall outside round-1 cutoffs"
        );

        let args = query(PLAN_V2, question);
        let v2 = ask(&mut vault, &args);
        assert_eq!(v2.mark, Mark::Full, "{v2:?}");
        assert!(v2.rows.len() >= 2);
        assert_eq!(v2.rows[0].key, seed);
        assert_eq!(v2.rows[1].key, companion);

        assert!(
            v2.rows.len() >= 3 && score(&v2, &companion) > score(&v2, &v2.rows[2].key),
            "fetched companion must outrank distractors via reciprocal boost"
        );
        let unlinked = ask(&mut vault, &unlinked_v2(&args));
        assert!(
            !unlinked.rows.iter().any(|r| r.key == companion),
            "without reciprocal boost companion falls past the top-80 cut"
        );
        let ran = v2.plan.expect("v2 plan ran");
        assert!(ran.not_run.is_empty());
        assert!(
            ran.legs
                .iter()
                .any(|l| l.round == 2 && l.leg == "h" && l.hits == 1),
            "{:?}",
            ran.legs
        );
    }

    // Part B: written_from provenance fetches a companion outside round-1 top-k via recall.arm.sources.
    {
        let mut vault = opened();
        let source = document(
            &mut vault,
            home(),
            1,
            "ADR-0041",
            &format!("summary {}", "background ".repeat(120)),
            &[],
        );
        for slot in 10..220 {
            document(
                &mut vault,
                home(),
                slot,
                &format!("d-{slot}"),
                "cobalt ADR-0099 cobalt ADR-0099",
                &[],
            );
        }
        let seed = document_from(
            &mut vault,
            home(),
            221,
            "ADR-0040",
            "cobalt ADR-0040 ADR-0043 cobalt ADR-0040 ADR-0043 cobalt ADR-0040 ADR-0043",
            &[],
            vec![source.clone()],
        );

        let question = "cobalt ADR-0040 to ADR-0043";
        let v1 = ask(&mut vault, &query(PLAN_V1, question));
        assert!(!v1.rows.iter().any(|r| r.key == source));

        let v2 = ask(&mut vault, &query(PLAN_V2, question));
        assert_eq!(v2.mark, Mark::Full, "{v2:?}");
        assert!(v2.rows.len() >= 2);
        assert_eq!(v2.rows[0].key, seed);
        assert_eq!(v2.rows[1].key, source);
        let ran = v2.plan.expect("v2 plan ran");
        assert!(ran.not_run.is_empty());
        assert!(
            ran.legs
                .iter()
                .any(|l| l.round == 2 && l.leg == "s" && l.hits == 1),
            "{:?}",
            ran.legs
        );
        assert!(!ran.legs.iter().any(|l| l.round == 2 && l.leg == "h"));
    }
}

#[test]
fn scoped_lexical_v2_blocks_hidden_intermediate_traversal() {
    let mut vault = opened();
    let c_outside = document(
        &mut vault,
        home(),
        1,
        "doc-c-out",
        &format!("quartz {}", "background ".repeat(120)),
        &[
            ("qualified_id", "west/doc-c-out"),
            ("links", "vault/hidden-h"),
        ],
    );
    for slot in 10..220 {
        document(
            &mut vault,
            home(),
            slot,
            &format!("d-{slot}"),
            "quartz lantern quartz lantern",
            &[],
        );
    }
    let c_visible = document(
        &mut vault,
        home(),
        221,
        "doc-c-vis",
        "quartz lantern beacon",
        &[
            ("qualified_id", "east/doc-c-vis"),
            ("title", "Quartz Lantern Beacon"),
            ("links", "vault/hidden-h"),
        ],
    );
    let a = document(
        &mut vault,
        home(),
        222,
        "ADR-0099",
        "quartz lantern ADR-0099 quartz lantern",
        &[
            ("qualified_id", "north/doc-a"),
            ("title", "Quartz Lantern ADR-0099"),
            ("links", "vault/hidden-h"),
        ],
    );
    document(
        &mut vault,
        elsewhere(),
        223,
        "hidden-h",
        "quartz lantern beacon ADR-0099",
        &[
            ("qualified_id", "vault/hidden-h"),
            ("links", "west/doc-c-out; east/doc-c-vis"),
            ("backlinks", "north/doc-a; west/doc-c-out; east/doc-c-vis"),
        ],
    );

    let reader = vault.let_in("member-h", Some(home()));
    let args = query(PLAN_V2, "quartz lantern beacon ADR-0099");
    let v2 = ask_by(&mut vault, Some(reader.key), &args);
    let unlinked = ask_by(&mut vault, Some(reader.key), &unlinked_v2(&args));

    assert_eq!(v2.mark, Mark::Full, "{v2:?}");
    assert!(
        !v2.rows.iter().any(|r| r.key == c_outside),
        "C outside round 1 must never be gathered through hidden H"
    );
    assert_eq!(v2.rows[0].key, a);
    assert!(v2.rows.iter().any(|r| r.key == c_visible));
    assert_eq!(
        score(&v2, &c_visible).to_bits(),
        score(&unlinked, &c_visible).to_bits(),
        "C must receive zero hop boost through hidden H"
    );
    assert_eq!(
        score(&v2, &a).to_bits(),
        score(&unlinked, &a).to_bits(),
        "A must receive zero hop boost from hidden H"
    );
    let ran = v2.plan.expect("v2 plan ran");
    assert!(
        ran.legs
            .iter()
            .any(|l| l.round == 2 && l.leg == "h" && l.hits == 0),
        "{:?}",
        ran.legs
    );
}

#[test]
fn scoped_lexical_v2_ignores_hidden_target_and_preserves_view_non_interference() {
    let read = |private: bool| {
        let mut vault = opened();
        let body = format!("{}\n## Harbor\nquartz tariff", "preface ".repeat(300));
        document(
            &mut vault,
            home(),
            1,
            "rule",
            &body,
            &[("qualified_id", "home/rule"), ("links", "elsewhere/secret")],
        );
        document(
            &mut vault,
            home(),
            2,
            "note",
            "tariff notes",
            &[("qualified_id", "home/note")],
        );
        if private {
            document(
                &mut vault,
                elsewhere(),
                3,
                "secret",
                "harbor quartz tariff",
                &[
                    ("qualified_id", "elsewhere/secret"),
                    ("links", "home/rule"),
                    ("references", "home/rule"),
                    ("backlinks", "home/rule"),
                    ("supersedes", "home/rule"),
                ],
            );
            for i in 0..5 {
                record_at(
                    &mut vault,
                    &format!("hidden-{i}"),
                    "harbor quartz tariff",
                    elsewhere(),
                );
            }
        }
        let reader = vault.let_in("member-a", Some(home()));
        ask_by(
            &mut vault,
            Some(reader.key),
            &query(PLAN_V2, "harbor quartz tariff"),
        )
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
fn scoped_lexical_v2_disables_bare_id_mentions_and_avoids_short_id_collisions() {
    // (a) Prose mentions of doc_id create zero hop boost in scoped_lexical_v2.
    {
        let mut vault = opened();
        let x = document(&mut vault, home(), 1, "bridge", "quartz cites TOWER", &[]);
        let y = document(&mut vault, home(), 2, "tower", "quartz cites Bridge", &[]);
        let args = query(PLAN_V2, "quartz");
        let v2 = ask(&mut vault, &args);
        let unlinked = ask(&mut vault, &unlinked_v2(&args));
        let v1 = ask(&mut vault, &query(PLAN_V1, "quartz"));

        assert_eq!(score(&v2, &x).to_bits(), score(&unlinked, &x).to_bits());
        assert_eq!(score(&v2, &y).to_bits(), score(&unlinked, &y).to_bits());
        assert!(score(&v1, &x) > score(&v2, &x));
    }

    let place_a = home();
    let place_b = elsewhere();
    let place_c = Place::whole_world(Id::of(Purpose::new("recall.v2_test"), &[b"third world"]));

    // (b1) Colliding bare "notes" across two distinct visible places never cross-joins.
    {
        let mut vault = opened();
        let hub = document(
            &mut vault,
            place_a,
            1,
            "hub-a",
            "quartz H2",
            &[("qualified_id", "a/hub-a"), ("links", "notes")],
        );
        let b_notes = document(
            &mut vault,
            place_b,
            2,
            "notes",
            "quartz",
            &[("qualified_id", "b/notes"), ("links", "hub-a")],
        );
        let c_notes = document(
            &mut vault,
            place_c,
            3,
            "notes",
            "quartz",
            &[("qualified_id", "c/notes"), ("links", "hub-a")],
        );
        let args = query(PLAN_V2, "quartz H2");
        let v2 = ask(&mut vault, &args);
        let unlinked = ask(&mut vault, &unlinked_v2(&args));
        for key in [&hub, &b_notes, &c_notes] {
            assert_eq!(score(&v2, key).to_bits(), score(&unlinked, key).to_bits());
        }
    }

    // (b2) Exact qualified_id resolves cleanly without colliding with another place's "notes".
    {
        let mut vault = opened();
        let hub = document(
            &mut vault,
            place_a,
            1,
            "hub-q",
            "quartz H2",
            &[("qualified_id", "a/hub-q"), ("links", "b/notes")],
        );
        let b_notes = document(
            &mut vault,
            place_b,
            2,
            "notes",
            "quartz",
            &[("qualified_id", "b/notes"), ("links", "a/hub-q; notes")],
        );
        let c_notes = document(
            &mut vault,
            place_c,
            3,
            "notes",
            "quartz",
            &[("qualified_id", "c/notes"), ("links", "a/hub-q; notes")],
        );
        let args = query(PLAN_V2, "quartz H2");
        let v2 = ask(&mut vault, &args);
        let unlinked = ask(&mut vault, &unlinked_v2(&args));

        close(
            score(&v2, &b_notes),
            score(&unlinked, &b_notes) + 0.92 * score(&unlinked, &hub),
        );
        close(
            score(&v2, &hub),
            score(&unlinked, &hub) + 0.92 * score(&unlinked, &b_notes),
        );
        assert_eq!(
            score(&v2, &c_notes).to_bits(),
            score(&unlinked, &c_notes).to_bits()
        );
    }
}

#[test]
fn scoped_lexical_v2_never_promotes_zero_lexical_evidence_neighbor() {
    let mut vault = opened();
    let seed = document(
        &mut vault,
        home(),
        1,
        "seed-a",
        "quartz harbor",
        &[("qualified_id", "north/seed-a"), ("links", "south/zero-b")],
    );
    let neighbor = document(
        &mut vault,
        home(),
        2,
        "zero-b",
        "completely unrelated maple cedar",
        &[
            ("qualified_id", "south/zero-b"),
            ("links", "north/seed-a"),
            ("backlinks", "north/seed-a"),
        ],
    );

    let reply = ask(&mut vault, &query_no_window(PLAN_V2, "quartz harbor"));
    assert_eq!(reply.mark, Mark::Full, "{reply:?}");
    assert_eq!(reply.rows.len(), 1);
    assert_eq!(reply.rows[0].key, seed);
    assert!(!reply.rows.iter().any(|r| r.key == neighbor));

    let ran = reply.plan.expect("v2 plan ran");
    assert!(ran.not_run.is_empty());
    assert!(
        ran.legs
            .iter()
            .any(|l| l.round == 1 && l.leg == "w" && l.hits == 1),
        "{:?}",
        ran.legs
    );
    assert!(
        ran.legs
            .iter()
            .any(|l| l.round == 2 && l.leg == "h" && l.hits == 1),
        "round 2 must gather neighbor before scoring excludes it: {:?}",
        ran.legs
    );
}

#[test]
fn scoped_lexical_v2_activates_via_effort_plans_setting_without_codemode() {
    let mut vault = opened();
    let seed = document(
        &mut vault,
        home(),
        1,
        "seed-a",
        "a heron by the weir",
        &[("qualified_id", "north/seed-a"), ("links", "south/mate-b")],
    );
    let mate = document(
        &mut vault,
        home(),
        2,
        "mate-b",
        "companion note",
        &[
            ("qualified_id", "south/mate-b"),
            ("backlinks", "north/seed-a"),
        ],
    );

    let entry = Value::Text("shipped:scoped_lexical_v2".into());
    let plans = Value::Map([("light".into(), entry)].into());
    vault.put_setting(keys::EFFORT_PLANS, plans);

    let reply = ask(&mut vault, &light("heron"));
    assert_eq!(reply.mark, Mark::Full, "{reply:?}");
    assert_eq!(reply.rows.len(), 1);
    assert_eq!(reply.rows[0].key, seed);
    assert!(!reply.rows.iter().any(|r| r.key == mate));

    let ran = reply.plan.expect("the shipped v2 block ran");
    assert_eq!(ran.name, PLAN_V2);
    assert_eq!((ran.version, reply.plan_version), (None, None));
    assert!(ran.not_run.is_empty());
    assert!(ran.legs.iter().any(|l| l.round == 2 && l.leg == "s"));
    assert!(ran.legs.iter().any(|l| l.round == 2 && l.leg == "g"));
    assert!(
        ran.legs
            .iter()
            .any(|l| l.round == 2 && l.leg == "h" && l.hits == 1),
        "{:?}",
        ran.legs
    );
}

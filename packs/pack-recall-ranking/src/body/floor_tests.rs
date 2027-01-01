use super::replies_of_today::{EMBEDDER, NOW, Vault};
use super::stand_in_tests::{ask, cx, id, place, read, step};
use crate::evidence_floors::ANOMALOUS_REPEAT_RUN;
use crate::forms::{AskArgs, Mark, Read, Reply, Step, Why};
use crate::{FLOOR_STRONG, FLOOR_WEAK, declaration, floor_pair, keys, verbs, words};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActContext, SettingsInForce};
use proofs_host::models;

const FLAT: &str = "r4 0.41 e2 0.40 e4 0.39";
const LOW: &str = "r4 0.21 e2 0.12 e4 0.05";

fn asked(question: &str, near: &str, entries: &[(&str, (i64, i64))]) -> Reply {
    let mut vault = Vault::small();
    let near = vault.hits(near);
    (vault.near, vault.faint, vault.embeds) = (near.clone(), near, true);
    let shipped = declaration().keys.into_iter();
    let mut settings: SettingsInForce = shipped.map(|key| (key.name, key.default)).collect();
    if !entries.is_empty() {
        let entry = |(name, (weak, strong)): &(&str, (i64, i64))| {
            ((*name).to_owned(), floor_pair(*weak, *strong))
        };
        let floors = entries.iter().map(entry).collect();
        settings.insert(keys::FLOOR, Value::Map(floors));
    }
    let cx = ActContext {
        at: Moment(NOW),
        settings,
        ..cx()
    };
    let args = AskArgs {
        question: question.into(),
        effort: Some("light".into()),
        ..AskArgs::default()
    };
    ask(&cx, &vault, &args)
}

fn served<'n>(reply: &Reply, rows: &[&'n str]) -> Vec<&'n str> {
    let vault = Vault::small();
    let is_served = |name: &&str| reply.rows.iter().any(|row| row.key == vault.key(name));
    rows.iter().copied().filter(is_served).collect()
}

fn with_floors(entries: impl IntoIterator<Item = (String, Value)>) -> ActContext {
    ActContext {
        at: Moment(NOW),
        settings: [(keys::FLOOR, Value::Map(entries.into_iter().collect()))].into(),
        ..cx()
    }
}

#[test]
fn malformed_floors_refuse_the_whole_map_and_name_only_bad_entries() {
    let vault = Vault::small();
    let query = AskArgs::default();
    let check = |act: &ActContext| read(verbs::ASK, act, &vault, &query);
    let pair = || floor_pair(20, 60);
    let valid = [
        ("default".into(), pair()),
        ("5f".into(), floor_pair(0, 100)),
        ("5f/memory.claim".into(), floor_pair(15, 15)),
        ("aB".repeat(32), pair()),
        (id(EMBEDDER).to_hex(), pair()),
    ];
    check(&with_floors(valid)).unwrap();
    let map = |pairs: &[(&str, Value)]| {
        Value::Map(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    };
    let (weak, strong) = (("weak", Value::Int(30)), ("strong", Value::Int(50)));
    let invalid = [
        ("default", floor_pair(-1, 50)),
        ("default", floor_pair(30, 101)),
        ("default", floor_pair(60, 50)),
        ("default", map(&[strong.clone()])),
        ("default", map(&[weak.clone()])),
        (
            "default",
            map(&[weak.clone(), strong, ("note", Value::Int(1))]),
        ),
        (
            "default",
            map(&[weak, ("strong", Value::Text("50".into()))]),
        ),
        ("default", Value::Int(30)),
        ("5f", map(&[("memory.claim", pair())])),
    ];
    let bad_names = [
        "",
        "a/b/c",
        "/memory.claim",
        "5f/",
        "default/memory.claim",
        "xyz",
        "xyz/memory.claim",
    ];
    for (entry, value) in invalid
        .into_iter()
        .chain(bad_names.map(|key| (key, pair())))
    {
        let beside = |s: &str| (s.to_owned(), pair());
        let act = with_floors([
            beside("5e"),
            (entry.into(), value),
            beside("a//b"),
            beside("60"),
        ]);
        let refusal = check(&act).unwrap_err();
        assert_eq!(refusal.word, words::INPUT_REFUSED);
        let names = |key: &str| refusal.why.contains(&format!("{key:?}"));
        assert!(names(entry) && names("a//b"), "{refusal}");
        assert!(!names("5e") && !names("60"), "{refusal}");
    }
}

#[test]
fn a_space_nobody_measured_withholds_nothing_and_a_malformed_question_still_abstains() {
    for (question, near, rows) in [
        ("a heron", FLAT, vec!["r0", "r4", "e2", "e4"]),
        ("a walrus", LOW, vec!["r4", "e2", "e4"]),
    ] {
        let reply = asked(question, near, &[]);
        let told = (reply.mark, reply.withheld_by_floor);
        assert_eq!(told, (Mark::Full, 0), "{question}");
        assert_eq!(served(&reply, &rows), rows, "{question}");
    }
    let reply = asked(&"h".repeat(ANOMALOUS_REPEAT_RUN), FLAT, &[]);
    let abstained = (Mark::Abstained, vec![Why::NoEvidence], 0);
    assert_eq!((reply.mark, reply.why, reply.rows.len()), abstained);
}

#[test]
fn the_nearest_entry_judges_a_score_and_a_space_with_a_pair_is_held_to_the_old_rule() {
    let (space, another) = (id(EMBEDDER).to_hex(), id(b"another embedder").to_hex());
    let of_places = format!("{space}/x.place");
    let (space, another, of_places) = (space.as_str(), another.as_str(), of_places.as_str());
    let (old, lower) = ((FLOOR_WEAK, FLOOR_STRONG), (1, 2));
    for (question, near) in [("a heron", FLAT), ("a walrus", LOW)] {
        let reply = asked(question, near, &[(space, old)]);
        let abstained = (Mark::Abstained, vec![Why::NoEvidence], 0);
        let told = (reply.mark, reply.why, reply.rows.len());
        assert_eq!(told, abstained, "{question}");
    }
    let with_words = asked("a heron", LOW, &[(space, old)]);
    assert_eq!(with_words.mark, Mark::Full);
    assert_eq!(served(&with_words, &["r0"]), ["r0"]);
    let low = ["r4", "e2", "e4"];
    let cases: [(&[_], &[_]); 6] = [
        (&[(space, old)], &[]),
        (&[(space, old), (of_places, lower)], &["e4"]),
        (&[(of_places, old)], &["r4", "e2"]),
        (&[("default", old), (another, lower)], &[]),
        (&[("default", old), (space, lower)], &low),
        (&[(another, old)], &low),
    ];
    for (entries, kept) in cases {
        let reply = asked("a heron", &format!("r1 0.82 {LOW}"), entries);
        let told = (served(&reply, &low), reply.withheld_by_floor as usize);
        let expected = (kept.to_vec(), low.len() - kept.len());
        assert_eq!(told, expected, "{entries:?}");
    }
}

proptest::proptest! {
    #[test]
    fn floor_uppercase_hex_space_keys_normalize_and_preserve_kind_case(seed in 0..=u64::MAX) {
        let space = models::id(&seed.to_string());
        let upper = space.to_hex().to_ascii_uppercase();
        let mut vault = Vault::small();
        vault.near = vault.hits("r4 0.999 e4 0.001");
        let args = AskArgs {
            effort: Some("light".into()),
            vector_space: Some(space),
            vector: Some(vec![1.0, 0.0]),
            ..AskArgs::default()
        };
        for (kind, withheld) in [("memory.Record", 0), ("memory.record", 1)] {
            let act = with_floors([
                ("default".into(), floor_pair(100, 100)),
                (upper.clone(), floor_pair(0, 0)),
                (format!("{upper}/{kind}"), floor_pair(100, 100)),
            ]);
            let reply = ask(&act, &vault, &args);
            let has = |name| reply.rows.iter().any(|row| row.key == vault.key(name));
            proptest::prop_assert_eq!(reply.withheld_by_floor, withheld);
            proptest::prop_assert!(has("e4") && has("r4") == (withheld == 0));
        }
    }
}

#[test]
fn floor_case_colliding_hex_space_keys_are_refused() {
    let space = models::id("vectors").to_hex();
    for suffix in ["", "/memory.Record"] {
        let lower = format!("{space}{suffix}");
        let upper = format!("{}{suffix}", space.to_ascii_uppercase());
        let entries = [
            (lower.clone(), floor_pair(1, 2)),
            (upper, floor_pair(FLOOR_WEAK, FLOOR_STRONG)),
        ];
        let act = with_floors(entries);
        let refusal = read(verbs::ASK, &act, &Vault::small(), &AskArgs::default()).unwrap_err();
        assert_eq!(refusal.word, words::INPUT_REFUSED);

        assert!(refusal.why.contains(&format!("{lower:?}")), "{refusal:?}");
    }
}

#[test]
fn per_row_floor_empty_reports_below_threshold_not_partial() {
    let pair = floor_pair(FLOOR_WEAK, FLOOR_STRONG);
    let floors = Value::Map([("default".to_owned(), pair)].into());
    let cx = models::call_of_a_person(place(), NOW, [(keys::FLOOR, floors)].into());
    for (deadline_ms, mark, reason) in [
        (None, Mark::Full, "below_threshold"),
        (Some(1), Mark::Partial, "no_data"),
    ] {
        let mut vault = Vault::small();
        vault.a_read_takes = 1_000;
        let args = AskArgs {
            vector: Some(vec![0.0, 1.0]),
            deadline_ms,
            ..AskArgs::default()
        };
        let reply = ask(&cx, &vault, &args);
        assert_eq!(reply.mark, mark);
        assert!(reply.rows.is_empty() && reply.cut.is_empty());
        assert_eq!(reply.withheld_by_floor, 3);
        assert_eq!(reply.empty.unwrap().reason, reason);
    }
}

#[test]
fn abstaining_counts_only_rows_actually_withheld() {
    let mut vault = Vault::small();
    let space = id(b"a space with floors of its own");
    let records = format!("{}/memory.record", space.to_hex());
    let under = |weak, strong| with_floors([(records.clone(), floor_pair(weak, strong))]);
    let args = |question: &str| AskArgs {
        question: question.into(),
        vector: Some(vec![1.0, 0.0]),
        vector_space: Some(space),
        ..AskArgs::default()
    };
    let low = "r1 0.55 r2 0.40 r4 0.25";
    let flat = "r1 0.66 r2 0.65 r4 0.64";
    let malformed = "z".repeat(ANOMALOUS_REPEAT_RUN);
    for (question, near, withheld) in [
        ("a walrus", low, 3),
        ("a walrus", flat, 3),
        (&malformed, low, 0),
    ] {
        vault.near = vault.hits(near);
        let reply = ask(&under(60, 70), &vault, &args(question));
        assert_eq!(
            (reply.mark, reply.why, reply.rows.len()),
            (Mark::Abstained, vec![Why::NoEvidence], 0)
        );
        let found = reply.reads.iter().filter(|made| made.read == Read::Vector);
        assert_eq!(found.map(|made| made.hits).sum::<u32>(), 3);
        assert_eq!(reply.withheld_by_floor, withheld);
    }
    vault.near = vault.hits(low);
    let one = AskArgs {
        rows: Some(1),
        ..args("a walrus")
    };
    let first = step(&under(10, 90), &vault, None, Step::Search(one));
    let next = step(&under(60, 70), &vault, first.handle, Step::Continue);
    assert_eq!(
        (first.rows.len(), next.mark, next.withheld_by_floor),
        (1, Mark::Abstained, 2)
    );
}

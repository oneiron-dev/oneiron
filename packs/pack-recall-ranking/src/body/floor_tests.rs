//! What `recall.floor` makes of a vector score, asked of the body against the stand-in of the core: a space nobody set a
//! pair for withholds nothing, and one with a pair is held to the old rule, whole.

use super::ask::ask;
use super::replies_of_today::{EMBEDDER, NOW, Vault};
use super::stand_in_tests::{NoRows, cx, id};
use crate::evidence_floors::ANOMALOUS_REPEAT_RUN;
use crate::forms::{AskArgs, Mark, Reply, Why};
use crate::{FLOOR_STRONG, FLOOR_WEAK, declaration, floor_pair, keys};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActContext, SettingsInForce};

/// Scores all alike, none of them strong to the old engine's pair: of a record, a project and a place.
const FLAT: &str = "r4 0.41 e2 0.40 e4 0.39";
/// Scores of the same rows, all under its weak floor; the first stands clear of the next.
const LOW: &str = "r4 0.21 e2 0.12 e4 0.05";

/// What the small vault answers at light effort where its own embedder finds `near` for the question. Every key has the
/// value the pack ships it with, but for these entries of `recall.floor` where there are any.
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
    ask(&cx, &NoRows, &vault, &args, None).expect("answered")
}

/// Those of `rows` that the reply serves.
fn served<'n>(reply: &Reply, rows: &[&'n str]) -> Vec<&'n str> {
    let vault = Vault::small();
    let is_served = |name: &&str| reply.rows.iter().any(|row| row.key == vault.key(name));
    rows.iter().copied().filter(is_served).collect()
}

#[test]
fn only_hex_spaces_can_name_floors_beside_the_default() {
    let entry = |key: &str| (key.to_owned(), floor_pair(FLOOR_WEAK, FLOOR_STRONG));
    let valid = [
        entry("default"),
        entry("5f"),
        entry("5f/memory.claim"),
        entry(&"aB".repeat(32)),
        entry(&id(EMBEDDER).to_hex()),
    ];
    let floors = super::floors_of(&valid.into()).expect("hex spaces and the default");
    assert!(floors.pair.is_some() && floors.keys_space("5f"));
    assert_eq!(floors.by_space.len(), 3);

    let invalid = [entry("xyz"), entry("xyz/memory.claim")];
    let why = super::floors_of(&invalid.into()).expect_err("not hex");
    for key in ["xyz", "xyz/memory.claim"] {
        assert!(why.contains(&format!("{key:?}")), "{why}");
    }
}

/// The pack ships with no floors: a question its words answer is answered however its vector scores lie, and so is one
/// that only low scores answer, with nothing withheld. A malformed question abstains all the same: that is no floor.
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

/// A pair set for a space is the old rule there, whole and for every kind of row: flat scores abstain beside a word hit,
/// low ones without one, and a row under the weak floor is withheld and counted. A kind's own pair judges that kind and
/// no other; `default` judges the spaces with no entry of their own; what is set for another space judges nothing here.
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

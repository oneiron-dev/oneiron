//! The pure parts on their own: the ceilings of a definition's fields, the portable form's ceiling, and whether a
//! save widens or tightens (old `agent_def/widening.rs`, FIX 4472 and FIX 9558, as properties).

use crate::body::{LinkDecision, decide_link};
use crate::forms::{Bound, Definition, MadeAs, MadeSeen, SkillRef, VersionRef};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Moment, Place};
use crate::portable::{FETCHED_BYTES, read_portable};
use crate::rules::{ceilings, check_fields, compare, models_within};
use crate::words;
use core_pack_api::base::register::Name;
use proptest::prelude::*;

fn named(name: &str) -> Definition {
    Definition { name: name.into(), ..Definition::default() }
}

/// The chief's rule 5: each field a caller writes has one ceiling in code; at it a save passes, one more is refused
/// with a word that names the ceiling. (The seven Setting keys of the first run are gone: the old record asked past
/// a bound and kept any length, so a Setting that refuses would be a new cap.)
#[test]
fn every_field_at_its_ceiling_passes_and_one_more_is_refused_naming_the_ceiling() {
    type Make = Box<dyn Fn(usize) -> Definition>;
    let cases: Vec<(&str, usize, Make)> = vec![
        ("NAME_BYTES", ceilings::NAME_BYTES, Box::new(|n| named(&"n".repeat(n)))),
        ("DESCRIPTION_BYTES", ceilings::DESCRIPTION_BYTES, Box::new(|n| Definition { description: "d".repeat(n), ..named("a") })),
        ("INSTRUCTIONS_BYTES", ceilings::INSTRUCTIONS_BYTES, Box::new(|n| Definition { instructions: "i".repeat(n), ..named("a") })),
        ("NAME_BYTES", ceilings::NAME_BYTES, Box::new(|n| Definition { models: vec!["m".repeat(n)], ..named("a") })),
        ("NAME_BYTES", ceilings::NAME_BYTES, Box::new(|n| Definition { skills: vec![SkillRef { name: "s".into(), min_version: Some("v".repeat(n)) }], ..named("a") })),
        ("LIST_ENTRIES", ceilings::LIST_ENTRIES, Box::new(|n| Definition { connectors: vec!["c".into(); n], ..named("a") })),
    ];
    for (ceiling, at, make) in cases {
        assert!(check_fields(&make(at)).is_ok(), "{ceiling} at {at} passes");
        let refused = check_fields(&make(at + 1)).expect_err("one more is refused");
        assert_eq!(refused.word, words::OVER_CEILING);
        assert!(refused.why.contains(ceiling), "the refusal names {ceiling}: {}", refused.why);
    }
    assert_eq!(check_fields(&named(" ")).expect_err("an empty name").word, words::FIELD_EMPTY);
}

/// The portable form takes in no more than its ceiling, and bytes that are not a definition are refused.
#[test]
fn the_portable_form_refuses_bytes_over_its_ceiling_and_bytes_that_are_no_definition() {
    let saved = postcard::to_allocvec(&named("Heron counter")).expect("a definition encodes");
    assert_eq!(read_portable(&saved).expect("its own bytes read back").name, "Heron counter");
    let over = read_portable(&vec![0; FETCHED_BYTES + 1]).expect_err("over the ceiling");
    assert!(over.word == words::OVER_CEILING && over.why.contains("FETCHED_BYTES"), "{over:?}");
    assert_eq!(read_portable(b"\xff\xff").expect_err("not a definition").word, words::INPUT_UNREADABLE);
}

prop_compose! {
    fn a_definition()(verbs in proptest::collection::btree_set("[a-c]", 0..4), models in proptest::collection::vec("[x-z]", 0..4), propose_only: bool) -> Definition {
        Definition {
            name: "a".into(),
            models,
            bound: Bound { verbs: verbs.into_iter().map(|v| Name::parse(&format!("p.{v}")).expect("a name")).collect(), places: Vec::new(), propose_only },
            ..Definition::default()
        }
    }
}

proptest! {
    /// A save of the same fields changes nothing; a first version (no prior) widens nothing.
    #[test]
    fn the_same_fields_and_a_first_version_widen_and_tighten_nothing(d in a_definition()) {
        let same = compare(Some(&d), &d);
        prop_assert!(!same.widened() && !same.tightened);
        let first = compare(None, &d);
        prop_assert!(!first.widened() && !first.tightened);
    }

    /// The bound: a verb added widens, a verb taken away tightens; writes that land where they waited widen.
    #[test]
    fn a_verb_added_widens_and_a_verb_taken_away_tightens(d in a_definition()) {
        let mut more = d.clone();
        more.bound.verbs.push(Name::new("p.new"));
        prop_assert!(compare(Some(&d), &more).bound_widened);
        prop_assert!(compare(Some(&more), &d).tightened && !compare(Some(&more), &d).bound_widened);
        let mut landing = d.clone();
        landing.bound.propose_only = false;
        prop_assert_eq!(compare(Some(&d), &landing).bound_widened, d.bound.propose_only);
    }

    /// FIX 9558 (old): a model list narrowed to models the list before names stays within; FIX 4472: a model it did
    /// not name, or a cleared list (the house's routing), leaves it.
    #[test]
    fn a_narrowed_model_list_stays_within_and_a_new_or_cleared_one_leaves(d in a_definition(), keep in 0usize..4) {
        let mut narrowed = d.clone();
        narrowed.models.truncate(keep.max(1));
        if !narrowed.models.is_empty() {
            prop_assert!(models_within(&d, &narrowed));
        }
        let mut new = d.clone();
        new.models.push("w".into());
        prop_assert!(!models_within(&d, &new) && compare(Some(&d), &new).models_widened);
        let cleared = Definition { models: Vec::new(), ..d.clone() };
        prop_assert_eq!(models_within(&d, &cleared), d.models.is_empty());
    }
}

proptest! {
    /// Law of `agentdef.bind`: empty overlapping set writes once; one exact Resident link at the
    /// same place returns it unchanged (idempotent repeat); any competing version, definition,
    /// kind, overlapping place, or duplicate refuses without implicit overwrite.
    #[test]
    fn bind_link_decision_enforces_one_unambiguous_link_and_idempotent_repeat(
        target_def in 0u8..3,
        target_ver in 1u32..4,
        rows in proptest::collection::vec((0u8..2, 0u8..3, 1u32..4, any::<bool>(), 0u64..100), 0..4),
    ) {
        let purpose = Purpose::new("agentdef.bind.law_test");
        let id_of = |tag: &str, n: u8| Id::of(purpose, &[tag.as_bytes(), &[n]]);
        let place_of = |n: u8| Place::whole_world(id_of("world", n));
        let agent = id_of("agent", 0);
        let owner = id_of("owner", 0);
        let place = place_of(0);
        let from = VersionRef {
            definition: id_of("def", target_def),
            version: target_ver,
        };
        let existing: Vec<(Place, MadeSeen)> = rows
            .into_iter()
            .map(|(p, d, v, is_res, at)| {
                (
                    place_of(p),
                    MadeSeen {
                        from: VersionRef {
                            definition: id_of("def", d),
                            version: v,
                        },
                        made: agent,
                        made_as: if is_res { MadeAs::Resident } else { MadeAs::Run },
                        by: owner,
                        at: Moment(at),
                    },
                )
            })
            .collect();
        let decision = decide_link(&existing, place, from, agent);
        match existing.as_slice() {
            [] => prop_assert_eq!(decision, LinkDecision::WriteNew),
            [(p, m)] if *p == place && m.from == from && m.made_as == MadeAs::Resident => {
                prop_assert_eq!(decision, LinkDecision::ReturnExisting(m.clone()));
            }
            _ => prop_assert!(matches!(decision, LinkDecision::Conflict(_))),
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.6.0 ef15554518e1988d9bfe0542eb83f45b5e175480c3ebd3c6d920f15809094b4e",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

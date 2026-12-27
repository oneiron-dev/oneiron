//! The pure parts on their own: the ceilings of a definition's fields, the portable form's ceiling, and whether a
//! save widens or tightens (old `agent_def/widening.rs`, FIX 4472 and FIX 9558, as properties).

use crate::body::{LinkDecision, decide_link};
use crate::forms::{
    Bound, Definition, DefinitionWithEntries, EntryLabel, MadeAs, MadeSeen, SkillRef, VersionRef,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Moment, Place};
use crate::portable::{FETCHED_BYTES, read_portable};
use crate::rules::{ceilings, check_fields, check_version, compare, models_within};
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

proptest! {
    // Three verbs, three places and the right to land writes. A bit gained or lost
    // in any dimension must be visible even in a change that does both at once.
    #[test]
    fn bound_change_reports_gains_and_losses_independently(old in 0u8..128, new in 0u8..128) {
        let definition = |bits: u8| {
            let selected = |i: u8| bits & (1 << i) != 0;
            let purpose = Purpose::new("agentdef.bound_test");
            let bound = Bound {
                verbs: (0u8..3).filter(|&i| selected(i))
                    .map(|i| Name::parse(&format!("p.v{i}")).unwrap()).collect(),
                places: (0u8..3).filter(|&i| selected(i + 3))
                    .map(|i| Place::whole_world(Id::of(purpose, &[&[i]]))).collect(),
                propose_only: !selected(6),
            };
            Definition { bound, ..named("a") }
        };
        let change = compare(Some(&definition(old)), &definition(new));
        prop_assert_eq!(change.bound_widened, new & !old != 0);
        prop_assert_eq!(change.tightened, old & !new != 0);
        prop_assert!(!change.models_widened);
    }

    #[test]
    fn a_bad_model_label_is_refused_at_its_position(
        rows in prop::collection::vec(("[a-z][a-z0-9/.-]{0,6}", "[ -~]{0,8}[A-Za-z]"), 1..5),
        index in any::<prop::sample::Index>(),
        spoiled in 0u8..3,
    ) {
        let at = index.index(rows.len());
        let mut definition = named("a");
        let mut labels = Vec::new();
        for (i, (model, when)) in rows.into_iter().enumerate() {
            definition.models.push(model);
            labels.push(EntryLabel { name: format!("m{i}"), when });
        }
        let fields = DefinitionWithEntries::labelled(definition.clone(), labels.clone()).unwrap();
        prop_assert!(check_version(&fields).is_ok());
        for (i, entry) in fields.model_entries().iter().enumerate() {
            prop_assert_eq!(&entry.name, &labels[i].name);
            prop_assert_eq!(&entry.when, &labels[i].when);
            prop_assert_eq!(&entry.model, &definition.models[i]);
        }
        match spoiled {
            0 => labels[at].when.clear(),
            1 => labels[at].name.push(' '),
            _ => definition.models[at].insert(0, '-'),
        }
        let bad = DefinitionWithEntries::labelled(definition, labels).unwrap();
        let refusal = check_version(&bad).unwrap_err();
        prop_assert_eq!(refusal.word, words::INPUT_UNREADABLE);
        let location = format!("model_entries[{at}]:");
        prop_assert!(refusal.why.contains(&location));
    }
}

#[test]
fn model_label_names_are_unique_and_limits_count_bytes() {
    let label = |name: &str, when: &str| EntryLabel { name: name.into(), when: when.into() };
    let checked = |labels: Vec<EntryLabel>| {
        let models = vec!["heron".into(); labels.len()];
        let fields = DefinitionWithEntries::labelled(Definition { models, ..named("a") }, labels);
        check_version(&fields.unwrap())
    };
    let repeated = vec![label("one", "now"), label("two", "later"), label("one", "again")];
    let refusal = checked(repeated).unwrap_err();
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    assert!(refusal.why.contains("model_entries[2]"));

    let name = "a".repeat(ceilings::NAME_BYTES);
    let guidance = "é".repeat(ceilings::NAME_BYTES / 2);
    checked(vec![label(&name, &guidance)]).unwrap();
    for over in [label(&(name + "b"), "now"), label("a", &(guidance + "!"))] {
        let refusal = checked(vec![over]).unwrap_err();
        assert_eq!(refusal.word, words::OVER_CEILING);
        assert!(refusal.why.contains("NAME_BYTES"));
    }
}

#[test]
fn portable_definitions_preserve_legacy_bytes_and_read_exactly_one_labelled_record() {
    let old = Definition {
        models: vec!["heron".into(), "egret".into()],
        instructions: "Count carefully 🪶".into(),
        ..named("Birds")
    };
    let legacy = postcard::to_allocvec(&old).unwrap();
    let ids = DefinitionWithEntries::from(old.clone());
    assert_eq!(postcard::to_allocvec(&ids).unwrap(), legacy);
    assert_eq!(read_portable(&legacy).unwrap(), ids);

    let labels = vec![
        EntryLabel { name: "quick".into(), when: "short counts".into() },
        EntryLabel { name: "deep".into(), when: "long counts".into() },
    ];
    let labelled = DefinitionWithEntries::labelled(old, labels).unwrap();
    let mut bytes = postcard::to_allocvec(&labelled).unwrap();
    assert!(bytes.starts_with(&legacy));
    assert_eq!(read_portable(&bytes).unwrap(), labelled);
    let short = &bytes[..bytes.len() - 1];
    assert_eq!(read_portable(short).unwrap_err().word, words::INPUT_UNREADABLE);
    bytes.push(0);
    assert_eq!(read_portable(&bytes).unwrap_err().word, words::INPUT_UNREADABLE);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.11.0 4a04e4967e8c1f15a6a60a0a26d2d7ec176cb4da77def5212b705c876bb901b6",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

//! The declaration and the pure parts on their own: the bounds of a definition's fields, and whether a save widens
//! or tightens (old `agent_def/widening.rs`, FIX 4472 and FIX 9558, as properties).

use crate::declaration::BOUNDS;
use crate::forms::{Bound, Definition, SkillRef};
use crate::rules::{check_fields, compare, models_within};
use crate::{PACK, declaration, keys, verbs, words};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use proptest::prelude::*;

#[test]
fn the_declaration_is_named_by_the_pack_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.name, PACK);
    assert_eq!(d.pin(), declaration().pin(), "the same declaration pins the same");
}

/// Sentence 9: the installed declaration has no verb that leaves the Store, no money, no request with a secret, and
/// asks no Grant for itself but the one entry a filler of `hubs.taker` runs under (the guide, part 3).
#[test]
fn the_declaration_has_no_verb_that_leaves_the_store_no_money_no_secret_and_asks_no_grant_but_its_fillers_entry() {
    let d = declaration();
    assert!(d.requests.shapes.is_empty(), "no request leaves the vault");
    assert!(d.ports_offered.is_empty() && d.sealed_formats.is_empty(), "no port of its own, no sealed format");
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.ports.is_empty() && v.losses.is_empty()), "no money, no port called, no loss");
    assert_eq!(d.grant_asked.powers.iter().collect::<Vec<_>>(), [&verbs::TAKE_FETCHED]);
    assert!(d.keys.iter().all(|k| k.set_by == core_pack_api::decls::setting::SetBy::Normal), "every key is NORMAL");
}

fn settings_with(key: &Name, bound: i64) -> SettingsInForce {
    [(key.clone(), Value::Int(bound))].into_iter().collect()
}

fn named(name: &str) -> Definition {
    Definition { name: name.into(), ..Definition::default() }
}

/// Each field at today's bound is saved; one byte more is refused naming the key that would let it through.
#[test]
fn every_field_at_its_bound_passes_and_one_byte_more_is_refused_naming_its_key() {
    let none = SettingsInForce::new();
    let cases: Vec<(Name, Box<dyn Fn(usize) -> Definition>)> = vec![
        (keys::NAME_MAX_BYTES, Box::new(|n| named(&"n".repeat(n)))),
        (keys::DESCRIPTION_MAX_BYTES, Box::new(|n| Definition { description: "d".repeat(n), ..named("a") })),
        (keys::INSTRUCTIONS_MAX_BYTES, Box::new(|n| Definition { instructions: "i".repeat(n), ..named("a") })),
        (keys::MODEL_MAX_BYTES, Box::new(|n| Definition { models: vec!["m".repeat(n)], ..named("a") })),
        (keys::REFERENCE_MAX_BYTES, Box::new(|n| Definition { connectors: vec!["c".repeat(n)], ..named("a") })),
        (keys::VERSION_MAX_BYTES, Box::new(|n| Definition { skills: vec![SkillRef { name: "s".into(), min_version: Some("v".repeat(n)) }], ..named("a") })),
        (keys::LIST_MAX_ENTRIES, Box::new(|n| Definition { connectors: vec!["c".into(); n], ..named("a") })),
    ];
    for (key, make) in cases {
        let bound = BOUNDS.iter().find(|(k, _)| k == &key).expect("a bound for every key").1 as usize;
        assert!(check_fields(&make(bound), &none).is_ok(), "{key} at {bound} passes");
        let refused = check_fields(&make(bound + 1), &none).expect_err("one more is refused");
        assert_eq!(refused.word, words::OVER_BOUND);
        assert!(refused.why.contains(key.as_str()), "the refusal names {key}: {}", refused.why);
    }
    assert_eq!(check_fields(&named(" "), &none).expect_err("an empty name").word, words::FIELD_EMPTY);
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
    /// A Setting at the act lowers (or raises) the bound in force, and the refusal names that key.
    #[test]
    fn a_bound_set_at_the_act_is_the_one_in_force(bound in 1i64..64, len in 1usize..80) {
        let refused = check_fields(&named(&"n".repeat(len)), &settings_with(&keys::NAME_MAX_BYTES, bound));
        prop_assert_eq!(refused.is_err(), len as i64 > bound);
    }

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

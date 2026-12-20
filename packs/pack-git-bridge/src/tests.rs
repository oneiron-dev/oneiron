//! The declaration, and the pure rules of a push's ref moves as properties.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;

use crate::forms::OriginRow;
use crate::push_ref_requests::RefUpdate;
use crate::ref_landing_rules::{RefLandingRefusal, check_origin, check_ref_moves};
use crate::{declaration, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
    assert!(d.verbs.iter().any(|verb| verb.name == verbs::PUSH));
}

fn oid(n: u8) -> String {
    format!("{:040x}", u128::from(n) + 1)
}

fn update(name: &str, old: Option<u8>, new: Option<u8>) -> RefUpdate {
    RefUpdate { name: name.to_owned(), old_oid: old.map(oid), new_oid: new.map(oid) }
}

fn origin(number: u64) -> OriginRow {
    OriginRow { repository: Id::of(Purpose::new("git.test"), &[b"repository"]), machine: Id::of(Purpose::new("git.test"), &[b"machine"]), number }
}

proptest! {
    /// FIX 6867, 7608: the batch expects the origin's number; any other number, or no origin, is refused.
    #[test]
    fn a_push_lands_only_on_the_origin_number_it_expects(number in 0u64..1000, expected in 0u64..1000) {
        let checked = check_origin(Some(&origin(number)), expected);
        prop_assert_eq!(checked.is_ok(), number == expected);
        prop_assert!(check_origin(None, expected).is_err());
    }

    /// A move whose old id is not the ref's id now is refused, and the refusal names that ref.
    #[test]
    fn a_move_from_another_id_than_the_refs_is_ref_moved(now in 0u8..20, claimed in 0u8..20, new in 0u8..20) {
        let current = BTreeMap::from([("refs/heads/main".to_owned(), oid(now))]);
        let here: BTreeSet<String> = (0u8..20).map(oid).collect();
        let checked = check_ref_moves(&[update("refs/heads/main", Some(claimed), Some(new))], &current, &here);
        if claimed == now {
            prop_assert!(checked.is_ok());
        } else {
            prop_assert_eq!(checked, Err(RefLandingRefusal::RefMoved { name: "refs/heads/main".to_owned() }));
        }
    }

    /// How many refs a push moves is never a reason: any number of distinct creations of ids here lands whole.
    #[test]
    fn the_number_of_refs_is_never_a_reason(count in 0usize..300) {
        let moves: Vec<RefUpdate> = (0..count).map(|n| update(&format!("refs/heads/b{n}"), None, Some(1))).collect();
        let here = BTreeSet::from([oid(1)]);
        prop_assert_eq!(check_ref_moves(&moves, &BTreeMap::new(), &here).map(|landing| landing.len()), Ok(count));
    }
}

proptest! {
    /// Losses none in this build (brief section 2, `git.push`'s loss "data with no copy" waits for G3): a new id must
    /// be a ref tip or a kept id, so after any run of pushes every tip is a kept id and no move loses a commit.
    #[test]
    fn after_any_run_of_landed_pushes_every_ref_tip_is_a_kept_id(kept in proptest::collection::btree_set(0u8..8, 1..4), steps in proptest::collection::vec((0u8..4, proptest::option::of(0u8..12)), 0..40)) {
        let kept: BTreeSet<String> = kept.into_iter().map(oid).collect();
        let mut current: BTreeMap<String, String> = BTreeMap::new();
        for (branch, new) in steps {
            let name = format!("refs/heads/b{branch}");
            let old = current.get(&name).cloned();
            let here: BTreeSet<String> = current.values().chain(kept.iter()).cloned().collect();
            let moves = [RefUpdate { name: name.clone(), old_oid: old, new_oid: new.map(oid) }];
            if let Ok(landing) = check_ref_moves(&moves, &current, &here) {
                for update in landing {
                    match update.new_oid {
                        Some(new) => current.insert(update.name, new),
                        None => current.remove(&update.name),
                    };
                }
            }
            prop_assert!(current.values().all(|tip| kept.contains(tip)), "{current:?} {kept:?}");
        }
    }
}

#[test]
fn a_name_twice_under_refs_replace_or_outside_the_grammar_lands_nothing() {
    let here = BTreeSet::from([oid(1)]);
    for moves in [
        vec![update("refs/heads/a", None, Some(1)), update("refs/heads/a", None, Some(1))],
        vec![update("refs/replace/0123", None, Some(1))],
        vec![update("refs/heads/a..b", None, Some(1))],
        vec![update("HEAD", None, Some(1))],
    ] {
        assert!(matches!(check_ref_moves(&moves, &BTreeMap::new(), &here), Err(RefLandingRefusal::Unlandable(_))), "{moves:?}");
    }
}

#[test]
fn a_new_id_whose_objects_are_not_here_is_refused_and_a_delete_needs_none() {
    let current = BTreeMap::from([("refs/heads/main".to_owned(), oid(1))]);
    let here = BTreeSet::from([oid(1)]);
    assert_eq!(check_ref_moves(&[update("refs/heads/next", None, Some(2))], &current, &here), Err(RefLandingRefusal::ObjectNotHere { name: "refs/heads/next".to_owned() }));
    assert_eq!(check_ref_moves(&[update("refs/heads/main", Some(1), None)], &current, &here).map(|landing| landing.len()), Ok(1));
    assert_eq!(check_ref_moves(&[update("refs/heads/main", Some(1), Some(1))], &current, &here), Ok(vec![]));
}

#[test]
fn an_id_that_is_not_lower_hex_or_is_null_is_refused() {
    let here = BTreeSet::new();
    for bad in ["0".repeat(40), "A".repeat(40), "a".repeat(39)] {
        let moves = [RefUpdate { name: "refs/heads/a".to_owned(), old_oid: None, new_oid: Some(bad) }];
        assert!(matches!(check_ref_moves(&moves, &BTreeMap::new(), &here), Err(RefLandingRefusal::NotAnId { .. })));
    }
}

/// The reading's MED line on `git.origin.move`: a call that names the machine before does not bring the number back
/// (each move is the number one above the last), so the verb declares no undo of its own.
#[test]
fn git_origin_move_declares_no_undo_because_a_move_back_does_not_restore_the_number() {
    let d = declaration();
    let verb = d.verbs.iter().find(|verb| verb.name == verbs::ORIGIN_MOVE).expect("git.origin.move is declared");
    assert!(matches!(&verb.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. }), "{:?}", verb.access);
}

/// The reading's LOW line: `git.keep`, which wrote a kept id on the caller's word, is not declared; a keep row comes
/// only with the objects it names (the export, a push's pack: G32, G3). The body has no code that writes one.
#[test]
fn the_verb_git_keep_is_not_declared() {
    let names: Vec<String> = declaration().verbs.iter().map(|verb| verb.name.to_string()).collect();
    assert!(!names.iter().any(|name| name == "git.keep"), "{names:?}");
}

/// The reading's HIGH line: the move of a standing ref or a delete goes through the verb that declares the core's
/// guarded effect on a protected ref, so it asks at every call; `git.push` reaches no guarded effect.
#[test]
fn only_the_forcing_push_declares_the_protected_ref_guarded_effect() {
    let protected = core_pack_api::decls::checkin::effects::PROTECTED_REF_MOVE_OR_DELETE;
    let d = declaration();
    let effects_of = |name: &str| d.verbs.iter().find(|verb| verb.name.as_str() == name).map(|verb| verb.effects.clone());
    assert_eq!(effects_of("git.push.force").map(|effects| effects.contains(&protected)), Some(true));
    assert_eq!(effects_of("git.push").map(|effects| effects.contains(&protected)), Some(false));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 28b54f64e90147b48784d3fbf57be72686a10729bb635a67daa7940029d25eb6",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

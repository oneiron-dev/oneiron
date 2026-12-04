//! The join of the Setting's seams in the build: the rules the core's notions supply reach the table of keys, and a
//! key takes a value at a row only of a kind its own pack declares (need G80).

use crate::tests::core;
use crate::{put_together, put_together_with, words};
use core_base::register::{Name, Refusal};
use core_decls::setting::{ChangeSigner, CompareRule, KeyDecl, PlaceKind, SuppliedRule, Value};
use core_pack_api::{Declaration, Version};
use core_rows::store::{KindDecl, Shape};

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn pack(name: &'static str, key: KeyDecl) -> Declaration {
    let mut d = Declaration::new(n(name), Version::new(1, 0, 0));
    d.keys = vec![key];
    d
}

fn only_the_owner(_: &[Value], _: Option<&Value>, signer: ChangeSigner) -> Result<(), Refusal> {
    if signer == ChangeSigner::Owner { Ok(()) } else { Err(Refusal::new(Name::new("rooms.owner_only"), "only the Owner changes it")) }
}

/// A key that names a supplied rule stops a build that was handed no such rule, and builds when the rule is handed
/// in beside the declarations; the rule then stands in the table of keys.
#[test]
fn a_key_that_names_a_supplied_rule_builds_only_when_the_rule_is_handed_in() {
    let key = KeyDecl::new(n("rooms.guard"), Value::Int(1), Value::Int(0), CompareRule::SmallerIsStricter).supplied_rule(n("rooms.guard_rule"));
    let rooms = pack("rooms", key);
    assert_eq!(put_together(&core(), &[rooms.clone()]).err().map(|r| r.word), Some(core_setting::words::DECLARATION_INVALID));
    let rule = SuppliedRule { no_wider: |a, b| a == b, check: only_the_owner, check_signed: None };
    let tables = put_together_with(&core(), &[rooms], &[(n("rooms"), n("rooms.guard_rule"), rule)]).expect("the rule was handed in");
    assert!(tables.keys.supplied(&n("rooms.guard")).is_some(), "the table of keys holds the rule for the key");
}

/// A key takes a value at a row of a kind the SAME pack declares: a kind of another pack, or of nobody, is refused.
#[test]
fn a_key_at_a_row_names_a_kind_its_own_pack_declares() {
    let travels = |kind: &'static str| KeyDecl::new(n("rooms.posture"), Value::Int(1), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault, PlaceKind::Row]).rows_of(&[n(kind)]);
    let at_rows = |kind: &'static str| travels(kind).sync(core_decls::setting::Sync::Install);
    let mut own = pack("rooms", at_rows("rooms.room"));
    own.kinds = vec![KindDecl::new(n("rooms.room"), n("rooms.room"), Shape::Table)];
    put_together(&core(), &[own]).expect("a kind of the key's own pack");
    let mut halls = Declaration::new(n("halls"), Version::new(1, 0, 0));
    halls.kinds = vec![KindDecl::new(n("halls.hall"), n("halls.hall"), Shape::Table)];
    let word = |decls: &[Declaration]| put_together(&core(), decls).err().map(|r| r.word);
    assert_eq!(word(&[pack("rooms", at_rows("halls.hall")), halls]), Some(words::UNKNOWN_REFERENCE), "a kind of another pack");
    assert_eq!(word(&[pack("rooms", at_rows("rooms.nowhere"))]), Some(words::UNKNOWN_REFERENCE), "a kind nobody declares");
    // A value at a pack's row is kept on the machine it was set on: a key that says its values travel is refused.
    let mut says_it_travels = pack("rooms", travels("rooms.room"));
    says_it_travels.kinds = vec![KindDecl::new(n("rooms.room"), n("rooms.room"), Shape::Table)];
    assert_eq!(word(&[says_it_travels]), Some(words::KEY_AT_ROW_UNFIT), "a key at a row that is not `sync: install`");
}

//! `resolve.bind_name`: a bare name, read in a source, bound to one entity or to none. It never writes.

use super::*;
use core_pack_api::rows::memory::EntityBody;
use core_pack_api::rows::readers::Readers;
use pack_entity_resolution::forms::{BindName, BindNameArgs, BindNameOutput, SourceAt};

const PERSON: Name = Name::new("people.person");
const CONTACT: Name = Name::new("memory.contact");

fn people() -> Vault {
    let tagger = tag_stand_in::body_naming(&[("person", PERSON)]);
    installed(setup(tagger, pack_entity_resolution::body()))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("resolve.tests"), &[b"elsewhere"]))
}

fn put_at(v: &mut Vault, place: Place, kind: Name, origin: &str, label: &str, aliases: &[&str]) -> EntityId {
    let key: RowKey = v.owner_at(PUT_ENTITY, &entity(kind, origin, label, aliases), place);
    EntityId(Id::from_stored(&key.key).unwrap())
}

fn source(v: &mut Vault, key: &RowKey) -> SourceAt {
    let rows = v.rows_and_reopen();
    let (_, row) = rows.iter().find(|(at, _)| at == key).expect("the source stands");
    SourceAt { key: key.clone(), version: row.version() }
}

/// The name asked, and the whole store unchanged by the asking.
#[track_caller]
fn bind(v: &mut Vault, kind: &str, name: &str, witnesses: Vec<SourceAt>, place: Place) -> BindName {
    let stored = |v: &mut Vault| -> Vec<(RowKey, Id)> {
        let rows = v.rows_and_reopen().into_iter();
        let kept = rows.filter(|(key, _)| key.table == TABLE_ENTITY || key.table.is_under(&Name::new("resolve")));
        kept.map(|(key, row)| (key, row.version())).collect()
    };
    let before = stored(v);
    let args = BindNameArgs { kind: kind.into(), name: name.into(), witnesses };
    let out: BindNameOutput = v.owner(verbs::BIND_NAME, &args, place);
    assert_eq!(stored(v), before, "a read makes and changes nothing");
    out.bind
}

#[test]
fn a_name_is_bound_by_a_label_or_an_alias_of_either_kind_of_person_and_two_bind_nobody() {
    let mut v = people();
    let ann = put(&mut v, PERSON, "ann-1", "Ann Lee", &["Annie"]);
    let cy = put(&mut v, CONTACT, "cy-1", "Cy Dunn", &[]);
    put(&mut v, PERSON, "robin-1", "Robin Marsh", &["Robin Vale"]);
    put(&mut v, CONTACT, "robin-2", "Robin Vale", &[]);
    put_at(&mut v, elsewhere(), PERSON, "maren-1", "Maren", &[]);
    let text = turn(&mut v, "Ann Lee met Cy Dunn, Robin Vale and Maren");
    let at = source(&mut v, &text);
    let mut person = |name: &str| bind(&mut v, "person", name, vec![at.clone()], home());
    for (name, who) in [("Ann Lee", ann), ("ann  LEE", ann), (" Annie ", ann), ("Cy Dunn", cy)] {
        assert_eq!(person(name), BindName::Known(who), "{name}");
    }
    // Two of one name, one of another place, one nobody knows, a word of role, and no name at all.
    for name in ["Robin Vale", "Maren", "Astrid", "my manager", "  "] {
        assert_eq!(person(name), BindName::Unresolved, "{name}");
    }
    assert_eq!(bind(&mut v, CONTACT.as_str(), "Cy Dunn", vec![at.clone()], home()), BindName::Known(cy));
    assert_eq!(bind(&mut v, CONTACT.as_str(), "Ann Lee", vec![at], home()), BindName::Unresolved, "a kind named whole is that kind");
}

#[test]
fn a_name_is_bound_only_from_sources_that_stand_where_it_is_asked() {
    let mut v = people();
    let ann = put(&mut v, PERSON, "ann-1", "Ann Lee", &[]);
    put_at(&mut v, elsewhere(), PERSON, "ann-2", "Ann Lee", &[]);
    let text = turn(&mut v, "I met Ann Lee today");
    let good = source(&mut v, &text);
    let moved = SourceAt { version: ann.0, ..good.clone() };
    let absent = SourceAt { key: RowKey::by_id(TABLE_ENTITY, good.version), ..good.clone() };
    assert_eq!(bind(&mut v, "person", "Ann Lee", vec![good.clone()], home()), BindName::Known(ann));
    for witnesses in [vec![], vec![moved.clone()], vec![absent], vec![good.clone(), moved]] {
        assert_eq!(bind(&mut v, "person", "Ann Lee", witnesses, home()), BindName::Unresolved);
    }
    assert_eq!(bind(&mut v, "person", "Ann Lee", vec![good], elsewhere()), BindName::Unresolved, "read at another place");
}

#[test]
fn a_name_a_person_answered_as_someone_new_is_bound_though_no_label_gives_it() {
    let mut v = people();
    let text = turn(&mut v, "I met Nova Reed today");
    let met = observe(&mut v, &text, &[(6, 15)]).remove(0);
    v.tick_after(1_000);
    let at = source(&mut v, &text);
    assert_eq!(bind(&mut v, "person", "Nova Reed", vec![at.clone()], home()), BindName::Unresolved, "nobody answered yet");
    let nova = someone_new(&mut v, &met);
    assert_eq!(stored_of_kind(&mut v, &kinds::SOMEONE), 1);
    assert_eq!(bind(&mut v, "person", "nova reed", vec![at.clone()], home()), BindName::Known(nova));
    put(&mut v, PERSON, "nova-2", "Nova Reed", &[]);
    assert_eq!(bind(&mut v, "person", "Nova Reed", vec![at], home()), BindName::Unresolved, "a namesake came: it is nobody's to guess");
}

/// A caller is told of no entity it is not shown, and not that there was one.
#[test]
fn a_name_is_bound_to_no_entity_the_caller_is_not_shown() {
    let mut v = people();
    let secret = PutEntityInput { level: 2, ..entity(PERSON, "ann-1", "Ann Lee", &[]) };
    let key: RowKey = v.owner_at(PUT_ENTITY, &secret, home());
    let said = v.keep_record("I met Ann Lee today", home());
    let at = source(&mut v, &said);
    assert!(matches!(bind(&mut v, "person", "Ann Lee", vec![at.clone()], home()), BindName::Known(_)));
    v.hold_rows(&[key], Readers::named([]));
    let member = v.let_in("a member at home", Some(home()));
    let args = BindNameArgs { kind: "person".into(), name: "Ann Lee".into(), witnesses: vec![at] };
    let out: BindNameOutput = v.done_by(Some(member.key), verbs::BIND_NAME, &args, home());
    assert_eq!(out.bind, BindName::Unresolved);
    assert!(v.rows_and_reopen().iter().any(|(_, row)| row.read::<EntityBody>().is_some_and(|body| body.label == "Ann Lee")));
}

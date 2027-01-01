//! Whom a named subject is: an entity at the round's place by one of its names, else as `entity-resolution` knows the
//! name, and never an entity made for it.

use super::settle::{named, settle};
use super::*;
use core_pack_api::rows::memory::{TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::scope::Moment;
use pack_entity_resolution::forms::{Binding, Choice, MentionAt, SettleArgs, SettleOutput};
use pack_entity_resolution::tag_forms::{Envelope, MadeBy, Mention, Mood, Observation, Reading};

const PEOPLE: Name = Name::new("people.person");

fn put(v: &mut Vault, kind: Name, origin: &str, label: &str, aliases: &[&str], place: Place) -> EntityId {
    let mut new = memory::entity(kind, origin, label);
    new.fields = aliases.iter().enumerate().map(|(n, alias)| (format!("alias.{n}"), (*alias).into())).collect();
    let key: RowKey = v.owner_at(PUT_ENTITY, &new, place);
    EntityId(Id::from_stored(&key.key).unwrap())
}

/// The subject of the claim the words of `text` came to when they are settled as said of `name`; `None`: refused for
/// want of one. Settling makes no entity either way.
#[track_caller]
fn subject_of(v: &mut Vault, name: &str, text: &str) -> Option<EntityId> {
    let key = v.keep_record(text, home());
    let entities = |v: &mut Vault| v.rows_and_reopen().iter().filter(|(key, _)| key.table == TABLE_ENTITY).count();
    let before = entities(v);
    let candidate = named(v, &key, text, name, "fact.drinks");
    let outcome = settle(v, vec![candidate]).items.remove(0).outcome;
    assert_eq!(entities(v), before, "no entity is made for a name");
    match outcome {
        ItemOutcome::NewClaim { claim } | ItemOutcome::Supported { head: claim } => claim_of_key(&claim).map(|(subject, _)| subject),
        ItemOutcome::Refused { why: RefusedWhy::SubjectNotAnEntity } => None,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_person_is_found_by_an_alias_and_by_a_name_written_with_other_spaces_and_case() {
    let mut v = vault();
    let ana = put(&mut v, KIND_CONTACT, "ana-1", "Ana  Maria Lind", &["Anita", "ana maria lind"], home());
    // A label and an alias that are one name are one person, not two.
    assert_eq!(subject_of(&mut v, " ana maria\tLIND ", "Ana Maria Lind drinks tea."), Some(ana));
    assert_eq!(subject_of(&mut v, "ANITA", "Anita drinks tea."), Some(ana));
}

#[test]
fn a_name_two_persons_have_one_of_another_place_and_an_alias_of_no_person_are_nobody() {
    let mut v = installed(test_notes::notes().with_pack(declaration(), body()));
    put(&mut v, KIND_CONTACT, "robin-1", "Robin Marsh", &["Robin Vale"], home());
    put(&mut v, KIND_CONTACT, "robin-2", "Robin Vale", &[], home());
    put(&mut v, KIND_CONTACT, "maren-1", "Soren", &["Maren"], elsewhere());
    for (name, text) in [("Robin Vale", "Robin Vale drinks tea."), ("Maren", "Maren drinks tea.")] {
        assert_eq!(subject_of(&mut v, name, text), None, "{name}");
    }
}

fn with_resolver() -> Vault {
    let tagger = tag_stand_in::body_naming(&[("person", PEOPLE)]);
    installed(
        Build::default()
            .with_pack(tag_stand_in::declaration(), tagger)
            .with_pack(pack_entity_resolution::declaration(), pack_entity_resolution::body())
            .with_pack(declaration(), body()),
    )
}

/// "Nova Reed" as a person answered for it: someone new, whose entity shows the name nowhere.
fn someone_new(v: &mut Vault) -> EntityId {
    let text = "I met Nova Reed today";
    let (turn, _): (Id, Id) = v.owner(tag_stand_in::PUT_TURN, &text, home());
    let turn = RowKey::by_id(TABLE_ENTITY, turn);
    let id = |word: &[u8]| Id::of(TEST, &[word]);
    let envelope = Envelope {
        input_hash: id(b"in"),
        text_hash: None,
        reading: Reading::First,
        made_by: MadeBy::Tagger,
        model: "stand-in-tagger".into(),
        stack: None,
        labels_hash: id(b"labels"),
    };
    let mention = Mention { message: 0, start: 6, end: 15, label: "person".into(), confidence: 0.9, antecedent: None };
    let observation = Observation {
        envelope,
        mentions: vec![mention],
        relations: None,
        mood: Mood::default(),
        context_links: vec![],
        speaker_links: vec![],
        observed_at: Moment(0),
        messages: vec![],
    };
    let _: Id = v.owner(tag_stand_in::OBSERVE, &(&turn, observation), home());
    v.tick_after(1_000);
    let args = SettleArgs { mention: MentionAt { turn, message: 0, start: 6, end: 15 }, choice: Choice::SomeoneNew };
    let settled: SettleOutput = v.owner(pack_entity_resolution::verbs::SETTLE, &args, home());
    let Binding::Known(nova) = settled.binding else { panic!("{:?}", settled.binding) };
    nova
}

#[test]
fn a_name_no_entity_shows_is_the_one_entity_resolution_knows_by_it() {
    let mut v = with_resolver();
    let text = "Nova Reed drinks tea.";
    assert_eq!(subject_of(&mut v, "Nova Reed", text), None, "nobody knows the name yet, and nobody is made for it");
    let nova = someone_new(&mut v);
    assert_eq!(subject_of(&mut v, "nova  reed", text), Some(nova));
    // What a label here says stands over it: the pack is asked only where no label answers.
    let named_so = put(&mut v, KIND_CONTACT, "nova-2", "Nova Reed", &[], home());
    assert_eq!(subject_of(&mut v, "Nova Reed", text), Some(named_so));
}

/// Without the pack, and for a caller without its power, a name no label shows is nobody: refused as before, with the
/// rest of the round settled.
#[test]
fn a_name_no_entity_shows_is_nobody_where_the_resolver_is_not_there_or_not_open_to_the_caller() {
    let text = "Nova Reed drinks tea.";
    assert_eq!(subject_of(&mut vault(), "Nova Reed", text), None);
    let mut v = with_resolver();
    someone_new(&mut v);
    // Of no role: a member's role gives the power of the resolver's reads.
    let steward = v.let_in("steward", None);
    v.give(
        Holder::person(steward.person),
        None,
        &[verbs::SETTLE, powers::READ, powers::WORK, powers::ARCHIVE],
        core_grant::Reach::At(home()),
    );
    let key = v.keep_record(text, home());
    let candidate = named(&mut v, &key, text, "Nova Reed", "fact.drinks");
    let settled: Settled = v.done_by(Some(steward.key), verbs::SETTLE, &SettleAsked { candidates: vec![candidate] }, home());
    assert!(matches!(settled.items[0].outcome, ItemOutcome::Refused { why: RefusedWhy::SubjectNotAnEntity }), "{:?}", settled.items);
}

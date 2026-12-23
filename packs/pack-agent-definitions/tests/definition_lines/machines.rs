//! Two machines of one vault that did not know of each other: each saved the next version, or stopped the definition,
//! and then they meet. There is one definition on both, with all that either did.

use crate::calls::*;
use crate::earlier::Earlier;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_definitions::definition_forms::{ResolveAnswer, ResolveInput, Resolved};
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, BindArgs, Bound, Definition, DefinitionSeen, SwitchArgs, Switched,
    VersionRef,
};
use pack_agent_definitions::rules::tree::Entry;
use pack_agent_definitions::{verbs, version_key};
use proofs_host::{LetIn, Vault};
use serde::Serialize;

fn digest<T: Serialize>(of: &T) -> ContentHash {
    ContentHash::of(&postcard::to_allocvec(of).expect("plain data"))
}

/// The two blocks a definition starts with, in their order.
fn at_first() -> [Entry; 2] {
    [
        entry("how", "count them once"),
        entry("where", "at the north shore"),
    ]
}

/// Every version saved under `version`, each by itself.
fn originals(v: &mut Vault, who: &LetIn, version: VersionRef) -> Vec<Resolved> {
    let cuts = match ask(v, Some(who), &ResolveInput::Cuts { version }) {
        ResolveAnswer::Cuts(cuts) => cuts,
        other => panic!("the cuts of a label: {other:?}"),
    };
    let mut read = Vec::new();
    for saved in cuts {
        let cut = saved.cut;
        let question = ResolveInput::InspectCut { version, cut };
        read.push(resolved(v, Some(who), &question));
    }
    read
}

/// An agent on one machine and a person on the other change two blocks, and each saves version 2. Once the machines
/// have met there is one version 2 on both, with both changes and one digest, and what each of them saved reads as it
/// was saved. An agent bound to the first of the two before that is still made from that one. Both go on from there:
/// two changes of one block meet too, and the next save stands on both.
#[test]
fn edits_of_two_blocks_made_apart_both_stand_and_both_originals_read() {
    let mut here = vault();
    let agent = member(&mut here, "Rewriter");
    let bound = member(&mut here, "Counter");
    let person = here.let_in("a member", Some(home()));
    let new = entries(None, heron_counter(), &at_first());
    let first = save(&mut here, None, &new).made;
    let definition = first.definition;
    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    let [once, north] = at_first();
    let twice = entry("how", "count them twice");
    let south = entry("where", "at the south shore");
    let ours = entries(Some(first), heron_counter(), &[once, south.clone()]);
    let theirs = entries(Some(first), heron_counter(), &[twice.clone(), north]);
    let second = save(&mut here, Some(&agent), &ours).made;
    assert_eq!(save(&mut there, Some(&person), &theirs).made, second);
    assert_eq!((second.definition, second.version), (definition, 2));
    let bind = BindArgs {
        agent: bound.person.0,
        definition,
        version: second.version,
    };
    let bind = here.owner_answer(verbs::BIND, &bind, home());
    here.done_or_confirmed(bind, &verbs::BIND);
    let apart = [
        inspect(&mut here, Some(&agent), second),
        inspect(&mut there, Some(&person), second),
    ];
    assert_ne!(apart[0].entries, apart[1].entries);
    here.exchange_with(&mut there);

    let mut read = Vec::new();
    for (v, who) in [(&mut here, &agent), (&mut there, &person)] {
        let both = inspect(v, Some(who), second);
        assert_eq!(both.entries, [twice.clone(), south.clone()]);
        let now = get(v, Some(who), definition, None);
        assert_eq!((now.made, now.on), (second, true));
        let words = "count them twice\nat the south shore";
        assert_eq!(now.fields.instructions, words);
        let saved = originals(v, who, second);
        assert_eq!(saved.len(), 2);
        assert!(apart.iter().all(|original| saved.contains(original)));
        assert_eq!(inspect(v, Some(who), first).entries, at_first());
        read.push((digest(&(&both.fields, &both.entries)), both, now));
    }
    assert_eq!(read[0], read[1]);
    assert_eq!(inspect(&mut here, Some(&bound), second), apart[0]);

    let ours = entry("where", "at the south shore, at dawn");
    let theirs = entry("where", "quietly at the south shore");
    let ours = entries(Some(second), heron_counter(), &[twice.clone(), ours]);
    let theirs = entries(Some(second), heron_counter(), &[twice, theirs]);
    save(&mut here, Some(&agent), &ours);
    save(&mut there, Some(&person), &theirs);
    here.exchange_with(&mut there);
    let mut said = heron_counter();
    said.instructions = "count them twice\nquietly at the south shore, at dawn".into();
    let now = get(&mut there, Some(&person), definition, None);
    assert_eq!((now.made.version, &now.fields), (3, &said));
    said.description = "Counts birds quietly".into();
    let next = fields(Some(now.made), said.clone());
    save(&mut there, Some(&person), &next);
    here.exchange_with(&mut there);
    let now = get(&mut here, Some(&agent), definition, None);
    assert_eq!((now.made.version, now.fields), (4, said));
}

/// A definition saved before it had a document reads as it was written and is admitted under the digest it always had.
/// The next save lays out its document. Two machines that each make that save on their own make one document of it, with
/// what both changed, in one text too; and the old versions stay as they were.
#[test]
fn a_definition_from_before_documents_gets_one_document_from_two_machines() {
    let (earlier, mut here) = Earlier::vault();
    let person = here.let_in("a member", Some(home()));
    let once = Definition {
        bound: Bound {
            verbs: vec![verbs::GET],
            ..Bound::default()
        },
        ..heron_counter()
    };
    let twice = Definition {
        instructions: "count the herons twice".into(),
        ..once.clone()
    };
    let named = calling(twice.clone(), &["plan", "count"]);
    let first = earlier.save(&mut here, None, once.clone());
    let second = earlier.save(&mut here, Some(first), named.clone());
    let as_written = [(first, once.into()), (second, named.clone())];
    for (version, said) in &as_written {
        let read = get_named(&mut here, None, version.definition, Some(version.version));
        assert_eq!((read.made, &read.fields), (*version, said));
        let entity = RowKey::by_id(TABLE_ENTITY, read.version_id);
        assert_eq!(entity, version_key(version));
    }
    let admit = AdmitArgs {
        definition: second.definition,
        version: second.version,
    };
    let admitted: Admitted = here.owner(verbs::ADMIT, &admit, home());
    assert_eq!((admitted.from, admitted.digest), (second, digest(&named)));

    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);
    let ours = Definition {
        description: "Counts birds at dawn".into(),
        instructions: "quietly count the herons twice".into(),
        ..twice.clone()
    };
    let theirs = Definition {
        instructions: "count the herons twice, then rest".into(),
        ..twice
    };
    let [ours_named, theirs] = [ours.clone(), theirs].map(|said| calling(said, &["plan", "count"]));
    save(&mut here, None, &fields(Some(second), ours_named));
    save(&mut there, Some(&person), &fields(Some(second), theirs));
    here.exchange_with(&mut there);
    let both = Definition {
        instructions: "quietly count the herons twice, then rest".into(),
        ..ours
    };
    let both = calling(both, &["plan", "count"]);
    for (v, who) in [(&mut here, None), (&mut there, Some(&person))] {
        let now = get_named(v, who, first.definition, None);
        assert_eq!((now.made.version, &now.fields), (3, &both));
        for (version, said) in &as_written {
            let read = get_named(v, who, version.definition, Some(version.version));
            assert_eq!(&read.fields, said);
        }
    }
}

/// What a save on one machine calls the models stands beside what one on the other writes of the same version. The
/// names of the version before are read with it as they were.
#[test]
fn names_given_to_the_models_apart_from_a_change_of_the_words_stand_beside_it() {
    let mut here = vault();
    let person = here.let_in("a member", Some(home()));
    let as_first = calling(heron_counter(), &["plan", "count"]);
    let first = save(&mut here, None, &fields(None, as_first.clone())).made;
    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    let renamed = calling(heron_counter(), &["think", "look"]);
    let renamed = save(&mut here, None, &fields(Some(first), renamed));
    assert!(renamed.on && !renamed.widened);
    let twice = Definition {
        instructions: "count the herons twice".into(),
        ..heron_counter()
    };
    let reworded = calling(twice.clone(), &["plan", "count"]);
    save(&mut there, Some(&person), &fields(Some(first), reworded));
    here.exchange_with(&mut there);
    let both = calling(twice, &["think", "look"]);
    for (v, who) in [(&mut here, None), (&mut there, Some(&person))] {
        let now = get_named(v, who, first.definition, None);
        assert_eq!((now.made.version, &now.fields), (2, &both));
        let before = get_named(v, who, first.definition, Some(1));
        assert_eq!(before.fields, as_first);
    }
}

/// The Owner switches a definition on the first machine.
fn switch(v: &mut Vault, verb: Name, definition: Id) -> Switched {
    call(v, None, verb, &SwitchArgs { definition })
}

/// The machines meet, and the definition as both read it then.
fn met(here: &mut Vault, there: &mut Vault, person: &LetIn, definition: Id) -> DefinitionSeen {
    here.exchange_with(there);
    let read = get(here, None, definition, None);
    assert_eq!(get(there, Some(person), definition, None), read);
    read
}

/// Whether a definition is on is not what the machine that wrote last says. Switched off here, it is off though a save
/// that did not know of it was made there; and a save there that may not stay on without a holder's leave stops it,
/// though it was switched on here meanwhile by one who did not know of that save. Once he knows, he switches it on.
#[test]
fn a_definition_stopped_on_one_machine_is_not_started_by_the_other() {
    let mut here = vault();
    let person = here.let_in("a member", Some(home()));
    let first = save(&mut here, None, &fields(None, heron_counter())).made;
    let definition = first.definition;
    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    switch(&mut here, verbs::SET_OFF, definition);
    let mut said = heron_counter();
    said.instructions = "count the herons twice".into();
    let second = fields(Some(first), said.clone());
    let second = save(&mut there, Some(&person), &second);
    assert!(second.on, "nothing there tells of the stop");
    let now = met(&mut here, &mut there, &person, definition);
    assert_eq!((now.newest, now.on), (2, false));

    switch(&mut here, verbs::SET_ON, definition);
    assert!(met(&mut here, &mut there, &person, definition).on);
    said.models.push("model-c".into());
    let third = save(&mut there, Some(&person), &fields(Some(second.made), said));
    assert!(third.widened && !third.on);
    switch(&mut here, verbs::SET_OFF, definition);
    assert!(switch(&mut here, verbs::SET_ON, definition).on);
    let now = met(&mut here, &mut there, &person, definition);
    assert_eq!((now.newest, now.on), (3, false));
    switch(&mut here, verbs::SET_ON, definition);
    assert!(met(&mut here, &mut there, &person, definition).on);
}

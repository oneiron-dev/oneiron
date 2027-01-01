//! Two machines of one vault that did not know of each other: each saved the next version, or stopped the definition,
//! and then they meet. There is one definition on both, with all that either did.

use crate::calls::*;
use crate::earlier::Earlier;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_definitions::definition_forms::{Patch, ResolveAnswer, ResolveInput, Resolved};
use pack_agent_definitions::forms::{
    Admitted, Bound, Definition, DefinitionSeen, SwitchArgs, Switched, VersionRef,
};
use pack_agent_definitions::rules::tree::Entry;
use pack_agent_definitions::{verbs, version_key};
use proofs_host::{LetIn, Vault};
use serde::Serialize;

fn peer(here: &mut Vault) -> Vault {
    let mut copy = here.pair_a_second_machine();
    here.give_a_full_copy(&mut copy);
    copy
}

fn digest<T: Serialize>(of: &T) -> ContentHash {
    ContentHash::of(&postcard::to_allocvec(of).expect("plain data"))
}

fn at_first() -> [Entry; 2] {
    [
        entry("how", "count them once"),
        entry("where", "at the north shore"),
    ]
}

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

#[test]
fn edits_of_two_blocks_made_apart_both_stand_and_both_originals_read() {
    let mut here = vault();
    let agent = member(&mut here, "Rewriter");
    let bound = member(&mut here, "Counter");
    let person = here.let_in("a member", Some(home()));
    let new = entries(None, heron_counter(), &at_first());
    let first = save(&mut here, None, &new).made;
    let definition = first.definition;
    let mut there = peer(&mut here);

    let [once, north] = at_first();
    let twice = entry("how", "count them twice");
    let south = entry("where", "at the south shore");
    let ours = entries(Some(first), heron_counter(), &[once, south.clone()]);
    let theirs = entries(Some(first), heron_counter(), &[twice.clone(), north]);
    let second = save(&mut here, Some(&agent), &ours).made;
    assert_eq!(save(&mut there, Some(&person), &theirs).made, second);
    assert_eq!((second.definition, second.version), (definition, 2));
    let bind = bind(bound.person.0, second);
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
    let admitted: Admitted = here.owner(verbs::ADMIT, &admit(second), home());
    assert_eq!((admitted.from, admitted.digest), (second, digest(&named)));

    let mut there = peer(&mut here);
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

#[test]
fn names_given_to_the_models_apart_from_a_change_of_the_words_stand_beside_it() {
    let mut here = vault();
    let person = here.let_in("a member", Some(home()));
    let as_first = calling(heron_counter(), &["plan", "count"]);
    let first = save(&mut here, None, &fields(None, as_first.clone())).made;
    let mut there = peer(&mut here);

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

fn switch(v: &mut Vault, verb: Name, definition: Id) -> Switched {
    call(v, None, verb, &SwitchArgs { definition })
}

fn met(here: &mut Vault, there: &mut Vault, person: &LetIn, definition: Id) -> DefinitionSeen {
    here.exchange_with(there);
    let read = get(here, None, definition, None);
    assert_eq!(get(there, Some(person), definition, None), read);
    read
}

#[test]
fn a_definition_stopped_on_one_machine_is_not_started_by_the_other() {
    let mut here = vault();
    restrict_model_changes(&mut here);
    let person = here.let_in("a member", Some(home()));
    let first = save(&mut here, None, &fields(None, heron_counter())).made;
    let definition = first.definition;
    let mut there = peer(&mut here);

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

#[test]
fn peer_edits_of_a_pinned_fork_keep_both_words_and_independent_metadata() {
    for rekey in [false, true] {
        let mut here = vault();
        let member = here.let_in("a member", Some(home()));
        let mut start = at_first().to_vec();
        if !rekey {
            start.insert(1, entry("when", "before noon"));
        }
        let base = save(&mut here, None, &entries(None, heron_counter(), &start)).made;
        let patch = Patch {
            base: Some(base),
            pin: true,
            ..Patch::default()
        };
        let mut fields = Definition {
            name: "Forked counter".into(),
            ..heron_counter()
        };
        let fork = save(&mut here, None, &partial(None, &fields.name, patch)).made;
        let mut there = peer(&mut here);

        // Swap rewording and relabeling between the two blocks to exercise both merge orders.
        let mut ours = start.clone();
        let mut theirs = start;
        ours[0].text = Some("quietly count them once".into());
        theirs[0].text = Some("count them once, then rest".into());
        ours.last_mut().unwrap().text = Some("at the north shore, at dawn".into());
        theirs.last_mut().unwrap().text = Some("quietly at the north shore".into());
        if rekey {
            ours[0].labels = vec!["north".into()];
            theirs[0].key = "01-how".into();
            ours[1].labels = vec!["here".into()];
            theirs[1].labels = vec!["there".into()];
        } else {
            theirs[0].labels = vec!["rule".into()];
            ours[1].labels = vec!["timing".into()];
            theirs[1].text = Some("shortly before noon".into());
            ours[2].labels = vec!["shore".into()];
        }
        let edit = |changes: &[Entry]| entries(Some(fork), fields.clone(), changes);
        let next = save(&mut here, None, &edit(&ours)).made;
        assert_eq!(save(&mut there, Some(&member), &edit(&theirs)).made, next);
        here.exchange_with(&mut there);

        let merged = inspect(&mut here, None, next);
        let seen = get(&mut here, None, fork.definition, None);
        assert_eq!(inspect(&mut there, Some(&member), next), merged);
        assert_eq!(get(&mut there, Some(&member), fork.definition, None), seen);
        let mut how = entry("how", "quietly count them once, then rest");
        let mut shore = entry("where", "quietly at the north shore, at dawn");
        if rekey {
            how.labels = vec!["north".into()];
            how.key = "01-how".into();
            assert_eq!(merged.entries.len(), 2);
            assert_eq!(merged.entries[0], how);
            assert_eq!(merged.entries[1].id, shore.id);
            assert_eq!(merged.entries[1].text, shore.text);
        } else {
            let mut when = entry("when", "shortly before noon");
            when.labels = vec!["timing".into()];
            how.labels = vec!["rule".into()];
            shore.labels = vec!["shore".into()];
            let expected = [how, when, shore];
            assert_eq!(merged.entries, expected);
            assert_eq!(
                seen.fields.instructions,
                "quietly count them once, then rest\nshortly before noon\nquietly at the north shore, at dawn"
            );
            fields.description = "Counts birds carefully".into();
            let third = save(&mut here, None, &entries(Some(next), fields, &expected)).made;
            here.exchange_with(&mut there);
            assert_eq!(inspect(&mut there, Some(&member), third).entries, expected);
        }
    }
}

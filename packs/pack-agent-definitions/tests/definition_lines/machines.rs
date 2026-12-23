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
    here.set_role_power(
        &verbs::SAVE,
        core_pack_api::decls::grant::roles::MEMBER,
        core_grant::Reach::Vault,
        false,
    );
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

/// On a document that records changes over a base (such as a partial fork where neither machine has edited an entry
/// yet), one machine rewording a base entry (`Replace`) and the other relabeling it (`Drop` + `Add`, with or without
/// also rewording it) keep the entry and both machines' words, whichever block lands first in the CRDT layout.
#[test]
fn concurrent_reword_and_relabel_of_base_entry_keeps_both_edits() {
    let mut here = vault();
    let person = here.let_in("a member", Some(home()));
    let base_entries = [
        entry("how", "count them once"),
        entry("when", "before noon"),
        entry("where", "at the north shore"),
    ];
    let base = save(
        &mut here,
        None,
        &entries(None, heron_counter(), &base_entries),
    )
    .made;
    let fork_patch = Patch {
        base: Some(base),
        pin: true,
        ..Patch::default()
    };
    let fork = save(
        &mut here,
        None,
        &partial(None, "Forked counter", fork_patch),
    )
    .made;
    let fork_fields = Definition {
        name: "Forked counter".into(),
        ..heron_counter()
    };

    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    // Swap roles across `how` and `where` so one exercises Replace-primary/Add-twin (case a) and the other exercises
    // Add-primary/Replace-twin (case b), regardless of machine order; `when` also tests a relabel-only edit against
    // a concurrent reword.
    let mut here_where = entry("where", "at the north shore, at dawn");
    here_where.labels = vec!["shore".into()];
    let mut here_when = entry("when", "before noon");
    here_when.labels = vec!["timing".into()];
    let ours = entries(
        Some(fork),
        fork_fields.clone(),
        &[
            entry("how", "quietly count them once"),
            here_when,
            here_where,
        ],
    );

    let mut there_how = entry("how", "count them once, then rest");
    there_how.labels = vec!["rule".into()];
    let theirs = entries(
        Some(fork),
        fork_fields.clone(),
        &[
            there_how,
            entry("when", "shortly before noon"),
            entry("where", "quietly at the north shore"),
        ],
    );

    let second = save(&mut here, None, &ours).made;
    assert_eq!(save(&mut there, Some(&person), &theirs).made, second);
    here.exchange_with(&mut there);

    let mut expected_how = entry("how", "quietly count them once, then rest");
    expected_how.labels = vec!["rule".into()];
    let mut expected_when = entry("when", "shortly before noon");
    expected_when.labels = vec!["timing".into()];
    let mut expected_where = entry("where", "quietly at the north shore, at dawn");
    expected_where.labels = vec!["shore".into()];
    let expected = [expected_how, expected_when, expected_where];

    let mut read = Vec::new();
    for (v, who) in [(&mut here, None), (&mut there, Some(&person))] {
        let both = inspect(v, who, second);
        assert_eq!(both.entries, expected);
        let now = get(v, who, fork.definition, None);
        assert_eq!(
            now.fields.instructions,
            "quietly count them once, then rest\nshortly before noon\nquietly at the north shore, at dawn"
        );
        read.push((both, now));
    }
    assert_eq!(read[0], read[1]);

    // A further save on top of the joined version keeps every entry intact across both machines.
    let mut next_fields = fork_fields;
    next_fields.description = "Counts birds carefully".into();
    let third = save(
        &mut here,
        None,
        &entries(Some(second), next_fields, &expected),
    )
    .made;
    here.exchange_with(&mut there);
    assert_eq!(inspect(&mut there, Some(&person), third).entries, expected);
}

/// When both machines concurrently relabel/rekey AND reword the same untouched base entry (`Drop` + `Add` on each
/// side), neither machine's words are lost and both machines converge to the exact same entries.
#[test]
fn concurrent_relabel_and_reword_on_both_machines_keeps_both_words() {
    let mut here = vault();
    let person = here.let_in("a member", Some(home()));
    let base = save(
        &mut here,
        None,
        &entries(None, heron_counter(), &at_first()),
    )
    .made;
    let fork_patch = Patch {
        base: Some(base),
        pin: true,
        ..Patch::default()
    };
    let fork = save(
        &mut here,
        None,
        &partial(None, "Forked counter", fork_patch),
    )
    .made;
    let fork_fields = Definition {
        name: "Forked counter".into(),
        ..heron_counter()
    };

    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    let mut here_how = entry("how", "quietly count them once");
    here_how.labels = vec!["north".into()];
    let mut here_where = entry("where", "at the north shore, at dawn");
    here_where.labels = vec!["here".into()];
    let ours = entries(Some(fork), fork_fields.clone(), &[here_how, here_where]);

    let mut there_how = entry("how", "count them once, then rest");
    there_how.key = "01-how".into();
    let mut there_where = entry("where", "quietly at the north shore");
    there_where.labels = vec!["there".into()];
    let theirs = entries(Some(fork), fork_fields, &[there_how, there_where]);

    let second = save(&mut here, None, &ours).made;
    assert_eq!(save(&mut there, Some(&person), &theirs).made, second);
    here.exchange_with(&mut there);

    let here_read = inspect(&mut here, None, second);
    let there_read = inspect(&mut there, Some(&person), second);
    assert_eq!(here_read, there_read);
    assert_eq!(
        get(&mut here, None, fork.definition, None),
        get(&mut there, Some(&person), fork.definition, None)
    );

    let how = here_read
        .entries
        .iter()
        .find(|e| e.id == "how")
        .expect("how survives");
    assert_eq!(
        how.text.as_deref(),
        Some("quietly count them once, then rest")
    );
    assert_eq!(how.labels, ["north"]);
    assert_eq!(how.key, "01-how");

    let where_entry = here_read
        .entries
        .iter()
        .find(|e| e.id == "where")
        .expect("where survives");
    assert_eq!(
        where_entry.text.as_deref(),
        Some("quietly at the north shore, at dawn")
    );
}

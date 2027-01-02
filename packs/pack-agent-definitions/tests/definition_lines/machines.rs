//! Two machines of one vault that did not know of each other: each saved the next version, or stopped the definition,
//! and then they meet. There is one definition on both, with all that either did.

use crate::calls::*;
use crate::earlier::Earlier;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Change, Op, RowKey};
use pack_agent_definitions::definition_forms::{
    CutSeen, Patch, ResolveAnswer, ResolveInput, Resolved,
};
use pack_agent_definitions::forms::{
    Admitted, Bound, Definition, DefinitionSeen, GetArgs, SeatOf, SeatOfArgs, SwitchArgs, Switched,
    VersionRef,
};
use pack_agent_definitions::rules::tree::Entry;
use pack_agent_definitions::{kinds, verbs, version_key, words};
use proofs_host::{LetIn, Vault, refused};
use serde::Serialize;
use std::collections::BTreeSet;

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
        read.push((both, now));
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
    let renamed = calling(ours.clone(), &["think", "look"]);
    let saved = save(&mut here, None, &fields(Some(second), renamed));
    assert!(saved.on && !saved.widened);
    let theirs = calling(theirs, &["plan", "count"]);
    save(&mut there, Some(&person), &fields(Some(second), theirs));
    here.exchange_with(&mut there);
    let both = Definition {
        instructions: "quietly count the herons twice, then rest".into(),
        ..ours
    };
    let both = calling(both, &["think", "look"]);
    for (v, who) in [(&mut here, None), (&mut there, Some(&person))] {
        let now = get_named(v, who, first.definition, None);
        assert_eq!((now.made.version, &now.fields), (3, &both));
        for (version, said) in &as_written {
            let read = get_named(v, who, version.definition, Some(version.version));
            assert_eq!(&read.fields, said);
        }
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

/// A resident that is a member of one project and holds nothing above it, asking at that project.
struct AtItsProject {
    resident: LetIn,
    project: Place,
}

impl AtItsProject {
    fn of(v: &mut Vault, name: &str) -> AtItsProject {
        let project = v.start_project(name, world());
        let resident = v.let_in_agent("Resident", Some(project));
        AtItsProject { resident, project }
    }

    fn bound_to(&self, v: &mut Vault, made: VersionRef) {
        let bound = bind(self.resident.person.0, made);
        let bound = v.owner_answer(verbs::BIND, &bound, home());
        v.done_or_confirmed(bound, &verbs::BIND);
    }

    fn get(&self, v: &mut Vault, definition: Id, version: Option<u32>) -> DefinitionSeen {
        let args = GetArgs {
            definition,
            version,
        };
        v.done_by(Some(self.resident.key), verbs::GET, &args, self.project)
    }

    fn ask(&self, v: &mut Vault, question: &ResolveInput) -> ResolveAnswer {
        v.done_by(
            Some(self.resident.key),
            verbs::RESOLVE,
            question,
            self.project,
        )
    }

    fn resolved(&self, v: &mut Vault, question: &ResolveInput) -> Resolved {
        match self.ask(v, question) {
            ResolveAnswer::Resolved(Some(resolved)) => resolved,
            other => panic!("{question:?} resolves: {other:?}"),
        }
    }

    fn cuts(&self, v: &mut Vault, version: VersionRef) -> Vec<CutSeen> {
        match self.ask(v, &ResolveInput::Cuts { version }) {
            ResolveAnswer::Cuts(cuts) => cuts,
            other => panic!("the cuts of a label: {other:?}"),
        }
    }

    fn is_shown_nothing(&self, v: &mut Vault, question: &ResolveInput) {
        let answer = v.call_as(&self.resident.key, verbs::RESOLVE, question, self.project);
        assert_eq!(
            refused(answer).word,
            words::NO_SUCH_DEFINITION,
            "{question:?}"
        );
    }
}

fn select(own: VersionRef, one_shot: Option<Patch>) -> ResolveInput {
    ResolveInput::Select {
        own,
        kind: "solo".into(),
        template: None,
        one_shot,
    }
}

fn following(base: VersionRef) -> Patch {
    Patch {
        base: Some(base),
        pin: false,
        ..Patch::default()
    }
}

fn all_cuts(v: &mut Vault, who: &LetIn, version: VersionRef) -> Vec<CutSeen> {
    match ask(v, Some(who), &ResolveInput::Cuts { version }) {
        ResolveAnswer::Cuts(cuts) => cuts,
        other => panic!("the cuts of a label: {other:?}"),
    }
}

#[test]
fn a_resident_with_its_project_alone_is_given_its_own_save_and_none_made_beside_or_after_it() {
    let mut here = vault();
    let agent = member(&mut here, "Rewriter");
    let person = here.let_in("a member", Some(home()));
    let bound = AtItsProject::of(&mut here, "Shore");
    let mut said = heron_counter();
    said.seat = Some(Name::new("loop"));
    let first = save(&mut here, None, &entries(None, said.clone(), &at_first())).made;
    let definition = first.definition;
    let mut there = peer(&mut here);

    let [once, north] = at_first();
    let south = entry("where", "at the south shore");
    let twice = entry("how", "count them twice");
    let ours = [once, south.clone()];
    let mut elsewhere = said.clone();
    elsewhere.seat = Some(Name::new("another"));
    elsewhere.name = "Their counter".into();
    let theirs = entries(Some(first), elsewhere, &[twice.clone(), north]);
    let second = entries(Some(first), said.clone(), &ours);
    let second = save(&mut here, Some(&agent), &second).made;
    assert_eq!(save(&mut there, Some(&person), &theirs).made, second);
    bound.bound_to(&mut here, second);
    let alone = bound.get(&mut here, definition, None);
    let words = "count them once\nat the south shore";
    assert_eq!(alone.fields.instructions, words);
    assert_eq!(alone.saved_by, agent.person.0);
    here.exchange_with(&mut there);

    let is_ours = |v: &mut Vault, newest: u32| {
        for version in [None, Some(second.version)] {
            let got = bound.get(v, definition, version);
            // Whether the definition is on is told of it whole: a save beside that gives it another seat stops it.
            let now = DefinitionSeen {
                newest,
                on: got.on,
                ..alone.clone()
            };
            assert_eq!(got, now);
        }
        let agent = bound.resident.person.0;
        let who = Some(bound.resident.key);
        let seat: SeatOf = v.done_by(who, verbs::SEAT_OF, &SeatOfArgs { agent }, bound.project);
        assert_eq!((seat.version, seat.seat), (2, Name::new("loop")));

        let own = bound.cuts(v, second);
        let all = all_cuts(v, &person, second);
        assert_eq!((own.len(), all.len()), (1, 2));
        assert_eq!(own[0].saved_by, alone.saved_by);
        let cut = own[0].cut.clone();
        let beside = all.into_iter().find(|saved| saved.cut != cut).unwrap().cut;
        for question in [
            ResolveInput::Inspect { version: second },
            ResolveInput::InspectCut {
                version: second,
                cut: cut.clone(),
            },
            select(second, None),
            select(second, Some(following(second))),
        ] {
            let read = bound.resolved(v, &question);
            assert_eq!(read.entries, ours, "{question:?}");
            assert_eq!(read.fields, alone.fields, "{question:?}");
        }
        let blocks = |cut| ResolveInput::Blocks {
            version: second,
            cut,
        };
        let whole = bound.ask(v, &blocks(None));
        assert_eq!(whole, bound.ask(v, &blocks(Some(cut.clone()))));
        assert!(!format!("{whole:?}").contains("twice"));
        bound.is_shown_nothing(v, &blocks(Some(beside.clone())));
        // Half of its own cut is no cut of its own.
        let mut mixed = [cut.clone(), cut];
        mixed[0].at.text = beside.at.text.clone();
        mixed[1].at.layout = beside.at.layout.clone();
        let mixed = mixed.into_iter().filter(|mixed| *mixed != own[0].cut);
        for cut in mixed.chain([beside]) {
            bound.is_shown_nothing(
                v,
                &ResolveInput::InspectCut {
                    version: second,
                    cut,
                },
            );
        }
    };
    for v in [&mut here, &mut there] {
        is_ours(v, 2);
        // Who reads at the vault reads both together, as before.
        let now = get(v, Some(&person), definition, None);
        assert_eq!(
            now.fields.instructions,
            "count them twice\nat the south shore"
        );
    }

    // And a later version, saved on what both said.
    let third = [twice, entry("where", "at the south shore, at dawn")];
    let third = entries(Some(second), said, &third);
    let third = save(&mut there, Some(&person), &third).made;
    assert_eq!(third.version, 3);
    here.exchange_with(&mut there);
    for v in [&mut here, &mut there] {
        is_ours(v, 3);
        bound.is_shown_nothing(v, &ResolveInput::Inspect { version: third });
        bound.is_shown_nothing(v, &ResolveInput::Cuts { version: third });
        let now = get(v, Some(&person), definition, None);
        assert_eq!(now.made, third);
    }
}

#[test]
fn a_resident_of_a_fork_is_given_what_the_fork_stood_on_when_it_was_bound() {
    for pin in [true, false] {
        let mut here = vault();
        let person = here.let_in("a member", Some(home()));
        let bound = AtItsProject::of(&mut here, "Shore");
        let base = save(
            &mut here,
            None,
            &entries(None, heron_counter(), &at_first()),
        )
        .made;
        let patch = Patch {
            pin,
            ..following(base)
        };
        let fork = save(&mut here, None, &partial(None, "Forked counter", patch)).made;
        let mut there = peer(&mut here);

        let [once, north] = at_first();
        let twice = entry("how", "count them twice");
        let south = entry("where", "at the south shore");
        let ours = entries(Some(base), heron_counter(), &[once, south]);
        let theirs = entries(Some(base), heron_counter(), &[twice, north]);
        let next = save(&mut here, None, &ours).made;
        assert_eq!(save(&mut there, Some(&person), &theirs).made, next);
        bound.bound_to(&mut here, fork);
        let stood = if pin {
            "count them once\nat the north shore"
        } else {
            "count them once\nat the south shore"
        };
        here.exchange_with(&mut there);
        for v in [&mut here, &mut there] {
            for version in [None, Some(fork.version)] {
                let got = bound.get(v, fork.definition, version);
                assert_eq!(got.fields.instructions, stood, "{pin} {version:?}");
            }
            let base = if pin { base } else { next };
            let questions = [
                select(fork, None),
                select(fork, Some(following(fork))),
                select(fork, Some(following(base))),
                ResolveInput::Inspect { version: fork },
                ResolveInput::Inspect { version: base },
            ];
            for question in questions.into_iter().take(if pin { 4 } else { 5 }) {
                let read = bound.resolved(v, &question);
                assert_eq!(read.fields.instructions, stood, "{pin} {question:?}");
            }
            assert_eq!(bound.cuts(v, base).len(), 1);
            let now = get(v, Some(&person), fork.definition, None);
            let together = "count them twice\nat the south shore";
            assert_eq!(now.fields.instructions, if pin { stood } else { together });
        }
    }
}

/// What two machines of one vault each saved as version 2 of one definition, and a resident bound to it at the first.
struct TwoSaves {
    here: Vault,
    there: Vault,
    ours: LetIn,
    theirs: LetIn,
    bound: AtItsProject,
    first: VersionRef,
    second: VersionRef,
}

impl TwoSaves {
    /// Each machine saves `entries` of its own over `start`, the second later than the first.
    fn of(start: &[Entry], ours: &[Entry], theirs: &[Entry]) -> TwoSaves {
        let mut here = vault();
        let agent = member(&mut here, "Rewriter");
        let person = here.let_in("a member", Some(home()));
        let bound = AtItsProject::of(&mut here, "Shore");
        let first = save(&mut here, None, &entries(None, heron_counter(), start)).made;
        let mut there = peer(&mut here);
        let ours = entries(Some(first), heron_counter(), ours);
        let second = save(&mut here, Some(&agent), &ours).made;
        there.machine.later(5_000);
        let theirs = entries(Some(first), heron_counter(), theirs);
        assert_eq!(save(&mut there, Some(&person), &theirs).made, second);
        TwoSaves {
            here,
            there,
            ours: agent,
            theirs: person,
            bound,
            first,
            second,
        }
    }
}

/// The one save the resident is told of under `version`, and that the vault's readers are told of both.
fn told_of_its_own_save(
    v: &mut Vault,
    bound: &AtItsProject,
    reader: &LetIn,
    version: VersionRef,
    own: &CutSeen,
) {
    for named in [None, Some(version.version)] {
        let got = bound.get(v, version.definition, named);
        assert_eq!(got.made, version);
        let saved = (got.saved_by, got.saved_at);
        assert_eq!(saved, (own.saved_by, own.saved_at), "{named:?}");
    }
    assert_eq!(bound.cuts(v, version), std::slice::from_ref(own));
    let all = all_cuts(v, reader, version);
    assert_eq!(all.len(), 2);
    assert!(all.contains(own));
}

#[test]
fn a_resident_of_a_fork_is_told_who_saved_the_base_it_was_bound_on() {
    let [once, north] = at_first();
    let twice = entry("how", "count them twice");
    let south = entry("where", "at the south shore");
    for pin in [true, false] {
        let mut two = TwoSaves::of(
            &at_first(),
            &[once.clone(), south.clone()],
            &[twice.clone(), north.clone()],
        );
        let (here, there, base) = (&mut two.here, &mut two.there, two.second);
        let patch = Patch {
            pin,
            ..following(base)
        };
        let fork = save(here, None, &partial(None, "Forked counter", patch)).made;
        two.bound.bound_to(here, fork);
        let [own] = <[CutSeen; 1]>::try_from(all_cuts(here, &two.ours, base)).unwrap();
        assert_eq!(own.saved_by, two.ours.person.0);
        let alone = two.bound.get(here, base.definition, None);
        assert_eq!(
            alone.fields.instructions,
            "count them once\nat the south shore"
        );
        here.exchange_with(there);
        for v in [here, there] {
            told_of_its_own_save(v, &two.bound, &two.theirs, base, &own);
            for version in [None, Some(base.version)] {
                let got = two.bound.get(v, base.definition, version);
                assert_eq!(got.fields, alone.fields, "{pin} {version:?}");
            }
            // The later of the two, for who reads the whole.
            let now = get(v, Some(&two.ours), base.definition, None);
            assert_eq!(now.saved_by, two.theirs.person.0);
            assert!(now.saved_at > own.saved_at);
        }
    }
}

#[test]
fn of_two_saves_that_changed_nothing_a_resident_is_told_of_the_one_it_was_bound_on() {
    for forked in [false, true] {
        let mut two = TwoSaves::of(&at_first(), &at_first(), &at_first());
        let (here, there, second) = (&mut two.here, &mut two.there, two.second);
        let made = if forked {
            let patch = Patch {
                pin: true,
                ..following(second)
            };
            save(here, None, &partial(None, "Forked counter", patch)).made
        } else {
            second
        };
        two.bound.bound_to(here, made);
        let [own] = <[CutSeen; 1]>::try_from(all_cuts(here, &two.ours, second)).unwrap();
        here.exchange_with(there);
        for v in [here, there] {
            // One cut, two saves: nothing but the act of each tells them apart.
            let all = all_cuts(v, &two.ours, second);
            assert_eq!(all.len(), 2);
            assert_eq!(all[0].cut, all[1].cut);
            assert_ne!(all[0].act, all[1].act);
            assert_ne!(all[0].saved_by, all[1].saved_by);
            assert_ne!(all[0].saved_at, all[1].saved_at);
            assert_eq!(all_cuts(v, &two.ours, two.first)[0].cut, all[0].cut);
            told_of_its_own_save(v, &two.bound, &two.theirs, second, &own);
            assert_eq!(own.saved_by, two.ours.person.0);
        }
    }
}

/// The rows of the saves of every definition.
fn saves_of(v: &mut Vault) -> BTreeSet<RowKey> {
    let rows = v.rows_and_reopen().into_iter().map(|(key, _)| key);
    rows.filter(|key| key.table == kinds::VERSION).collect()
}

/// Where the row of the save a resident was bound on is not here and one made beside it is, under the same number, the
/// resident is told of none: not by whom, nor when, the other was saved.
#[test]
fn a_resident_whose_own_save_is_not_here_is_not_told_of_the_one_made_beside_it() {
    let [once, north] = at_first();
    let twice = entry("how", "count them twice");
    let south = entry("where", "at the south shore");
    let apart = [[once, south], [twice, north]];
    for [ours, theirs] in [apart, [at_first(), at_first()]] {
        for forked in [false, true] {
            let mut two = TwoSaves::of(&at_first(), &ours, &theirs);
            let (here, there, second) = (&mut two.here, &mut two.there, two.second);
            let own = &saves_of(here) - &saves_of(there);
            let own = own.first().expect("the save of this machine").clone();
            let made = if forked {
                let patch = Patch {
                    pin: true,
                    ..following(second)
                };
                save(here, None, &partial(None, "Forked counter", patch)).made
            } else {
                second
            };
            two.bound.bound_to(here, made);
            here.exchange_with(there);
            let told = two.bound.get(here, second.definition, None);
            assert_eq!(told.saved_by, two.ours.person.0);

            here.close();
            {
                let (_store, mut writer) = here.machine.closed_store_with_writer();
                let gone = Change {
                    expects: vec![],
                    ops: vec![Op::Delete { key: own }],
                };
                writer.apply(gone).expect("the row of the save goes");
            }
            here.reopen();
            for version in [None, Some(second.version)] {
                let args = GetArgs {
                    definition: second.definition,
                    version,
                };
                let who = two.bound.resident.key;
                let answer = here.call_as(&who, verbs::GET, &args, two.bound.project);
                let said = refused(answer).word;
                assert_eq!(said, words::NO_SUCH_DEFINITION, "{version:?} {forked}");
            }
            assert!(two.bound.cuts(here, second).is_empty());
            // Who reads at the vault is told of the one that is here.
            let now = get(here, Some(&two.ours), second.definition, None);
            assert_eq!(now.saved_by, two.theirs.person.0);
        }
    }
}

/// Who holds the reading of the vault is answered by what was saved, whether it is bound to the definition or not.
#[test]
fn a_bound_reader_of_the_vault_is_shown_what_any_reader_of_it_is() {
    let [once, north] = at_first();
    let twice = entry("how", "count them twice");
    let south = entry("where", "at the south shore");
    let mut two = TwoSaves::of(&at_first(), &[once, south.clone()], &[twice.clone(), north]);
    let (here, there, second) = (&mut two.here, &mut two.there, two.second);
    let reader = member(here, "Reader");
    let bound = bind(reader.person.0, second);
    let bound = here.owner_answer(verbs::BIND, &bound, home());
    here.done_or_confirmed(bound, &verbs::BIND);
    here.exchange_with(there);
    let same = |v: &mut Vault| {
        let now = get(v, Some(&reader), second.definition, None);
        assert_eq!(now, get(v, Some(&two.theirs), second.definition, None));
        assert_eq!(
            now.fields.instructions,
            "count them twice\nat the south shore"
        );
        now
    };
    for v in [&mut *here, &mut *there] {
        assert_eq!(same(v).saved_by, two.theirs.person.0);
        assert_eq!(all_cuts(v, &reader, second).len(), 2);
    }
    // And where the newest version was taken by an erase: what stands under the label before it.
    let third = [twice, entry("where", "at the south shore, at dawn")];
    let third = entries(Some(second), heron_counter(), &third);
    let third = save(here, Some(&two.ours), &third).made;
    here.erase(&version_key(&third), home());
    let now = same(here);
    assert_eq!((now.made, now.newest), (second, 3));
}

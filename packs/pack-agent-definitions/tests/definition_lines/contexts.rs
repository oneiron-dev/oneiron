//! What a start changes of the view its child is given, as a definition keeps it: beside all it says of the agent, and
//! in versions of the same document.

use crate::calls::*;
use core_pack_api::base::register::Name;
use core_pack_api::definition::{ContextPatch, Cut, FieldValue, Sparse};
use core_pack_api::{CompiledBody, MadeOn};
use pack_agent_definitions::definition_forms::{Patch, ResolveAnswer, ResolveInput, SaveInput};
use pack_agent_definitions::forms::{Definition, ForkArgs, Saved, VersionRef};
use pack_agent_definitions::{body, state_key, verbs, version_key, words};
use proofs_host::{Vault, refused};

/// A change of the words of one block.
fn saying(text: &str) -> ContextPatch {
    let says = Sparse::default().saying("aim", FieldValue::Text(text.into()));
    ContextPatch {
        said: says.said,
        ..ContextPatch::default()
    }
}

/// A save of `context` over the version `on`.
fn keep(on: VersionRef, context: ContextPatch) -> SaveInput {
    SaveInput::Context {
        definition: on.definition,
        after: Some(on.version),
        context,
    }
}

/// The changes a start from `version` lays, those of one definition together, the root first.
fn kept_by(v: &mut Vault, version: VersionRef) -> Vec<Vec<ContextPatch>> {
    let read = ask(v, None, &ResolveInput::Inspect { version });
    let text = serde_json::to_string(&read).expect("plain data");
    let again: ResolveAnswer = serde_json::from_str(&text).expect("the form it was written in");
    assert_eq!(again, read);
    match read {
        ResolveAnswer::InContext(read) => {
            let kept = read.context.kept.into_iter();
            kept.map(|kept| kept.says).collect()
        }
        _ => Vec::new(),
    }
}

/// A save of a change leaves the fields as they are, and a save of the fields leaves the change. The next change takes
/// its place, and an empty one leaves none. What is made from the definition has it under its own, and a copy has them
/// all, in their order.
#[test]
fn a_saved_change_stays_until_the_next_and_goes_on_to_what_is_made_from_it() {
    let mut v = vault();
    let first = save(&mut v, None, &fields(None, heron_counter())).made;
    let (near, far) = (saying("look near"), saying("look far"));
    let with = save(&mut v, None, &keep(first, near.clone())).made;
    assert_eq!(kept_by(&mut v, with), [[near.clone()]]);
    let [before, after] =
        [first, with].map(|of| get(&mut v, None, of.definition, Some(of.version)));
    assert_eq!(after.fields, before.fields);
    let moved = Definition {
        description: "Counts birds at dawn".into(),
        ..heron_counter()
    };
    let moved = save(&mut v, None, &fields(Some(with), moved)).made;
    assert_eq!(kept_by(&mut v, moved), [[near.clone()]]);

    let on_it = Patch {
        base: Some(moved),
        ..Patch::default()
    };
    let made = save(&mut v, None, &partial(None, "Far", on_it)).made;
    assert_eq!(kept_by(&mut v, made), [[near.clone()]]);
    let made = save(&mut v, None, &keep(made, far.clone())).made;
    assert_eq!(kept_by(&mut v, made), [[near.clone()], [far.clone()]]);
    let copy = ForkArgs {
        from: made.definition,
        version: Some(made.version),
        name: "Copy".into(),
    };
    let copy: Saved = call(&mut v, None, verbs::FORK, &copy);
    assert_eq!(kept_by(&mut v, copy.made), [[near, far.clone()]]);

    let next = save(&mut v, None, &keep(moved, far.clone())).made;
    assert_eq!(kept_by(&mut v, next), [[far.clone()]]);
    let none = save(&mut v, None, &keep(next, ContextPatch::default())).made;
    assert!(kept_by(&mut v, none).is_empty());
    let late = v.owner_answer(verbs::SAVE, &keep(next, far), home());
    assert_eq!(refused(late).word, words::NOT_THE_NEWEST);
}

/// A change may name the version of a view it is made on. One that whoever saves it, or starts with it, is not shown is
/// refused, and nothing is saved.
#[test]
fn a_change_made_on_a_view_that_is_not_shown_is_refused() {
    let mut v = vault();
    let own = save(&mut v, None, &fields(None, heron_counter())).made;
    let context = ContextPatch {
        pin: Some(Cut::of_parts(&Name::new("board.turn"), &[b"nowhere"])),
        ..ContextPatch::default()
    };
    let started = ResolveInput::InContext {
        own,
        kind: "solo".into(),
        template: None,
        one_shot: None,
        context: Box::new(context.clone()),
    };
    let saved = v.owner_answer(verbs::SAVE, &keep(own, context), home());
    let started = v.owner_answer(verbs::RESOLVE, &started, home());
    for answer in [saved, started] {
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    assert_eq!(get(&mut v, None, own.definition, None).newest, own.version);
}

/// Whoever may read the version a change is saved over may ask for that save; one that names no version is made on none.
#[test]
fn a_save_of_a_change_is_made_on_the_version_it_names() {
    let on = VersionRef {
        definition: id("kept"),
        version: 3,
    };
    let made_on = |after| {
        let save = SaveInput::Context {
            definition: on.definition,
            after,
            context: saying("look near"),
        };
        let args = postcard::to_allocvec(&save).expect("plain data");
        body().made_on(&verbs::SAVE, &args)
    };
    let rows = vec![state_key(&on.definition), version_key(&on)];
    let read = verbs::GET;
    assert_eq!(made_on(Some(3)), Some(MadeOn { read, rows }));
    assert_eq!(made_on(None), None);
}

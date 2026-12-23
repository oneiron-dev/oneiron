//! What a start changes of the view its child is given, as a definition keeps it: beside all it says of the agent, and
//! in versions of the same document.

use crate::calls::*;
use core_grant::{Holder, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::definition::{
    BlockId, ContextPatch, Cut, Edit, FieldValue, Layer, Origin, SaidAt, Sparse,
};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, CompiledBody, MadeOn};
use pack_agent_definitions::definition_forms::{Patch, ResolveAnswer, ResolveInput, SaveInput};
use pack_agent_definitions::forms::{BindArgs, Definition, ForkArgs, Saved, VersionRef};
use pack_agent_definitions::{body, declaration, state_key, verbs, version_key, words};
use pack_context_board::forms::{
    BuildArgs, BuildCall, FrameAnswer, LayoutCall, LayoutEdits, LayoutStaged, Part, Select,
    ViewAsked, ViewEdits,
};
use pack_context_board::verbs as board;
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, Vault, decode, refused};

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

/// The version that `who` makes of the view of a turn by an edit of it.
fn own_view(v: &mut Vault, who: Who<'_>) -> Cut {
    let fold = Edit::Set {
        block: BlockId::from("worlds"),
        value: FieldValue::Folded(true),
    };
    let view = ViewEdits {
        select: Select::Turn,
        edits: vec![fold],
    };
    let edits = LayoutCall {
        plain: LayoutEdits { edits: Vec::new() },
        view: Some(view),
    };
    let _: LayoutStaged = call(v, who, board::LAYOUT_SET, &edits);
    let plain = BuildArgs {
        run: world(),
        step: world(),
        turn: None,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: None,
    };
    let view = ViewAsked {
        explain: true,
        opened: Some(Moment(u64::MAX)),
        ..ViewAsked::default()
    };
    let look = BuildCall {
        plain,
        view: Some(view),
    };
    let seen: FrameAnswer = call(v, who, board::FRAME_PEEK, &look);
    let why = seen.view.and_then(|view| view.derivation);
    let blocks = why.expect("asked why").blocks.into_iter();
    let mut reasons = blocks.flat_map(|block| block.planned.reasons.into_values());
    let own = reasons.find_map(|reason| match reason.from {
        Origin::Said(SaidAt {
            layer: Layer::Agent,
            cut,
            ..
        }) => cut,
        _ => None,
    });
    own.expect("a view of their own")
}

/// How many kept changes a start of `who` lays, where the pack that opens it asks `question`; else the word that
/// refuses it.
fn laid(v: &mut Vault, who: Who<'_>, question: &ResolveInput) -> Result<usize, String> {
    let args = postcard::to_allocvec(question).expect("plain data");
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    let asks = (verbs::RESOLVE, frame.encode());
    let told: Called = call(v, who, calling_pack::CALL, &asks);
    let Some(answer) = told.done else {
        return Err(told.refused.expect("a word"));
    };
    match decode(&answer) {
        ResolveAnswer::Resolved(Some(_)) => Ok(0),
        ResolveAnswer::InContext(read) => Ok(read.context.kept.len()),
        other => panic!("{question:?} resolves: {other:?}"),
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

/// What a definition keeps is laid for a start that picks it: by its name, as the base of a change, or by its id. An
/// agent made from it that starts another as it is itself picks none. So where the view that a kept change was made on
/// is erased, a start that picks it is refused, unless its call names a view that is shown, and one that picks none is
/// not.
#[test]
fn a_kept_change_holds_to_its_view_only_the_starts_that_pick_it() {
    let (relay, relay_body) = calling_pack::calling_any([verbs::GET, powers::READ]);
    let board = pack_context_board::declaration();
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(board.clone(), pack_context_board::body())
        .with_pack(relay.clone(), relay_body);
    let mut v = installed(build, &[declaration(), board, relay]);
    let agent = member(&mut v, "Counter");
    let holder = Holder::person(agent.person);
    v.give(holder, None, &[calling_pack::CALL], Reach::At(home()));

    let on = |view: &Cut| ContextPatch {
        pin: Some(view.clone()),
        ..ContextPatch::default()
    };
    let gone = own_view(&mut v, None);
    let first = save(&mut v, None, &fields(None, heron_counter())).made;
    let own = save(&mut v, None, &keep(first, on(&gone))).made;
    let bind = BindArgs {
        agent: agent.person.0,
        definition: own.definition,
        version: own.version,
    };
    let bind = v.owner_answer(verbs::BIND, &bind, home());
    v.done_or_confirmed(bind, &verbs::BIND);
    let _ = v.erase(&RowKey::by_id(TABLE_ENTITY, gone.line.entity.0), home());
    let [its, the_owners] = [Some(&agent), None].map(|who| own_view(&mut v, who));

    let named = Some(heron_counter().name);
    let changed = |base| {
        Some(Patch {
            base,
            connectors: Some(Vec::new()),
            ..Patch::default()
        })
    };
    let starts = [
        (Some(&agent), &its, None, None, false),
        (Some(&agent), &its, None, changed(None), false),
        (Some(&agent), &its, named, None, true),
        (Some(&agent), &its, None, changed(Some(own)), true),
        (None, &the_owners, None, None, true),
    ];
    for (who, shown, template, one_shot, picks) in starts {
        let plain = ResolveInput::Select {
            own,
            kind: "solo".into(),
            template: template.clone(),
            one_shot: one_shot.clone(),
        };
        let on_a_view = ResolveInput::InContext {
            own,
            kind: "solo".into(),
            template,
            one_shot,
            context: Box::new(on(shown)),
        };
        let expected = if picks {
            Err(words::INPUT_UNREADABLE.as_str().to_owned())
        } else {
            Ok(0)
        };
        assert_eq!(laid(&mut v, who, &plain), expected, "{plain:?}");
        assert_eq!(laid(&mut v, who, &on_a_view), Ok(usize::from(picks)));
    }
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

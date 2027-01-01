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
use pack_agent_definitions::definition_forms::{Patch, ResolveAnswer, ResolveInput, SaveInput};
use pack_agent_definitions::forms::{Definition, ForkArgs, Saved, VersionRef};
use pack_agent_definitions::{body, declaration, verbs, words};
use pack_context_board::forms::{
    BuildArgs, BuildCall, FrameAnswer, LayoutCall, LayoutEdits, LayoutStaged, Part, Select,
    ViewAsked, ViewEdits,
};
use pack_context_board::verbs as board;
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, Vault, decode, refused};

pub(crate) fn saying(text: &str) -> ContextPatch {
    let says = Sparse::default().saying("aim", FieldValue::Text(text.into()));
    ContextPatch {
        said: says.said,
        ..ContextPatch::default()
    }
}

fn keep(on: VersionRef, context: ContextPatch) -> SaveInput {
    SaveInput::Context {
        definition: on.definition,
        after: Some(on.version),
        context,
    }
}

fn kept_by(v: &mut Vault, version: VersionRef) -> Vec<Vec<ContextPatch>> {
    let read = ask(v, None, &ResolveInput::Inspect { version });
    let text = serde_json::to_string(&read).expect("plain data");
    let again: ResolveAnswer = serde_json::from_str(&text).expect("the form it was written in");
    assert_eq!(again, read);
    match read {
        ResolveAnswer::InContext(read) => read.context.kept.into_iter().map(|k| k.says).collect(),
        ResolveAnswer::Resolved(Some(_)) => Vec::new(),
        other => panic!("{version:?} did not resolve: {other:?}"),
    }
}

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

fn laid(v: &mut Vault, who: Who<'_>, question: &ResolveInput) -> Result<usize, String> {
    let frame = proofs_host::openings::plain(question);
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

#[test]
fn a_kept_change_holds_to_its_view_only_the_starts_that_pick_it() {
    let (relay, relay_body) = calling_pack::calling_any([verbs::GET, powers::READ]);
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(relay, relay_body);
    let mut v = installed(build);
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
    let bind = bind(agent.person.0, own);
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

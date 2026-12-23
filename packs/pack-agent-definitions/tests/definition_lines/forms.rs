//! The forms on the wire: each old one as it was, to the byte, and beside it the new ones, told from it and from each
//! other by their first byte; as text, one object with no tag.

use crate::calls::*;
use core_pack_api::definition::{Block, BlockKind, DefinitionDecl, FieldValue};
use core_pack_api::layout::DocumentLayout;
use core_pack_api::{CompiledBody, FormNames, MadeOn};
use pack_agent_definitions::definition_forms::{
    ListInput, Patch, ResolveAnswer, ResolveInput, Resolved, SaveInput,
};
use pack_agent_definitions::forms::{
    DefinitionWithEntries, ForkArgs, ListArgs, SaveArgs, SwitchArgs, VersionRef,
};
use pack_agent_definitions::rules::tree::Edit;
use pack_agent_definitions::{body, declaration, forms, kinds, state_key, verbs, version_key};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::fmt::Debug;

fn bytes<T: Serialize>(of: &T) -> Vec<u8> {
    postcard::to_allocvec(of).expect("plain data")
}

/// `form` has these bytes, and comes back from them and from its text.
fn is_written<T: Serialize + DeserializeOwned + PartialEq + Debug>(form: &T, as_bytes: &[u8]) {
    assert_eq!(bytes(form), as_bytes, "{form:?}");
    assert_eq!(postcard::from_bytes::<T>(as_bytes).as_ref(), Ok(form));
    let text = serde_json::to_string(form).expect("it is said as text");
    let read = serde_json::from_str::<T>(&text);
    assert_eq!(&read.expect("its own text"), form, "{text}");
}

fn third() -> VersionRef {
    VersionRef {
        definition: id("a definition"),
        version: 3,
    }
}

/// A change of every sort, and an empty list that is not the base's.
fn change() -> Patch {
    Patch {
        base: Some(third()),
        pin: true,
        edits: vec![
            Edit::Replace("how".into(), "twice".into()),
            Edit::Drop("where".into()),
            Edit::Add(entry("last", "rest")),
        ],
        models: Some(Vec::new()),
        connectors: None,
        verbs: Some(vec![verbs::GET]),
        places: Some(vec![home()]),
    }
}

#[test]
fn an_old_save_and_list_keep_their_bytes_and_a_new_one_is_told_by_its_first() {
    for before in [None, Some(third())] {
        let (definition, after) = (
            before.map(|made| made.definition),
            before.map(|made| made.version),
        );
        let now = fields(before, heron_counter());
        let old = SaveArgs {
            definition,
            after,
            fields: heron_counter(),
        };
        is_written(&now, &bytes(&old));
        let old = SaveArgs {
            definition,
            after,
            fields: DefinitionWithEntries::from(heron_counter()),
        };
        let text = serde_json::to_value(&now).unwrap();
        assert_eq!(text, serde_json::to_value(&old).unwrap());
    }
    let (definition, after) = (Some(third().definition), Some(3u32));
    let edits = (
        3u8,
        (0u8, "how", "twice"),
        (1u8, "where"),
        (2u8, "last", None::<&str>, "last", Vec::<&str>::new()),
        Some("rest"),
    );
    let template = (
        Some((id("a definition"), 3u32)),
        (true, edits),
        (Some(Vec::<&str>::new()), None::<Vec<&str>>),
        (Some(vec!["agentdef.get"]), Some(vec![home()])),
    );
    let fork = partial(Some(third()), "Counter", change());
    let written = bytes(&(2u8, definition, after, "Counter", template));
    is_written(&fork, &written);
    let kept = SaveInput::Promote {
        name: "Counter".into(),
        from_child: id("a run"),
    };
    is_written(&kept, &bytes(&(3u8, "Counter", id("a run"))));
    let listed = vec![entry("how", "once"), entry("where", "north")];
    let of_entries = (4u8, definition, after, heron_counter(), &listed);
    let blocks = vec![
        Block::new_zone("around"),
        Block::new("how", BlockKind::Text)
            .within("around")
            .with(FieldValue::Text("once".into())),
    ];
    let of_blocks = (5u8, definition, after, heron_counter(), &blocks);
    let in_blocks = |fields| SaveInput::Blocks {
        definition,
        after,
        fields,
        blocks: blocks.clone(),
    };
    let ids_alone = DefinitionWithEntries::from(heron_counter());
    is_written(
        &entries(Some(third()), ids_alone.clone(), &listed),
        &bytes(&of_entries),
    );
    is_written(&in_blocks(ids_alone), &bytes(&of_blocks));
    // What the models are called is one field behind the last byte, as it is behind an old save's.
    let named = calling(heron_counter(), &["plan", "count"]);
    let labels = named.labels().to_vec();
    is_written(
        &entries(Some(third()), named.clone(), &listed),
        &bytes(&(of_entries, &labels)),
    );
    is_written(&in_blocks(named), &bytes(&(of_blocks, &labels)));

    for words in [None, Some("heron".to_owned())] {
        let args = ListArgs {
            words: words.clone(),
            with_retired: true,
        };
        for usable in [false, true] {
            let written = match usable {
                false => bytes(&args),
                true => bytes(&(2u8, &words, true, true)),
            };
            let args = args.clone();
            is_written(&ListInput { args, usable }, &written);
        }
    }
}

/// What is left out as text is the caller's own version, followed, and what that says; an object that says two of the
/// forms, or half of one, is none.
#[test]
fn a_save_as_text_is_one_object_and_says_one_form() {
    let text = json!({
        "name": "Counter",
        "template": { "edits": [{ "Replace": ["how", "twice"] }], "models": [] },
    });
    let said = Patch {
        edits: vec![Edit::Replace("how".into(), "twice".into())],
        models: Some(Vec::new()),
        ..Patch::default()
    };
    let read: SaveInput = serde_json::from_value(text).unwrap();
    assert_eq!(read, partial(None, "Counter", said));
    let run = id("a run");
    let no_form = [
        json!({ "name": "Counter" }),
        json!({ "name": "Counter", "template": {}, "from_child": run }),
        json!({ "name": "Counter", "from_child": run, "after": 3 }),
        json!({ "fields": heron_counter(), "entries": [], "blocks": [] }),
        json!({ "name": "Counter", "template": { "note": "unknown" } }),
    ];
    for text in no_form {
        let read = serde_json::from_value::<SaveInput>(text.clone());
        assert!(read.is_err(), "{text}");
    }
}

/// Whoever may read what a call was made on may ask for it. That is each version it names, and a definition whose newest
/// one it follows. A first save, the promotion of a run, a save that names no version it was made after, one that does
/// not read to its end and every other verb are made on nothing.
#[test]
fn a_call_is_made_on_the_versions_it_names_and_a_first_save_on_none() {
    let body = body();
    let made_on = |rows: Vec<_>| {
        let read = verbs::GET;
        Some(MadeOn { read, rows })
    };
    let on = |made: VersionRef| vec![state_key(&made.definition), version_key(&made)];
    let base = VersionRef {
        definition: id("a base"),
        version: 2,
    };
    let of_the_base = Patch {
        base: Some(base),
        ..Patch::default()
    };
    let listed = [entry("how", "once")];
    let later = fields(Some(third()), heron_counter());
    let unread = SaveInput::Fields(SaveArgs {
        definition: Some(third().definition),
        after: None,
        fields: heron_counter().into(),
    });
    let promoted = SaveInput::Promote {
        name: "Counter".into(),
        from_child: id("a run"),
    };
    let both = [on(base), on(third())].concat();
    let saves = [
        (later.clone(), made_on(on(third()))),
        (
            entries(Some(third()), heron_counter(), &listed),
            made_on(on(third())),
        ),
        (
            partial(None, "Counter", of_the_base.clone()),
            made_on(on(base)),
        ),
        (
            partial(Some(third()), "Counter", of_the_base),
            made_on(both),
        ),
        (fields(None, heron_counter()), None),
        (partial(None, "Counter", Patch::default()), None),
        (unread, None),
        (promoted, None),
    ];
    for (save, on) in saves {
        assert_eq!(body.made_on(&verbs::SAVE, &bytes(&save)), on, "{save:?}");
    }
    let cut_short = bytes(&later);
    let cut_short = &cut_short[..cut_short.len() - 1];
    assert_eq!(body.made_on(&verbs::SAVE, cut_short), None);

    let from = third().definition;
    let fork = |version| {
        let name = "Copy".to_owned();
        bytes(&ForkArgs {
            from,
            version,
            name,
        })
    };
    let named = body.made_on(&verbs::FORK, &fork(Some(3)));
    assert_eq!(named, made_on(on(third())));
    let newest = body.made_on(&verbs::FORK, &fork(None));
    assert_eq!(newest, made_on(vec![state_key(&from)]));
    let switch = bytes(&SwitchArgs { definition: from });
    assert_eq!(body.made_on(&verbs::SET_OFF, &switch), None);
}

/// `agentdef.resolve` as those who ask it hold it: the questions of a launch, in their order, before every later one,
/// and the answer to them with nothing around it.
#[test]
fn a_launch_asks_and_is_answered_in_the_bytes_it_was_published_with() {
    let (own, child) = (third(), id("a run"));
    let select = ResolveInput::Select {
        own,
        kind: "solo".into(),
        template: Some("Counter".into()),
        one_shot: Some(change()),
    };
    let written = bytes(&(0u8, own, "solo", Some("Counter"), Some(change())));
    is_written(&select, &written);
    is_written(&ResolveInput::Run { child }, &bytes(&(1u8, child)));
    is_written(&ResolveInput::Inspect { version: own }, &bytes(&(2u8, own)));
    let resolved = Resolved {
        kind: "solo".into(),
        chain: vec![own],
        fields: heron_counter(),
        entries: vec![entry("how", "once")],
        delta: Some(change()),
        from_child: Some(child),
    };
    let fields = (&resolved.fields, &resolved.entries);
    let written = bytes(&Some((
        "solo",
        vec![own],
        fields,
        Some(change()),
        Some(child),
    )));
    let answer = ResolveAnswer::Resolved(Some(resolved.clone()));
    is_written(&answer, &written);
    is_written(&ResolveAnswer::Resolved(None), &bytes(&None::<Resolved>));
    is_written(&ResolveAnswer::Cuts(Vec::new()), &[2, 0]);
    let blocks = vec![Block::new_zone("around")];
    let written = bytes(&(3u8, &blocks));
    is_written(&ResolveAnswer::Blocks(blocks), &written);
}

/// Each form the declaration names is walked once with its type. A definition is kept as one document, a tree in which
/// blocks of all four kinds are read; and every verb the pack had is there beside the new read.
#[test]
fn the_declaration_has_its_forms_its_document_and_every_verb_it_had() {
    let declared = declaration();
    let mut walked = FormNames::default();
    forms(&mut walked);
    walked.against(&declared).unwrap();
    let document = declared.kinds.iter().find(|k| k.name == kinds::DOCUMENT);
    let layout = document.and_then(|kind| kind.document_layout);
    assert_eq!(layout, Some(DocumentLayout::Tree));
    let all = [
        BlockKind::Program,
        BlockKind::Query,
        BlockKind::Reference,
        BlockKind::Text,
    ];
    let of_all = DefinitionDecl::new(kinds::DOCUMENT, &all);
    assert_eq!(declared.definitions, [of_all]);
    let mut had = vec![
        verbs::SAVE,
        verbs::FORK,
        verbs::SET_OFF,
        verbs::SET_ON,
        verbs::RETIRE,
        verbs::ADMIT,
        verbs::BIND,
        verbs::GET,
        verbs::LIST,
        verbs::MADE_FROM,
        verbs::SEAT_OF,
        verbs::TAKE_FETCHED,
    ];
    let mut verbs_now = declared.verbs;
    let resolve = verbs_now
        .iter()
        .position(|verb| verb.name == verbs::RESOLVE);
    let resolve = verbs_now.remove(resolve.expect("the new read"));
    assert_eq!(resolve.power, verbs::GET);
    let mut now: Vec<_> = verbs_now.into_iter().map(|verb| verb.name).collect();
    now.sort();
    had.sort();
    assert_eq!(now, had);
}

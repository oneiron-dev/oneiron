//! Rendered reads and click resolution through the Gate.

use crate::live_filler;
use crate::set_up::{
    bound, facet, file, home, note, notes_read, propose, propose_answer, render_slot,
    render_version, section, text, tree, vault, words,
};
use core_gate::core_body::part_a::memory::{SeenRow, TableSelection};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{
    Action, ActionArgs, ActionDecl, LensFile, Proposed, ReadDecl, ReadRole, RenderWhat, Rendered,
    SlotsArgs,
};
use pack_lens::verbs;
use pack_lens::wire::atom::{LensAtom, LensNode};
use pack_lens::wire::self_ui::{ButtonControl, SelfUiAction, SelfUiControl};
use pack_lens::wire::wire_ids::{LensAtomId, SelfUiActionId, SelfUiControlId};
use proofs_host::models::encode;
use proofs_host::{Vault, decode, done, refused};
use proofs_test_client::forms::{ArchiveArgs, ListArgs, NoteSeen};

/// The rows one read of a rendering answered its viewer.
fn rows_of(rendered: &Rendered, handle: &str) -> Vec<RowKey> {
    let read = rendered.reads.iter().find(|read| read.handle == handle).expect("the read is answered by its handle");
    decode::<Vec<SeenRow>>(read.output.as_ref().unwrap_or_else(|| panic!("the viewer was answered: {:?}", read.refused))).into_iter().map(|seen| seen.key).collect()
}

// Both reads use Memory's read power. The host must still scope each to the viewer.
#[test]
fn one_lens_over_two_read_verbs_rendered_for_two_viewers_shows_each_only_their_own_rows_the_counts_differ_and_no_row_id_comes_from_the_tree() {
    let mut vault = vault();
    let at_home = [note(&mut vault, None, home(), "seeds for the tomatoes"), note(&mut vault, None, home(), "a letter to the bank")];
    let in_facet = note(&mut vault, None, facet(), "the plan of the garden");
    let by_place = ReadDecl {
        handle: "records".into(),
        role: ReadRole::EntitySet,
        verb: Name::new("memory.read_by_place"),
        args: encode(&TableSelection { table: TABLE_RECORD, limit: 0 }),
        place_in_frame: true,
    };
    let rows = vec![
        bound(words("kind", "by kind"), "notes"),
        bound(words("place", "by place"), "records"),
    ];
    let layout = tree(section("root", "Notes", rows));
    let lens = file("ledger", layout, vec![notes_read("notes", 0), by_place], vec![]);
    let version = propose(&mut vault, facet(), &lens).version;
    let ben = vault.let_in("Ben", Some(facet()));

    let for_owner: Rendered = vault.owner(verbs::RENDER, &render_version(version), home());
    let for_ben: Rendered = vault.done_by(Some(ben.key),verbs::RENDER,&render_version(version),facet());
    for handle in ["notes", "records"] {
        let (owner, his) = (rows_of(&for_owner, handle), rows_of(&for_ben, handle));
        assert_eq!(owner.len(), 3, "{handle}: {owner:?}");
        assert!(at_home.iter().chain([&in_facet]).all(|key| owner.contains(key)));
        assert_eq!(his, [in_facet.clone()], "{handle}: Ben is answered the facet's note alone");
    }
    assert_eq!((for_owner.withheld, for_ben.withheld), (0, 0));
    for key in at_home.iter().chain([&in_facet]) {
        let id = core_pack_api::base::hex::encode(&key.key);
        for drawn in [&lens.tree, &for_owner.render, &for_ben.render] {
            assert!(!drawn.to_lowercase().contains(&id), "a tree holds no row id");
        }
    }
    assert_eq!(for_owner.fingerprint, for_ben.fingerprint, "one lens, one fingerprint");
    assert_eq!(refused(vault.call_as(&ben.key, verbs::RENDER, &render_version(version), home())).word, core_grant::words::MISSING_POWER);
}

fn button(element: &str, label: &str, command: &str) -> LensNode {
    let control = ButtonControl {
        id: SelfUiControlId::new(format!("{element}-control")).unwrap(),
        label: text(label),
        action: SelfUiAction {
            command: SelfUiActionId::new(command).unwrap(),
            args: vec![],
        },
    };
    LensNode::with_fallback_text(
        LensAtomId::new(element).unwrap(),
        LensAtom::SelfUi(SelfUiControl::Button(control)),
        text(label),
    )
}

fn ledger(verb: Name, input: Vec<u8>) -> LensFile {
    let button = button("archive", "Archive", "archive_note");
    let action = ActionDecl {
        command: "archive_note".into(),
        verb,
        input,
    };
    file(
        "ledger",
        tree(section("root", "Notes", vec![button])),
        vec![],
        vec![action],
    )
}

fn click(what: RenderWhat, element: &str, saw: Id) -> ActionArgs {
    let event = serde_json::json!({
        "cardId": "ledger", "elementId": element, "actionId": "archive_note", "occurredAt": 0
    });
    ActionArgs {
        what,
        event: event.to_string(),
        saw,
    }
}

#[test]
fn lens_action_resolve_answers_one_verb_call_for_a_button_and_a_clicker_whose_grant_lacks_that_verb_is_refused_by_the_gate_although_the_card_showed_the_button() {
    let mut vault = vault();
    let row = note(&mut vault, None, home(), "a note to archive");
    let note_id = Id::from_stored(&row.key).expect("a record's key is its stored id");
    let lens = ledger(proofs_test_client::verbs::ARCHIVE,encode(&ArchiveArgs{note:note_id}));
    let version = propose(&mut vault, home(), &lens).version;
    // Carla may draw the lens and resolve its actions; her Grant lacks the notes pack's archive.
    let carla = vault.let_in("Carla", None);
    vault.give(Holder::person(carla.person), None, &[verbs::RENDER, verbs::ACTION_RESOLVE, core_pack_api::decls::grant::powers::READ, proofs_test_client::verbs::LIST], Reach::At(home()));

    // The card shows her the button.
    let drawn: Rendered = vault.done_by(Some(carla.key),verbs::RENDER,&render_version(version),home());
    let render: serde_json::Value = serde_json::from_str(&drawn.render).expect("a render is JSON");
    assert_eq!(render["actions"][0]["actionId"], "archive_note", "the render declares the button's action: {}", drawn.render);
    // What it means: ONE verb call, with the input the file bound; nothing was executed.
    let resolve = click(RenderWhat::Version(version),"archive",drawn.fingerprint);
    let action: Action = vault.done_by(Some(carla.key),verbs::ACTION_RESOLVE,&resolve,home());
    assert_eq!((action.verb.clone(), action.input.clone()), (proofs_test_client::verbs::ARCHIVE, encode(&ArchiveArgs { note: note_id })));
    let listed = |vault: &mut Vault| -> Vec<NoteSeen> { vault.owner(proofs_test_client::verbs::LIST, &ListArgs::default(), home()) };
    assert_eq!(listed(&mut vault).len(), 1, "resolving archived nothing");
    let frame = || ActInput { args: action.input.clone(), ..ActInput::default() };
    assert_eq!(refused(vault.call(Some(carla.key), action.verb.clone(), frame(), home())).word, core_grant::words::MISSING_POWER);
    assert_eq!(listed(&mut vault).len(), 1, "her refused call archived nothing");
    done(vault.call(None, action.verb.clone(), frame(), home()), &action.verb);
    assert!(listed(&mut vault).is_empty(), "the Owner's own call archived the note");
    let stray = click(RenderWhat::Version(version),"root",drawn.fingerprint);
    assert_eq!(refused(vault.owner_answer(verbs::ACTION_RESOLVE, &stray, home())).word, pack_lens::words::NO_SUCH);
}

#[test]
fn a_click_on_a_drawing_that_is_no_longer_the_live_one_is_refused_and_never_resolves_to_the_new_versions_verb() {
    let mut vault = live_filler::vault();
    let old = ledger(Name::new("notes.archive"),vec![]);
    let slot = old.slot.clone();
    let (first,receipt) = done(propose_answer(&mut vault,None,home(),&old),&verbs::PROPOSE);
    let first: Proposed = decode(&first);
    assert_eq!(receipt.word, Some(pack_lens::words::PROPOSED), "a done proposal's receipt ends in the pack's word");
    let second = propose(&mut vault, home(), &ledger(Name::new("notes.erase"),vec![]));
    assert_ne!(first.fingerprint, second.fingerprint, "another verb behind the button is not a change of layout alone");
    let _: () = vault.owner(live_filler::CHOOSE, &(slot.clone(), first.version), home());
    let draw = render_slot(slot.clone());
    let saw: Rendered = vault.owner(verbs::RENDER, &draw, home());
    assert_eq!((saw.version, saw.fingerprint), (Some(first.version), first.fingerprint));
    let event = |saw| click(draw.what.clone(),"archive",saw);
    let action: Action = vault.owner(verbs::ACTION_RESOLVE, &event(saw.fingerprint), home());
    assert_eq!(action.verb, Name::new("notes.archive"));
    let _: () = vault.owner(live_filler::CHOOSE, &(slot.clone(), second.version), home());
    assert_eq!(refused(vault.owner_answer(verbs::ACTION_RESOLVE, &event(saw.fingerprint), home())).word, pack_lens::words::STALE_REF);
    let again: Rendered = vault.owner(verbs::RENDER, &draw, home());
    let action: Action = vault.owner(verbs::ACTION_RESOLVE, &event(again.fingerprint), home());
    assert_eq!(action.verb, Name::new("notes.erase"));
}

#[test]
fn rendered_lowered_counts_coupled_actions_lowered_with_rejected_result_set() {
    use pack_lens::wire::atom::{GeneratedUiResultSetAtom, GeneratedUiResultSetSelectAll};
    use pack_lens::wire::generated_ui::*;
    use pack_lens::wire::wire_ids::LensRenderId;
    let set = GeneratedUiResultSetAtom {
        rows: Vec::new(),
        select_all: GeneratedUiResultSetSelectAll::Disabled {},
        action_bar: vec![SelfUiActionId::new("list_views").unwrap()],
    };
    let mut root = LensNode::new(LensAtomId::new("views").unwrap(), LensAtom::ResultSet(set));
    root.children
        .push(button("button", "List views", "list_views"));
    let button = &root.children[0];
    let action = button.atom.action().unwrap().clone();
    let tool = GeneratedUiActionDeclaration {
        element_id: button.id.clone(),
        action_id: action.command.clone(),
        tier: GeneratedUiActionTier::DeterministicTool,
        action,
    };
    let local = GeneratedUiActionDeclaration {
        tier: GeneratedUiActionTier::Local,
        ..tool.clone()
    };
    let card = |actions| {
        GeneratedUiCard::interactive(
            LensRenderId::new("views").unwrap(),
            GeneratedLens::new(root.clone()).unwrap(),
            actions,
            Default::default(),
        )
    };
    card(vec![tool.clone()]).unwrap();
    for (actions, why) in [
        (
            vec![],
            "result set action bar must reference a declared card action",
        ),
        (
            vec![tool.clone(), tool],
            "generated-ui action ids must be declared exactly once",
        ),
        (
            vec![local],
            "result set action bar must reference deterministic-tool actions",
        ),
    ] {
        assert_eq!(card(actions).unwrap_err().to_string(), why);
    }

    let list = ActionDecl {
        command: "list_views".into(),
        verb: verbs::SLOTS,
        input: encode(&SlotsArgs::default()),
    };
    let mut vault = vault();
    let proposal = file("views", tree(root), vec![], vec![list]);
    let mut args = render_version(propose(&mut vault, home(), &proposal).version);
    let mut surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
    surface.max_catalog_version = 2;
    assert!(surface.supports(GeneratedUiPrimitive::SelfUi));
    assert!(!surface.supports(GeneratedUiPrimitive::ResultSet));
    args.surface = serde_json::to_string(&surface).unwrap();
    let drawn: Rendered = vault.owner(verbs::RENDER, &args, home());
    assert_eq!(drawn.lowered, 2);
    let wire: serde_json::Value = serde_json::from_str(&drawn.render).unwrap();
    assert_eq!(wire["actions"], serde_json::json!([]));
}

#[test]
fn fix_11257_a_long_literal_is_framed_at_the_bound_in_force_and_never_refused_for_its_length() {
    use core_pack_api::decls::setting::Value;
    use pack_lens::wire::atom::LensTextSpan;
    use pack_lens::wire::generated_ui::{GeneratedUiDecoded, GeneratedUiRender};
    let mut v = vault();
    let long = "word ".repeat(10_000);
    let root = section("root", "words", vec![words("leaf", "x")]);
    let encoded = tree(root).replace(r#""value":"x""#, &format!(r#""value":"{long}""#));
    let source = file("literal", encoded, vec![], vec![]);
    for text_max in [64, 4096, 16384, 100000] {
        v.put_setting(pack_lens::keys::TEXT_MAX, Value::Int(text_max as i64));
        let version = propose(&mut v, home(), &source).version;
        let view: Rendered = v.owner(verbs::RENDER, &render_version(version), home());
        let GeneratedUiDecoded::Supported(draw) =
            GeneratedUiRender::decode_json(&view.render).unwrap()
        else {
            panic!("unexpected fallback")
        };
        let LensAtom::TextBlock(block) = &draw.nodes[1].atom else {
            panic!("lost text")
        };
        let mut carried = String::new();
        for span in &block.spans {
            let LensTextSpan::Literal(words) = span else {
                panic!("lost literal")
            };
            assert!(words.as_str().len() <= text_max);
            carried.push_str(words.as_str());
        }
        assert_eq!(carried, long);
        assert!(block.spans.len() >= long.len() / text_max.min(16384));
    }
}

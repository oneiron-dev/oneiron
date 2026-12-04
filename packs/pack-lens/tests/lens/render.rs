//! The drawing of a lens through the base host: sentences 1, 2 and 5 of the gate.

use crate::live_filler;
use crate::set_up::{bound, encoded, facet, file, home, note, notes_read, propose, section, text, tree, vault, words};
use core_gate::core_body::part_a::memory::{SeenRow, TableSelection};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{Action, ActionArgs, ActionDecl, LensFile, ReadDecl, ReadRole, RenderArgs, RenderSource, RenderWhat, Rendered, Slot};
use pack_lens::wire::atom::{LensAtom, LensNode};
use pack_lens::wire::self_ui::{ButtonControl, SelfUiAction, SelfUiControl};
use pack_lens::wire::wire_ids::{LensAtomId, SelfUiActionId, SelfUiControlId};
use pack_lens::{builtin, keys, verbs};
use proofs_test_client::forms::{ArchiveArgs, ListArgs, NoteSeen};
use proofs_host::{Build, Vault, decode, done, refused};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The rows one read of a rendering answered its viewer.
fn rows_of(rendered: &Rendered, handle: &str) -> Vec<RowKey> {
    let read = rendered.reads.iter().find(|read| read.handle == handle).expect("the read is answered by its handle");
    decode::<Vec<SeenRow>>(read.output.as_ref().unwrap_or_else(|| panic!("the viewer was answered: {:?}", read.refused))).into_iter().map(|seen| seen.key).collect()
}

fn render_version(version: core_pack_api::base::fingerprint::Id) -> RenderArgs {
    RenderArgs { what: RenderWhat::Version(version), surface: String::new() }
}

/// NOT PASSED as the gate words it (requests LENS-N1, LENS-N2): the lens here is PROPOSED, not built in, and both
/// reads are the core's own under Memory's read power. What this proves: the rows of a rendering come from the reads,
/// called as each viewer.
#[test]
fn one_lens_over_two_read_verbs_rendered_for_two_viewers_shows_each_only_their_own_rows_the_counts_differ_and_no_row_id_comes_from_the_tree() {
    let mut vault = vault();
    let at_home = [note(&mut vault, None, home(), "seeds for the tomatoes"), note(&mut vault, None, home(), "a letter to the bank")];
    let in_facet = note(&mut vault, None, facet(), "the plan of the garden");
    let by_place = ReadDecl { handle: "records".into(), role: ReadRole::EntitySet, verb: Name::new("memory.read_by_place"), args: encoded(&TableSelection { table: TABLE_RECORD, limit: 0 }), place_in_frame: true };
    let lens = file("ledger", tree(section("root", "Notes", vec![bound(words("kind", "by kind"), "notes"), bound(words("place", "by place"), "records")])), vec![notes_read("notes", 0), by_place], Vec::new());
    let version = propose(&mut vault, facet(), &lens).version;
    let ben = vault.let_in("Ben", Some(facet()));

    let for_owner: Rendered = vault.owner(verbs::RENDER, &render_version(version), home());
    let for_ben: Rendered = decode(&done(vault.call_as(&ben.key, verbs::RENDER, &render_version(version), facet()), &verbs::RENDER).0);
    // The Owner at the world sees the three notes by both reads; Ben in the facet sees its one note.
    for handle in ["notes", "records"] {
        let (owner, his) = (rows_of(&for_owner, handle), rows_of(&for_ben, handle));
        assert_eq!(owner.len(), 3, "{handle}: {owner:?}");
        assert!(at_home.iter().chain([&in_facet]).all(|key| owner.contains(key)));
        assert_eq!(his, [in_facet.clone()], "{handle}: Ben is answered the facet's note alone");
    }
    assert_eq!((for_owner.withheld, for_ben.withheld), (0, 0));
    // No row id comes from the tree: neither the file's tree nor what is drawn holds a note's id; the reads do.
    for key in at_home.iter().chain([&in_facet]) {
        let id = hex(&key.key);
        for drawn in [&lens.tree, &for_owner.render, &for_ben.render] {
            assert!(!drawn.to_lowercase().contains(&id), "a tree holds no row id");
        }
    }
    assert_eq!(for_owner.fingerprint, for_ben.fingerprint, "one lens, one fingerprint");
    // Outside his facet Ben holds no power: the Gate refuses him before this pack runs.
    assert_eq!(refused(vault.call_as(&ben.key, verbs::RENDER, &render_version(version), home())).word, core_grant::words::MISSING_POWER);
}

#[test]
fn lens_action_resolve_answers_one_verb_call_for_a_button_and_a_clicker_whose_grant_lacks_that_verb_is_refused_by_the_gate_although_the_card_showed_the_button() {
    let mut vault = vault();
    let row = note(&mut vault, None, home(), "a note to archive");
    let note_id = core_pack_api::base::fingerprint::Id::from_stored(&row.key).expect("a record's key is its stored id");
    let button = ButtonControl { id: SelfUiControlId::new("archive-control").expect("an id"), label: text("Archive"), action: SelfUiAction { command: SelfUiActionId::new("archive_note").expect("a command"), args: Vec::new() } };
    let control = LensNode::with_fallback_text(LensAtomId::new("archive").expect("an id"), LensAtom::SelfUi(SelfUiControl::Button(button)), text("Archive"));
    let action = ActionDecl { command: "archive_note".into(), verb: proofs_test_client::verbs::ARCHIVE, input: encoded(&ArchiveArgs { note: note_id }) };
    let lens = file("ledger", tree(section("root", "Notes", vec![control])), Vec::new(), vec![action]);
    let version = propose(&mut vault, home(), &lens).version;
    // Carla may draw the lens and resolve its actions; her Grant lacks the notes pack's archive.
    let carla = vault.let_in("Carla", None);
    vault.give(Holder::person(carla.person), None, &[verbs::RENDER, verbs::ACTION_RESOLVE, core_pack_api::decls::grant::powers::READ, proofs_test_client::verbs::LIST], Reach::At(home()));

    // The card shows her the button.
    let drawn: Rendered = decode(&done(vault.call_as(&carla.key, verbs::RENDER, &render_version(version), home()), &verbs::RENDER).0);
    let render: serde_json::Value = serde_json::from_str(&drawn.render).expect("a render is JSON");
    assert_eq!(render["actions"][0]["actionId"], "archive_note", "the render declares the button's action: {}", drawn.render);
    // What it means: ONE verb call, with the input the file bound; nothing was executed.
    let event = serde_json::json!({ "cardId": "ledger", "elementId": "archive", "actionId": "archive_note", "occurredAt": 0 }).to_string();
    let resolve = ActionArgs { what: RenderWhat::Version(version), event, saw: drawn.fingerprint };
    let action: Action = decode(&done(vault.call_as(&carla.key, verbs::ACTION_RESOLVE, &resolve, home()), &verbs::ACTION_RESOLVE).0);
    assert_eq!((action.verb.clone(), action.input.clone()), (proofs_test_client::verbs::ARCHIVE, encoded(&ArchiveArgs { note: note_id })));
    let listed = |vault: &mut Vault| -> Vec<NoteSeen> { vault.owner(proofs_test_client::verbs::LIST, &ListArgs::default(), home()) };
    assert_eq!(listed(&mut vault).len(), 1, "resolving archived nothing");
    // The host makes the call as the clicker: the Gate refuses Carla, and takes the Owner's.
    let frame = || ActInput { args: action.input.clone(), ..ActInput::default() };
    assert_eq!(refused(vault.call(Some(carla.key), action.verb.clone(), frame(), home())).word, core_grant::words::MISSING_POWER);
    assert_eq!(listed(&mut vault).len(), 1, "her refused call archived nothing");
    done(vault.call(None, action.verb.clone(), frame(), home()), &action.verb);
    assert!(listed(&mut vault).is_empty(), "the Owner's own call archived the note");
    // An event for an element that is no control of this lens resolves to nothing.
    let stray = ActionArgs { what: RenderWhat::Version(version), event: serde_json::json!({ "cardId": "ledger", "elementId": "root", "actionId": "archive_note", "occurredAt": 0 }).to_string(), saw: drawn.fingerprint };
    assert_eq!(refused(vault.owner_answer(verbs::ACTION_RESOLVE, &stray, home())).word, pack_lens::words::NO_SUCH);
}

fn about() -> RenderArgs {
    RenderArgs { what: RenderWhat::Slot(Slot { pack: pack_lens::PACK, view: builtin::VIEW_ABOUT.into() }), surface: String::new() }
}

#[test]
fn a_slot_with_no_filler_of_lens_live_draws_the_file_its_pack_shipped() {
    let mut vault = vault();
    let drawn: Rendered = vault.owner(verbs::RENDER, &about(), home());
    assert_eq!((drawn.source, drawn.version), (RenderSource::Shipped, None));
    // The shipped file is a file the declaration lists, by the hash of the bytes that stand in the pack's folder.
    let shipped = builtin::SHIPPED.iter().find(|file| file.view == builtin::VIEW_ABOUT).expect("the pack ships a file for the view");
    assert!(pack_lens::declaration().files.contains(&core_pack_api::FileDecl::of(shipped.path, shipped.bytes)), "the declaration lists the shipped file");
    // What is drawn is what those bytes hold: every text of the file's own tree, and nothing built in code.
    let file: LensFile = serde_json::from_slice(shipped.bytes).expect("the shipped bytes read as a lens file");
    let tree: serde_json::Value = serde_json::from_str(&file.tree).expect("its tree is JSON");
    let props = &tree["root"]["atom"]["props"];
    let texts: Vec<&str> = props["lines"].as_array().expect("lines").iter().chain([&props["title"]]).map(|text| text.as_str().expect("a text")).collect();
    assert!(texts.len() >= 3 && texts.iter().all(|text| drawn.render.contains(text)), "the shipped file's own words are drawn: {}", drawn.render);
    let checked: pack_lens::forms::Checked = vault.owner(verbs::CHECK, &file, home());
    assert_eq!(drawn.fingerprint, checked.fingerprint, "the drawing is of the file as it stands");
}

#[test]
fn a_slot_whose_filler_of_lens_live_names_a_version_draws_that_version_and_a_version_of_another_slot_is_not_drawn() {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(live_filler::declaration(), live_filler::LiveFiller);
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&live_filler::declaration());
    let slot = Slot { pack: pack_lens::PACK, view: builtin::VIEW_ABOUT.into() };
    let live = LensFile { slot: slot.clone(), ..file("about", tree(section("root", "The live version", Vec::new())), Vec::new(), Vec::new()) };
    let version = propose(&mut vault, home(), &live).version;
    let other = propose(&mut vault, home(), &file("another", tree(section("root", "Of another slot", Vec::new())), Vec::new(), Vec::new())).version;
    // The Owner names the filler in this pack's Setting; until the filler names a version, the shipped file is drawn.
    let set = vault.set(None, keys::LIVE_FILLER, Value::Text(live_filler::PACK.as_str().into()));
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    let drawn: Rendered = vault.owner(verbs::RENDER, &about(), home());
    assert_eq!(drawn.source, RenderSource::Shipped, "the filler names no version yet");
    // A version of ANOTHER slot is data, not proof: it is not drawn for this slot.
    let _: () = vault.owner(live_filler::CHOOSE, &(slot.clone(), other), home());
    let drawn: Rendered = vault.owner(verbs::RENDER, &about(), home());
    assert_eq!(drawn.source, RenderSource::Shipped, "a version made for another slot is not this slot's live version");
    let _: () = vault.owner(live_filler::CHOOSE, &(slot, version), home());
    let drawn: Rendered = vault.owner(verbs::RENDER, &about(), home());
    assert_eq!((drawn.source, drawn.version), (RenderSource::Live, Some(version)));
    assert!(drawn.render.contains("The live version"), "{}", drawn.render);
    // The live version is not withdrawn; one that is live nowhere is.
    let withdraw = |version| pack_lens::forms::VersionArgs { version };
    assert_eq!(refused(vault.owner_answer(verbs::WITHDRAW, &withdraw(version), home())).word, pack_lens::words::VERSION_LIVE);
    done(vault.owner_answer(verbs::WITHDRAW, &withdraw(other), home()), &verbs::WITHDRAW);
}

#[test]
fn a_click_on_a_drawing_that_is_no_longer_the_live_one_is_refused_and_never_resolves_to_the_new_versions_verb() {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(live_filler::declaration(), live_filler::LiveFiller);
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&live_filler::declaration());
    // Two versions of one slot with the same button; the second binds its command to another verb.
    let button = || {
        let control = ButtonControl { id: SelfUiControlId::new("archive-control").expect("an id"), label: text("Archive"), action: SelfUiAction { command: SelfUiActionId::new("archive_note").expect("a command"), args: Vec::new() } };
        LensNode::with_fallback_text(LensAtomId::new("archive").expect("an id"), LensAtom::SelfUi(SelfUiControl::Button(control)), text("Archive"))
    };
    let bound_to = |verb: &'static str| file("ledger", tree(section("root", "Notes", vec![button()])), Vec::new(), vec![ActionDecl { command: "archive_note".into(), verb: Name::new(verb), input: Vec::new() }]);
    let slot = bound_to("notes.archive").slot;
    let (first, receipt) = done(crate::set_up::propose_answer(&mut vault, None, home(), &bound_to("notes.archive")), &verbs::PROPOSE);
    let first: pack_lens::forms::Proposed = decode(&first);
    assert_eq!(receipt.word, Some(pack_lens::words::PROPOSED), "a done proposal's receipt ends in the pack's word");
    let second = propose(&mut vault, home(), &bound_to("notes.erase"));
    assert_ne!(first.fingerprint, second.fingerprint, "another verb behind the button is not a change of layout alone");
    let set = vault.set(None, keys::LIVE_FILLER, Value::Text(live_filler::PACK.as_str().into()));
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    let _: () = vault.owner(live_filler::CHOOSE, &(slot.clone(), first.version), home());
    let draw = RenderArgs { what: RenderWhat::Slot(slot.clone()), surface: String::new() };
    let saw: Rendered = vault.owner(verbs::RENDER, &draw, home());
    assert_eq!((saw.version, saw.fingerprint), (Some(first.version), first.fingerprint));
    let click = |saw| ActionArgs { what: RenderWhat::Slot(slot.clone()), event: serde_json::json!({ "cardId": "ledger", "elementId": "archive", "actionId": "archive_note", "occurredAt": 0 }).to_string(), saw };
    let action: Action = vault.owner(verbs::ACTION_RESOLVE, &click(saw.fingerprint), home());
    assert_eq!(action.verb, Name::new("notes.archive"));
    // The slot moves. The click on the old drawing is refused; it does not resolve to the new version's verb.
    let _: () = vault.owner(live_filler::CHOOSE, &(slot.clone(), second.version), home());
    assert_eq!(refused(vault.owner_answer(verbs::ACTION_RESOLVE, &click(saw.fingerprint), home())).word, pack_lens::words::STALE_REF);
    // Drawn again, the same button resolves to what the drawing now shown binds it to.
    let again: Rendered = vault.owner(verbs::RENDER, &draw, home());
    let action: Action = vault.owner(verbs::ACTION_RESOLVE, &click(again.fingerprint), home());
    assert_eq!(action.verb, Name::new("notes.erase"));
}

#[test]
fn a_slot_with_no_version_and_no_shipped_file_draws_the_default_view_from_the_viewers_own_rows_each_with_its_reference() {
    let mut vault = vault();
    let seen = note(&mut vault, None, facet(), "the plan of the garden");
    let hidden = note(&mut vault, None, home(), "a letter to the bank");
    let ben = vault.let_in("Ben", Some(facet()));
    let slot = RenderArgs { what: RenderWhat::Slot(Slot { pack: Name::new("pages"), view: "overview".into() }), surface: String::new() };
    let for_ben: Rendered = decode(&done(vault.call_as(&ben.key, verbs::RENDER, &slot, facet()), &verbs::RENDER).0);
    assert_eq!(for_ben.source, RenderSource::Default);
    assert!(for_ben.render.contains("the plan of the garden") && !for_ben.render.contains("a letter to the bank"), "{}", for_ben.render);
    assert_eq!(for_ben.refs.iter().map(|atom| atom.reference.row.clone()).collect::<Vec<_>>(), [seen.clone()], "one atom, tied to the row he is shown");
    // The reference of an atom resolves for him, under his own view.
    let resolved: pack_lens::forms::RefResolved = decode(&done(vault.call_as(&ben.key, verbs::REF_RESOLVE, &for_ben.refs[0].reference, facet()), &verbs::REF_RESOLVE).0);
    assert_eq!(resolved.snippet, "the plan of the garden");
    let for_owner: Rendered = vault.owner(verbs::RENDER, &slot, home());
    let rows: Vec<RowKey> = for_owner.refs.iter().map(|atom| atom.reference.row.clone()).collect();
    assert!(rows.contains(&seen) && rows.contains(&hidden), "the Owner at the world is shown both: {rows:?}");
}

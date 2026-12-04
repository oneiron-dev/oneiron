//! Sentence 7, the half without Check-in's asks (G15), against the pack `lens` itself (a dev-dependency): a button
//! of a card resolves through `lens.action.resolve` to ONE call of a verb, which the host makes as the clicker.

use crate::*;
use core_pack_api::ActInput;
use pack_lens::forms::{Action, ActionArgs, ActionDecl, LensFile, Proposed, RenderArgs, RenderWhat, Rendered, Slot};
use pack_lens::wire::atom::{LensAtom, LensNode, LensText, SectionAtom};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::self_ui::{ButtonControl, SelfUiAction, SelfUiControl};
use pack_lens::wire::wire_ids::{LensAtomId, SelfUiActionId, SelfUiControlId};
use pack_vault_views::forms::{Mark, MarkArgs, Marked};
use pack_vault_views::{kinds, words};
use proofs_host::{done, refused};

fn text(words: &str) -> LensText {
    LensText::new(words).expect("a text within the ceiling")
}

/// A card of one section holding one button whose command is bound to `views.mark` with `args`.
fn card_with_a_done_button(args: &MarkArgs) -> LensFile {
    let button = ButtonControl { id: SelfUiControlId::new("done-control").expect("an id"), label: text("Done"), action: SelfUiAction { command: SelfUiActionId::new("mark_done").expect("a command"), args: Vec::new() } };
    let control = LensNode::with_fallback_text(LensAtomId::new("done").expect("an id"), LensAtom::SelfUi(SelfUiControl::Button(button)), text("Done"));
    let mut root = LensNode::with_fallback_text(LensAtomId::new("root").expect("an id"), LensAtom::DossierSection(SectionAtom { title: text("Needs you"), lines: Vec::new() }), text("Needs you"));
    root.children = vec![control];
    let tree = serde_json::to_string(&GeneratedLens::new(root).expect("a tree of the closed set")).expect("plain data");
    let action = ActionDecl { command: "mark_done".into(), verb: verbs::MARK, input: postcard::to_allocvec(args).expect("plain data") };
    LensFile { slot: Slot { pack: pack_vault_views::PACK, view: "needs_you".into() }, tree, reads: Vec::new(), actions: vec![action], intent: "a needs-you card with one button".into() }
}

/// The card's button resolves to ONE call of `views.mark` with the input the card bound, and resolving writes no
/// row; the host makes that call as the clicker, and the pack writes the clicker's mark and no other row; the same
/// call made by another person is refused with this pack's word, since a mark is its reader's own.
#[test]
fn a_button_of_a_needs_you_card_resolves_through_the_lens_to_views_mark_called_as_the_clicker_and_the_pack_writes_no_row_but_her_mark() {
    let mut v = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
            .with_pack(pack_lens::declaration(), pack_lens::body()),
    );
    v.install(&proofs_test_client::declaration());
    v.install(&pack_lens::declaration());
    v.install(&declaration());
    let cleo = v.let_in("Cleo", Some(home()));
    let ben = v.let_in("Ben", Some(home()));
    let cleo_id: Id = cleo.person.into();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "the seed order came in", vec![]), home()).item;
    let args = MarkArgs { reader: cleo_id, item: item.clone(), mark: Mark::Done, until: None };
    let file = card_with_a_done_button(&args);
    let proposed: Proposed = decode(&done(v.call(None, pack_lens::verbs::PROPOSE, ActInput { place: Some(home()), args: postcard::to_allocvec(&file).expect("plain data"), ..ActInput::default() }, home()), &pack_lens::verbs::PROPOSE).0);

    // Cleo is shown the card with its button, and her click resolves to one verb call; nothing is written.
    let render = RenderArgs { what: RenderWhat::Version(proposed.version), surface: String::new() };
    let drawn: Rendered = outcome(v.call_as(&cleo.key, pack_lens::verbs::RENDER, &render, home())).expect("a member draws the card");
    assert!(drawn.render.contains("mark_done"), "the drawing declares the button's action: {}", drawn.render);
    let before = pack_rows(&mut v);
    let event = serde_json::json!({ "cardId": "needs_you", "elementId": "done", "actionId": "mark_done", "occurredAt": 0 }).to_string();
    let click = ActionArgs { what: RenderWhat::Version(proposed.version), event, saw: drawn.fingerprint };
    let action: Action = outcome(v.call_as(&cleo.key, pack_lens::verbs::ACTION_RESOLVE, &click, home())).expect("her click resolves");
    assert_eq!((action.verb.clone(), action.input.clone()), (verbs::MARK, postcard::to_allocvec(&args).expect("plain data")), "one call of views.mark, the card's input");
    assert_eq!(pack_rows(&mut v), before, "resolving the click wrote no row");

    // The host makes the call as the clicker: her mark is written, and no other row of the pack's.
    let frame = || ActInput { args: action.input.clone(), ..ActInput::default() };
    let marked: Marked = decode(&done(v.call(Some(cleo.key), action.verb.clone(), frame(), home()), &verbs::MARK).0);
    assert_eq!(marked.before, Mark::Unmarked);
    let after = pack_rows(&mut v);
    let added: Vec<&(RowKey, Vec<u8>)> = after.iter().filter(|row| !before.contains(row)).collect();
    assert_eq!(added.len(), 1, "one row was written: {added:?}");
    assert!(added[0].0.table == kinds::MARK && mark_row(cleo_id, &item)(&added[0].0, &added[0].1), "it is Cleo's mark on the item");
    assert!(before.iter().all(|row| after.contains(row)), "no other row of the pack's changed");
    let hers: ViewPage = outcome(v.call_as(&cleo.key, verbs::ACTIVITY, &ActivityArgs::default(), home())).expect("she reads her activity");
    assert!(hers.groups.is_empty(), "her done hides the item");

    // The same call made by Ben: a mark is its reader's own.
    assert_eq!(refused(v.call(Some(ben.key), action.verb.clone(), frame(), home())).word, words::NOT_YOUR_MARK);
}

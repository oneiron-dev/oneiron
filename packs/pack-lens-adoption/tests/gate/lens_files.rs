//! The trees these tests write, in the wire of the REAL pack `lens` (a dev-dependency since lens landed; it stands
//! installed in every test vault), and one test that this pack's copies of lens' forms write and read the same bytes
//! as lens' own for one request and one answer of `lens.export`, `lens.check` and `lens.propose`.

use super::*;
use pack_lens::wire::atom::{LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom};
use pack_lens::wire::generated_ui::{GeneratedLens, LensVersionStamp};
use pack_lens::wire::wire_ids::{LensAtomId, LensHandleName, LensHandleRef, LensHandleRole};
use pack_lens_adoption::forms::{Checked, ExportArgs, Exported};

fn text(words: &str) -> LensText {
    LensText::new(words).expect("a text within the ceiling")
}

fn section(id: &str, title: &str, children: Vec<LensNode>) -> LensNode {
    let mut node = LensNode::with_fallback_text(LensAtomId::new(id).expect("an id"), LensAtom::DossierSection(SectionAtom { title: text(title), lines: Vec::new() }), text(title));
    node.children = children;
    node
}

/// A block of `leaf` words bound to the read `notes` as a set of entities.
fn notes_block(leaf: &str) -> LensNode {
    let mut node = LensNode::with_fallback_text(LensAtomId::new("list").expect("an id"), LensAtom::TextBlock(TextBlockAtom { spans: vec![LensTextSpan::Literal(text(leaf))] }), text(leaf));
    node.bindings.push(LensHandleRef { name: LensHandleName::new("notes").expect("a handle"), role: LensHandleRole::EntitySet });
    node
}

/// The pair of the installed lens: what `lens.check` answers as `current_kit_version`, `current_apps_contract_version`.
pub fn current() -> (u16, u16) {
    let stamp = LensVersionStamp::current();
    (stamp.kit_version(), stamp.apps_contract_version())
}

/// The base tree at the installed pair: one section over a block of `leaf` words bound to `notes`; with
/// `another_layout`, an empty section more before it (another structure, the same reads).
pub fn tree(leaf: &str, another_layout: bool) -> String {
    let inner = another_layout.then(|| section("inner", "More", Vec::new()));
    let root = section("root", "Notes", inner.into_iter().chain([notes_block(leaf)]).collect());
    serde_json::to_string(&GeneratedLens::new(root).expect("a tree of the closed set")).expect("a tree is plain data")
}

/// The same tree as its JSON states another pair (lens' tree names the pair it was made for).
pub fn of_pair(tree: &str, (kit, apps): (u16, u16)) -> String {
    let (now_kit, now_apps) = current();
    tree.replacen(&format!("\"kit_version\":{now_kit}"), &format!("\"kit_version\":{kit}"), 1)
        .replacen(&format!("\"apps_contract_version\":{now_apps}"), &format!("\"apps_contract_version\":{apps}"), 1)
}

/// The same tree with an atom that is not of lens' closed set.
pub fn with_an_unknown_atom(tree: &str) -> String {
    assert!(tree.contains("\"dossier_section\""), "the tree names its atoms by kind: {tree}");
    tree.replace("\"dossier_section\"", "\"hologram\"")
}

/// The bytes of one done call of the Owner's at the slot's place.
fn answer_bytes<T: Serialize>(vault: &mut Vault, verb: Name, args: &T) -> Vec<u8> {
    done(vault.owner_answer(verb.clone(), args, home()), &verb).0
}

/// Written in this pack's copy, read in lens' own form, written again: the same bytes (postcard is by position).
fn same_bytes<Ours: Serialize, Theirs: Serialize + DeserializeOwned>(ours: &Ours) -> Theirs {
    let bytes = postcard::to_allocvec(ours).expect("plain data");
    let theirs: Theirs = postcard::from_bytes(&bytes).expect("lens reads this pack's copy");
    assert_eq!(postcard::to_allocvec(&theirs).expect("plain data"), bytes, "one form, byte for byte");
    theirs
}

#[test]
fn this_packs_copies_of_the_forms_of_lens_export_check_and_propose_are_byte_for_byte_lens_own() {
    let mut vault = vault();
    let ours = file(tree("a", false));
    // The requests: a file (of `lens.check` and `lens.propose`) and the input of `lens.export`; and the two forms of
    // the port `lens.live` this pack fills.
    let _: pack_lens::forms::LensFile = same_bytes(&ours);
    let _: pack_lens::forms::LiveRequest = same_bytes(&pack_lens_adoption::forms::LiveRequest { slot: slot() });
    let _: pack_lens::forms::LiveAnswer = same_bytes(&pack_lens_adoption::forms::LiveAnswer { version: Some(Id::of(Purpose::new("lensadopt.tests"), &[b"a version"])) });
    // The answers, as the real lens wrote them: read in this pack's copy, written again, the same bytes.
    let checked = answer_bytes(&mut vault, pack_lens::verbs::CHECK, &ours);
    let read: Checked = postcard::from_bytes(&checked).expect("this pack reads lens' Checked");
    assert_eq!(postcard::to_allocvec(&read).expect("plain data"), checked, "Checked, byte for byte");
    assert_eq!((read.current_kit_version, read.current_apps_contract_version), current(), "the two last fields: the installed pair");
    let proposed = done(vault.owner_frame(pack_lens::verbs::PROPOSE, at(&ours), home()), &pack_lens::verbs::PROPOSE).0;
    let version: Proposed = postcard::from_bytes(&proposed).expect("this pack reads lens' Proposed");
    assert_eq!(postcard::to_allocvec(&version).expect("plain data"), proposed, "Proposed, byte for byte");
    let args = ExportArgs { version: version.version, with_intent: false };
    let _: pack_lens::forms::ExportArgs = same_bytes(&args);
    let exported = answer_bytes(&mut vault, pack_lens::verbs::EXPORT, &args);
    let read: Exported = postcard::from_bytes(&exported).expect("this pack reads lens' Exported");
    assert_eq!(postcard::to_allocvec(&read).expect("plain data"), exported, "Exported, byte for byte");
    assert_eq!(read.proposer, Some(vault.owner_person().0), "the last field: the proposer the Gate proved");
}

//! What the tests of this binary share: the vault with the lens pack and the notes pack, two places, a note.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::KindSelection;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_lens::forms::{ActionDecl, LensFile, Proposed, ReadDecl, ReadRole, Slot};
use pack_lens::wire::atom::{LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::{LensAtomId, LensHandleName, LensHandleRef, LensHandleRole};
use proofs_test_client::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;

const TEST: Purpose = Purpose::new("lens.test");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// Another world: a person who reaches it does not reach `home`.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A rooted vault with the lens pack and the notes pack installed by the core's verb and a tick.
pub fn vault() -> Vault {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&proofs_test_client::declaration());
    vault
}

/// The same vault with the test's own pack of pages: a row whose text can be written again.
pub fn vault_with_pages() -> Vault {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(crate::pages::declaration(), crate::pages::PagesBody);
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&crate::pages::declaration());
    vault
}

/// A note put through the notes pack's verb by `who` (none: the Owner) at `place`: the key of its record.
pub fn note(vault: &mut Vault, who: Option<KeyHandle>, place: Place, text: &str) -> RowKey {
    let put: PutOutput = vault.done_by(who, proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, place);
    record_key(RecordId(put.note))
}

/// One facet of the home world: a person who reaches it alone does not reach the rest of the world.
pub fn facet() -> Place {
    Place { facet: Axis::One(Id::of(TEST, &[b"a facet"])), ..home() }
}

pub fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub fn text(words: &str) -> LensText {
    LensText::new(words).expect("a text within the ceiling")
}

/// A section with children: a container atom.
pub fn section(id: &str, title: &str, children: Vec<LensNode>) -> LensNode {
    let mut node = LensNode::with_fallback_text(LensAtomId::new(id).expect("an id"), LensAtom::DossierSection(SectionAtom { title: text(title), lines: Vec::new() }), text(title));
    node.children = children;
    node
}

/// A block of plain words: a leaf.
pub fn words(id: &str, words: &str) -> LensNode {
    LensNode::with_fallback_text(LensAtomId::new(id).expect("an id"), LensAtom::TextBlock(TextBlockAtom { spans: vec![LensTextSpan::Literal(text(words))] }), text(words))
}

/// The same node, bound to a handle as a set of entities.
pub fn bound(mut node: LensNode, handle: &str) -> LensNode {
    node.bindings.push(LensHandleRef { name: LensHandleName::new(handle).expect("a handle"), role: LensHandleRole::EntitySet });
    node
}

pub fn tree(root: LensNode) -> String {
    serde_json::to_string(&GeneratedLens::new(root).expect("a tree of the closed set")).expect("a tree is plain data")
}

/// A read of every note the viewer is shown, by the core's own read verb, cut at `limit` (0: no cut).
pub fn notes_read(handle: &str, limit: u32) -> ReadDecl {
    ReadDecl { handle: handle.into(), role: ReadRole::EntitySet, verb: Name::new("memory.read_by_kind"), args: encoded(&KindSelection { kind: proofs_test_client::kinds::NOTE, limit }), place_in_frame: false }
}

/// A lens file of this test's own pack-less slot `(pages, <view>)`.
pub fn file(view: &str, tree: String, reads: Vec<ReadDecl>, actions: Vec<ActionDecl>) -> LensFile {
    LensFile { slot: Slot { pack: Name::new("pages"), view: view.into() }, tree, reads, actions, intent: "a view made by a test".into() }
}

/// `lens.propose` at `place`: the caller names the place in the frame, as the verb's declaration reads it.
pub fn propose_answer(vault: &mut Vault, who: Option<KeyHandle>, place: Place, file: &LensFile) -> CallAnswer {
    vault.call(who, pack_lens::verbs::PROPOSE, ActInput { place: Some(place), args: encoded(file), ..ActInput::default() }, place)
}

pub fn propose(vault: &mut Vault, place: Place, file: &LensFile) -> Proposed {
    decode(&done(propose_answer(vault, None, place, file), &pack_lens::verbs::PROPOSE).0)
}

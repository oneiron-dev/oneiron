//! The body against a stand-in of the core, for two rules no test vault reaches through the base host: a reader
//! who is shown a version's row and not its document, and an inner read that is held.

use super::LensBody;
use crate::forms::{LensFile, LiveAnswer, ReadDecl, ReadRole, RenderArgs, RenderWhat, Slot, VersionArgs};
use crate::wire::atom::{LensAtom, LensNode, LensText, SectionAtom, LensTextSpan, TextBlockAtom};
use crate::wire::generated_ui::GeneratedLens;
use crate::wire::wire_ids::LensAtomId;
use crate::{PACK, PURPOSE_REF, keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityBody, EntityId, Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen,
    TABLE_ENTITY, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};

fn id(of: &[u8]) -> Id {
    Id::of(PURPOSE_REF, &[of])
}

fn place() -> Place {
    Place::whole_world(id(b"a world"))
}

fn not_made() -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, "the stand-in of the core makes no such move")
}

/// A view with no row: the stand-in answers every read itself.
struct NoRows;

impl View for NoRows {
    fn get(&self, _key: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// A core that shows ONE version of the slot `(lens, view)`: its row always, its document only when `document`
/// is set. The filler of `lens.live` names `live`; every inner read is held under `held`; an archive is taken.
struct StandIn {
    version: Id,
    document: Option<String>,
    live: Option<Id>,
    held: HeldAct,
}

impl MemoryCalls for StandIn {
    fn put_record(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        Err(not_made())
    }
    fn archive(&self, _view: &dyn View, _cx: &WriteContext, _key: &RowKey) -> Result<Batch, Refusal> {
        Ok(Batch::new())
    }
    fn read_row(&self, _view: &dyn View, key: &RowKey) -> Option<Row> {
        let mut entity = EntityBody::new(kinds::LENS, "lens/view");
        entity.fields = [("slot.pack", PACK.as_str()), ("slot.view", "view")].into_iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        let stamp = Stamp { who: id(b"ann"), when: Moment(1), basis: id(b"an act"), machine: id(b"a machine") };
        (key == &RowKey::by_id(TABLE_ENTITY, self.version)).then(|| {
            Row::new(
                kinds::LENS,
                place(),
                stamp,
                postcard::to_allocvec(&entity).expect("an entity encodes"),
            )
        })
    }
    fn read_rows(&self, _view: &dyn View, _table: &Name, _filter: &Filter, _limit: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _view: &dyn View, _query: &Query) -> Vec<Found> {
        Vec::new()
    }
    fn read_document(&self, _view: &dyn View, entity: EntityId) -> Option<String> {
        self.document.clone().filter(|_| entity.0 == self.version)
    }
}

impl CoreCalls for StandIn {
    fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
        InnerCall::Held(self.held)
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(not_made())
    }
    fn read_blob(&self, _view: &dyn View, _row: &RowKey, _hash: &BlobHash, _range: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(not_made())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, _call: &PortCall, _request: &[u8], _bound: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Answered(postcard::to_allocvec(&LiveAnswer { version: self.live }).expect("an answer encodes"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

/// An act of a person at the place, with a filler of `lens.live` named.
fn cx() -> ActContext {
    let actor = Holder::person(id(b"ann"));
    let settings = [(keys::LIVE_FILLER, Value::Text("stand-in-filler".into()))].into_iter().collect();
    ActContext { actor, for_whom: actor, place: place(), settings, at: Moment(2), act: id(b"this act"), scope: ScopeValue::nothing(actor.id, Moment(2)) }
}

#[test]
fn a_reader_shown_a_versions_row_and_not_its_document_cannot_withdraw_the_version_that_is_live_for_its_slot() {
    let version = id(b"a version");
    let shown_the_row_alone = |live| StandIn { version, document: None, live, held: HeldAct(id(b"a held act")) };
    // The slot is read from the row's own fields: the guard holds with no document at hand.
    let refusal = LensBody::new().withdraw(&cx(), &NoRows, &shown_the_row_alone(Some(version)), VersionArgs { version }).expect_err("the version is live");
    assert_eq!(refusal.word, words::VERSION_LIVE);
    // With the slot moved to another version, or to none, the same reader's withdrawal is taken.
    for live in [Some(id(b"another version")), None] {
        let answer = LensBody::new().withdraw(&cx(), &NoRows, &shown_the_row_alone(live), VersionArgs { version }).expect("not live: withdrawn");
        assert_eq!(answer.ends_in, Some(words::WITHDRAWN));
    }
}

#[test]
fn a_drawing_whose_inner_read_is_held_waits_on_that_act_and_answers_no_rows() {
    let version = id(b"a version");
    let title = || LensText::new("Notes").expect("a text");
    let root = LensNode::with_fallback_text(LensAtomId::new("root").expect("an id"), LensAtom::DossierSection(SectionAtom { title: title(), lines: Vec::new() }), title());
    let tree = serde_json::to_string(&GeneratedLens::new(root).expect("a tree")).expect("plain data");
    let read = ReadDecl { handle: "notes".into(), role: ReadRole::EntitySet, verb: Name::new("memory.read_by_kind"), args: Vec::new(), place_in_frame: false };
    let file = LensFile { slot: Slot { pack: PACK, view: "view".into() }, tree, reads: vec![read], actions: Vec::new(), intent: String::new() };
    let held = HeldAct(id(b"a held act"));
    let core = StandIn { version, document: Some(serde_json::to_string(&file).expect("plain data")), live: None, held };
    let answer = LensBody::new()
        .render(
            &cx(),
            &NoRows,
            &core,
            RenderArgs {
                what: RenderWhat::Version(version),
                surface: String::new(),
                if_none_match: None,
            },
        )
        .expect("a held read is no refusal");
    assert_eq!(answer.waits_on, Some(held), "the drawing waits on the act its read is held under");
    assert!(answer.output.is_empty(), "a drawing that waits answers nothing yet");
}

/// A file whose one leaf is a text block holding `words`.
fn file_with(words: &str) -> LensFile {
    let text = |words: &str| LensText::new(words).expect("a text");
    let mut root = LensNode::with_fallback_text(LensAtomId::new("root").expect("an id"), LensAtom::DossierSection(SectionAtom { title: text("title"), lines: Vec::new() }), text("title"));
    root.children = vec![LensNode::with_fallback_text(LensAtomId::new("a").expect("an id"), LensAtom::TextBlock(TextBlockAtom { spans: vec![LensTextSpan::Literal(text(words))] }), text("words"))];
    let tree = serde_json::to_string(&GeneratedLens::new(root).expect("a tree")).expect("plain data");
    LensFile { slot: Slot { pack: PACK, view: "view".into() }, tree, reads: Vec::new(), actions: Vec::new(), intent: String::new() }
}

// Guards against a leaf address leaving the vault while the guard is on.
#[test]
fn a_tree_whose_leaf_holds_an_address_is_refused_while_the_guard_is_on() {
    let with_address = file_with("see https://example.org/track.png for more");
    let refusal = LensBody::new().check(&cx(), with_address.clone()).expect_err("a leaf address is refused");
    assert_eq!(refusal.word, words::ADDRESS_IN_LEAF);
    assert!(refusal.why.contains(keys::REFUSE_ADDRESSES_IN_LEAVES.as_str()), "{}", refusal.why);
    // With the guard switched off the same tree is checked, and a plain tree is checked with it on.
    let mut off = cx();
    off.settings.insert(keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
    assert!(LensBody::new().check(&off, with_address).is_ok());
    assert!(LensBody::new().check(&cx(), file_with("every note")).is_ok());
}

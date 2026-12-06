//! The body on a bench: the core's real store and its real text layer BELOW the Gate (Memory's own door for a
//! pack's body, over the whole store), each answered batch applied as the Gate's commit will. Nothing here is a
//! stand-in text: every read, cursor, fork and import is the core's. What the bench does NOT prove is the Gate:
//! who may call, the hold of an accept, the view's cut of the pack's rows, the erase. Those are the gate's
//! sentences and wait for the Gate's door to the text layer.

use crate::body::DocumentsBody;
use crate::forms::*;
use crate::{PACK, keys, verbs, words};
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::{ReaderScope, SideRows, put_entity_with_document};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::memory::{MemoryCalls, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_pack_api::rows::store::{BlobHash, ByteRange, Change, DocumentForm, KindDecl, RowKey, Shape, Stamp, View};
use core_pack_api::{ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall, SettingsInForce};
use core_store::{Store, WriteHandle};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("documents.bench");

fn id(s: &str) -> Id {
    Id::of(TEST, &[s.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(id("world"))
}

/// The core a body is handed on the bench: Memory's own door for one pack's body, and nothing else.
struct Core<M: MemoryCalls>(M);

impl<M: MemoryCalls> CoreCalls for Core<M> {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core on the bench answers {verb}")))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core on the bench stages bytes"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core on the bench reads bytes"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core on the bench answers {}", call.port)))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.0
    }
}

/// Memory's own door, counting each read of a fork's text it answers (a `documents.read` reaches no other call).
struct CountsForkReads<'a> {
    door: ScopedMemory<'a>,
    fork_reads: std::cell::Cell<usize>,
}

impl MemoryCalls for CountsForkReads<'_> {
    fn put_record(&self, view: &dyn View, kind: &KindDecl, cx: &WriteContext, new: core_pack_api::rows::memory::NewRecord) -> Result<(core_pack_api::rows::memory::RecordId, core_pack_api::rows::store::Batch), Refusal> {
        self.door.put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<core_pack_api::rows::store::Batch, Refusal> {
        self.door.archive(view, cx, key)
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<core_pack_api::rows::store::Row> {
        self.door.read_row(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &core_pack_api::rows::memory::Filter, limit: usize) -> Vec<core_pack_api::rows::memory::Seen> {
        self.door.read_rows(view, table, filter, limit)
    }
    fn plain_search(&self, view: &dyn View, query: &core_pack_api::rows::memory::Query) -> Vec<core_pack_api::rows::memory::Found> {
        self.door.plain_search(view, query)
    }
    fn read_at(&self, view: &dyn View, document: DocumentId, at: Option<&Version>) -> Option<core_pack_api::document::DocumentRead> {
        if document.fork.is_some() {
            self.fork_reads.set(self.fork_reads.get() + 1);
        }
        self.door.read_at(view, document, at)
    }
}

struct Bench {
    store: Store,
    write: WriteHandle,
    body: DocumentsBody,
    acts: u64,
    settings: SettingsInForce,
}

/// The kind of the entity the bench edits: another pack's, as this body names it from the entity's row.
fn page_kind() -> KindDecl {
    KindDecl::new(Name::new("pages.page"), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write, body: DocumentsBody::new(), acts: 0, settings: SettingsInForce::new() }
    }

    fn apply(&mut self, who: Id, at: Moment, act: Id, batch: core_pack_api::rows::store::Batch) {
        let stamp = Stamp { who, when: at, basis: act, machine: id("machine") };
        self.write.apply(Change::from_batch(batch, &stamp)).expect("the batch applies whole");
    }

    /// A page with its first text, put as its owning pack would put it.
    fn page(&mut self, origin: &str, text: &str) -> DocumentId {
        self.acts += 1;
        let cx = WriteContext { writer: Writer { id: id("alder"), class: WriterClass::Human }, at: Moment(1_000 + self.acts) };
        let new = NewEntity { origin: origin.as_bytes().to_vec(), place: world(), label: "field notes".into(), fields: Default::default(), level: level::PRIVATE, document: Some(text.into()), source: Source::UserStated, written_from: Vec::new() };
        let (entity, batch) = put_entity_with_document(&self.store.snapshot(), &|_| true, &page_kind(), &cx, new).expect("the page is put");
        self.apply(cx.writer.id, cx.at, id("the page's act"), batch);
        DocumentId::head(entity)
    }

    /// One run of a verb's body by the person `who`, who sees the whole world (`sees`) or another room only, on the
    /// core's door over the store as it stands: the answer and the stamp its batch would be applied under. Nothing
    /// is applied.
    fn run<A: Serialize>(&mut self, who: &str, sees: bool, verb: Name, args: &A) -> Result<(Answer, Stamp), Refusal> {
        self.acts += 1;
        let (actor, at) = (Holder::person(id(who)), Moment(1_000 + self.acts));
        let place = if sees { world() } else { Place { relationship: Axis::One(id("another room")), ..world() } };
        let scope = ScopeValue { reader: actor.id, at, sights: vec![Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED }] };
        let cx = ActContext { actor, for_whom: actor, place: world(), settings: self.settings.clone(), at, act: id(&format!("act-{}", self.acts)), scope: scope.clone() };
        let input = ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }.encode();
        let view = self.store.snapshot();
        let core = Core(ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(scope), SideRows(&view), PACK));
        let answer = self.body.call(&verb, &cx, &view, &input, &core)?;
        Ok((answer, Stamp { who: actor.id, when: at, basis: cx.act, machine: id("machine") }))
    }

    /// One `documents.read` by `alder` on Memory's own door, and the number of reads of a FORK's text it made.
    fn read_counting_fork_reads(&mut self, args: &ReadArgs) -> (Result<Answer, Refusal>, usize) {
        self.acts += 1;
        let (actor, at) = (Holder::person(id("alder")), Moment(1_000 + self.acts));
        let scope = ScopeValue { reader: actor.id, at, sights: vec![Sight { place: world(), window: Window::ALWAYS, floor: level::RESTRICTED }] };
        let cx = ActContext { actor, for_whom: actor, place: world(), settings: self.settings.clone(), at, act: id(&format!("act-{}", self.acts)), scope: scope.clone() };
        let input = ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }.encode();
        let view = self.store.snapshot();
        let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(scope), SideRows(&view), PACK);
        let core = Core(CountsForkReads { door, fork_reads: std::cell::Cell::new(0) });
        let answer = self.body.call(&verbs::READ, &cx, &view, &input, &core);
        (answer, core.0.fork_reads.get())
    }

    /// One call: the body runs, and its batch is applied whole as the Gate's commit will.
    fn call_seeing<A: Serialize, O: DeserializeOwned>(&mut self, who: &str, sees: bool, verb: Name, args: &A) -> Result<O, Refusal> {
        let (answer, stamp) = self.run(who, sees, verb, args)?;
        self.write.apply(Change::from_batch(answer.batch, &stamp)).expect("the batch applies whole");
        Ok(postcard::from_bytes(&answer.output).expect("the output reads as its form"))
    }

    fn call<A: Serialize, O: DeserializeOwned>(&mut self, who: &str, verb: Name, args: &A) -> Result<O, Refusal> {
        self.call_seeing(who, true, verb, args)
    }

    fn text(&mut self, document: DocumentId) -> TextSeen {
        match self.call("alder", verbs::READ, &ReadArgs::Text { document, at: None }).expect("the text reads") {
            DocumentSeen::Text(seen) => seen,
            other => panic!("a text was asked for: {other:?}"),
        }
    }

    fn text_at(&mut self, document: DocumentId, at: &Version) -> String {
        match self.call("alder", verbs::READ, &ReadArgs::Text { document, at: Some(at.clone()) }).expect("the version reads") {
            DocumentSeen::Text(seen) => seen.text,
            other => panic!("a text was asked for: {other:?}"),
        }
    }

    /// An anchor over the first place `quote` stands at in the document as it reads now.
    fn anchor(&mut self, who: &str, document: DocumentId, quote: &str) -> Anchor {
        let text = self.text(document).text;
        let start = text.find(quote).map(|at| text[..at].chars().count()).expect("the quote is in the text") as u32;
        match self.call(who, verbs::ANCHOR, &AnchorArgs::Make { document, at: None, start, end: start + quote.chars().count() as u32 }).expect("the anchor is made") {
            AnchorSeen::Made(anchor) => anchor,
            other => panic!("an anchor was asked for: {other:?}"),
        }
    }

    fn edit(&mut self, who: &str, document: DocumentId, placement: Placement, anchor: &Anchor, text: &str) -> Result<Edited, Refusal> {
        self.call(who, verbs::EDIT, &EditArgs { document, edits: vec![AnchoredEdit { placement, anchor: anchor.clone(), text: text.into() }], sources: Vec::new() })
    }

    fn fork(&mut self, who: &str, document: DocumentId, proposal: Option<Id>) -> Forked {
        self.call(who, verbs::FORK, &ForkArgs { entity: document.entity, at: None, proposal, reason: Some("a reason given".into()) }).expect("the fork opens")
    }

    fn tree(&mut self, document: DocumentId, archived: bool) -> (Version, Vec<ForkSeen>, Vec<ProposalSeen>, Vec<HeadMoveSeen>) {
        match self.call("alder", verbs::READ, &ReadArgs::Tree { entity: document.entity, archived }).expect("the tree reads") {
            DocumentSeen::Tree { head, forks, proposals, head_moves } => (head, forks, proposals, head_moves),
            other => panic!("a tree was asked for: {other:?}"),
        }
    }
}

fn word<T: std::fmt::Debug>(answer: Result<T, Refusal>) -> Name {
    answer.expect_err("the call is refused").word
}

const HERON: &str = "the heron stood in the shallows at dawn";

/// Sentence 1 of the gate, on the bench: two people edit one head at two anchors and both edits stand; a replace
/// on a span that moved since its anchor was made still replaces that span; an anchor whose text is gone answers
/// detached, and the original quote is kept.
#[test]
fn on_the_bench_two_edits_at_two_anchors_both_stand_a_moved_span_is_still_replaced_and_a_gone_span_is_detached() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let (heron, dawn, stale) = (b.anchor("alder", head, "heron"), b.anchor("birch", head, "dawn"), b.anchor("cedar", head, "heron"));
    let first = b.edit("alder", head, Placement::ReplaceQuotedSpan, &heron, "grey heron").expect("the first replace lands");
    assert_eq!((first.taken_out.clone(), first.said_new.clone()), (vec!["heron".to_string()], vec![true]));
    // The second anchor was made before the first edit moved its span five characters on.
    let second = b.edit("birch", head, Placement::ReplaceQuotedSpan, &dawn, "dusk").expect("the replace follows its span");
    assert_eq!(second.before, first.after, "the second edit was placed on the version the first made");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk", "both edits are in the read");

    // The third anchor's text is gone: the edit is refused, nothing is written, and a resolve keeps the quote.
    assert_eq!(word(b.edit("cedar", head, Placement::ReplaceQuotedSpan, &stale, "egret")), words::ANCHOR_DETACHED);
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk");
    let resolved: AnchorSeen = b.call("cedar", verbs::ANCHOR, &AnchorArgs::Resolve { anchor: stale.clone(), document: head, at: None }).unwrap();
    assert!(matches!(&resolved, AnchorSeen::Detached { quote, .. } if quote == "heron"), "{resolved:?}");
    // At its own version the anchor still resolves, and the old version reads as it read.
    let at_its_version: AnchorSeen = b.call("cedar", verbs::ANCHOR, &AnchorArgs::Resolve { anchor: stale.clone(), document: head, at: Some(stale.version.clone()) }).unwrap();
    assert!(matches!(&at_its_version, AnchorSeen::Live { start: 4, end: 9, quote, .. } if quote == "heron"), "{at_its_version:?}");
    assert_eq!(b.text_at(head, &stale.version), HERON);

    // The two other edits: an insert after an anchor and an append to a section, each placed by live cursors.
    let shallows = b.anchor("alder", head, "shallows");
    b.edit("alder", head, Placement::InsertAfterAnchor, &shallows, " of the pond").expect("the insert lands");
    let whole = b.anchor("alder", head, "the grey heron stood in the shallows of the pond at dusk");
    b.edit("alder", head, Placement::AppendToSection, &whole, ".").expect("the append lands");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows of the pond at dusk.");
    // A replace by the very text it replaces says nothing new and writes no operation (FIX 1227).
    let pond = b.anchor("alder", head, "pond");
    let same = b.edit("alder", head, Placement::ReplaceQuotedSpan, &pond, "pond").expect("the call is done");
    assert_eq!((same.said_new, same.before == same.after), (vec![false], true));
    // An anchor of another entity's document is refused for this one.
    let other = b.page("page/other", HERON);
    let foreign = b.anchor("alder", other, "heron");
    assert_eq!(word(b.edit("alder", head, Placement::InsertAfterAnchor, &foreign, "x")), words::ANOTHER_DOCUMENT);
}

/// Sentence 2 of the gate, on the bench: a fork at a version, edits on the fork while the head keeps moving, then
/// an accept by merge: the head holds the fork's edits and every edit made on the head after the fork, and one
/// head move names both versions. A second accept changes nothing.
#[test]
fn on_the_bench_a_merge_keeps_the_forks_edits_and_the_heads_later_edits_and_one_head_move_names_both_versions() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let forked = b.fork("birch", head, None);
    assert_eq!(forked.base, b.text(head).version, "the fork starts at the head's version");
    let on_fork = b.anchor("birch", forked.fork, "dawn");
    b.edit("birch", forked.fork, Placement::ReplaceQuotedSpan, &on_fork, "dusk").expect("the fork takes the edit");
    let on_head = b.anchor("alder", head, "heron");
    b.edit("alder", head, Placement::ReplaceQuotedSpan, &on_head, "grey heron").expect("the head keeps moving");
    assert_eq!((b.text(head).text.as_str(), b.text(forked.fork).text.as_str()), ("the grey heron stood in the shallows at dawn", "the heron stood in the shallows at dusk"));
    let against: DocumentSeen = b.call("alder", verbs::READ, &ReadArgs::ForkAgainstHead { fork: forked.fork }).unwrap();
    assert!(matches!(&against, DocumentSeen::ForkAgainstHead { base, state: ForkState::Open, .. } if base.text == HERON), "{against:?}");

    let before = b.text(head).version;
    let settled: Settled = b.call("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge }).expect("the merge lands");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk", "the fork's edit and the head's later edit both stand");
    let (now, forks, proposals, moves) = b.tree(head, false);
    assert_eq!(settled.head.as_ref(), Some(&now));
    let [moved] = moves.as_slice() else { panic!("one head move: {moves:?}") };
    assert_eq!((&moved.before, &moved.after, moved.how, moved.fork, moved.undone), (&before, &now, HeadMoveHow::Merge, forked.fork, false));
    assert_eq!(settled.forks, vec![ForkSettled { fork: forked.fork, state: ForkState::Merged, head_move: Some(moved.head_move) }]);
    assert_eq!((forks.len(), forks[0].state, forks[0].opener, forks[0].rewrite), (1, ForkState::Merged, Holder::person(id("birch")), false));
    assert_eq!((proposals.len(), proposals[0].proposal, proposals[0].reason.as_deref()), (1, forked.proposal, Some("a reason given")));

    // One settlement for each fork: a second accept, a reject and an edit of the merged fork change nothing.
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge })), words::FORK_NOT_OPEN);
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::REJECT, &ForkRef { fork: forked.fork })), words::FORK_NOT_OPEN);
    assert_eq!(word(b.edit("birch", forked.fork, Placement::InsertAfterAnchor, &on_fork, "x")), words::FORK_NOT_OPEN);
    assert_eq!(b.tree(head, true).3.len(), 1, "still one head move");
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: head, how: AcceptHow::Merge })), words::NOT_A_FORK);
}

/// Sentence 3 of the gate, on the bench, as far as a fork that is opened and then edited goes: a switch on a head
/// that moved answers `documents.base_moved` and a merge then works; on an unmoved head the switch moves the head,
/// and the undo puts it back once.
#[test]
fn on_the_bench_a_switch_on_a_moved_head_is_base_moved_a_merge_then_works_and_an_unmoved_switch_is_undone_once() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let forked = b.fork("birch", head, None);
    let on_fork = b.anchor("birch", forked.fork, "dawn");
    b.edit("birch", forked.fork, Placement::ReplaceQuotedSpan, &on_fork, "dusk").unwrap();
    let on_head = b.anchor("alder", head, "heron");
    b.edit("alder", head, Placement::ReplaceQuotedSpan, &on_head, "grey heron").unwrap();
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Switch })), words::BASE_MOVED);
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dawn", "a refused switch leaves the head");
    assert_eq!(b.tree(head, false).1[0].state, ForkState::Open, "and the fork open");
    b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge }).expect("a merge then works");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk");

    // An unmoved head: the switch moves it, and the undo puts it back once. The words the undo puts back are the
    // text door's (an undo of the old door's first text is refused until need DOCED-OP-SOURCES).
    let shallows = b.anchor("alder", head, "shallows");
    b.edit("alder", head, Placement::ReplaceQuotedSpan, &shallows, "shoals").unwrap();
    let second = b.fork("birch", head, None);
    let before = b.text(head);
    let on_fork = b.anchor("birch", second.fork, "shoals");
    b.edit("birch", second.fork, Placement::ReplaceQuotedSpan, &on_fork, "reeds").unwrap();
    let switched: Settled = b.call("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: second.fork, how: AcceptHow::Switch }).expect("the switch lands");
    assert_eq!(switched.forks[0].state, ForkState::Switched);
    assert_eq!(b.text(head).text, "the grey heron stood in the reeds at dusk", "the head reads as the fork");
    let head_move = switched.forks[0].head_move.expect("a switch writes a head move");
    let undone: Settled = b.call("alder", verbs::UNDO_ACCEPT, &UndoAcceptArgs { entity: head.entity, head_move }).expect("the undo lands");
    assert_eq!(b.text(head).text, before.text, "the head reads as before the accept");
    assert_eq!(b.text_at(head, switched.head.as_ref().unwrap()), "the grey heron stood in the reeds at dusk", "the accepted text stays readable at its version");
    assert_eq!(b.text_at(head, &before.version), before.text, "and the old head at its version");
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::UNDO_ACCEPT, &UndoAcceptArgs { entity: head.entity, head_move })), words::NO_SUCH_HEAD_MOVE, "the head goes back once");
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::UNDO_ACCEPT, &UndoAcceptArgs { entity: head.entity, head_move: undone.forks[0].head_move.unwrap() })), words::NO_SUCH_HEAD_MOVE, "an undo is not undone by an undo");
    let moves = b.tree(head, true).3;
    assert_eq!(moves.iter().filter(|m| m.how == HeadMoveHow::Undo).count(), 1, "a second head move records the undo");
    assert_eq!(moves.iter().filter(|m| m.undone).count(), 1);
}

/// Reading run 5, MED `body/mod.rs` line 183: a versioned read of the head checks the version against the other
/// lines, and used to read every unmerged fork whole to do it. A version every head of which the head's own live
/// read holds names no operation of another line: with three forks open that the version does not name, NO fork is
/// read. A version of one of them is still refused, after reading the forks (the cost that stays until the core's
/// line check, need DOCED-VERSION-OF-LINE).
#[test]
fn on_the_bench_a_head_version_read_with_three_unrelated_forks_open_reads_no_fork() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let mut last = None;
    for (who, quote, text) in [("birch", "dawn", "dusk"), ("cedar", "heron", "egret"), ("alder", "stood", "waded")] {
        let forked = b.fork(who, head, None);
        let on_fork = b.anchor(who, forked.fork, quote);
        last = Some(b.edit(who, forked.fork, Placement::ReplaceQuotedSpan, &on_fork, text).unwrap().after);
    }
    let at = b.text(head).version;
    let (answer, fork_reads) = b.read_counting_fork_reads(&ReadArgs::Text { document: head, at: Some(at) });
    assert!(answer.is_ok(), "the head's own version reads: {answer:?}");
    assert_eq!(fork_reads, 0, "a head version the head's live read holds reads no fork");
    let (answer, fork_reads) = b.read_counting_fork_reads(&ReadArgs::Text { document: head, at: last });
    assert_eq!(word(answer), words::NOT_SHOWN, "a fork's version is still no version of the head");
    assert!(fork_reads > 0, "that refusal still reads the forks until the core checks the line");
}

/// Sentence 8 of the gate, on the bench, its first clause: a reject and a withdraw archive the fork and a reopen
/// brings its text back; only the opener withdraws; nothing is deleted.
#[test]
fn on_the_bench_reject_and_withdraw_archive_the_fork_and_reopen_brings_its_text_back() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let forked = b.fork("birch", head, None);
    let on_fork = b.anchor("birch", forked.fork, "dawn");
    b.edit("birch", forked.fork, Placement::ReplaceQuotedSpan, &on_fork, "dusk").unwrap();
    let fork_text = b.text(forked.fork).text;

    assert_eq!(word(b.call::<_, Settled>("alder", verbs::WITHDRAW, &ForkRef { fork: forked.fork })), words::NOT_THE_OPENER);
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::REOPEN, &ForkRef { fork: forked.fork })), words::FORK_NOT_ARCHIVED);
    for (who, verb, state) in [("alder", verbs::REJECT, ForkState::Rejected), ("birch", verbs::WITHDRAW, ForkState::Withdrawn)] {
        let settled: Settled = b.call(who, verb.clone(), &ForkRef { fork: forked.fork }).expect("the fork is archived");
        assert_eq!((settled.forks[0].state, settled.forks[0].head_move, settled.head.clone()), (state, None, None));
        assert_eq!(b.text(head).text, HERON, "the head stays");
        assert!(b.tree(head, false).1.is_empty(), "an archived fork is out of the open forks");
        assert_eq!(b.tree(head, true).1[0].state, state, "and is listed with the archived");
        assert_eq!(word(b.call::<_, DocumentSeen>("alder", verbs::READ, &ReadArgs::Text { document: forked.fork, at: None })), words::FORK_NOT_OPEN);
        assert_eq!(word(b.call::<_, Settled>(who, verb, &ForkRef { fork: forked.fork })), words::FORK_NOT_OPEN);
        assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge })), words::FORK_NOT_OPEN);
        // The undo of a reopen (`documents.withdraw` by the one who reopened) restores the state the reopen undid,
        // rejected or withdrawn; nobody else but the opener withdraws; and it is taken back once.
        b.call::<_, Settled>("cedar", verbs::REOPEN, &ForkRef { fork: forked.fork }).expect("the fork is open again");
        assert_eq!(word(b.call::<_, Settled>("alder", verbs::WITHDRAW, &ForkRef { fork: forked.fork })), words::NOT_THE_OPENER);
        let taken_back: Settled = b.call("cedar", verbs::WITHDRAW, &ForkRef { fork: forked.fork }).expect("the reopen is taken back");
        assert_eq!((taken_back.forks[0].state, b.tree(head, true).1[0].state), (state, state), "the fork is archived again as it was");
        assert_eq!(word(b.call::<_, Settled>("cedar", verbs::WITHDRAW, &ForkRef { fork: forked.fork })), words::FORK_NOT_OPEN);
        let reopened: Settled = b.call("alder", verbs::REOPEN, &ForkRef { fork: forked.fork }).expect("the fork is open again");
        assert_eq!(reopened.forks[0].state, ForkState::Open);
        assert_eq!(b.text(forked.fork).text, fork_text, "its text is back");
    }
    // A settlement ends what a reopen left open: after a holder's reject, the one who reopened earlier takes
    // nothing back, and the opener's own withdraw of a reopened fork is a withdraw.
    b.call::<_, Settled>("alder", verbs::REJECT, &ForkRef { fork: forked.fork }).expect("a holder says no");
    b.call::<_, Settled>("cedar", verbs::REOPEN, &ForkRef { fork: forked.fork }).unwrap();
    let own: Settled = b.call("birch", verbs::WITHDRAW, &ForkRef { fork: forked.fork }).expect("the opener takes its fork back");
    assert_eq!(own.forks[0].state, ForkState::Withdrawn);
    b.call::<_, Settled>("alder", verbs::REOPEN, &ForkRef { fork: forked.fork }).unwrap();
    b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge }).expect("a reopened fork is accepted");
    assert_eq!(b.text(head).text, fork_text);
}

/// The forks of one proposal settle together, in one batch or none; with `documents.review.each_fork` on, an
/// accept names a verdict for each open fork.
#[test]
fn on_the_bench_the_forks_of_one_proposal_settle_together_and_each_fork_asks_a_verdict_for_each() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let first = b.fork("birch", head, None);
    // A fork joins a proposal of its own opener's only (old `forks.rs` line 617).
    assert_eq!(word(b.call::<_, Forked>("cedar", verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: Some(first.proposal), reason: None })), words::NO_SUCH_PROPOSAL);
    let second = b.fork("birch", head, Some(first.proposal));
    assert_eq!(second.proposal, first.proposal, "the second fork joined the proposal");
    assert_eq!(word(b.call::<_, Forked>("cedar", verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: Some(id("no such proposal")), reason: None })), words::NO_SUCH_PROPOSAL);
    let (a, c) = (b.anchor("birch", first.fork, "dawn"), b.anchor("birch", second.fork, "heron"));
    b.edit("birch", first.fork, Placement::ReplaceQuotedSpan, &a, "dusk").unwrap();
    b.edit("birch", second.fork, Placement::ReplaceQuotedSpan, &c, "egret").unwrap();
    let proposal = |each| AcceptArgs::Proposal { entity: head.entity, proposal: first.proposal, how: AcceptHow::Merge, each };

    b.settings.insert(keys::REVIEW_EACH_FORK, Value::Bool(true));
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &proposal(vec![(first.fork, Verdict::Accept(AcceptHow::Merge))]))), words::VERDICT_FOR_EACH_FORK);
    assert_eq!(b.text(head).text, HERON, "nothing landed");
    let settled: Settled = b.call("alder", verbs::ACCEPT, &proposal(vec![(first.fork, Verdict::Accept(AcceptHow::Merge)), (second.fork, Verdict::Reject)])).expect("a verdict for each fork");
    let state_of = |fork| settled.forks.iter().find(|f| f.fork == fork).map(|f| (f.state, f.head_move.is_some()));
    assert_eq!((state_of(first.fork), state_of(second.fork)), (Some((ForkState::Merged, true)), Some((ForkState::Rejected, false))));
    assert_eq!(settled.forks.len(), 2);
    assert_eq!(b.text(head).text, "the heron stood in the shallows at dusk", "the accepted fork landed, the rejected one did not");
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &proposal(Vec::new()))), words::NO_SUCH_PROPOSAL, "a settled proposal has no open fork");
    // A settled proposal is closed: no fork joins it again (old `forks.rs` line 617).
    assert_eq!(word(b.call::<_, Forked>("birch", verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: Some(first.proposal), reason: None })), words::NO_SUCH_PROPOSAL);
}

/// Sentence 6 of the gate, on the bench, for the texts: a reader the core does not show the entity gets nothing
/// from `documents.read` and `documents.anchor`, and opens no fork. (That the same reader is given no fork's row
/// and no proposal's reason is the view's cut by the reader rule, which only the Gate makes.)
#[test]
fn on_the_bench_a_reader_the_core_does_not_show_the_entity_gets_no_text_no_tree_and_no_anchor() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let forked = b.fork("birch", head, None);
    let anchor = b.anchor("alder", head, "heron");
    assert_eq!(b.text(head).text, HERON, "the one who is shown reads it");
    let hidden = |b: &mut Bench, args: ReadArgs| word(b.call_seeing::<_, DocumentSeen>("a stranger", false, verbs::READ, &args));
    assert_eq!(hidden(&mut b, ReadArgs::Text { document: head, at: None }), words::NOT_SHOWN);
    assert_eq!(hidden(&mut b, ReadArgs::Text { document: forked.fork, at: None }), words::NOT_SHOWN);
    assert_eq!(hidden(&mut b, ReadArgs::ForkAgainstHead { fork: forked.fork }), words::NOT_SHOWN);
    assert_eq!(hidden(&mut b, ReadArgs::Tree { entity: head.entity, archived: true }), words::NOT_SHOWN);
    assert_eq!(word(b.call_seeing::<_, AnchorSeen>("a stranger", false, verbs::ANCHOR, &AnchorArgs::Make { document: head, at: None, start: 0, end: 3 })), words::NOT_SHOWN);
    assert_eq!(word(b.call_seeing::<_, AnchorSeen>("a stranger", false, verbs::ANCHOR, &AnchorArgs::Resolve { anchor, document: head, at: None })), words::NOT_SHOWN);
    assert_eq!(word(b.call_seeing::<_, Forked>("a stranger", false, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None })), words::NOT_SHOWN);
    assert_eq!(b.tree(head, true).1.len(), 1, "no fork was opened by the one who is not shown");
}

/// `documents.write_whole`: a whole text read from a version the head has left is kept as a rewrite fork, so an
/// edit made on the head since stands and nothing it took out comes back (the lead's ruling on reading 7); a text
/// equal to its base writes nothing; on the head as it stands only the runs that differ are changed.
#[test]
fn on_the_bench_a_whole_new_text_from_a_moved_base_is_a_rewrite_fork_and_an_edit_made_on_the_head_since_stands() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let read = b.text(head);
    let on_head = b.anchor("alder", head, "heron");
    b.edit("alder", head, Placement::ReplaceQuotedSpan, &on_head, "grey heron").unwrap();
    let whole = WriteWholeArgs { entity: head.entity, base: Some(read.version.clone()), text: "the heron stood in the shallows at dusk".into(), proposal: None, reason: None, sources: Vec::new() };
    let written: WholeWritten = b.call("birch", verbs::WRITE_WHOLE, &whole).expect("the whole text is kept");
    assert!(matches!(&written, WholeWritten::RewriteFork { fork, .. } if fork.base == read.version), "{written:?}");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dawn", "the concurrent edit stands and the head is not written");
    let same = WriteWholeArgs { entity: head.entity, base: None, text: b.text(head).text, proposal: None, reason: None, sources: Vec::new() };
    assert_eq!(b.call::<_, WholeWritten>("birch", verbs::WRITE_WHOLE, &same).unwrap(), WholeWritten::SaysNothingNew);

    // Written on the head as it stands, the declared undo (the inverse edit) is made from the answer alone: an
    // anchor over what landed at the version after, replaced by what the version before read there.
    let stood = b.text(head);
    let again = WriteWholeArgs { entity: head.entity, base: None, text: "the grey heron waded through the shallows at dawn".into(), proposal: None, reason: None, sources: Vec::new() };
    let WholeWritten::MergedIntoHead { before, after, took, landed: Some(landed), .. } = b.call("birch", verbs::WRITE_WHOLE, &again).expect("the whole text lands") else { panic!("written on the head as it stood") };
    assert_eq!((&before, b.text(head).version), (&stood.version, after.clone()));
    let taken: String = b.text_at(head, &before).chars().skip(took.start as usize).take((took.end - took.start) as usize).collect();
    let AnchorSeen::Made(over) = b.call("birch", verbs::ANCHOR, &AnchorArgs::Make { document: head, at: Some(after), start: landed.start, end: landed.end }).unwrap() else { panic!("an anchor") };
    assert_eq!((over.quote.as_str(), taken.as_str()), ("waded through", "stood in"));
    b.edit("birch", head, Placement::ReplaceQuotedSpan, &over, &taken).expect("the inverse edit lands");
    assert_eq!(b.text(head).text, stood.text, "the text is back");
}

/// The numbered fixes of the old edit verbs, on the bench. FIX 9848: the edits of one call are one operation,
/// however many, and a refused later edit rolls back the set. FIX 7790: the operation names the rows its writer
/// read for it, and a source the writer is not shown refuses the call. FIX 853: an anchor whose hash does not
/// prove its quote is no anchor.
#[test]
fn on_the_bench_the_edits_of_one_call_land_as_one_or_not_at_all_and_name_their_sources_and_a_forged_anchor_is_refused() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let (heron, dawn) = (b.anchor("alder", head, "heron"), b.anchor("alder", head, "dawn"));
    let stale = heron.clone();
    let edit = |placement, anchor: &Anchor, text: &str| AnchoredEdit { placement, anchor: anchor.clone(), text: text.into() };

    // Two edits in one call: one version after, both in the read.
    let source = crate::body::entity_key(b.page("page/source", "what the writer read").entity);
    let both = EditArgs { document: head, edits: vec![edit(Placement::ReplaceQuotedSpan, &heron, "grey heron"), edit(Placement::ReplaceQuotedSpan, &dawn, "dusk")], sources: vec![source.clone()] };
    let edited: Edited = b.call("alder", verbs::EDIT, &both).expect("both edits land");
    assert_eq!((edited.taken_out, edited.said_new, edited.after.heads.len()), (vec!["heron".to_string(), "dawn".to_string()], vec![true, true], 1), "one operation for the two edits");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk");

    // A good edit and then a detached one: the call is refused and the good one did not land.
    let shallows = b.anchor("alder", head, "shallows");
    let set = EditArgs { document: head, edits: vec![edit(Placement::ReplaceQuotedSpan, &shallows, "reeds"), edit(Placement::ReplaceQuotedSpan, &stale, "egret")], sources: Vec::new() };
    assert_eq!(word(b.call::<_, Edited>("alder", verbs::EDIT, &set)), words::ANCHOR_DETACHED);
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk", "a refused later edit rolls back the set");

    // Two replaces of one call whose spans overlap: the second's span is changed by the first, as the old verb
    // found it when it applied them one after another. Nothing lands.
    let (stood_in, in_the) = (b.anchor("alder", head, "stood in"), b.anchor("alder", head, "in the"));
    let overlap = EditArgs { document: head, edits: vec![edit(Placement::ReplaceQuotedSpan, &stood_in, "waded through"), edit(Placement::ReplaceQuotedSpan, &in_the, "by the")], sources: Vec::new() };
    assert_eq!(word(b.call::<_, Edited>("alder", verbs::EDIT, &overlap)), words::ANCHOR_DETACHED);
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk");

    // An insert that lands inside the span a LATER replace of the call quotes: the old verb, one after another,
    // found that span no longer reading its quote. Nothing lands.
    let stood = b.anchor("alder", head, "stood");
    let inside = EditArgs { document: head, edits: vec![edit(Placement::InsertAfterAnchor, &stood, " still"), edit(Placement::ReplaceQuotedSpan, &stood_in, "waded through")], sources: Vec::new() };
    assert_eq!(word(b.call::<_, Edited>("alder", verbs::EDIT, &inside)), words::ANCHOR_DETACHED);
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk");

    // A source that is no row the writer is shown refuses the call with the core's own word, and nothing lands.
    let unseen = RowKey::new(TABLE_ENTITY, id("no such row").to_stored().to_vec());
    let from_nowhere = EditArgs { document: head, edits: vec![edit(Placement::ReplaceQuotedSpan, &shallows, "reeds")], sources: vec![unseen] };
    let refusal = b.call::<_, Edited>("alder", verbs::EDIT, &from_nowhere).expect_err("a source that is not shown");
    assert!(refusal.word.as_str().starts_with("memory."), "the core's own word passes through: {refusal:?}");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk");

    // A forged anchor: the quote was changed and the hash was not.
    let forged = Anchor { quote: "shallow".into(), ..shallows.clone() };
    assert_eq!(word(b.edit("alder", head, Placement::InsertAfterAnchor, &forged, "x")), words::INPUT_UNREADABLE);
    assert_eq!(word(b.call::<_, AnchorSeen>("alder", verbs::ANCHOR, &AnchorArgs::Resolve { anchor: forged, document: head, at: None })), words::INPUT_UNREADABLE);
    // A span past the end makes no anchor.
    assert_eq!(word(b.call::<_, AnchorSeen>("alder", verbs::ANCHOR, &AnchorArgs::Make { document: head, at: None, start: 3, end: 999 })), words::SPAN_OUT_OF_BOUNDS);
    assert_eq!(word(b.call::<_, AnchorSeen>("alder", verbs::ANCHOR, &AnchorArgs::Make { document: head, at: None, start: 5, end: 3 })), words::SPAN_OUT_OF_BOUNDS);
}

/// One settlement for each fork, also for two acts that read the fork open at the same moment (a held accept
/// that resumes beside a reject): each batch holds only while the fork's row is as its act read it, so the second
/// does not land and the head moves once.
#[test]
fn on_the_bench_two_settlements_made_from_one_reading_do_not_both_land() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let forked = b.fork("birch", head, None);
    let on_fork = b.anchor("birch", forked.fork, "dawn");
    b.edit("birch", forked.fork, Placement::ReplaceQuotedSpan, &on_fork, "dusk").unwrap();
    let (merge, merge_stamp) = b.run("alder", true, verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge }).expect("the merge is planned");
    let (reject, reject_stamp) = b.run("cedar", true, verbs::REJECT, &ForkRef { fork: forked.fork }).expect("the reject is planned from the same reading");
    b.write.apply(Change::from_batch(reject.batch, &reject_stamp)).expect("the first lands");
    assert!(b.write.apply(Change::from_batch(merge.batch, &merge_stamp)).is_err(), "the second was made on a row that changed since: it does not land");
    assert_eq!(b.text(head).text, HERON, "the head did not move");
    let (_, forks, _, moves) = b.tree(head, true);
    assert_eq!((forks[0].state, moves.len()), (ForkState::Rejected, 0));
}

/// An accept walks its forks in order on the head as it moves it. One accept brings ONE fork into the head (the
/// core cannot yet make a second import of a batch see the first, need DOCED-IMPORT-BATCH): one verdict for a
/// proposal of two forks is refused by a word that names the need and NOTHING is recorded; a switch of the second
/// fork meets the head the first moved. Accepted one by one, each head move names the true version before and
/// after its step, the last one's `after` is the head, and the undo puts back exactly one accept.
#[test]
fn on_the_bench_an_accept_brings_one_fork_in_and_forks_accepted_one_by_one_chain_their_head_moves_and_undo_one() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let first = b.fork("birch", head, None);
    let second = b.fork("birch", head, Some(first.proposal));
    let (a, c) = (b.anchor("birch", first.fork, "dawn"), b.anchor("birch", second.fork, "heron"));
    b.edit("birch", first.fork, Placement::ReplaceQuotedSpan, &a, "dusk").unwrap();
    b.edit("birch", second.fork, Placement::ReplaceQuotedSpan, &c, "egret").unwrap();
    let start = b.text(head).version;
    let whole = |how| AcceptArgs::Proposal { entity: head.entity, proposal: first.proposal, how, each: Vec::new() };
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &whole(AcceptHow::Merge))), words::ONE_FORK_IN_AN_ACCEPT);
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &whole(AcceptHow::Switch))), words::BASE_MOVED, "the second switch meets the head the first moved");
    let (now, forks, _, moves) = b.tree(head, true);
    assert_eq!((b.text(head).text.as_str(), now == start, moves.len()), (HERON, true, 0), "a refused accept records nothing");
    assert!(forks.len() == 2 && forks.iter().all(|f| f.state == ForkState::Open), "and both forks are open: {forks:?}");

    // One by one: the first merge moves the head; a switch of the second then meets a moved head; its merge
    // merges onto the head the first left.
    let one: Settled = b.call("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: first.fork, how: AcceptHow::Merge }).expect("the first fork comes in");
    let after_one = b.text(head);
    assert_eq!((after_one.text.as_str(), one.head.as_ref()), ("the heron stood in the shallows at dusk", Some(&after_one.version)));
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::ACCEPT, &AcceptArgs::Fork { fork: second.fork, how: AcceptHow::Switch })), words::BASE_MOVED);
    let two: Settled = b.call("alder", verbs::ACCEPT, &whole(AcceptHow::Merge)).expect("the proposal's last open fork comes in");
    let (now, _, _, moves) = b.tree(head, true);
    assert_eq!(b.text(head).text, "the egret stood in the shallows at dusk", "both forks' edits stand in the head");
    let move_of = |settled: &Settled| moves.iter().find(|m| Some(m.head_move) == settled.forks[0].head_move).expect("the accept's head move").clone();
    let (first_move, second_move) = (move_of(&one), move_of(&two));
    assert_eq!((&first_move.before, &first_move.after), (&start, &after_one.version), "the first step, as it happened");
    assert_eq!((&second_move.before, &second_move.after, two.head.as_ref()), (&after_one.version, &now, Some(&now)), "the second starts where the first ended and ends at the head");
    assert_eq!(moves.len(), 2);

    // The undo puts back exactly one accept: the last. The first is no longer the head and stays.
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::UNDO_ACCEPT, &UndoAcceptArgs { entity: head.entity, head_move: first_move.head_move })), words::BASE_MOVED);
    // The last accept took out the first text's `heron`, the old door's: its undo cannot name the rows those words
    // were written from, and is refused, nothing written (need DOCED-OP-SOURCES; the undo of the text door's words
    // is the bench's switch above and the door's sentence 3).
    assert_eq!(word(b.call::<_, Settled>("alder", verbs::UNDO_ACCEPT, &UndoAcceptArgs { entity: head.entity, head_move: second_move.head_move })), words::RESTORED_TEXT_SOURCES_NOT_SHOWN);
    assert_eq!(b.text(head).text, "the egret stood in the shallows at dusk", "the refused undo wrote nothing");
}

/// `documents.write_whole` with `documents.diff.wait` 0 goes the way of a rewrite fork and reads the CALLER'S
/// proposal by the rule of a join (old `verbs.rs` lines 271 to 276): another's proposal is refused. The fork opens
/// WITH its whole text in one move of the core's (`fork_at_and_edit`), joins the caller's proposal, and the answer
/// names `documents.withdraw` as what takes it back; the head is not written.
#[test]
fn on_the_bench_a_whole_text_with_no_wait_joins_the_callers_proposal_as_a_rewrite_fork_with_its_text() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let first = b.fork("birch", head, None);
    b.settings.insert(keys::DIFF_WAIT, Value::Int(0));
    let whole = |text: &str, proposal| WriteWholeArgs { entity: head.entity, base: None, text: text.into(), proposal, reason: None, sources: Vec::new() };
    assert_eq!(word(b.call::<_, WholeWritten>("cedar", verbs::WRITE_WHOLE, &whole("the egret stood", Some(first.proposal)))), words::NO_SUCH_PROPOSAL, "a proposal of its own opener's only");
    let written = b.call::<_, WholeWritten>("birch", verbs::WRITE_WHOLE, &whole("the egret stood in the shallows at dawn", Some(first.proposal))).expect("a rewrite fork with its text");
    let WholeWritten::RewriteFork { fork, taken_back_by } = written else { panic!("a rewrite fork: {written:?}") };
    assert_eq!((fork.proposal, taken_back_by), (first.proposal, verbs::WITHDRAW), "it joined the caller's proposal and names its true undo");
    assert_eq!(b.text(fork.fork).text, "the egret stood in the shallows at dawn", "the fork holds the whole text");
    assert_eq!((b.text(head).text.as_str(), b.tree(head, true).1.len()), (HERON, 2), "the head is as it was; two forks stand");
}

/// The words of a text with the place of each, in characters.
fn spans_of(words: &[String]) -> (String, Vec<(u32, u32)>) {
    let (mut text, mut spans) = (String::new(), Vec::new());
    for (at, word) in words.iter().enumerate() {
        // One space between two words, also beside a word that an edit emptied.
        if at > 0 {
            text.push(' ');
        }
        let start = text.chars().count() as u32;
        text.push_str(word);
        spans.push((start, text.chars().count() as u32));
    }
    (text, spans)
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]

    /// Sentence 1's second and third clauses as a property against the core's cursors (the anchor cases of the old
    /// `verbs.rs` and `pins.rs`): whatever another writer replaces BESIDE an anchor's span, before it or after it,
    /// with a longer, a shorter or an empty text, the anchor still resolves to its span and a replace lands on
    /// exactly that span; whatever is replaced INSIDE the span, the anchor is detached, the original quote is kept
    /// and the replace writes nothing.
    #[test]
    fn on_the_bench_an_anchor_follows_its_span_through_an_edit_beside_it_and_is_detached_by_one_inside_it(
        words in proptest::collection::vec("[a-zé]{1,6}", 3..9),
        (pick, other) in (0usize..64, 1usize..64),
        put in "[A-Zß]{0,5}",
        inside in proptest::prelude::any::<bool>(),
    ) {
        let (text, spans) = spans_of(&words);
        let anchored = pick % words.len();
        // The other writer's word: the anchored one itself, or any other.
        let edited = if inside { anchored } else { (anchored + 1 + other % (words.len() - 1)) % words.len() };
        // Inside the span the new text always differs from the old, so the span is really changed.
        let put = if inside { format!("{put}!") } else { put };
        let mut b = Bench::new();
        let head = b.page("page/property", &text);
        let make = |b: &mut Bench, who: &str, (start, end): (u32, u32)| match b.call(who, verbs::ANCHOR, &AnchorArgs::Make { document: head, at: None, start, end }).expect("the anchor is made") {
            AnchorSeen::Made(anchor) => anchor,
            other => panic!("an anchor was asked for: {other:?}"),
        };
        let (mine, theirs) = (make(&mut b, "alder", spans[anchored]), make(&mut b, "birch", spans[edited]));
        proptest::prop_assert_eq!(&mine.quote, &words[anchored]);
        b.edit("birch", head, Placement::ReplaceQuotedSpan, &theirs, &put).expect("the other writer's replace lands");
        let mut after = words.clone();
        after[edited] = put.clone();
        let (now, places) = spans_of(&after);
        proptest::prop_assert_eq!(&b.text(head).text, &now);

        let resolved: AnchorSeen = b.call("alder", verbs::ANCHOR, &AnchorArgs::Resolve { anchor: mine.clone(), document: head, at: None }).unwrap();
        let replaced = b.edit("alder", head, Placement::ReplaceQuotedSpan, &mine, "MINE");
        if inside {
            proptest::prop_assert!(matches!(&resolved, AnchorSeen::Detached { quote, .. } if quote == &words[anchored]), "{:?}", resolved);
            proptest::prop_assert_eq!(replaced.expect_err("a detached anchor replaces nothing").word, words::ANCHOR_DETACHED);
            proptest::prop_assert_eq!(&b.text(head).text, &now);
        } else {
            let (start, end) = places[anchored];
            proptest::prop_assert!(matches!(&resolved, AnchorSeen::Live { start: s, end: e, quote, .. } if (*s, *e) == (start, end) && quote == &words[anchored]), "{:?} is not {}..{}", resolved, start, end);
            proptest::prop_assert_eq!(replaced.expect("the replace follows its span").taken_out, vec![words[anchored].clone()]);
            after[anchored] = "MINE".into();
            proptest::prop_assert_eq!(&b.text(head).text, &spans_of(&after).0);
        }
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    /// The declared undo of `documents.edit`, on the core's real text layer: any edits of one call (replaces,
    /// inserts and appends at any words, also two at one place), then the inverse edit made from the ANSWER ALONE
    /// (an anchor over each landed span at the version after, replaced by what the edit took out, from the last
    /// span to the first), gives the text back. Each landed span reads its edit's text at the version after.
    #[test]
    fn on_the_bench_the_inverse_edit_made_from_an_edits_answer_alone_gives_the_text_back(
        words in proptest::collection::vec("[a-zé]{1,6}", 3..9),
        asked in proptest::collection::vec((proptest::prelude::any::<proptest::sample::Index>(), 0..3usize, "[A-Zé]{0,4}"), 1..6),
    ) {
        let (text, spans) = spans_of(&words);
        let mut b = Bench::new();
        let head = b.page("page/words", &text);
        let made = |b: &mut Bench, at: Option<Version>, (start, end): (u32, u32)| match b.call("alder", verbs::ANCHOR, &AnchorArgs::Make { document: head, at, start, end }).expect("the anchor is made") {
            AnchorSeen::Made(anchor) => anchor,
            other => panic!("an anchor was asked for: {other:?}"),
        };
        let edits: Vec<AnchoredEdit> = asked.iter().map(|(word, placement, text)| AnchoredEdit { placement: [Placement::ReplaceQuotedSpan, Placement::InsertAfterAnchor, Placement::AppendToSection][*placement], anchor: made(&mut b, None, spans[word.index(spans.len())]), text: text.clone() }).collect();
        match b.call::<_, Edited>("alder", verbs::EDIT, &EditArgs { document: head, edits: edits.clone(), sources: Vec::new() }) {
            // Two edits of the call met (FIX 9848): the set is rolled back.
            Err(refusal) => {
                proptest::prop_assert_eq!(refusal.word, words::ANCHOR_DETACHED);
                proptest::prop_assert_eq!(&b.text(head).text, &text);
            }
            Ok(edited) => {
                let after: Vec<char> = b.text_at(head, &edited.after).chars().collect();
                proptest::prop_assert_eq!(edited.landed.iter().map(Option::is_some).collect::<Vec<_>>(), edited.said_new.clone());
                let mut inverse = Vec::new();
                for ((edit, landed), taken_out) in edits.iter().zip(&edited.landed).zip(&edited.taken_out) {
                    let Some(span) = landed else { continue };
                    proptest::prop_assert_eq!(after[span.start as usize..span.end as usize].iter().collect::<String>(), edit.text.clone(), "the landed span reads the edit's text");
                    inverse.push((*span, AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor: made(&mut b, Some(edited.after.clone()), (span.start, span.end)), text: taken_out.clone() }));
                }
                inverse.sort_by_key(|(span, _)| std::cmp::Reverse((span.start, span.end)));
                let undone: Edited = b.call("alder", verbs::EDIT, &EditArgs { document: head, edits: inverse.into_iter().map(|(_, edit)| edit).collect(), sources: Vec::new() }).expect("the inverse edit lands");
                proptest::prop_assert_eq!(&undone.before, &edited.after);
                proptest::prop_assert_eq!(&b.text(head).text, &text, "the text is back");
            }
        }
    }
}

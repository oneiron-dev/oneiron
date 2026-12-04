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
struct Core<'a>(ScopedMemory<'a>);

impl CoreCalls for Core<'_> {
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

    // An unmoved head: the switch moves it, and the undo puts it back once.
    let second = b.fork("birch", head, None);
    let before = b.text(head);
    let on_fork = b.anchor("birch", second.fork, "shallows");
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
        let reopened: Settled = b.call("alder", verbs::REOPEN, &ForkRef { fork: forked.fork }).expect("the fork is open again");
        assert_eq!(reopened.forks[0].state, ForkState::Open);
        assert_eq!(b.text(forked.fork).text, fork_text, "its text is back");
    }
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

/// `documents.write_whole`: the smallest change is made on the version the writer read, so an edit made on the
/// head since stands beside it; a text equal to its base writes nothing.
#[test]
fn on_the_bench_a_whole_new_text_is_one_small_change_and_an_edit_made_on_the_head_since_stands_beside_it() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let read = b.text(head);
    let on_head = b.anchor("alder", head, "heron");
    b.edit("alder", head, Placement::ReplaceQuotedSpan, &on_head, "grey heron").unwrap();
    let whole = WriteWholeArgs { entity: head.entity, base: Some(read.version.clone()), text: "the heron stood in the shallows at dusk".into(), reason: None, sources: Vec::new() };
    let written: WholeWritten = b.call("birch", verbs::WRITE_WHOLE, &whole).expect("the whole text lands");
    assert!(matches!(written, WholeWritten::MergedIntoHead { .. }), "{written:?}");
    assert_eq!(b.text(head).text, "the grey heron stood in the shallows at dusk", "the concurrent edit is not overwritten");
    let same = WriteWholeArgs { entity: head.entity, base: None, text: b.text(head).text, reason: None, sources: Vec::new() };
    assert_eq!(b.call::<_, WholeWritten>("birch", verbs::WRITE_WHOLE, &same).unwrap(), WholeWritten::SaysNothingNew);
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

/// With one verdict for the whole proposal (`documents.review.each_fork` off, the default), every open fork of it
/// is merged in ONE batch: both forks' edits stand in the head, and each fork has its head move.
#[test]
fn on_the_bench_one_verdict_merges_every_open_fork_of_a_proposal_in_one_batch() {
    let mut b = Bench::new();
    let head = b.page("page/heron", HERON);
    let first = b.fork("birch", head, None);
    let second = b.fork("birch", head, Some(first.proposal));
    let (a, c) = (b.anchor("birch", first.fork, "dawn"), b.anchor("birch", second.fork, "heron"));
    b.edit("birch", first.fork, Placement::ReplaceQuotedSpan, &a, "dusk").unwrap();
    b.edit("birch", second.fork, Placement::ReplaceQuotedSpan, &c, "egret").unwrap();
    let settled: Settled = b.call("alder", verbs::ACCEPT, &AcceptArgs::Proposal { entity: head.entity, proposal: first.proposal, how: AcceptHow::Merge, each: Vec::new() }).expect("the proposal is accepted whole");
    assert!(settled.forks.len() == 2 && settled.forks.iter().all(|f| f.state == ForkState::Merged && f.head_move.is_some()), "{settled:?}");
    assert_eq!(b.text(head).text, "the egret stood in the shallows at dusk", "both forks' edits stand in the head");
    assert_eq!(b.tree(head, true).3.len(), 2, "a head move for each fork");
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

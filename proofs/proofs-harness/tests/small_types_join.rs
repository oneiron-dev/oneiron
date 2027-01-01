//! Each law accepts an example and catches a planted fault through its public API.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, ContentHash, CoreCalls, HookOutcome, HookPoint, InnerCall, Pin, VerbDecl, Version,
};
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{BlobHash, ByteRange, Row, RowKey, Stamp, View};
use proofs_harness::proptest::collection::{btree_set, vec};
use proofs_harness::proptest::prelude::*;
use proofs_harness::twin_vaults::{Body, ModelTwins, ModelView};
use proofs_harness::{Held, change_whole, fold_stored, it_ends, join, laws, one_form, twin_vaults, two_copies, used_once};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn found(held: Held, rule: &str) {
    let fault = held.expect_err("the harness did not find the planted fault").to_string();
    assert!(fault.contains(rule), "the harness found another fault than the planted one: {fault}");
}

// H1 laws

#[derive(Clone, Copy, Debug, PartialEq)]
struct Level(u8);
impl laws::Meet for Level {
    fn meet(&self, other: &Self) -> Option<Self> {
        Some(Self(self.0.min(other.0)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FirstStands(u8);
impl laws::Meet for FirstStands {
    fn meet(&self, _: &Self) -> Option<Self> {
        Some(*self)
    }
}

/// A stretch of moments; two that share no moment have no meet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stretch {
    from: u8,
    until: u8,
}
impl laws::Meet for Stretch {
    fn meet(&self, other: &Stretch) -> Option<Stretch> {
        let (from, until) = (self.from.max(other.from), self.until.min(other.until));
        (from < until).then_some(Stretch { from, until })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Seen8(BTreeSet<u8>);
impl laws::Join for Seen8 {
    fn join(&self, other: &Seen8) -> Seen8 {
        Seen8(self.0.union(&other.0).copied().collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Amount(u64);
impl laws::Monoid for Amount {
    const ANY_ORDER: bool = true;
    fn nothing() -> Amount {
        Amount(0)
    }
    fn add(&self, other: &Amount) -> Amount {
        Amount(self.0 + other.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Feed<const COMMUTATIVE: bool = false>(Vec<u8>);
impl<const COMMUTATIVE: bool> laws::Monoid for Feed<COMMUTATIVE> {
    const ANY_ORDER: bool = COMMUTATIVE;
    fn nothing() -> Self {
        Self(Vec::new())
    }
    fn add(&self, other: &Self) -> Self {
        Self([self.0.as_slice(), other.0.as_slice()].concat())
    }
}

// Appending instead of deduplicating counts a replay twice.
impl laws::Join for Feed {
    fn join(&self, other: &Self) -> Self {
        laws::Monoid::add(self, other)
    }
}

fn levels() -> impl Strategy<Value = Level> + Clone {
    (0u8..5).prop_map(Level)
}
fn stretches() -> impl Strategy<Value = Stretch> + Clone {
    (0u8..8, 1u8..8).prop_map(|(from, long)| Stretch { from, until: from + long })
}
fn feeds() -> impl Strategy<Value = Feed> + Clone {
    vec(any::<u8>(), 0..4).prop_map(Feed)
}
fn cap_at_3(level: &Level) -> Level {
    Level(level.0.min(3))
}

join!(h1_meet_level: laws::meet(levels()));
join!(h1_meet_stretch: laws::meet(stretches()));
join!(h1_join_seen: laws::join(btree_set(0u8..6, 0..4).prop_map(Seen8)));
join!(h1_monoid_amount: laws::monoid((0u64..1000).prop_map(Amount)));
join!(h1_monoid_feed: laws::monoid(feeds()));
join!(h1_monotone_cap: laws::monotone(levels(), cap_at_3));
join!(h1_idempotent_cap: laws::idempotent(levels(), cap_at_3));
join!(h1_homomorphism_feed_length: laws::homomorphism(feeds(), |feed: &Feed| Amount(feed.0.len() as u64)));
join!(h1_commute_two_caps: laws::commute(levels(), cap_at_3, |level: &Level| Level(level.0.min(1))));

#[test]
fn h1_finds_planted_faults() {
    found(laws::meet((0u8..5).prop_map(FirstStands)), "the side a value stands on");
    found(laws::monoid(vec(any::<u8>(), 0..4).prop_map(Feed::<true>)), "the order of its parts");
    found(laws::join(feeds()), "the join");
    found(laws::idempotent(levels(), |level: &Level| Level(level.0 + 1)), "the second time");
    found(laws::monotone(levels(), |level: &Level| Level(4 - level.0)), "a narrower value went to a wider one");
    found(laws::homomorphism(feeds(), |feed: &Feed| Amount(feed.0.len() as u64 + 1)), "nothing did not go to nothing");
    found(laws::commute(levels(), cap_at_3, |level: &Level| Level(level.0 + 1)), "in the other order");
}

// H2 two copies

struct Roster<const OVERWRITE: bool = false>;
impl<const OVERWRITE: bool> two_copies::Apart for Roster<OVERWRITE> {
    type Copy = (BTreeSet<u8>, BTreeSet<u8>);
    type Move = (bool, u8);
    type Sent = Self::Copy;
    type Shown = BTreeSet<u8>;
    fn start() -> (Self::Copy, Self::Copy) {
        Default::default()
    }
    fn moves() -> BoxedStrategy<Self::Move> {
        (any::<bool>(), 0u8..4).boxed()
    }
    fn make(copy: &mut Self::Copy, (add, member): &Self::Move) {
        if *add { copy.0.insert(*member) } else { copy.1.insert(*member) };
    }
    fn send(copy: &Self::Copy) -> Self::Copy {
        copy.clone()
    }
    fn receive(copy: &mut Self::Copy, sent: &Self::Copy) {
        if OVERWRITE {
            copy.clone_from(sent);
        } else {
            copy.0.extend(&sent.0);
            copy.1.extend(&sent.1);
        }
    }
    fn shown(copy: &Self::Copy) -> BTreeSet<u8> {
        copy.0.difference(&copy.1).copied().collect()
    }
    fn rules(_: &Self::Copy) -> Result<(), String> {
        Ok(())
    }
}

join!(h2_roster_where_a_remove_wins: two_copies::converge::<Roster>());

#[test]
fn h2_finds_a_planted_fault() {
    found(two_copies::converge::<Roster<true>>(), "the two copies differ after they met");
}

// H3 used once

struct Pass<const MULTIPLE: bool = false>;
impl<const MULTIPLE: bool> used_once::UsedOnce for Pass<MULTIPLE> {
    type Held = Option<u8>;
    type Taker = u8;
    type Outcome = u8;
    fn fresh() -> Option<u8> {
        None
    }
    fn takers() -> BoxedStrategy<u8> {
        (0u8..4).boxed()
    }
    fn take(held: &mut Option<u8>, taker: &u8) -> Option<u8> {
        (MULTIPLE || held.get_or_insert(*taker) == taker).then_some(*taker)
    }
}

join!(h3_one_time_pass: used_once::at_most_one::<Pass>());

#[test]
fn h3_finds_a_planted_fault() {
    found(used_once::at_most_one::<Pass<true>>(), "a second taker took what was taken");
}

// H4 twin vaults

const PURPOSE: Purpose = Purpose::new("proof.small");
const NOTES: Name = Name::new("proof.note");
const GET: Name = Name::new("proof.note.get");
const COUNT: Name = Name::new("proof.note.count");
const NOT_THERE: Name = Name::new("proof.not_there");

fn id(text: &str) -> Id {
    Id::of(PURPOSE, &[text.as_bytes()])
}
fn key(number: u8) -> RowKey {
    RowKey::new(NOTES, [number])
}
fn notes(world: &str, entries: Vec<(u8, u8)>) -> Vec<(RowKey, Row)> {
    let stamp = Stamp { who: id("someone"), when: Moment(0), basis: id("act"), machine: id("machine") };
    let place = Place::whole_world(id(world));
    entries.into_iter().map(|(n, byte)| {
        (key(n), Row { kind: NOTES, place, stamp, body: vec![byte], readers: None })
    }).collect()
}

fn narrowed(vault: &ModelView) -> ModelView {
    let open = id("open");
    let rows = BTreeMap::from_iter(vault.rows.iter()
        .filter(|(_, row)| row.place.world == open)
        .map(|(key, row)| (key.clone(), row.clone())));
    ModelView { seq: rows.len() as u64, rows }
}

fn twins(narrow: fn(&ModelView) -> ModelView) -> impl Strategy<Value = ModelTwins> {
    let open = vec((0u8..8, any::<u8>()), 0..6);
    let closed = vec((8u8..16, any::<u8>()), 0..6);
    (open, closed, vec(16u8..20, 0..3)).prop_map(move |(open, closed, absent)| {
        let absent = absent.into_iter().map(key).collect();
        ModelTwins::weave(notes("open", open), notes("closed", closed), absent, narrow)
    })
}

struct NotesBody;
impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        Pin { name: Name::new("proof"), version: Version::new(0, 0, 1), hash: ContentHash::of(b"proof") }
    }
    fn call(&self, name: &Name, _: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let output = if *name == GET {
            view.get(&RowKey::new(NOTES, input)).ok_or_else(|| Refusal::new(NOT_THERE, "there is no such note"))?.body
        } else {
            [view.scan(&NOTES, &[]).len() as u64, view.seq()].iter().flat_map(|n| n.to_be_bytes()).collect()
        };
        Ok(Answer { output, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct NothingAsked;
impl CoreCalls for NothingAsked {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        panic!("unexpected verb")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        panic!("unexpected blob write")
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        panic!("unexpected blob read")
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        panic!("unexpected fill")
    }
    fn call_port(&self, _: &core_pack_api::PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> core_pack_api::PortAnswer {
        panic!("unexpected port")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        panic!("unexpected memory call")
    }
}

fn notes_verb_over(decl: VerbDecl, narrow: fn(&ModelView) -> ModelView) -> Held {
    let cx = ActContext {
        actor: Holder::person(id("reader")),
        for_whom: Holder::person(id("reader")),
        place: Place::whole_world(id("open")),
        settings: BTreeMap::new(),
        at: Moment(0),
        act: id("act"),
        scope: ScopeValue::nothing(id("reader"), Moment(0)),
    };
    let verb = Body { decl, body: &NotesBody, cx: &cx, core: &NothingAsked, questions: |about| vec![about.key.clone()] };
    twin_vaults::same_bytes(&verb, twins(narrow))
}
fn read(name: Name) -> VerbDecl {
    VerbDecl::read(name, Name::new("proof.note.key"), Name::new("proof.note.bytes"))
}

join!(h4_get_note: notes_verb_over(read(GET), narrowed));
join!(h4_count_notes: notes_verb_over(read(COUNT), narrowed));

#[test]
fn h4_finds_planted_faults() {
    let told = "told the reader of rows it may not read";
    found(notes_verb_over(read(GET), ModelView::clone), told);
    // NI-12: even with filtered rows, the global commit number reveals hidden writes.
    let leaks_seq = |vault: &ModelView| ModelView { seq: vault.seq, ..narrowed(vault) };
    found(notes_verb_over(read(COUNT), leaks_seq), told);
    let write = VerbDecl::write(
        GET, Name::new("proof.note.key"), Name::new("proof.note.bytes"),
        Name::new("proof.class"), core_pack_api::Undo::OneWay, &[],
    );
    found(notes_verb_over(write, narrowed), "is declared as a write");
}

// H5 fold equals stored

struct TotalLength<const SUBTRACTS: bool, const MADE_AGAIN: bool>;
impl<const SUBTRACTS: bool, const MADE_AGAIN: bool> fold_stored::KeptView for TotalLength<SUBTRACTS, MADE_AGAIN> {
    type State = (BTreeMap<u8, u32>, u64);
    type Kept = u64;
    type Act = (u8, Option<u32>);
    fn start() -> Self::State {
        Default::default()
    }
    fn acts() -> BoxedStrategy<Self::Act> {
        (0u8..5, prop::option::of(0u32..100)).boxed()
    }
    fn apply((rows, total): &mut Self::State, (key, length): &Self::Act) {
        let before = match length {
            Some(length) => rows.insert(*key, *length).filter(|_| SUBTRACTS),
            None => rows.remove(key),
        };
        *total = *total - u64::from(before.unwrap_or(0)) + u64::from(length.unwrap_or(0));
    }
    fn stored(state: &Self::State) -> u64 {
        state.1
    }
    fn fold((rows, _): &Self::State) -> u64 {
        rows.values().map(|length| u64::from(*length)).sum()
    }
    fn back_in(mut state: Self::State) -> Self::State {
        state.1 = if MADE_AGAIN { Self::fold(&state) } else { 0 };
        state
    }
}

join!(h5_total_length: fold_stored::equals::<TotalLength<true, true>>());

#[test]
fn h5_finds_planted_faults() {
    found(fold_stored::equals::<TotalLength<false, true>>(), "differs from the fold of the ground rows");
    found(fold_stored::equals::<TotalLength<true, false>>(), "after a way back in");
}

// H6 change equals whole

enum ListMessage {
    Whole(BTreeSet<u8>),
    Change { from: BTreeSet<u8>, edit: Option<(bool, u8)> },
}

struct ReceiptList<const CHECKS_FROM: bool, const TELLS_LEAVES: bool>;
impl<const CHECKS_FROM: bool, const TELLS_LEAVES: bool> change_whole::Sent for ReceiptList<CHECKS_FROM, TELLS_LEAVES> {
    type Source = BTreeSet<u8>;
    type Whole = BTreeSet<u8>;
    type Step = (bool, u8);
    type Message = ListMessage;
    type Reader = Option<BTreeSet<u8>>;
    fn start() -> BTreeSet<u8> {
        BTreeSet::new()
    }
    fn steps() -> BoxedStrategy<(bool, u8)> {
        (any::<bool>(), 0u8..5).boxed()
    }
    fn step(list: &mut Self::Source, &(put, receipt): &Self::Step) -> Option<ListMessage> {
        let from = list.clone();
        let changed = if put { list.insert(receipt) } else { list.remove(&receipt) };
        let edit = (put || TELLS_LEAVES).then_some((put, receipt));
        changed.then_some(ListMessage::Change { from, edit })
    }
    fn now(list: &BTreeSet<u8>) -> BTreeSet<u8> {
        list.clone()
    }
    fn whole(list: &BTreeSet<u8>) -> ListMessage {
        ListMessage::Whole(list.clone())
    }
    fn reader() -> Option<BTreeSet<u8>> {
        None
    }
    fn receive(reader: &mut Option<BTreeSet<u8>>, message: &ListMessage) -> bool {
        match (message, reader.as_mut()) {
            (ListMessage::Whole(whole), _) => *reader = Some(whole.clone()),
            (ListMessage::Change { from, edit }, Some(held)) if !CHECKS_FROM || held == from => {
                match edit {
                    Some((true, receipt)) => held.insert(*receipt),
                    Some((false, receipt)) => held.remove(receipt),
                    None => false,
                };
            }
            _ => return false,
        }
        true
    }
    fn held(reader: &Option<BTreeSet<u8>>) -> Option<BTreeSet<u8>> {
        reader.clone()
    }
}

join!(h6_receipt_list: change_whole::equals::<ReceiptList<true, true>>());

#[test]
fn h6_finds_planted_faults() {
    found(change_whole::equals::<ReceiptList<false, true>>(), "the reader");
    // The fault the Store's pilot found (PF-1, card T8): a reader is not told that a row left its sight.
    found(change_whole::equals::<ReceiptList<true, false>>(), "old whole plus change is not the new whole");
}

// H7 one form

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Hold {
    line: u32,
    amount: u64,
    #[serde(default)]
    note: String,
}
impl one_form::Form for Hold {
    fn read(bytes: &[u8]) -> Option<Hold> {
        rmp_serde::from_slice::<Hold>(bytes).ok().filter(|hold| hold.form() == bytes)
    }
    fn pinned() -> (Hold, Vec<u8>) {
        let golden = b"\x83\xa4line\x07\xa4note\xa1a\xa6amount\xcd\x01\x2c";
        (Hold { line: 7, amount: 300, note: "a".to_string() }, golden.to_vec())
    }
}

// Permissive decoding is sound only when the form does not claim canonical spelling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Loose<const CANONICAL: bool>(Hold);
impl<const CANONICAL: bool> one_form::Form for Loose<CANONICAL> {
    const EXACT: bool = CANONICAL;
    fn read(bytes: &[u8]) -> Option<Self> {
        rmp_serde::from_slice(bytes).ok()
    }
    fn pinned() -> (Self, Vec<u8>) {
        let (hold, golden) = Hold::pinned();
        (Self(hold), golden)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct HoldWithoutAmount(Hold);
impl one_form::Form for HoldWithoutAmount {
    fn form(&self) -> Vec<u8> {
        Hold { amount: 0, ..self.0.clone() }.form()
    }
    fn read(bytes: &[u8]) -> Option<HoldWithoutAmount> {
        Hold::read(bytes).map(HoldWithoutAmount)
    }
    fn pinned() -> (HoldWithoutAmount, Vec<u8>) {
        let (hold, _) = Hold::pinned();
        let pinned = HoldWithoutAmount(Hold { amount: 0, ..hold });
        (pinned.clone(), pinned.form())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct HoldWithOldGoldenBytes(Hold);
impl one_form::Form for HoldWithOldGoldenBytes {
    fn read(bytes: &[u8]) -> Option<HoldWithOldGoldenBytes> {
        Hold::read(bytes).map(HoldWithOldGoldenBytes)
    }
    fn pinned() -> (HoldWithOldGoldenBytes, Vec<u8>) {
        (HoldWithOldGoldenBytes(Hold::pinned().0), b"\x93\x07\xcd\x01\x2c\xa1a".to_vec())
    }
}

fn holds() -> impl Strategy<Value = Hold> + Clone {
    (0u32..3, 0u64..3, "[ab]{0,2}").prop_map(|(line, amount, note)| Hold { line, amount, note })
}

join!(h7_hold: one_form::holds(holds()));
join!(h7_hold_sound_only: one_form::holds(holds().prop_map(Loose::<false>)));

#[test]
fn h7_finds_planted_faults() {
    found(one_form::holds(holds().prop_map(Loose::<true>)), "bytes that are not a value's form were read as that value");
    found(one_form::holds(holds().prop_map(HoldWithoutAmount)), "form");
    found(one_form::holds(holds().prop_map(HoldWithOldGoldenBytes)), "the pinned example does not give its golden bytes");
}

// H8 it ends

struct Ladder<const CLIMBS: bool>;
impl<const CLIMBS: bool> it_ends::Measured for Ladder<CLIMBS> {
    type State = u8;
    fn states() -> BoxedStrategy<u8> {
        (0u8..20).boxed()
    }
    fn measure(rungs_left: &u8) -> u64 {
        u64::from(*rungs_left)
    }
    fn turn(rungs_left: &u8) -> Option<u8> {
        (*rungs_left > 0).then(|| if CLIMBS { rungs_left - 1 } else { *rungs_left })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Open,
    Answered,
    Cancelled,
}
struct OpenAsk<const LISTED: bool>;
impl<const LISTED: bool> it_ends::Declared for OpenAsk<LISTED> {
    type State = Ask;
    fn states() -> BoxedStrategy<Ask> {
        prop_oneof![Just(Ask::Open), Just(Ask::Answered), Just(Ask::Cancelled)].boxed()
    }
    fn goes_on(ask: &Ask) -> bool {
        *ask == Ask::Open
    }
    fn on_wait_list(ask: &Ask) -> Option<it_ends::WaitRow> {
        let row = it_ends::WaitRow {
            waits_for: Name::new("proof.ask.answer"),
            holds: Vec::new(),
            ended_by: Name::new("proof.ask.cancel"),
        };
        (LISTED && *ask == Ask::Open).then_some(row)
    }
    fn stop(ask: &Ask) -> Ask {
        if *ask == Ask::Open { Ask::Cancelled } else { *ask }
    }
}

join!(h8_ladder: it_ends::within_its_measure::<Ladder<true>>());
join!(h8_open_ask: it_ends::declared_and_stopped::<OpenAsk<true>>());

#[test]
fn h8_finds_planted_faults() {
    found(it_ends::within_its_measure::<Ladder<false>>(), "did not lower its measure");
    found(it_ends::declared_and_stopped::<OpenAsk<false>>(), "is not on the wait list");
}

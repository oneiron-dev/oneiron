//! Two (and three) machines of one vault, each a Gate over its own `Store::open_in_memory()`, set
//! up through the Gate's own entries: machine A opens with `Gate::open` in start A (the first
//! commit and the rooting: the first machine's Grant to hold the vault and its level are in it);
//! machines B and C open with `Start::Joining` (their first commit is their store row alone). The
//! pairing goes through `call` on A by the Owner (`machine.show_link`, `machine.redeem`, its two
//! acts folded as one run by the commit door) and `Gate::answer_pairing` on the new machine. One
//! step has no verb of the core: the new machine's residence level as a signed act (`setting.set`
//! refuses another machine's slot, `machine.set_residence` writes a row that stays on A), so the
//! Owner's act for it is signed here with A's key and landed through the door (TRIAL[gate-j3-4]).

use super::*;
use crate::commit;
use crate::kinds::TABLE_RECEIPT;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{CallAnswer, CallReq};
use core_grant::fold::{Give, act_kinds as grant_kinds, payload as grant_payload};
use core_decls::grant::powers;
use core_grant::{GrantKind, Reach};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer, TemporaryUse};
use core_machine::{KEY_RESIDENCE, ResidenceLevel};
use core_rows::memory::TABLE_RECORD;
use core_rows::memory::{NewRecord, Source, record_key};
use core_memory::{Mark, erase_begin, mark_of, purge, put_record};
use core_pack_api::{ActInput, Declaration, Version};
use core_people::acts::{Admitted, KIND_PERSON_ADMITTED};
use core_people::{PersonId, PersonKind, Presented};
use core_replica::{CarriedRow, MergeRule};
use core_rows::scope::{Moment, Place};
use core_secret::KeyHandle;
use core_setting::{ACT_SET, SettingActPayload, SettingPlace, SlotId, SlotWrite};
use core_rows::store::{KindDecl, Row, RowKey, Shape};
use core_vault::log::Verdict;
use core_vault::ActBody;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const P: Purpose = Purpose::new("test.gate.receive");
const NOTES: Name = Name::new("notes");
/// A pack's plain table that travels.
const NOTE: Name = Name::new("notes.note");
/// A pack's kind of Memory's record, indexed by words.
const MEMO: Name = Name::new("notes.memo");

const SHOW_LINK: Name = Name::new("machine.show_link");
const REDEEM: Name = Name::new("machine.redeem");

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(super) fn world(s: &str) -> Place {
    Place::whole_world(id(s))
}
pub(super) fn t(n: u64) -> Times {
    Times { recording: Moment(n), authority: Moment(n) }
}
fn bytes<T: serde::Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a payload encodes")
}

fn notes_pack() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(1, 0, 0));
    let mut memo = KindDecl::new(MEMO, TABLE_RECORD, Shape::Record);
    memo.indexed.words = true;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table), memo];
    d
}

fn compiled(with_pack: bool) -> Vec<Declaration> {
    if with_pack { vec![notes_pack()] } else { Vec::new() }
}

// ---------------------------------------------------------------------------------------------
// The machines, opened through `Gate::open`
// ---------------------------------------------------------------------------------------------

/// The vault's first person and the key that speaks for him, kept in A's keystore (start A: the
/// owner's key roots the vault and is bound to the first person).
pub(super) struct Owner {
    pub(super) first: PersonId,
    key: KeyHandle,
}

impl Owner {
    fn header(&self, call: &str) -> ActHeader {
        let who = Holder::person(self.first);
        ActHeader { call: CallId(id(call)), verb: Name::new("gate.test_write"), actor: who, for_whom: who, place: log::log_place(), under: Vec::new(), origin: Origin::Host, proved: None }
    }
    pub(super) fn writes(&self, at: u64) -> WriteContext {
        WriteContext { writer: Writer { id: self.first.0, class: WriterClass::Human }, at: Moment(at) }
    }
}

/// Machine A: start A through `Gate::open` at `at`.
fn open_a_at(at: StoreAt, with_pack: bool) -> (Owner, Gate) {
    let a = OpenArgs::new(at, core_secret::Keystore::in_memory(), t(1))
        .compiled(compiled(with_pack))
        .start(Start::OwnersKey)
        .first_person("the owner")
        .open()
        .unwrap_or_else(|r| panic!("machine A opens in start A: {r}"));
    let first = a
        .folded
        .people
        .first_person()
        .expect("the first commit wrote the first person");
    let key = a
        .signing_key
        .expect("start A keeps the owner's key on the first machine");
    (Owner { first, key }, a)
}

/// Machine A: start A through `Gate::open`.
fn open_a(with_pack: bool) -> (Owner, Gate) {
    open_a_at(StoreAt::InMemory, with_pack)
}

/// Machine A on disk in `dir`, with machine B paired at Vault reach, zero page cache, and the
/// pairing commits compacted into the first page file.
pub(super) fn pair_on_disk(dir: &std::path::Path) -> (Owner, Gate, MachineId) {
    let (o, mut a) = open_a_at(StoreAt::Folder(dir.to_path_buf()), true);
    let mut b = open_joining(true, 10);
    pair(&mut a, &o, &mut b, Reach::Vault, 20);
    a.writer.handle.hold_pages_under(Some(0));
    a.writer.handle.compact().unwrap();
    (o, a, me(&b))
}

/// Machine A on disk with a persisted keystore in `keys_dir`, paired with machine B at `reach`.
pub(super) fn pair_on_disk_with_keys(
    data_dir: &std::path::Path,
    keys_dir: &std::path::Path,
    reach: Reach,
) -> (Owner, Gate, MachineId) {
    let ks = core_secret::Keystore::open(keys_dir).expect("keystore opens");
    let mut a = crate::open::OpenRequest::from(
        OpenArgs::new(StoreAt::Folder(data_dir.to_path_buf()), ks, t(1))
            .start(Start::OwnersKey)
            .first_person("the owner"),
    )
    .line_raise_allowed(true)
    .open()
        .unwrap_or_else(|r| panic!("machine A opens on disk: {r}"));
    let first = a
        .folded
        .people
        .first_person()
        .expect("the first commit wrote the first person");
    let key = a
        .signing_key
        .expect("start A keeps the owner's key on the first machine");
    let o = Owner { first, key };
    let mut b = open_joining(false, 10);
    pair(&mut a, &o, &mut b, reach, 20);
    (o, a, me(&b))
}

/// A machine that joins later: `Gate::open` with `Start::Joining`.
fn open_joining(with_pack: bool, at: u64) -> Gate {
    OpenArgs::new(StoreAt::InMemory, core_secret::Keystore::in_memory(), t(at))
        .compiled(compiled(with_pack))
        .start(Start::Joining)
        .open()
        .unwrap_or_else(|r| panic!("a joining machine opens: {r}"))
}

pub(super) fn me(g: &Gate) -> MachineId {
    MachineId(g.machine)
}

/// The input frame of a core verb.
fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: bytes(args), ..ActInput::default() }.encode()
}

/// One call by the Owner on A, proved by the owner's key against the Gate's challenge.
fn call_as_owner<T: Serialize>(a: &mut Gate, o: &Owner, call: &str, verb: Name, args: &T, at: u64) -> (Vec<u8>, Receipt) {
    let call = CallId(id(call));
    let message = a.challenge_for(call, t(at)).message();
    let presented = Presented::Key {
        key: a.keystore.public(&o.key).expect("the owner's key is kept on A"),
        signature: a.keystore.sign(&o.key, core_people::proof::PURPOSE_CALLER_PROOF, &message).expect("it signs"),
    };
    let req = CallReq { call, verb: verb.clone(), input: frame(args), presented, for_whom: None, place: log::log_place() };
    match a.call(req, t(at)) {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the Owner's {verb} is applied: {other:?}"),
    }
}

/// `machine.show_link`'s input, in the layout of part B's own (private) form.
#[derive(Serialize, Deserialize)]
struct ShowLinkArgs {
    reach: Reach,
    answer: Option<LinkAnswer>,
    temporary: Option<TemporaryUse>,
}

/// Signed acts by the Owner on A, chained after the log's heads, in ONE commit through the door
/// with `batch`; every act must count (the door refuses the plan otherwise).
fn acts(a: &mut Gate, o: &Owner, drafts: Vec<(Name, Vec<u8>)>, batch: Batch, at: u64) -> Vec<SignedAct> {
    let view = a.store.snapshot();
    let public = a.keystore.public(&o.key).expect("the owner's key");
    let vault = a.folded.vault.vault().expect("a rooted vault");
    let mut seq = log::signer_seq(&view, &public).map_or(0, |s| s.last);
    let mut parents = log::heads(&view);
    parents.sort();
    let mut out = Vec::new();
    for (kind, payload) in drafts {
        seq += 1;
        let body = ActBody { vault: Some(vault), kind, payload, signer: public, seq, parents, at: Moment(at), actor: None };
        let act = SignedAct::sign(body, &a.keystore, &o.key).expect("the keystore signs");
        parents = vec![act.id()];
        out.push(act);
    }
    let mut p = plan(o.header(&format!("acts {at}")), ReceiptEnd::Applied, batch, Vec::new(), Vec::new());
    p.acts = out.clone();
    let done = commit::commit_at(a, p, t(at)).unwrap_or_else(|r| panic!("the acts land: {r}"));
    assert_eq!(done.receipt.acts, out.iter().map(SignedAct::id).collect::<Vec<_>>(), "the receipt lists the acts appended");
    out
}

fn give(holder: Holder, power: Name, reach: Reach) -> (Name, Vec<u8>) {
    let g = Give { holder, role: None, powers: [power].into(), reach, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
    (grant_kinds::GIVE, grant_payload(&g))
}

/// The Owner's signed act for a machine's residence level (no verb of the core gives it: see the
/// head of this file). Machine's ceiling (`residence_in_force`) caps it by the machine's Grant
/// when a peer reads it.
// TRIAL[gate-j3-4]: `machine.set_residence` writes a row of a `sync: vault` key that stays on one machine and `setting.set` refuses another machine's slot, so no verb gives a paired machine its level as a signed act; the test signs Setting's act with A's key.
fn residence(a: &Gate, m: MachineId, level: ResidenceLevel) -> (Name, Vec<u8>) {
    let place = SettingPlace::Machine(m.0);
    let seen = a.folded.setting.heads(&SlotId { key: KEY_RESIDENCE, place });
    let write = SlotWrite::set(KEY_RESIDENCE, place, &level.value(), seen);
    (ACT_SET, SettingActPayload { writes: vec![write] }.encode())
}

/// What one pairing cost on A.
#[derive(Debug)]
struct Pairing {
    machine: MachineId,
    /// Signed acts the pairing appended to the log (the redeem's and the residence's).
    acts: usize,
    /// Commits on A (the link, the redeem, the residence).
    commits_on_a: u64,
    /// Commits on the new machine before it is sent anything (its answer to the pin).
    commits_on_new: u64,
}

/// The pairing of `new` on A: the link through `call`, the new machine's answer, the redeem
/// through `call` (Machine's `machine.paired` and Grant's give of `machine.hold`, two dependent
/// acts the door folds as one run), and the new machine's level.
fn pair(a: &mut Gate, o: &Owner, new: &mut Gate, reach: Reach, at: u64) -> Pairing {
    let (seq_a, seq_new) = (a.seq(), new.seq());
    let log_before = log::acts(&a.store.snapshot()).len();
    let (out, _) = call_as_owner(a, o, &format!("show link {at}"), SHOW_LINK, &ShowLinkArgs { reach, answer: None, temporary: None }, at);
    let offer: ChallengeBoundPin = postcard::from_bytes(&out).expect("the link's output is the challenge-bound pin");
    let answer = new.answer_pairing(&offer, t(at + 1)).unwrap_or_else(|r| panic!("the new machine answers the pin: {r}"));
    let (out, receipt) = call_as_owner(a, o, &format!("redeem {at}"), REDEEM, &answer, at + 2);
    let machine: MachineId = postcard::from_bytes(&out).expect("the redeem's output is the machine's id");
    assert_eq!(machine, me(new), "the machine A paired is the machine that answered");
    assert_eq!(receipt.acts.len(), 2, "the redeem's receipt lists its two acts");
    acts(a, o, vec![residence(a, machine, ResidenceLevel::FullCopy)], Batch::new(), at + 3);
    Pairing {
        machine,
        acts: log::acts(&a.store.snapshot()).len() - log_before,
        commits_on_a: a.seq() - seq_a,
        commits_on_new: new.seq() - seq_new,
    }
}

/// One vault: A made it; B and C were paired on A and have received nothing yet.
pub(super) struct Fixture {
    pub(super) o: Owner,
    pub(super) a: Gate,
    pub(super) b: Gate,
    c: Gate,
    b_paired: Pairing,
}

pub(super) fn fixture(b_knows_pack: bool, b_reach: Reach) -> Fixture {
    let (o, mut a) = open_a(true);
    let mut b = open_joining(b_knows_pack, 10);
    let mut c = open_joining(true, 11);
    let b_paired = pair(&mut a, &o, &mut b, b_reach, 20);
    pair(&mut a, &o, &mut c, Reach::Vault, 30);
    Fixture { o, a, b, c, b_paired }
}

/// A commit of rows by the Owner on `g` (what `call` would land for a write of the Owner's).
pub(super) fn write(g: &mut Gate, o: &Owner, call: &str, batch: Batch, at: u64) -> CommitDone {
    commit::commit_at(g, plan(o.header(call), ReceiptEnd::Applied, batch, Vec::new(), Vec::new()), t(at))
        .unwrap_or_else(|r| panic!("the write lands: {r}"))
}

fn note(key: &str) -> RowKey {
    RowKey::new(NOTE, key.as_bytes().to_vec())
}

pub(super) fn put_note(g: &mut Gate, o: &Owner, key: &str, at_world: &str, text: &str, at: u64) -> RowKey {
    let k = note(key);
    let is = g.store.snapshot().get(&k).map_or(Expected::Absent, |r| Expected::Version(r.version()));
    write(g, o, &format!("note {key} {at}"), Batch::new().expect(k.clone(), is).put(Draft::of(k.clone(), NOTE, world(at_world), &text.to_string())), at);
    k
}

pub(super) fn put_memo(
    g: &mut Gate,
    o: &Owner,
    origin: &str,
    text: &str,
    from: Vec<RowKey>,
    at: u64,
) -> RowKey {
    let kind = g.tables.kinds.get(&MEMO).cloned().expect("this machine knows the memo kind");
    let new = NewRecord {
        place: world("w1"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) = put_record(&g.store.snapshot(), &kind, &o.writes(at), new).expect("the record is put");
    write(g, o, &format!("memo {origin}"), batch, at);
    record_key(rid)
}

pub(super) fn raw(g: &Gate, key: &RowKey) -> Option<Row> {
    g.store.snapshot().get(key)
}

/// The index entries this machine holds for a row: its per-row list (it names every entry, ME-8).
fn has_index_entries(g: &Gate, key: &RowKey) -> bool {
    raw(g, &RowKey::new(index::TABLE_ROW, index::encode_row_key(key))).is_some()
}

/// Every row of Memory's indexes, by key, with its body (the shared counts among them).
fn index_bodies(g: &Gate) -> BTreeMap<RowKey, Vec<u8>> {
    let snapshot = g.store.snapshot();
    // The row that says this machine's order by time is built is the machine's own, as Memory's erase marks' row is
    // (row hole-list-index): the first commit writes it, a copy that joined writes it at an open after.
    snapshot
        .raw_rows()
        .filter(|(k, _)| k.table.is_under(&index::INDEX_PREFIX))
        .filter(|(k, _)| *k != index::order_built_key())
        .map(|(k, r)| (k.clone(), r.body.clone()))
        .collect()
}

/// The rows that travel, as this machine holds them. Left out: the authority log (Vault stamps an
/// act on each machine), receipts (one per commit, and commits differ by grouping), lineage
/// (sealed may differ by machine, ME-7), the indexes, the views of the fold (each machine writes
/// its own, `send::FOLD_VIEW_TABLES`), and what this machine writes for itself on arrival (its
/// confirmations, what it set aside).
fn travelling(g: &Gate) -> BTreeMap<RowKey, Row> {
    let snapshot = g.store.snapshot();
    let skip = [TABLE_RECEIPT, core_replica::TABLE_SET_ASIDE, core_replica::TABLE_ERASE_CONFIRMATION, core_memory::shapes::TABLE_LINEAGE];
    snapshot
        .raw_rows()
        .filter(|(_, r)| snapshot.kind(&r.kind).is_none_or(|k| k.travels()))
        .filter(|(k, _)| !k.table.is_under(&Name::new("vault")) && !k.table.is_under(&index::INDEX_PREFIX) && !skip.contains(&k.table))
        .filter(|(k, _)| !send::FOLD_VIEW_TABLES.contains(&k.table))
        .map(|(k, r)| (k.clone(), r.clone()))
        .collect()
}

/// The bodies of the views of the fold, which each machine writes from its own log.
fn fold_views(g: &Gate) -> BTreeMap<RowKey, Vec<u8>> {
    let snapshot = g.store.snapshot();
    snapshot.raw_rows().filter(|(k, _)| send::FOLD_VIEW_TABLES.contains(&k.table)).map(|(k, r)| (k.clone(), r.body.clone())).collect()
}

pub(super) fn decoded(units: &[Vec<u8>]) -> Vec<Unit> {
    units.iter().map(|u| core_replica::decode(u).expect("a unit this build sent")).collect()
}

pub(super) fn sync(x: &mut Gate, y: &mut Gate, at: u64) -> Exchanged {
    let done = exchange_until_quiet(x, y, t(at), 8);
    let last = done.reports.last().map(|(a, b)| (a.taken, b.taken, a.refused.clone(), b.refused.clone()));
    assert!(done.quiet, "the exchange comes to rest: {last:?}");
    done
}

/// The folded state of two machines of one vault, part by part (VA-9).
fn assert_same_fold(x: &Gate, y: &Gate) {
    assert_eq!(x.folded.vault, y.folded.vault, "Vault's part");
    assert_eq!(x.folded.people, y.folded.people, "People's part");
    assert_eq!(x.folded.grant, y.folded.grant, "Grant's part");
    assert_eq!(x.folded.machine, y.folded.machine, "Machine's part");
    assert_eq!(x.folded.setting, y.folded.setting, "Setting's part");
    assert_eq!(x.folded.rooted, y.folded.rooted);
    assert_eq!(x.folded.order(), y.folded.order(), "the fold's order of the log");
}

// ---------------------------------------------------------------------------------------------
// The two-machine setup itself
// ---------------------------------------------------------------------------------------------

#[test]
fn a_second_machine_set_up_through_the_gates_entries_holds_the_log_the_catalogue_and_its_rows() {
    let (o, mut a) = open_a(true);
    let rooting_acts = log::acts(&a.store.snapshot()).len();
    // The first machine has, from its rooting alone, a Grant to hold the vault and a level.
    let ma = me(&a);
    assert!(a.folded.grant.standing_of(&Holder::machine(ma.0)).iter().any(|g| g.powers.contains(&core_machine::powers::HOLD) && g.reach == Reach::Vault));
    assert_eq!(handed::peer_wants(&a, &a.store.snapshot(), ma, t(2)).level, core_replica::Level::FullCopy);

    let mut b = open_joining(true, 2);
    assert_eq!(
        b.store.snapshot().raw_rows().map(|(k, _)| k.table.as_str().to_string()).collect::<Vec<_>>(),
        vec!["store.copy".to_string()],
        "the joining machine's first commit is its store row alone"
    );
    let note_key = put_note(&mut a, &o, "n1", "w1", "a row of A's", 5);
    let paired = pair(&mut a, &o, &mut b, Reach::Vault, 10);
    // Before the exchange: B holds the pin and its own row, not one row of the vault.
    let vb = b.store.snapshot();
    assert_eq!(core_vault::log::identity(&vb).map(|i| i.vault), a.folded.vault.vault(), "the pin: the vault's id from the pairing");
    assert!(log::acts(&vb).is_empty() && raw(&b, &note_key).is_none());

    let done = sync(&mut a, &mut b, 20);
    let first_row_round = done.reports.iter().position(|(_, at_b)| at_b.receipts.iter().any(|r| r.changed.contains(&note_key))).map(|n| n + 1);
    println!(
        "TWO-MACHINE-SETUP rooting_acts={rooting_acts} pairing_acts={} commits_on_a={} commits_on_b_before_sent={} rounds_to_first_row={first_row_round:?} rounds_to_quiet={} units_round_1={} refused={:?}",
        paired.acts,
        paired.commits_on_a,
        paired.commits_on_new,
        done.rounds,
        done.reports[0].1.taken + done.reports[0].1.known,
        done.reports.iter().flat_map(|(x, y)| x.refused.iter().chain(&y.refused)).map(|r| r.word.clone()).collect::<Vec<_>>(),
    );
    assert_eq!(first_row_round, Some(1), "B holds A's row after the first round");
    assert_eq!(paired.machine, me(&b));
    assert_eq!(paired.acts, 3, "the pairing's signed acts: machine.paired, the give of machine.hold, the level");

    // B holds the whole log, A's catalogue row, the rows its Grant admits; its copy has joined and
    // its fold is A's.
    let (va, vb) = (a.store.snapshot(), b.store.snapshot());
    assert_eq!(log::acts(&va).len(), log::acts(&vb).len(), "the whole log");
    for act in log::acts(&vb) {
        assert_eq!(log::verdict(&vb, &act.id()), log::verdict(&va, &act.id()), "{}", act.body.kind);
    }
    assert_eq!(core_pack::read_catalogue(&vb).0.len(), core_pack::read_catalogue(&va).0.len(), "the catalogue");
    assert_eq!(raw(&b, &note_key), raw(&a, &note_key), "A's row, its stamp included");
    assert!(b.copy.joined, "B's copy state is joined");
    assert!(b.folded.rooted);
    assert_same_fold(&a, &b);
    assert_eq!(fold_views(&a), fold_views(&b), "the views of the fold, each machine's own, are equal");
    assert_eq!(travelling(&a), travelling(&b), "every row that travels is on both");
    // The views of the fold were not sent: B's are written by B's fold, A takes none of B's back.
    let sent_back = decoded(&b.units_for(ma, t(30)));
    assert!(!sent_back.iter().any(send::is_view_of_the_fold));
    let at_a: usize = done.reports.iter().map(|(at_a, _)| at_a.taken).sum();
    println!("TWO-MACHINE-SETUP taken_back_on_a={at_a} (B's own receipts and its pairing row only)");
}

// ---------------------------------------------------------------------------------------------
// The tests of G7-receive, on the setup above
// ---------------------------------------------------------------------------------------------

#[test]
fn a_row_written_on_a_arrives_on_b_with_as_stamp() {
    let mut f = fixture(true, Reach::Vault);
    let key = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let done = sync(&mut f.a, &mut f.b, 60);
    let on_a = raw(&f.a, &key).expect("A holds its row");
    let on_b = raw(&f.b, &key).expect("the row arrived on B");
    assert_eq!(on_a, on_b, "the row, its stamp included, is the same on both machines");
    assert_eq!(on_b.stamp.machine, f.a.machine, "the stamp names the machine it was written on");
    // The commit that took it in on B has a receipt of its own: the end Received, the actor A.
    let receipt = done.reports[0].1.receipts.iter().find(|r| r.changed.contains(&key)).expect("a receipt names the row");
    assert_eq!(receipt.end, ReceiptEnd::Received);
    assert_eq!(receipt.actor, Holder::machine(f.a.machine));
    assert_eq!(receipt.verb, VERB_RECEIVE);
    // The receipt of the acts' commit lists the acts it appended.
    assert!(done.reports[0].1.receipts.iter().any(|r| !r.acts.is_empty()), "the acts' receipt names them");
    // That receipt stays on B, head and lines: B holds its head as a row of the kind that stays, and nothing B
    // sends A is a row of that table or of the lines that stay, so no loop of receipts starts.
    let head = core_rows::store::RowKey::by_id(crate::kinds::TABLE_RECEIPT_OF_ARRIVAL, receipt.id.0);
    assert!(f.b.store.snapshot().get(&head).is_some(), "B keeps the receipt of the arrival");
    let stays = [crate::kinds::TABLE_RECEIPT_OF_ARRIVAL, crate::kinds::TABLE_RECEIPT_LINE_HERE];
    let back = decoded(&f.b.units_for(me(&f.a), t(61)));
    assert!(!back.iter().any(|u| matches!(u, Unit::Row(c) if stays.contains(&c.key.table))));
    // The authority log goes first, parents before children (step 2, 4.5 "A machine that joins later").
    let units = decoded(&f.a.units_for(me(&f.b), t(62)));
    let first_row = units.iter().position(|u| !matches!(u, Unit::Act(_))).expect("rows after the acts");
    assert!(units[first_row..].iter().all(|u| !matches!(u, Unit::Act(_))), "every act comes before every row");
    assert!(matches!(&units[0], Unit::Act(a) if a.body.vault.is_none()), "the first act first");
}

/// GA13, its second part: a row that arrives is judged against the rows staged before it in the same receive (each
/// is laid on the run's view before the next is read), so two rows of one partition leave the counts the writer had.
#[test]
fn two_rows_of_one_partition_that_arrive_in_one_receive_leave_the_writers_shared_counts() {
    let mut f = fixture(true, Reach::Vault);
    put_memo(&mut f.a, &f.o, "m1", "milk and bread", Vec::new(), 50);
    put_memo(&mut f.a, &f.o, "m2", "bread and honey", Vec::new(), 51);
    let done = sync(&mut f.a, &mut f.b, 60);
    let at_b = &done.reports[0].1;
    println!("SHARED-COUNTS commits_on_b_round_1={} units_taken={}", at_b.receipts.len(), at_b.taken);
    // Replica's second pass: two `Taken`s joined into one commit count a partition twice unless
    // each is judged on the store the ones before it leave (the run's view does that here).
    assert_eq!(index_bodies(&f.a), index_bodies(&f.b), "B's index entries and shared counts are A's");
}

/// Guards a receive run landing a batch whose expectations no longer hold.
#[test]
fn a_receive_run_whose_expectation_no_longer_holds_lands_nothing() {
    let (o, mut a) = open_a(true);
    let key = put_note(&mut a, &o, "k", "w1", "first words", 50);
    let from = me(&a);
    let cx = Receiving { from, call: receive_call(from, t(80)), times: t(80) };
    let mut run = RowRun::start(&a, &cx);
    let held_row = raw(&a, &key).expect("the note is there");
    run.units.push(Unit::Row(CarriedRow::new(key.clone(), held_row, MergeRule::LaterStamp, Vec::new())));
    let judged_version = raw(&a, &key).expect("the note is there").version();
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(judged_version))
        .put(Draft::of(key.clone(), NOTE, world("w1"), &"stale copy".to_string()));
    run.lay(Vec::new(), batch);
    // The row is written again after the run judged it: the expectation no longer holds.
    put_note(&mut a, &o, "k", "w1", "live words", 71);
    let mut report = ReceiveReport::default();
    flush(&mut a, &mut Some(run), &cx, &mut report, &mut None);
    assert!(
        report.refused.iter().any(|r| r.word == crate::words::STALE),
        "the run is refused whole: {:?}",
        report.refused
    );
    let row = raw(&a, &key).expect("the live row stands");
    assert_eq!(row.read::<String>().expect("the note's text"), "live words", "the stale copy was not merged over it");
}

#[test]
fn a_signed_act_that_arrives_before_its_parent_is_held_aside_and_counts_when_the_parent_arrives() {
    let mut f = fixture(true, Reach::Vault);
    sync(&mut f.a, &mut f.b, 50);
    let p2 = PersonId::of(&[b"second"]);
    let admitted = Admitted { person: p2, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let signed = acts(
        &mut f.a,
        &f.o,
        vec![(KIND_PERSON_ADMITTED, bytes(&admitted)), give(Holder::person(p2), powers::READ, Reach::Vault)],
        Batch::new(),
        60,
    );
    let (parent, child) = (&signed[0], &signed[1]);
    let ma = me(&f.a);
    let r = f.b.receive(ma, vec![core_replica::encode(&Unit::Act(child.clone()))], t(61));
    assert_eq!((r.taken, r.refused.len()), (1, 0), "{:?}", r.refused);
    let v = f.b.store.snapshot();
    assert!(log::held(&v, &child.id()).is_some(), "held aside: its parent is not here");
    assert!(!log::in_log(&v, &child.id()), "and not in the log");
    assert!(f.b.folded.grant.standing_of(&Holder::person(p2)).is_empty(), "it counts for nothing yet");
    // Sent again while it waits: known, no commit.
    let again = f.b.receive(ma, vec![core_replica::encode(&Unit::Act(child.clone()))], t(62));
    assert_eq!((again.known, again.receipts.len()), (1, 0));
    // The parent arrives: both are in the log and the child counts, in the same receive.
    let r = f.b.receive(ma, vec![core_replica::encode(&Unit::Act(parent.clone()))], t(63));
    assert!(r.refused.is_empty(), "{:?}", r.refused);
    let v = f.b.store.snapshot();
    assert!(log::in_log(&v, &parent.id()) && log::in_log(&v, &child.id()));
    assert_eq!(log::verdict(&v, &child.id()), Some(Verdict::Counted));
    assert!(log::held(&v, &child.id()).is_none());
    assert_eq!(f.b.folded.grant.standing_of(&Holder::person(p2)).len(), 1, "the Grant stands on B");
}

/// Step 3, 1.19, rank 1 (the first proof of step 4): late arrivals against delete and erase, on
/// two machines that are not alike. RP-3, RP-4; ME-3, ME-4, ME-8; PK-1.
fn first_proof(b_knows_pack: bool) {
    let mut f = fixture(b_knows_pack, Reach::Vault);
    let memo = put_memo(&mut f.a, &f.o, "m1", "words to be erased", Vec::new(), 50);
    assert!(has_index_entries(&f.a, &memo));
    sync(&mut f.a, &mut f.b, 51);
    sync(&mut f.a, &mut f.c, 52);
    assert!(raw(&f.b, &memo).is_some(), "B carries the row");
    if b_knows_pack {
        assert!(has_index_entries(&f.b, &memo), "B indexed it on arrival, in the commit that took it in");
    } else {
        assert!(f.b.store.shown().get(&memo).is_none(), "B shows a row of a kind it does not know to nobody (ST-7)");
        assert!(!has_index_entries(&f.b, &memo), "and holds no index of it");
    }
    // B is away from A; it writes a row derived from the memo (only a machine that knows the kind can).
    let derived = b_knows_pack.then(|| put_memo(&mut f.b, &f.o, "d1", "derived words", vec![memo.clone()], 60));

    // A erases the memo, in the two commits of table 1.5, both through the commit door: the door
    // lets the first commit's emptied body through under the erase's mark (gate-g7r-15 mended).
    let (_, first) = erase_begin(&f.a.store.snapshot(), &f.o.writes(70), &memo).expect("the erase begins");
    write(&mut f.a, &f.o, "erase", first, 70);
    let second = purge(&f.a.store.snapshot(), &f.o.writes(71), &memo).expect("the purge");
    write(&mut f.a, &f.o, "purge", second, 71);
    assert!(raw(&f.a, &memo).is_none() && !has_index_entries(&f.a, &memo));

    // B comes back: after the exchange the row and its index entries are gone on B, the mark kept.
    sync(&mut f.a, &mut f.b, 80);
    assert!(raw(&f.b, &memo).is_none(), "the bytes are destroyed on B");
    assert!(!has_index_entries(&f.b, &memo), "ME-8: every index entry of it is gone on B");
    assert!(matches!(mark_of(&f.b.store.snapshot(), &memo), Some(Mark::Erased { .. })), "the erase mark is kept (RP-3)");
    if let Some(d) = &derived {
        // Replica's second pass: the erase that arrives reaches what was derived HERE (B's own
        // reach), so the row B derived while away goes with its source (gate-g7r-14 closed).
        assert!(raw(&f.b, d).is_none(), "the row derived on B goes with the erase");
        assert!(!has_index_entries(&f.b, d));
    }

    // C was away and still holds the old copy: sent to B and to A, it does not come back (RP-4).
    let (mb, ma, mc) = (me(&f.b), me(&f.a), me(&f.c));
    for (target, peer) in [(&mut f.b, mb), (&mut f.a, ma)] {
        let late = f.c.units_for(peer, t(90));
        assert!(decoded(&late).iter().any(|u| matches!(u, Unit::Row(c) if c.key == memo)), "C still sends its old copy");
        let r = target.receive(mc, late, t(91));
        assert!(r.refused.iter().any(|x| x.word == core_memory::words::ROW_ERASED), "{:?}", r.refused.iter().map(|x| &x.word).collect::<Vec<_>>());
        assert!(raw(target, &memo).is_none(), "the old copy does not bring the row back");
        assert!(!has_index_entries(target, &memo));
    }
}

#[test]
fn rank_1_late_arrivals_against_erase_when_b_does_not_know_the_kind_and_holds_no_index() {
    first_proof(false);
}

#[test]
fn rp_6_b_is_sent_only_what_its_grant_admits() {
    let mut f = fixture(true, Reach::At(world("w1")));
    // B's level: follow worlds (a Grant at one world caps a full copy at "predicted", Machine's
    // ceiling); B takes the log in, then says through `call` on itself that it follows w1.
    let level = residence(&f.a, me(&f.b), ResidenceLevel::FollowWorlds);
    acts(&mut f.a, &f.o, vec![level], Batch::new(), 40);
    sync(&mut f.a, &mut f.b, 41);
    let inside = put_note(&mut f.a, &f.o, "n1", "w1", "inside B's Grant", 50);
    let outside = put_note(&mut f.a, &f.o, "n2", "w2", "outside B's Grant", 51);
    let before = decoded(&f.a.units_for(me(&f.b), t(52)));
    assert!(!before.iter().any(|u| matches!(u, Unit::Row(c) if c.key == inside)), "a pack's row is content: not sent before B says it follows w1");
    let refused = say_follows(&mut f.b, [id("w2")].into(), 52);
    assert_eq!(refused, Err(core_replica::words::NOT_CARRIED_HERE), "B may not say it follows a world its Grant does not admit");
    say_follows(&mut f.b, [id("w1")].into(), 52).expect("B says it follows w1");
    sync(&mut f.b, &mut f.a, 52);
    assert!(core_replica::follows_of(&f.a.store.snapshot(), me(&f.b)).is_some_and(|w| w.worlds.contains(&id("w1"))), "A holds B's word");
    let units = decoded(&f.a.units_for(me(&f.b), t(52)));
    assert!(units.iter().any(|u| matches!(u, Unit::Row(c) if c.key == inside)));
    assert!(!units.iter().any(|u| matches!(u, Unit::Row(c) if c.key == outside)), "A decides what B is sent (RP-6)");
    sync(&mut f.a, &mut f.b, 53);
    assert!(raw(&f.b, &inside).is_some());
    assert!(raw(&f.b, &outside).is_none());
    // Sent anyway, by a sender that does not filter: refused on B by B's own carriage.
    let row = raw(&f.a, &outside).expect("A holds it");
    let unit = Unit::Row(CarriedRow::new(outside.clone(), row, MergeRule::LaterStamp, Vec::new()));
    let r = f.b.receive(me(&f.a), vec![core_replica::encode(&unit)], t(54));
    assert_eq!(r.refused.iter().map(|x| x.word.clone()).collect::<Vec<_>>(), vec![core_replica::words::NOT_CARRIED_HERE]);
    assert!(raw(&f.b, &outside).is_none());
}

#[test]
fn follow_worlds_places_gate_sync_and_grant_check() {
    use crate::core_body::part_b::replica::SayFollowsArgs;
    use core_rows::scope::Axis;

    let w = world("w1");
    let alpha = Place { project: Axis::One(id("alpha")), ..w };
    let beta = Place { project: Axis::One(id("beta")), ..w };
    let mut f = fixture(true, Reach::At(w));
    let level = residence(&f.a, me(&f.b), ResidenceLevel::FollowWorlds);
    acts(&mut f.a, &f.o, vec![level], Batch::new(), 40);
    sync(&mut f.a, &mut f.b, 41);

    let notes = Batch::new()
        .put(Draft::of(note("alpha"), NOTE, alpha, &"in alpha"))
        .put(Draft::of(note("beta"), NOTE, beta, &"in beta"));
    write(&mut f.a, &f.o, "project notes", notes, 50);
    let follow = |place| SayFollowsArgs {
        places: BTreeSet::from([place]),
        ..Default::default()
    };
    let outside = Place { world: id("w2"), ..alpha };
    let refused = f.b.say_follows(follow(outside), t(51)).unwrap_err();
    assert_eq!(refused.word, core_replica::words::NOT_CARRIED_HERE);

    f.b.say_follows(follow(alpha), t(52)).expect("B follows only alpha");
    sync(&mut f.a, &mut f.b, 53);
    assert!(raw(&f.b, &note("alpha")).is_some());
    assert!(raw(&f.b, &note("beta")).is_none());
}

/// `replica.say_follows` on `g`, for itself (`Gate::say_follows`; TRIAL[gate-j7b-1]).
fn say_follows(g: &mut Gate, worlds: std::collections::BTreeSet<Id>, at: u64) -> Result<(), Name> {
    let args = crate::core_body::part_b::replica::SayFollowsArgs { worlds, ..Default::default() };
    g.say_follows(args, t(at)).map(|_| ()).map_err(|r| r.word)
}

#[test]
fn st_7_pk_1_a_row_of_a_kind_b_does_not_know_is_carried_untouched_shown_to_nobody_and_travels_on() {
    let mut f = fixture(false, Reach::Vault);
    let key = put_note(&mut f.a, &f.o, "n1", "w1", "a pack's row", 50);
    sync(&mut f.a, &mut f.b, 51);
    let on_a = raw(&f.a, &key).expect("A holds it");
    assert_eq!(raw(&f.b, &key).as_ref(), Some(&on_a), "carried untouched, its stamp and bytes included");
    assert!(f.b.store.shown().get(&key).is_none(), "shown to nobody on B (ST-7)");
    // C never met A: it gets the row from B, unchanged, and C knows the kind (PK-1: rows outlive a pack's absence).
    sync(&mut f.b, &mut f.c, 52);
    assert_eq!(raw(&f.c, &key).as_ref(), Some(&on_a), "travels on from B to C unchanged");
    assert!(f.c.store.shown().get(&key).is_some(), "C knows the kind and shows it");
    assert_same_fold(&f.a, &f.c);
}

/// Finding 4: `settle_catalogue` deletes `gate.local/proved_catalogue/<pack>` both when an arriving
/// delete removes `pack.catalogue/<pack>` and when a fresh/re-installed `Unit::Catalogue` arrives
/// while `view.get(&c.key)` is `None`.
#[test]
fn settle_catalogue_cleans_stale_proved_catalogue_on_delete_and_fresh_install() {
    let mut f = fixture(true, Reach::Vault);
    sync(&mut f.a, &mut f.b, 32);
    let decl = notes_pack();
    let cat_key = core_pack::row_key(&NOTES);
    let proved_key = crate::open::proved_catalogue_key(&NOTES);

    // Install `notes` on A with its Owner `ACT_INSTALL` so A holds a proved `pack.catalogue/notes`.
    let (_, install_batch) =
        core_pack::install_given(&f.a.store.snapshot(), &decl, false, log::log_place()).unwrap();
    let install_payload = bytes(&core_pack::InstallAct { pin: decl.pin() });
    acts(&mut f.a, &f.o, vec![(core_pack::ACT_INSTALL, install_payload)], install_batch, 35);
    let a_cat = raw(&f.a, &cat_key).expect("A holds notes catalogue row");

    // Seed a stale `proved_catalogue/notes` on B while `pack.catalogue/notes` is absent.
    write(
        &mut f.b,
        &f.o,
        "seed-stale-proved",
        Batch::new().put(crate::open::proved_catalogue_draft(&NOTES, &a_cat)),
        40,
    );
    assert!(raw(&f.b, &cat_key).is_none());
    assert!(raw(&f.b, &proved_key).is_some());

    // 1) Arriving delete of `pack.catalogue/notes` triggers `settle_catalogue` to delete proved.
    let snap = f.b.store.snapshot();
    let delete_taken = Taken {
        outcome: Outcome::Applied,
        carried: vec![Op::Delete { key: cat_key.clone() }],
        batch: Batch::new(),
        then: Vec::new(),
    };
    let dummy_unit = Unit::Row(CarriedRow::new(
        RowKey::new(NOTE, b"dummy".to_vec()),
        a_cat.clone(),
        MergeRule::LaterStamp,
        Vec::new(),
    ));
    let settled = settle_catalogue(&f.b, &snap, &dummy_unit, delete_taken)
        .expect("settle succeeds");
    assert!(
        settled
            .batch
            .wants
            .iter()
            .any(|w| matches!(w, Want::Delete(k) if *k == proved_key)),
        "arriving delete of pack.catalogue must delete proved_catalogue/<pack>"
    );

    // 2) Sync A -> B (`view.get(&c.key)` is `None` on B): stale `proved_catalogue/notes` is removed.
    sync(&mut f.a, &mut f.b, 45);
    assert!(raw(&f.b, &cat_key).is_some(), "re-installed catalogue row landed");
    assert!(
        raw(&f.b, &proved_key).is_none(),
        "stale proved_catalogue/<pack> must be removed on fresh Unit::Catalogue arrival"
    );
}


#[test]
fn temporary_machine_with_no_job_sends_and_receives_nothing_after_cutoff_and_gives_itself_up() {
    let (o, mut a) = open_a(true);
    let mut b = open_joining(true, 10);
    let cutoff = core_rows::scope::Moment(1_000);
    let temp = TemporaryUse { job: None, cutoff };
    let (out, _) = call_as_owner(
        &mut a,
        &o,
        "show temp link",
        SHOW_LINK,
        &ShowLinkArgs {
            reach: Reach::Vault,
            answer: Some(LinkAnswer {
                owner: o.first,
                class: core_machine::MachineClass::Rented,
            }),
            temporary: Some(temp),
        },
        20,
    );
    let offer: ChallengeBoundPin = postcard::from_bytes(&out).expect("offer");
    let answer = b.answer_pairing(&offer, t(21)).expect("answer");
    let (out, _) = call_as_owner(&mut a, &o, "redeem temp link", REDEEM, &answer, 22);
    let b_id: MachineId = postcard::from_bytes(&out).expect("machine id");
    let full_copy = residence(&a, b_id, ResidenceLevel::FullCopy);
    acts(&mut a, &o, vec![full_copy], Batch::new(), 23);
    sync(&mut a, &mut b, 25);
    assert!(b.copy.joined);
    assert!(a.folded.machine.is_in(&b_id));
    assert!(b.folded.machine.is_in(&b_id));

    // Before cutoff: A sends a note to B and B receives it.
    write(
        &mut a,
        &o,
        "before-cutoff",
        Batch::new().put(Draft::of(note("before"), NOTE, world("w1"), &"hello".to_string())),
        500,
    );
    sync(&mut a, &mut b, 501);
    assert!(raw(&b, &note("before")).is_some());

    // At/after cutoff, EVEN BEFORE B gives itself up or lapse_grants runs:
    // A sends nothing to B, and A takes nothing from B (neither rows nor acts).
    write(
        &mut a,
        &o,
        "after-cutoff-on-a",
        Batch::new().put(Draft::of(note("after-a"), NOTE, world("w1"), &"secret".to_string())),
        1_000,
    );
    assert!(
        a.units_for(b_id, t(1_000)).is_empty(),
        "A must send nothing to B at/after cutoff even before B gives itself up"
    );
    assert!(
        a.units_since(b_id, t(1_000), None).units.is_empty(),
        "units_since must send nothing to B at/after cutoff"
    );

    // B writes a note at t=1_001 (without having ticked/given itself up) and tries to send it to A.
    write(
        &mut b,
        &o,
        "after-cutoff-on-b",
        Batch::new().put(Draft::of(note("after-b"), NOTE, world("w1"), &"late".to_string())),
        1_001,
    );
    let b_row = raw(&b, &note("after-b")).expect("B holds its own row");
    let forged_unit = core_replica::encode(&Unit::Row(CarriedRow::new(
        note("after-b"),
        b_row,
        MergeRule::LaterStamp,
        Vec::new(),
    )));
    let rep = a.receive(b_id, vec![forged_unit], t(1_002));
    assert_eq!(rep.taken, 0, "A must take nothing from B after cutoff");
    assert_eq!(rep.refused.len(), 1);
    assert_eq!(rep.refused[0].word, core_replica::words::SENDER_MAY_NOT_CARRY);
    assert!(raw(&a, &note("after-b")).is_none());

    // When B ticks at/after cutoff while still running, B lapses its grant and gives itself up.
    let b_tick = b.tick(t(1_005), crate::tick::TickBudget::default());
    assert!(b_tick.refused.is_empty(), "B tick refused: {:?}", b_tick.refused);
    assert!(!b.folded.machine.is_in(&b_id), "running B must give itself up at cutoff");
    assert_eq!(
        b.folded.machine.record(&b_id).map(|r| r.standing),
        Some(core_machine::MachineStanding::Removed)
    );

    // When A ticks at/after cutoff, A lapses B's ComputePermit grant.
    let a_tick = a.tick(t(1_005), crate::tick::TickBudget::default());
    assert!(a_tick.refused.is_empty(), "A tick refused: {:?}", a_tick.refused);
    assert!(
        a.folded
            .grant
            .standing_of(&core_decls::grant::Holder::machine(b_id.0))
            .is_empty(),
        "B's ComputePermit grant must be ended on A"
    );
}

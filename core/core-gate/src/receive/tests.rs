//! Real Gate pairing and replication. The new machine starts with only its Store row.
//! Machine A receives the Owner-signed residence act directly because setting.set
//! refuses another machine's slot (TRIAL[gate-j3-4]).

use super::*;
use crate::commit;
use crate::core_body::part_b::machine::ShowLinkArgs;
use crate::kinds::TABLE_RECEIPT;
use crate::open::{OpenArgs, Start, StoreAt};
pub(super) use crate::walk::bench::at as t;
use crate::walk::{bench::sign_chain, paired::pair_with};
use core_decls::grant::powers;
use core_grant::fold::{Give, act_kinds as grant_kinds, payload as grant_payload};
use core_grant::{GrantKind, Reach};
use core_machine::pairing::{LinkAnswer, TemporaryUse};
use core_machine::{KEY_RESIDENCE, ResidenceLevel};
use core_memory::{Mark, erase_begin, mark_of, purge, put_record};
use core_pack_api::{Declaration, Version};
use core_people::acts::KIND_PERSON_ADMITTED;
use core_people::PersonId;
use core_replica::{CarriedRow, MergeRule};
use core_rows::memory::TABLE_RECORD;
use core_rows::memory::{NewRecord, Source, record_key};
use core_rows::scope::{Moment, Place};
use core_rows::store::{KindDecl, Row, RowKey, Shape};
use core_setting::{ACT_SET, SettingActPayload, SettingPlace, SlotId, SlotWrite};
use core_vault::log::Verdict;
use std::collections::BTreeMap;

const P: Purpose = Purpose::new("test.gate.receive");
const NOTES: Name = Name::new("notes");
const NOTE: Name = Name::new("notes.note");
const MEMO: Name = Name::new("notes.memo");

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
pub(super) fn world(s: &str) -> Place {
    Place::whole_world(id(s))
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

pub(super) struct Owner {
    pub(super) first: PersonId,
}

impl Owner {
    fn of(gate: &Gate) -> Self {
        Self {
            first: gate.folded.people.first_person().expect("first person"),
        }
    }

    fn plan(&self, call: &str, batch: Batch) -> CommitPlan {
        crate::open::plan_of(
            CallId(id(call)),
            Name::new("gate.test_write"),
            Holder::person(self.first),
            Origin::Host,
            ReceiptEnd::Applied,
            batch,
        )
    }

    pub(super) fn writes(&self, at: u64) -> WriteContext {
        WriteContext {
            writer: Writer {
                id: self.first.0,
                class: WriterClass::Human,
            },
            at: Moment(at),
        }
    }
}

fn open_a(at: StoreAt) -> (Owner, Gate) {
    let a = OpenArgs::new(at, core_secret::Keystore::in_memory(), t(1))
        .compiled(vec![notes_pack()])
        .start(Start::OwnersKey)
        .first_person("the owner")
        .open()
        .unwrap_or_else(|r| panic!("machine A opens in start A: {r}"));
    (Owner::of(&a), a)
}

// Disable caching and isolate the pairing commit so later faults affect only the new pages.
pub(super) fn pair_on_disk(dir: &std::path::Path) -> (Owner, Gate, MachineId) {
    let (o, mut a) = open_a(StoreAt::Folder(dir.to_path_buf()));
    let mut b = open_joining(true, 10);
    pair(&mut a, &o, &mut b, Reach::Vault, 20);
    a.writer.handle.hold_pages_under(Some(0));
    a.writer.handle.compact().unwrap();
    (o, a, me(&b))
}

pub(super) fn persisted_pair(dir: &std::path::Path) -> (Gate, MachineId) {
    let args = crate::walk::paired::disk(dir, Start::OwnersKey, 1).first_person("the owner");
    let mut home = crate::open::OpenRequest::from(args)
        .line_raise_allowed(true)
        .open()
        .unwrap();
    let owner = Owner::of(&home);
    let mut peer = open_joining(false, 10);
    pair(&mut home, &owner, &mut peer, Reach::Vault, 20);
    (home, me(&peer))
}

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

pub(super) fn signed_acts(a: &Gate, drafts: Vec<(Name, Vec<u8>)>, at: u64) -> Vec<SignedAct> {
    let chain = drafts
        .into_iter()
        .map(|(kind, payload)| (None, kind, payload))
        .collect();
    sign_chain(a, chain, t(at))
}

pub(super) fn acts(a: &mut Gate, o: &Owner, drafts: Vec<(Name, Vec<u8>)>, batch: Batch, at: u64) -> Vec<SignedAct> {
    let out = signed_acts(a, drafts, at);
    let mut p = o.plan(&format!("acts {at}"), batch);
    p.acts = out.clone();
    let done = commit::commit_at(a, p, t(at)).unwrap_or_else(|r| panic!("the acts land: {r}"));
    assert_eq!(
        done.receipt.acts,
        out.iter().map(SignedAct::id).collect::<Vec<_>>(),
        "the receipt lists the acts appended"
    );
    out
}

fn give(holder: Holder, power: Name, reach: Reach) -> (Name, Vec<u8>) {
    let g = Give::new(holder, None, [power].into(), reach, GrantKind::Ordinary);
    (grant_kinds::GIVE, grant_payload(&g))
}

// TRIAL[gate-j3-4]: `machine.set_residence` writes a row of a `sync: vault` key that stays on one machine and `setting.set` refuses another machine's slot, so no verb gives a paired machine its level as a signed act; the test signs Setting's act with A's key.
pub(super) fn residence(a: &Gate, m: MachineId, level: ResidenceLevel) -> (Name, Vec<u8>) {
    let place = SettingPlace::Machine(m.0);
    let seen = a.folded.setting.heads(&SlotId {
        key: KEY_RESIDENCE,
        place,
    });
    let write = SlotWrite::set(KEY_RESIDENCE, place, &level.value(), seen);
    (ACT_SET, SettingActPayload { writes: vec![write] }.encode())
}

fn pair(a: &mut Gate, o: &Owner, new: &mut Gate, reach: Reach, at: u64) {
    let link = ShowLinkArgs {
        reach,
        answer: None,
        temporary: None,
    };
    let (machine, receipt) = pair_with(a, new, link, at);
    assert_eq!(receipt.acts.len(), 2, "redeem signs the pairing and machine.hold");
    acts(
        a,
        o,
        vec![residence(a, machine, ResidenceLevel::FullCopy)],
        Batch::new(),
        at + 3,
    );
}

// A has paired B and C. Neither has replicated the vault yet.
pub(super) struct Fixture {
    pub(super) o: Owner,
    pub(super) a: Gate,
    pub(super) b: Gate,
    pub(super) c: Gate,
}

pub(super) fn fixture(b_knows_pack: bool, b_reach: Reach) -> Fixture {
    let (o, mut a) = open_a(StoreAt::InMemory);
    let mut b = open_joining(b_knows_pack, 10);
    let mut c = open_joining(true, 11);
    pair(&mut a, &o, &mut b, b_reach, 20);
    pair(&mut a, &o, &mut c, Reach::Vault, 30);
    Fixture { o, a, b, c }
}

pub(super) fn write(g: &mut Gate, o: &Owner, call: &str, batch: Batch, at: u64) -> CommitDone {
    commit::commit_at(g, o.plan(call, batch), t(at))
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

fn has_index_entries(g: &Gate, key: &RowKey) -> bool {
    raw(g, &RowKey::new(index::TABLE_ROW, index::encode_row_key(key))).is_some()
}

fn index_bodies(g: &Gate) -> BTreeMap<RowKey, Vec<u8>> {
    let snapshot = g.store.snapshot();
    // The first open builds this copy-local index row. A joining copy builds it on reopen.
    snapshot
        .raw_rows()
        .filter(|(k, _)| k.table.is_under(&index::INDEX_PREFIX))
        .filter(|(k, _)| *k != index::order_built_key())
        .map(|(k, r)| (k.clone(), r.body.clone()))
        .collect()
}

// Compare replicated rows. Stamps, receipts, sealed lineage and folded views can differ by copy.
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

fn assert_same_fold(x: &Gate, y: &Gate) {
    assert_eq!(x.folded.vault, y.folded.vault, "Vault's part");
    assert_eq!(x.folded.people, y.folded.people, "People's part");
    assert_eq!(x.folded.grant, y.folded.grant, "Grant's part");
    assert_eq!(x.folded.machine, y.folded.machine, "Machine's part");
    assert_eq!(x.folded.setting, y.folded.setting, "Setting's part");
    assert_eq!(x.folded.rooted, y.folded.rooted);
    assert_eq!(x.folded.order(), y.folded.order(), "the fold's order of the log");
}

#[test]
fn a_second_machine_set_up_through_the_gates_entries_holds_the_log_the_catalogue_and_its_rows() {
    let (o, mut a) = open_a(StoreAt::InMemory);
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
    let before = log::acts(&a.store.snapshot()).len();
    pair(&mut a, &o, &mut b, Reach::Vault, 10);
    assert_eq!(log::acts(&a.store.snapshot()).len(), before + 3, "pairing, hold grant and residence");
    let vb = b.store.snapshot();
    assert_eq!(core_vault::log::identity(&vb).map(|i| i.vault), a.folded.vault.vault(), "the pin: the vault's id from the pairing");
    assert!(log::acts(&vb).is_empty() && raw(&b, &note_key).is_none());

    let done = sync(&mut a, &mut b, 20);
    assert!(done.reports[0].1.receipts.iter().any(|r| r.changed.contains(&note_key)),
        "B holds A's row after the first round");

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
    // Each peer rebuilds the view from its own log.
    let sent_back = decoded(&b.units_for(ma, t(30)));
    assert!(!sent_back.iter().any(send::is_view_of_the_fold));
}

#[test]
fn a_row_written_on_a_arrives_on_b_with_as_stamp() {
    let mut f = fixture(true, Reach::Vault);
    let key = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let done = sync(&mut f.a, &mut f.b, 60);
    let on_a = raw(&f.a, &key).expect("A holds its row");
    let on_b = raw(&f.b, &key).expect("the row arrived on B");
    assert_eq!(on_a, on_b, "the row, its stamp included, is the same on both machines");
    assert_eq!(on_b.stamp.machine, f.a.machine, "the stamp names the machine it was written on");
    let receipt = done.reports[0].1.receipts.iter().find(|r| r.changed.contains(&key)).expect("a receipt names the row");
    assert_eq!(receipt.end, ReceiptEnd::Received);
    assert_eq!(receipt.actor, Holder::machine(f.a.machine));
    assert_eq!(receipt.verb, VERB_RECEIVE);
    assert!(done.reports[0].1.receipts.iter().any(|r| !r.acts.is_empty()), "the acts' receipt names them");
    // An arrival receipt must stay local or every sync would generate another receipt.
    let head = core_rows::store::RowKey::by_id(crate::kinds::TABLE_RECEIPT_OF_ARRIVAL, receipt.id.0);
    assert!(f.b.store.snapshot().get(&head).is_some(), "B keeps the receipt of the arrival");
    let stays = [crate::kinds::TABLE_RECEIPT_OF_ARRIVAL, crate::kinds::TABLE_RECEIPT_LINE_HERE];
    let back = decoded(&f.b.units_for(me(&f.a), t(61)));
    assert!(!back.iter().any(|u| matches!(u, Unit::Row(c) if stays.contains(&c.key.table))));
    let units = decoded(&f.a.units_for(me(&f.b), t(62)));
    let first_row = units.iter().position(|u| !matches!(u, Unit::Act(_))).expect("rows after the acts");
    assert!(units[first_row..].iter().all(|u| !matches!(u, Unit::Act(_))), "every act comes before every row");
    assert!(matches!(&units[0], Unit::Act(a) if a.body.vault.is_none()), "the first act first");
}

// GA13. Later rows in one receive must see the staged index counts of earlier rows.
#[test]
fn two_rows_of_one_partition_that_arrive_in_one_receive_leave_the_writers_shared_counts() {
    let mut f = fixture(true, Reach::Vault);
    put_memo(&mut f.a, &f.o, "m1", "milk and bread", Vec::new(), 50);
    put_memo(&mut f.a, &f.o, "m2", "bread and honey", Vec::new(), 51);
    let done = sync(&mut f.a, &mut f.b, 60);
    assert!(done.reports[0].1.taken >= 2);
    assert_eq!(index_bodies(&f.a), index_bodies(&f.b), "B's index entries and shared counts are A's");
}

#[test]
fn a_receive_run_whose_expectation_no_longer_holds_lands_nothing() {
    let (o, mut a) = open_a(StoreAt::InMemory);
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
    let signed = acts(
        &mut f.a,
        &f.o,
        vec![(KIND_PERSON_ADMITTED, crate::walk::bench::admission(p2)), give(Holder::person(p2), powers::READ, Reach::Vault)],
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
    let again = f.b.receive(ma, vec![core_replica::encode(&Unit::Act(child.clone()))], t(62));
    assert_eq!((again.known, again.receipts.len()), (1, 0));
    let r = f.b.receive(ma, vec![core_replica::encode(&Unit::Act(parent.clone()))], t(63));
    assert!(r.refused.is_empty(), "{:?}", r.refused);
    let v = f.b.store.snapshot();
    assert!(log::in_log(&v, &parent.id()) && log::in_log(&v, &child.id()));
    assert_eq!(log::verdict(&v, &child.id()), Some(Verdict::Counted));
    assert!(log::held(&v, &child.id()).is_none());
    assert_eq!(f.b.folded.grant.standing_of(&Holder::person(p2)).len(), 1, "the Grant stands on B");
}

// RP-3, RP-4, ME-3/4/8, PK-1. Late arrivals after erasure on unlike machines.
#[test]
fn rank_1_late_arrivals_against_erase_when_b_does_not_know_the_kind_and_holds_no_index() {
    let mut f = fixture(false, Reach::Vault);
    let memo = put_memo(&mut f.a, &f.o, "m1", "words to be erased", Vec::new(), 50);
    assert!(has_index_entries(&f.a, &memo));
    sync(&mut f.a, &mut f.b, 51);
    sync(&mut f.a, &mut f.c, 52);
    assert!(raw(&f.b, &memo).is_some(), "B carries the row");
    assert!(f.b.store.shown().get(&memo).is_none(), "B shows a row of a kind it does not know to nobody (ST-7)");
    assert!(!has_index_entries(&f.b, &memo), "and holds no index of it");

    let (_, first) = erase_begin(&f.a.store.snapshot(), &f.o.writes(70), &memo).expect("the erase begins");
    write(&mut f.a, &f.o, "erase", first, 70);
    let second = purge(&f.a.store.snapshot(), &f.o.writes(71), &memo).expect("the purge");
    write(&mut f.a, &f.o, "purge", second, 71);
    assert!(raw(&f.a, &memo).is_none() && !has_index_entries(&f.a, &memo));

    sync(&mut f.a, &mut f.b, 80);
    assert!(raw(&f.b, &memo).is_none(), "the bytes are destroyed on B");
    assert!(!has_index_entries(&f.b, &memo), "ME-8: every index entry of it is gone on B");
    assert!(matches!(mark_of(&f.b.store.snapshot(), &memo), Some(Mark::Erased { .. })), "the erase mark is kept (RP-3)");

    // C still has the old copy. Its later arrival must leave the erasure intact.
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
fn rp_6_b_is_sent_only_what_its_grant_admits() {
    let mut f = fixture(true, Reach::At(world("w1")));
    // A grant limited to one world caps full residence at predicted.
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
    // Even when the sender ignores its filter, B must reject the row.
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
pub(super) fn say_follows(g: &mut Gate, worlds: std::collections::BTreeSet<Id>, at: u64) -> Result<(), Name> {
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
    // C knows the kind but has no contact with A.
    sync(&mut f.b, &mut f.c, 52);
    assert_eq!(raw(&f.c, &key).as_ref(), Some(&on_a), "travels on from B to C unchanged");
    assert!(f.c.store.shown().get(&key).is_some(), "C knows the kind and shows it");
    assert_same_fold(&f.a, &f.c);
}

// The proved catalogue can outlive a deleted or reinstalled pack.
#[test]
fn settle_catalogue_cleans_stale_proved_catalogue_on_delete_and_fresh_install() {
    let mut f = fixture(true, Reach::Vault);
    sync(&mut f.a, &mut f.b, 32);
    let decl = notes_pack();
    let cat_key = core_pack::row_key(&NOTES);
    let proved_key = crate::open::proved_catalogue_key(&NOTES);

    let (_, install_batch) =
        core_pack::install_given(&f.a.store.snapshot(), &decl, false, log::log_place()).unwrap();
    let install_payload = bytes(&core_pack::InstallAct { pin: decl.pin() });
    acts(&mut f.a, &f.o, vec![(core_pack::ACT_INSTALL, install_payload)], install_batch, 35);
    let a_cat = raw(&f.a, &cat_key).expect("A holds notes catalogue row");

    write(
        &mut f.b,
        &f.o,
        "seed-stale-proved",
        Batch::new().put(crate::open::proved_catalogue_draft(&NOTES, &a_cat)),
        40,
    );
    assert!(raw(&f.b, &cat_key).is_none());
    assert!(raw(&f.b, &proved_key).is_some());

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

    sync(&mut f.a, &mut f.b, 45);
    assert!(raw(&f.b, &cat_key).is_some(), "re-installed catalogue row landed");
    assert!(
        raw(&f.b, &proved_key).is_none(),
        "stale proved_catalogue/<pack> must be removed on fresh Unit::Catalogue arrival"
    );
}

/// The catalogue rows of one hand-over land in one commit, and the tables are built again once behind them: each pack
/// is in force before the next unit is judged, as with one build for each row.
#[test]
fn the_catalogue_rows_of_one_hand_over_land_in_one_commit_with_their_packs_in_force() {
    let mut f = fixture(true, Reach::Vault);
    sync(&mut f.a, &mut f.b, 32);
    let packs = ["extra_one", "extra_two", "extra_three"].map(Name::new);
    let mut pins = Vec::new();
    for (n, pack) in (0..).zip(&packs) {
        let decl =
            core_pack_api::Declaration::new(pack.clone(), core_pack_api::Version::new(1, 0, 0));
        let (_, batch) =
            core_pack::install_given(&f.a.store.snapshot(), &decl, false, log::log_place())
                .unwrap();
        let install = bytes(&core_pack::InstallAct { pin: decl.pin() });
        acts(&mut f.a, &f.o, vec![(core_pack::ACT_INSTALL, install)], batch, 35 + n);
        pins.push(decl.pin());
    }
    let note = put_note(&mut f.a, &f.o, "n1", "w1", "a row behind the packs", 40);
    let units = f.a.units_for(me(&f.b), t(41));
    let report = f.b.receive(me(&f.a), units, t(42));
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let keys: Vec<_> = packs.iter().map(core_pack::row_key).collect();
    let landed: Vec<_> = report
        .receipts
        .iter()
        .filter(|r| keys.iter().any(|k| r.changed.contains(k)))
        .collect();
    assert_eq!(landed.len(), 1, "one commit for the rows of the catalogue");
    assert!(keys.iter().all(|k| landed[0].changed.contains(k) && raw(&f.b, k) == raw(&f.a, k)));
    assert!(pins.iter().all(|pin| f.b.tables.pins.contains(pin)), "each pack is in the tables");
    let in_force = f.b.folded.active_in_force_pins();
    assert!(pins.iter().all(|pin| in_force.get(&pin.name) == Some(pin)), "and in force");
    assert_eq!(raw(&f.b, &note), raw(&f.a, &note), "the row behind them landed");
}

#[test]
fn temporary_machine_with_no_job_sends_and_receives_nothing_after_cutoff_and_gives_itself_up() {
    let (o, mut a) = open_a(StoreAt::InMemory);
    let mut b = open_joining(true, 10);
    let cutoff = core_rows::scope::Moment(1_000);
    let temp = TemporaryUse { job: None, cutoff };
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer { owner: o.first, class: core_machine::MachineClass::Rented }),
        temporary: Some(temp),
    };
    let (b_id, _) = pair_with(&mut a, &mut b, link, 20);
    let full_copy = residence(&a, b_id, ResidenceLevel::FullCopy);
    acts(&mut a, &o, vec![full_copy], Batch::new(), 23);
    sync(&mut a, &mut b, 25);
    assert!(b.copy.joined);
    assert!(a.folded.machine.is_in(&b_id));
    assert!(b.folded.machine.is_in(&b_id));

    write(
        &mut a,
        &o,
        "before-cutoff",
        Batch::new().put(Draft::of(note("before"), NOTE, world("w1"), &"hello".to_string())),
        500,
    );
    sync(&mut a, &mut b, 501);
    assert!(raw(&b, &note("before")).is_some());

    // A must enforce the cutoff even before either machine ticks.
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

    let b_tick = b.tick(t(1_005), crate::tick::TickBudget::default());
    assert!(b_tick.refused.is_empty(), "B tick refused: {:?}", b_tick.refused);
    assert!(!b.folded.machine.is_in(&b_id), "running B must give itself up at cutoff");
    assert_eq!(
        b.folded.machine.record(&b_id).map(|r| r.standing),
        Some(core_machine::MachineStanding::Removed)
    );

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

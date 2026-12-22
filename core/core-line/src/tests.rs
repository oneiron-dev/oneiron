//! Tests of Line: step 3's invariants LN-1 to LN-7 by id, and each move, on a Store in memory.

use core_setting::KeyDeclRules;
use super::*;
use core_base::fingerprint::Purpose;
use core_machine::{MachineId, MachinePart};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_decls::setting::Value;
use core_setting::{KeyTable, ReadAt, clear, first_commit, set, value_in_force};
use core_rows::store::{Batch, Change, Stamp};
use core_store::{Snapshot, Store, WriteHandle};

use std::collections::BTreeMap;

mod cap_standing;
mod count_rows;
mod hold_again;
mod hold_form;
mod line_of_place;
mod switched_book;
mod two_payers;

const P: Purpose = Purpose::new("test.line");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn machine(s: &str) -> MachineId {
    MachineId::of(&[s.as_bytes()])
}
fn usd() -> Unit {
    Unit::new(UnitClass::Cash, Name::new("usd"))
}
fn credit() -> Unit {
    Unit::new(UnitClass::Credit, Name::new("api_credit"))
}

fn part(machines_in: &[MachineId], removed: &[MachineId], home: Option<MachineId>) -> MachinePart {
    // Built through Machine's own door (the first form mirrored the stored layout, which broke
    // when Machine's part gained fields).
    let mut keystore = core_secret::Keystore::in_memory();
    let mut record = |m: &MachineId| {
        let handle = keystore.generate();
        core_machine::MachineRecord {
            id: *m,
            key: keystore.public(&handle).expect("a key just made is kept"),
            class: core_machine::MachineClass::Yours,
            residence: core_machine::Residence(6),
            standing: core_machine::MachineStanding::In,
        }
    };
    let mut part = MachinePart::default();
    for m in machines_in {
        let r = record(m);
        part.admit(r);
    }
    for m in removed {
        let r = record(m);
        part.admit(r);
        part.remove(m);
    }
    if let Some(h) = home {
        part.set_home(h);
    }
    for m in machines_in {
        assert!(part.is_in(m), "a machine that was admitted is in");
    }
    part
}

struct World {
    store: Store,
    write: WriteHandle,
    keys: KeyTable,
    machines: MachinePart,
    a: MachineId,
    b: MachineId,
    clock: u64,
    acts: u64,
}

impl World {
    fn new() -> World {
        let (store, write) = Store::open_in_memory();
        let keys = KeyTable::build([(Name::new("line"), cap_key())]).expect("Line's key holds together");
        let (a, b) = (machine("a"), machine("b"));
        let mut world = World { store, write, keys, machines: part(&[a, b], &[], Some(a)), a, b, clock: 1_000, acts: 0 };
        let first = first_commit(&world.keys);
        world.apply(first, a).expect("the first commit lands");
        world
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn act(&mut self) -> Id {
        self.acts += 1;
        id(&format!("act-{}", self.acts))
    }
    fn apply(&mut self, batch: Batch, on: MachineId) -> Result<(), Refusal> {
        self.clock += 1;
        let stamp = Stamp { who: id("owner"), when: Moment(self.clock), basis: id("receipt"), machine: on.0 };
        self.write.apply(Change::from_batch(batch, &stamp)).map(|_| ())
    }
    fn open(&mut self, unit: Unit, issuer: Option<MachineId>) -> LineId {
        self.open_for(id("payer"), unit, issuer)
    }
    fn open_for(&mut self, payer: Id, unit: Unit, issuer: Option<MachineId>) -> LineId {
        let spec = LineSpec { payer, unit, place: Place::whole_world(id("world")), issuer };
        let act = self.act();
        let machines = self.machines.clone();
        let here = ThisMachine { machine: self.a, machines: &machines };
        let (line, batch) = open_line(&self.view(), &here, &spec, act).expect("the line opens");
        self.apply(batch, self.a).expect("the line lands");
        line
    }
    /// Switches a cap on at `line`'s item (`Some`), or clears it (`None`), through Setting's own write.
    fn put_cap(&mut self, line: &LineId, cap: Option<i64>) {
        self.put_cap_at(cap_place(line), cap);
    }
    /// Switches a cap on at `place` (`Some`), or clears it (`None`), through Setting's own write.
    fn put_cap_at(&mut self, place: core_setting::SettingPlace, cap: Option<i64>) {
        let view = self.view();
        let batch = match cap {
            Some(cap) => set(&view, &self.keys, &KEY_CAP, place, Value::Int(cap)).expect("the cap is set"),
            None => clear(&view, &self.keys, &KEY_CAP, place).expect("the cap is cleared"),
        };
        self.apply(batch, self.a).expect("the cap lands");
    }
    fn set_cap(&mut self, line: &LineId, cap: i64) {
        self.put_cap(line, Some(cap));
    }
    fn cap(&self, line: &LineId) -> Cap {
        let view = self.view();
        let row = read_line(&view, line).expect("the line is there");
        cap_in_force(&view, &self.keys, &row).expect("the cap reads")
    }
    fn request(&self, line: &LineId, amount: u64, held_for: HeldFor) -> HoldRequest {
        let unit = read_line(&self.view(), line).expect("the line is there").unit;
        HoldRequest { line: *line, amount, unit, held_for }
    }
    /// Holds on `on` and applies the batch there.
    fn hold(&mut self, on: MachineId, line: &LineId, amount: u64, held_for: HeldFor) -> Result<HoldSummary, Refusal> {
        let request = self.request(line, amount, held_for);
        let cap = self.cap(line);
        let machines = self.machines.clone();
        let here = ThisMachine { machine: on, machines: &machines };
        match hold(&self.view(), &here, &request, cap, None)? {
            HoldAnswer::Held { batch, hold } => {
                self.apply(batch, on)?;
                Ok(hold)
            }
            HoldAnswer::Exists(hold) => Ok(hold),
            HoldAnswer::AskIssuer(r) => panic!("asked of the issuer {:?}", r.issuer),
        }
    }
    fn hold_act(&mut self, line: &LineId, amount: u64) -> Result<HoldSummary, Refusal> {
        let act = self.act();
        self.hold(self.a, line, amount, HeldFor::Act(act))
    }
    fn with<T>(&self, on: MachineId, f: impl FnOnce(&Snapshot, &ThisMachine) -> T) -> T {
        let view = self.view();
        f(&view, &ThisMachine { machine: on, machines: &self.machines })
    }
    fn count(&self, line: &LineId) -> LineCount {
        read_line_count(&self.view(), line).expect("the count reads")
    }
}

fn word(r: Result<impl std::fmt::Debug, Refusal>) -> Name {
    r.expect_err("a refusal").word
}

// ---------------------------------------------------------------------------------------------
// The tables
// ---------------------------------------------------------------------------------------------

#[test]
fn the_tables_have_no_faults_and_name_every_invariant_they_keep() {
    assert!(HOLD_LIFE.faults(INVARIANTS).is_empty(), "{:?}", HOLD_LIFE.faults(INVARIANTS));
    assert!(ISSUER_LIFE.faults(INVARIANTS).is_empty(), "{:?}", ISSUER_LIFE.faults(INVARIANTS));
    let ids: Vec<&str> = INVARIANTS.iter().map(|i| i.id).collect();
    assert_eq!(ids, ["LN-1", "LN-2", "LN-3", "LN-4", "LN-5", "LN-6", "LN-7", "LN-8"]);
    assert_eq!(HOLD_LIFE.rows.len(), 8, "six rows of the table for a hold, the fifth written as two, and the hold taken again (C75)");
    assert!(!HOLD_LIFE.allows(HoldStage::Spent, HoldMove::Settle), "a spent hold is settled once");
    assert!(!HOLD_LIFE.allows(HoldStage::Held, HoldMove::WriteOff), "a write-off is only of a hold whose outcome is unknown");
    for end in [HoldStage::Spent, HoldStage::WrittenOff] {
        assert!(HOLD_LIFE.is_end(end));
    }
    assert!(!HOLD_LIFE.is_end(HoldStage::GivenBack) && HOLD_LIFE.allows(HoldStage::GivenBack, HoldMove::Hold), "a given-back hold is taken again by its act (C75)");
    assert!(!HOLD_LIFE.allows(HoldStage::GivenBack, HoldMove::Settle) && !HOLD_LIFE.allows(HoldStage::GivenBack, HoldMove::GiveBack), "and nothing else moves it");
}

#[test]
fn words_kinds_and_the_cap_key_are_declared_once() {
    let words = words();
    let mut sorted = words.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), words.len());
    assert!(words.iter().all(|w| w.first_segment() == "line"));
    let kinds = kinds();
    assert_eq!(kinds.len(), 4);
    assert!(kinds.iter().all(|k| k.travels() && k.name.first_segment() == "line" && k.table.first_segment() == "line"));
    let key = cap_key();
    assert!(key.check().is_ok());
    assert!(key.refuses_work.is_none(), "no line has a cap until somebody switches one on, so the default refuses no work");
    assert_eq!(key.set_by, core_setting::SetBy::Risky, "the cap guards money leaving: only the Owner, or his Grant naming it, changes it");
}

// ---------------------------------------------------------------------------------------------
// LN-1
// ---------------------------------------------------------------------------------------------

#[test]
fn ln_1_two_requests_at_once_on_one_store_one_lands_the_other_is_stale() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let view = w.view();
    let (first, second) = (w.act(), w.act());
    let ask = |act| {
        let request = w.request(&line, 60, HeldFor::Act(act));
        w.with(w.a, |_, here| hold(&view, here, &request, w.cap(&line), None)).expect("each alone fits under the cap")
    };
    let (HoldAnswer::Held { batch: one, .. }, HoldAnswer::Held { batch: two, .. }) = (ask(first), ask(second)) else {
        panic!("both are held on the issuer");
    };
    let a = w.a;
    w.apply(one, a).expect("the first lands");
    assert_eq!(word(w.apply(two, a)), core_rows::store::words::STALE, "the second is refused as stale, not merged");
    assert_eq!(w.count(&line), LineCount { held: 60, spent: 0 });
    // Tried again on a fresh view, it is judged against the count the first left.
    assert_eq!(word(w.hold(a, &line, 60, HeldFor::Act(second))), words::OVER_CAP);
}

#[test]
fn ln_1_only_the_issuer_writes_a_line() {
    let mut w = World::new();
    let line = w.open(usd(), Some(machine("a")));
    w.set_cap(&line, 100);
    let act = w.act();
    let request = w.request(&line, 10, HeldFor::Act(act));
    let answer = w.with(w.b, |view, here| hold(view, here, &request, w.cap(&line), None)).expect("asked of the issuer");
    assert_eq!(answer, HoldAnswer::AskIssuer(IssuerRequest { issuer: w.a, generation: 1, hold: request.clone() }));
    let held = w.hold(w.a, &line, 10, HeldFor::Act(act)).expect("held on the issuer");
    assert!(w.with(w.a, |view, here| check_issuer(view, &line, 1, here)).is_ok());
    assert_eq!(word(w.with(w.b, |view, here| check_issuer(view, &line, 1, here))), words::NOT_THE_ISSUER);
    assert_eq!(word(w.with(w.b, |view, here| settle(view, here, &held.hold, Some(5)))), words::NOT_THE_ISSUER);
    assert_eq!(word(w.with(w.b, |view, here| give_back(view, here, &held.hold, NotHappened::SurelyNotSent))), words::NOT_THE_ISSUER);
    assert_eq!(word(w.with(w.b, |view, here| record_charge(view, here, &line, 5, id("by hand")))), words::NOT_THE_ISSUER);
}

// ---------------------------------------------------------------------------------------------
// LN-2
// ---------------------------------------------------------------------------------------------

#[test]
fn ln_2_a_hold_is_admitted_only_within_the_cap_and_held_is_neither_spent_nor_free() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let first = w.hold_act(&line, 60).expect("within the cap");
    assert_eq!(word(w.hold_act(&line, 50)), words::OVER_CAP, "held counts against the cap");
    w.hold_act(&line, 40).expect("exactly up to the cap");
    let a = w.a;
    let batch = w.with(a, |view, here| settle(view, here, &first.hold, Some(20))).expect("settles");
    w.apply(batch, a).expect("lands");
    assert_eq!(w.count(&line), LineCount { held: 40, spent: 20 });
    w.hold_act(&line, 40).expect("what the settle did not charge is room again");
    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
    // A cap lowered later leaves the line over it; then nothing new is held.
    w.set_cap(&line, 50);
    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
}

#[test]
fn ln_2_a_cash_line_starts_at_zero_and_credit_spends_freely() {
    // The condition changed with the owner's ruling of 30 Nov 2026 on brakes: no line has a cap
    // until somebody switches one on, cash and credit alike; a cap switched on binds its line only.
    let mut w = World::new();
    let cash = w.open(usd(), None);
    assert_eq!(w.cap(&cash), Cap::Uncapped, "a cash line has no cap until one is switched on");
    w.hold_act(&cash, 1_000_000).expect("no cap, no refusal for a cap");
    let other = w.open(usd(), None);
    w.set_cap(&other, 500);
    assert_eq!(w.cap(&other), Cap::AtMost(500));
    assert_eq!(w.cap(&cash), Cap::Uncapped, "a cap on one line leaves every other line without one");
    let refused = w.hold_act(&other, 501).expect_err("over the cap");
    assert_eq!(refused.word, words::OVER_CAP);
    assert!(format!("{refused:?}").contains(&other.0.to_hex()), "the refusal names the Setting's item that lets it through (LN21)");
    let paid = w.open(credit(), None);
    assert_eq!(w.cap(&paid), Cap::Uncapped);
    w.hold_act(&paid, 1_000_000_000).expect("credit spends freely");
    w.set_cap(&paid, 10);
    assert_eq!(word(w.hold_act(&paid, 1)), words::OVER_CAP, "a cap switched on binds a credit line too");
}

#[test]
fn ln_2_a_charge_recorded_by_hand_may_pass_the_cap_and_then_nothing_new_is_held() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let a = w.a;
    let refund = id("refund paid by hand");
    let batch = w.with(a, |view, here| record_charge(view, here, &line, 150, refund)).expect("money that left is recorded");
    w.apply(batch, a).expect("lands");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 150 });
    let again = w.with(a, |view, here| record_charge(view, here, &line, 150, refund)).expect("a replay");
    assert!(again.is_empty(), "a replay of the same entry writes nothing");
    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
    let entry = read_hold_row(&w.view(), &HeldFor::Act(refund).hold_id()).expect("the entry is a row");
    assert_eq!((entry.stage, entry.charged), (HoldStage::Spent, 150));
}

// ---------------------------------------------------------------------------------------------
// LN-3
// ---------------------------------------------------------------------------------------------

/// LN19, the part the core keeps: a cost reported above the hold is kept as evidence (`reported`) and never charged,
/// and a reply that reports no usage pays its whole hold, never zero; prices and currencies are the pack's. LN7, LN11:
/// only a held hold settles, once, charging the cost up to what was held.
#[test]
fn ln_3_a_hold_is_settled_once_and_never_for_more_than_was_held() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 1_000);
    let a = w.a;
    let first = w.hold_act(&line, 60).expect("held");
    let batch = w.with(a, |view, here| settle(view, here, &first.hold, Some(500))).expect("settles");
    w.apply(batch, a).expect("lands");
    let row = read_hold_row(&w.view(), &first.hold).expect("the hold");
    assert_eq!((row.stage, row.charged, row.reported), (HoldStage::Spent, 60, Some(500)), "the charge stops at the hold");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 60 });
    let replay = w.with(a, |view, here| settle(view, here, &first.hold, Some(500))).expect("a replay");
    assert!(replay.is_empty(), "the same settle again writes nothing");
    assert_eq!(word(w.with(a, |view, here| settle(view, here, &first.hold, Some(10)))), words::ALREADY_CLOSED);
    assert_eq!(
        word(w.with(a, |view, here| give_back(view, here, &first.hold, NotHappened::SurelyNotSent))),
        words::ALREADY_CLOSED
    );
    // A reply that reports no usage pays its hold, never zero.
    let second = w.hold_act(&line, 70).expect("held");
    let batch = w.with(a, |view, here| settle(view, here, &second.hold, None)).expect("settles");
    w.apply(batch, a).expect("lands");
    assert_eq!(read_hold_row(&w.view(), &second.hold).expect("the hold").charged, 70);
    // Two settles of one hold from one view: one lands.
    let third = w.hold_act(&line, 10).expect("held");
    let view = w.view();
    let one = w.with(a, |_, here| settle(&view, here, &third.hold, Some(3))).expect("settles");
    let two = w.with(a, |_, here| give_back(&view, here, &third.hold, NotHappened::RefusedBeforeSent)).expect("gives back");
    w.apply(one, a).expect("the first lands");
    assert_eq!(word(w.apply(two, a)), core_rows::store::words::STALE);
    assert_eq!(read_hold(&w.view(), &third.hold).expect("the hold").state, HoldState::Spent);
}

// ---------------------------------------------------------------------------------------------
// LN-4
// ---------------------------------------------------------------------------------------------

#[test]
fn ln_4_an_effect_that_can_make_money_leave_needs_a_hold() {
    // Changed with the ruling on brakes (30 Nov 2026): credit is `capped: true` as cash and seconds are (any line may
    // carry a cap somebody switched on). The exact value stays checked while `capped` is in the Gate's contract.
    let payer = Charged::Payer(id("cloud account"));
    for class in [UnitClass::Cash, UnitClass::ComputeSeconds, UnitClass::Credit] {
        assert_eq!(needs_hold(class, payer, true), HoldNeed::Hold { capped: true }, "{class:?} paid by a payer needs a hold");
    }
    assert_eq!(
        needs_hold(UnitClass::ComputeSeconds, Charged::OwnersOwnMachine, true),
        HoldNeed::NoHold(NoHoldBecause::OwnersOwnMachine),
        "free work on his own machines never meets the check"
    );
    assert_eq!(needs_hold(UnitClass::Cash, payer, false), HoldNeed::NoHold(NoHoldBecause::MoneyCannotLeave));
}

// ---------------------------------------------------------------------------------------------
// LN-5
// ---------------------------------------------------------------------------------------------

/// LN8: an unresolved hold stays held until a receipt, a signed loss or an Owner's write-off; unknown is never zero.
#[test]
fn ln_5_unknown_is_never_zero_and_never_given_back() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let a = w.a;
    let lost = w.hold_act(&line, 80).expect("held");
    let stays = on_unknown_outcome(&w.view(), &lost.hold).expect("the hold stays");
    assert_eq!(stays.state, HoldState::Held);
    assert_eq!(w.count(&line), LineCount { held: 80, spent: 0 }, "unknown frees no room");
    assert_eq!(word(w.hold_act(&line, 30)), words::OVER_CAP);
    let held_at = w.clock;
    let bound = 3_600_000;
    let early = Moment(held_at + bound - 1);
    assert_eq!(word(w.with(a, |view, here| write_off(view, here, &lost.hold, early, bound))), words::BOUND_NOT_REACHED);
    let late = Moment(held_at + bound);
    let batch = w.with(a, |view, here| write_off(view, here, &lost.hold, late, bound)).expect("an Owner writes it off");
    w.apply(batch, a).expect("lands");
    let row = read_hold_row(&w.view(), &lost.hold).expect("the hold");
    assert_eq!((row.stage, row.charged), (HoldStage::WrittenOff, 0), "closed at zero");
    assert_eq!(read_hold(&w.view(), &lost.hold).expect("the hold").state, HoldState::GivenBack, "TRIAL[line-1]");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 0 });
    let evidence = w.with(a, |view, here| settle_late(view, here, &lost.hold, Some(80))).expect("a receipt after a write-off");
    assert!(evidence.is_empty(), "is evidence and charges nothing");
    assert_eq!(word(on_unknown_outcome(&w.view(), &lost.hold)), words::NOT_HELD);
}

#[test]
fn ln_5_a_late_receipt_charges_a_hold_whose_outcome_was_unknown() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let a = w.a;
    let held = w.hold_act(&line, 50).expect("held");
    on_unknown_outcome(&w.view(), &held.hold).expect("stays");
    let batch = w.with(a, |view, here| settle_late(view, here, &held.hold, Some(45))).expect("the receipt arrives");
    w.apply(batch, a).expect("lands");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 45 });
    let batch = w.with(a, |view, here| write_off(view, here, &held.hold, Moment(u64::MAX / 2), 0));
    assert_eq!(word(batch), words::ALREADY_CLOSED);
}

// ---------------------------------------------------------------------------------------------
// LN-6
// ---------------------------------------------------------------------------------------------

/// LN6: a hold is reused only for the same act; a step that runs as a new act takes a new hold.
#[test]
fn ln_6_one_act_has_one_hold_and_one_piece_of_work_one_held_hold() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    let other = w.open(usd(), None);
    w.set_cap(&line, 1_000);
    w.set_cap(&other, 1_000);
    let a = w.a;
    let act = w.act();
    let first = w.hold(a, &line, 100, HeldFor::Act(act)).expect("held");
    let replay = w.hold(a, &line, 100, HeldFor::Act(act)).expect("a replay");
    assert_eq!(replay, first, "a replay returns the hold that exists");
    assert_eq!(w.count(&line).held, 100, "and holds nothing more");
    assert_eq!(word(w.hold(a, &line, 99, HeldFor::Act(act))), words::ACT_HAS_A_HOLD);
    assert_eq!(word(w.hold(a, &other, 100, HeldFor::Act(act))), words::ACT_HAS_A_HOLD, "on any line");

    let work = id("work");
    let try_1 = HeldFor::Try { work, try_id: id("try 1") };
    let try_2 = HeldFor::Try { work, try_id: id("try 2") };
    let held = w.hold(a, &line, 10, try_1).expect("the first try holds");
    assert_eq!(word(w.hold(a, &line, 10, try_2)), words::WORK_HAS_A_HELD_HOLD);
    let batch = w.with(a, |view, here| give_back(view, here, &held.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(batch, a).expect("lands");
    w.hold(a, &line, 10, try_2).expect("the next try takes a new hold once the first is closed");

    // Two tries of one piece of work asked at once, on two lines, from one view: one lands.
    let work = id("work 2");
    let view = w.view();
    let ask = |line: &LineId, try_name: &str| {
        let request = w.request(line, 5, HeldFor::Try { work, try_id: id(try_name) });
        match w.with(a, |_, here| hold(&view, here, &request, w.cap(line), None)).expect("held") {
            HoldAnswer::Held { batch, .. } => batch,
            other => panic!("{other:?}"),
        }
    };
    let (one, two) = (ask(&line, "try a"), ask(&other, "try b"));
    w.apply(one, a).expect("the first lands");
    assert_eq!(word(w.apply(two, a)), core_rows::store::words::STALE);
}

// ---------------------------------------------------------------------------------------------
// LN-7
// ---------------------------------------------------------------------------------------------

#[test]
fn ln_7_nothing_new_starts_while_the_issuer_cannot_be_reached() {
    let mut w = World::new();
    let line = w.open(usd(), Some(machine("a")));
    w.set_cap(&line, 100);
    let held = w.hold_act(&line, 30).expect("held on the issuer");
    let act = w.act();
    let request = w.request(&line, 10, HeldFor::Act(act));
    let HoldAnswer::AskIssuer(asked) = w.with(w.b, |view, here| hold(view, here, &request, w.cap(&line), None)).expect("asked") else {
        panic!("another machine asks the issuer");
    };
    assert_eq!(issuer_unreachable(&asked).word, words::ISSUER_UNREACHABLE, "the path failed: nothing new starts");
    // No election: an issuer that is still in is not replaced from another machine.
    let b = w.b;
    let refused = w.with(b, |view, here| move_issuer(view, here, &line, b, HandOnBasis::IssuerRemoved));
    assert_eq!(word(refused), words::ISSUER_STILL_IN);
    // An issuer that is no longer in: nothing new starts there.
    w.machines = part(&[w.b], &[w.a], Some(w.b));
    assert_eq!(word(w.hold(b, &line, 10, HeldFor::Act(act))), words::ISSUER_NOT_IN);
    assert_eq!(word(w.with(b, |view, here| settle(view, here, &held.hold, Some(1)))), words::ISSUER_NOT_IN);
}

// ---------------------------------------------------------------------------------------------
// The issuer handed on
// ---------------------------------------------------------------------------------------------

#[test]
fn the_issuer_is_handed_on_to_a_new_generation_and_the_old_one_settles_what_it_holds() {
    let mut w = World::new();
    let line = w.open(usd(), Some(machine("a")));
    w.set_cap(&line, 100);
    let (a, b) = (w.a, w.b);
    let old = w.hold_act(&line, 60).expect("held in generation 1");
    let refused = w.with(a, |view, here| move_issuer(view, here, &line, b, HandOnBasis::EveryHoldSettled));
    assert_eq!(word(refused), words::HOLDS_OUT);
    let refused = w.with(b, |view, here| move_issuer(view, here, &line, b, HandOnBasis::EndOfGeneration));
    assert_eq!(word(refused), words::NOT_THE_ISSUER, "the hand-on is written on the issuer, which stops in that write");
    let batch = w.with(a, |view, here| move_issuer(view, here, &line, b, HandOnBasis::EndOfGeneration)).expect("handed on");
    w.apply(batch, a).expect("lands");
    let row = read_line(&w.view(), &line).expect("the line");
    assert_eq!((row.issuer, row.generation), (b, 2));
    assert_eq!(read_count(&w.view(), &line, 1).expect("generation 1").issuer, a);

    let act = w.act();
    let request = w.request(&line, 10, HeldFor::Act(act));
    let asked = w.with(a, |view, here| hold(view, here, &request, w.cap(&line), None)).expect("asked");
    assert!(matches!(asked, HoldAnswer::AskIssuer(IssuerRequest { issuer, generation: 2, .. }) if issuer == b));
    assert_eq!(word(w.hold(b, &line, 50, HeldFor::Act(act))), words::OVER_CAP, "the cap counts every generation");
    let new = w.hold(b, &line, 40, HeldFor::Act(act)).expect("held in generation 2");
    assert_eq!(read_hold_row(&w.view(), &new.hold).expect("the hold").generation, 2);

    assert_eq!(word(w.with(b, |view, here| settle(view, here, &old.hold, Some(60)))), words::NOT_THE_ISSUER);
    let batch = w.with(a, |view, here| settle(view, here, &old.hold, Some(25))).expect("generation 1's issuer settles it");
    w.apply(batch, a).expect("lands");
    assert_eq!(w.count(&line), LineCount { held: 40, spent: 25 });
    // With nothing out, the issuer may be moved on that basis too.
    let batch = w.with(b, |view, here| settle(view, here, &new.hold, Some(40))).expect("settles");
    w.apply(batch, b).expect("lands");
    let batch = w.with(b, |view, here| move_issuer(view, here, &line, a, HandOnBasis::EveryHoldSettled)).expect("handed back");
    w.apply(batch, b).expect("lands");
    assert_eq!(read_line(&w.view(), &line).expect("the line").generation, 3);
}

#[test]
fn an_issuer_removed_for_good_hands_its_holds_to_the_machine_that_takes_the_line() {
    let mut w = World::new();
    let line = w.open(usd(), Some(machine("a")));
    w.set_cap(&line, 100);
    let (a, b) = (w.a, w.b);
    let out = w.hold_act(&line, 60).expect("held on a");
    w.machines = part(&[b], &[a], Some(b));
    let refused = w.with(b, |view, here| move_issuer(view, here, &line, machine("c"), HandOnBasis::IssuerRemoved));
    assert_eq!(word(refused), words::ISSUER_NOT_IN);
    let batch = w.with(b, |view, here| move_issuer(view, here, &line, b, HandOnBasis::IssuerRemoved)).expect("taken over");
    w.apply(batch, b).expect("lands");
    assert_eq!(read_count(&w.view(), &line, 1).expect("generation 1").issuer, b);
    let batch = w.with(b, |view, here| write_off(view, here, &out.hold, Moment(u64::MAX / 2), 0)).expect("written off by b");
    w.apply(batch, b).expect("lands");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 0 });
}

#[test]
fn a_hold_and_a_hand_on_from_one_view_do_not_both_land() {
    let mut w = World::new();
    let line = w.open(usd(), Some(machine("a")));
    w.set_cap(&line, 100);
    let (a, b) = (w.a, w.b);
    let view = w.view();
    let act = w.act();
    let request = w.request(&line, 10, HeldFor::Act(act));
    let Ok(HoldAnswer::Held { batch: held, .. }) = w.with(a, |_, here| hold(&view, here, &request, w.cap(&line), None)) else {
        panic!("held");
    };
    let moved = w.with(a, |_, here| move_issuer(&view, here, &line, b, HandOnBasis::EveryHoldSettled)).expect("nothing is out yet");
    w.apply(moved, a).expect("the hand-on lands");
    assert_eq!(word(w.apply(held, a)), core_rows::store::words::STALE, "the hold judged on the old issuer does not land");
}

// ---------------------------------------------------------------------------------------------
// The rest of the notion
// ---------------------------------------------------------------------------------------------

#[test]
fn a_line_opens_with_the_home_machine_as_its_issuer_by_default() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    let row = read_line(&w.view(), &line).expect("the line");
    assert_eq!((row.issuer, row.generation, row.payer), (w.a, 1, id("payer")));
    assert_eq!(read_count(&w.view(), &line, 1).expect("its count").held, 0);
    let homeless = part(&[w.a], &[], None);
    let spec = LineSpec { payer: id("payer"), unit: usd(), place: Place::whole_world(id("world")), issuer: None };
    let here = ThisMachine { machine: w.a, machines: &homeless };
    assert_eq!(word(open_line(&w.view(), &here, &spec, id("another act"))), words::NO_ISSUER);
    let gone = ThisMachine { machine: w.a, machines: &w.machines };
    let spec = LineSpec { issuer: Some(machine("stranger")), ..spec };
    assert_eq!(word(open_line(&w.view(), &gone, &spec, id("a third act"))), words::ISSUER_NOT_IN);
}

#[test]
fn a_grant_maximum_bounds_each_hold_beside_the_cap() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let a = w.a;
    let grant = GrantMaximum { grant: id("agent grant"), line, maximum: 45 };
    let ask = |w: &mut World, amount| {
        let act = w.act();
        let request = w.request(&line, amount, HeldFor::Act(act));
        let answer = w.with(a, |view, here| hold(view, here, &request, w.cap(&line), Some(&grant)))?;
        match answer {
            HoldAnswer::Held { batch, .. } => w.apply(batch, a),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(word(ask(&mut w, 50)), words::OVER_GRANT_MAXIMUM);
    ask(&mut w, 45).expect("within both");
    ask(&mut w, 45).expect("the maximum bounds one hold, not their sum");
    assert_eq!(word(ask(&mut w, 45)), words::OVER_CAP, "the cap bounds the sum");
}

/// LN18, the part the core keeps: a hold is quoted in the line's exact unit, or refused; the terms, the offer, the route
/// and the price behind a quote are the pack's (NOTES, "Old-fix properties").
#[test]
fn a_quote_in_another_unit_or_of_nothing_is_refused() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let act = w.act();
    let eur = HoldRequest { line, amount: 10, unit: Unit::new(UnitClass::Cash, Name::new("eur")), held_for: HeldFor::Act(act) };
    assert_eq!(word(w.with(w.a, |view, here| hold(view, here, &eur, w.cap(&line), None))), words::UNIT_MISMATCH);
    assert_eq!(word(w.hold_act(&line, 0)), words::ZERO_AMOUNT);
    assert_eq!(word(w.with(w.a, |view, here| settle(view, here, &HoldId::of(&[b"none"]), None))), words::NO_SUCH_HOLD);
}

#[test]
fn the_reads_give_the_hold_the_line_and_the_count() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 100);
    let act = w.act();
    let held = w.hold(w.a, &line, 30, HeldFor::Act(act)).expect("held");
    let read = read_hold(&w.view(), &held.hold).expect("the summary");
    assert_eq!(read, HoldSummary { hold: held.hold, line, amount: 30, state: HoldState::Held, held_for: act, payer: id("payer") });
    assert_eq!(read_line(&w.view(), &line).expect("the line").unit, usd());
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 });
    assert!(read_count(&w.view(), &line, 1).expect("the count").out.contains(&held.hold), "the hold is listed");
    assert_eq!(read_hold(&w.view(), &HoldId::of(&[b"none"])), None);
}

// ---------------------------------------------------------------------------------------------
// The caller and the payer (gate G1's half in Line), and brakes that are off by default
// ---------------------------------------------------------------------------------------------

use proptest::prelude::*;

/// The judgement takes the caller, the payers' permission and the maxima as values, and nothing else.
/// A maximum only tightens; the permission of the line's payer, and nothing else, opens another
/// payer's line; a permission proved against another payer is no permission.
#[test]
fn the_payer_is_judged_from_the_caller_and_the_line_as_values() {
    let mut w = World::new();
    let (me, other) = (id("me"), id("someone else"));
    let mine = w.open_for(me, usd(), None);
    let theirs = w.open_for(other, usd(), None);
    let view = w.view();
    let (mine, theirs) = (read_line(&view, &mine).unwrap(), read_line(&view, &theirs).unwrap());
    let (none, no_permission) = (BTreeMap::new(), PayerPermission::new());
    let caller = Caller { person: me, permission: &no_permission, maxima: &none };
    assert_eq!(judge_payer(&caller, &mine), PayerVerdict::OwnLine { maximum: None });
    assert_eq!(judge_payer(&caller, &theirs), PayerVerdict::AskPayer { payer: other });
    let named: BTreeMap<Id, u64> = [(theirs.line.0, 7), (mine.line.0, 3)].into_iter().collect();
    let caller = Caller { person: me, permission: &no_permission, maxima: &named };
    assert_eq!(judge_payer(&caller, &theirs), PayerVerdict::AskPayer { payer: other }, "a maximum is no permission");
    assert_eq!(judge_payer(&caller, &mine), PayerVerdict::OwnLine { maximum: Some(3) });
    let permission = PayerPermission::from([(theirs.line, other)]);
    let caller = Caller { person: me, permission: &permission, maxima: &named };
    assert_eq!(judge_payer(&caller, &theirs), PayerVerdict::Granted { maximum: Some(7) });
    let wrong = PayerPermission::from([(theirs.line, id("not the payer"))]);
    let caller = Caller { person: me, permission: &wrong, maxima: &named };
    assert_eq!(judge_payer(&caller, &theirs), PayerVerdict::AskPayer { payer: other }, "permission of another than the payer");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// LN13 (the second reader's finding on `hold_as`): no content of the maxima makes another
    /// payer's line spendable. Whatever the maxima hold (an entry for that line, for the caller's
    /// own, for lines that do not exist), and whatever permission stands for other lines or was
    /// proved against another payer, a hold on another payer's line answers that payer's full id
    /// to ask, holds nothing and spends nothing there.
    #[test]
    fn ln13_no_content_of_the_maxima_makes_another_payers_line_spendable(
        amount in 1u64..2_000,
        maxima_entries in proptest::collection::vec((0usize..4, 0u64..3_000), 0..6),
        permission_case in 0usize..3,
    ) {
        let mut w = World::new();
        let (me, other) = (id("me"), id("someone else"));
        let mine = w.open_for(me, usd(), None);
        let theirs = w.open_for(other, usd(), None);
        let stray = [mine.0, theirs.0, id("no line"), other];
        let maxima: BTreeMap<Id, u64> = maxima_entries.into_iter().map(|(k, m)| (stray[k], m)).collect();
        let permission = match permission_case {
            0 => PayerPermission::new(),
            1 => PayerPermission::from([(mine, me)]),
            _ => PayerPermission::from([(theirs, me)]),
        };
        let act = w.act();
        let request = w.request(&theirs, amount, HeldFor::Act(act));
        let caller = Caller { person: me, permission: &permission, maxima: &maxima };
        let answer = w.with(w.a, |view, here| hold_as(view, here, &caller, &request, Cap::Uncapped));
        prop_assert_eq!(answer, Ok(CallerHoldAnswer::AskPayer(PayerRequest { payer: other, hold: request })));
        prop_assert!(read_hold_row(&w.view(), &HeldFor::Act(act).hold_id()).is_none(), "nothing is held");
        prop_assert_eq!(w.count(&theirs), LineCount::default(), "nothing held or spent on the other payer's line");
    }

    /// LN13, LN14: with the payer's permission, or on its own line, the caller holds on the one line
    /// it named, and the maximum its Grants carry there binds the hold: it is never slipped.
    #[test]
    fn ln13_naming_another_payers_line_neither_spends_from_it_nor_slips_the_callers_maximum(
        amount in 1u64..2_000,
        own_maximum in proptest::option::of(1u64..1_000),
        maximum_on_theirs in proptest::option::of(1u64..1_000),
        permitted in any::<bool>(),
        name_theirs in any::<bool>(),
        cap in proptest::option::of(0i64..3_000),
    ) {
        let mut w = World::new();
        let (me, other) = (id("me"), id("someone else"));
        let mine = w.open_for(me, usd(), None);
        let theirs = w.open_for(other, usd(), None);
        if let Some(cap) = cap {
            w.set_cap(&theirs, cap);
            w.set_cap(&mine, cap);
        }
        let mut maxima = BTreeMap::new();
        if let Some(m) = own_maximum { maxima.insert(mine.0, m); }
        if let Some(m) = maximum_on_theirs { maxima.insert(theirs.0, m); }
        let permission = if permitted { PayerPermission::from([(theirs, other)]) } else { PayerPermission::new() };
        let named = if name_theirs { theirs } else { mine };
        let act = w.act();
        let request = w.request(&named, amount, HeldFor::Act(act));
        let cap_now = w.cap(&named);
        let caller = Caller { person: me, permission: &permission, maxima: &maxima };
        let answer = w.with(w.a, |view, here| hold_as(view, here, &caller, &request, cap_now));
        let maximum = maxima.get(&named.0).copied();
        let ask_payer = name_theirs && !permitted;
        match answer {
            Ok(CallerHoldAnswer::Answer(HoldAnswer::Held { batch, hold })) => {
                prop_assert!(!ask_payer, "another payer's line held without its permission");
                prop_assert!(maximum.is_none_or(|m| amount <= m), "the caller's maximum was slipped");
                prop_assert_eq!(hold.payer, if name_theirs { other } else { me });
                w.apply(batch, w.a).expect("lands");
            }
            Ok(CallerHoldAnswer::AskPayer(asked)) => {
                prop_assert!(ask_payer, "asked a payer whose word stands");
                prop_assert_eq!(asked.payer, other);
            }
            Ok(other_answer) => prop_assert!(false, "a first hold answered {:?}", other_answer),
            Err(r) => {
                let over_maximum = maximum.is_some_and(|m| amount > m);
                let over_cap = cap.is_some_and(|c| amount > c as u64);
                prop_assert!(
                    (!ask_payer && over_maximum && r.word == words::OVER_GRANT_MAXIMUM)
                        || (!ask_payer && !over_maximum && over_cap && r.word == words::OVER_CAP),
                    "refused with {:?}", r
                );
                prop_assert!(read_hold_row(&w.view(), &HeldFor::Act(act).hold_id()).is_none(), "a refusal holds nothing");
            }
        }
        if ask_payer || !name_theirs {
            prop_assert_eq!(w.count(&theirs), LineCount::default(), "nothing held or spent on the other payer's line");
        }
    }

    /// The owner's ruling on brakes (30 Nov 2026): a line with no cap switched on is never refused
    /// for a cap, whatever its unit and however much is held.
    #[test]
    fn a_line_with_no_cap_switched_on_is_never_refused_for_a_cap(
        class in prop_oneof![Just(UnitClass::Cash), Just(UnitClass::Credit), Just(UnitClass::ComputeSeconds)],
        amounts in proptest::collection::vec(1u64..u64::from(u32::MAX), 1..8),
    ) {
        let mut w = World::new();
        let line = w.open(Unit::new(class, Name::new("unit")), None);
        prop_assert_eq!(w.cap(&line), Cap::Uncapped);
        let mut held = 0u64;
        for amount in amounts {
            w.hold_act(&line, amount).expect("no cap, no refusal for a cap");
            held += amount;
        }
        prop_assert_eq!(w.count(&line), LineCount { held, spent: 0 });
    }

    /// The rule `may_change` on a cap (one property over the old cap and the new, `None` for no row; the largest number
    /// is a finite cap like any other): the smaller is stricter and the absent value, no cap, is looser than any number.
    /// Switching a cap on, or lowering it, tightens; raising or clearing one loosens, and the rule lets only the Owner,
    /// or a Grant of the Owner's that names the key, make it. The line reads the new cap. The door that applies the rule
    /// to a write is the Gate's `setting.set` and `setting.clear`, and its test is the Gate's.
    #[test]
    fn the_rule_may_change_lets_only_the_owner_or_his_naming_grant_raise_or_clear_a_cap(
        old in proptest::option::of(prop_oneof![0i64..1_000, Just(i64::MAX)]),
        new in proptest::option::of(prop_oneof![0i64..1_000, Just(i64::MAX)]),
    ) {
        use core_setting::{Actor, Direction, Kin, MayChange, OwnerGrant, classify_change, mark_in_force, may_change};
        let mut w = World::new();
        let line = w.open(usd(), None);
        w.put_cap(&line, old);
        let wider = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (None, b) => b.is_some(),
            (Some(_), None) => false,
            (Some(a), Some(b)) => a > b,
        };
        let expected = if old == new {
            Direction::Same
        } else if wider(old, new) {
            Direction::Tightens
        } else {
            Direction::Loosens
        };
        let view = w.view();
        let agent = Actor::Person(id("agent"));
        let class = classify_change(&view, &w.keys, &agent, &Kin::default(), &KEY_CAP, cap_place(&line), new.map(Value::Int).as_ref())
            .expect("classified");
        prop_assert_eq!(class.direction, expected);
        if class.direction.is_loose() {
            let mark = mark_in_force(&view, &w.keys, &KEY_CAP).expect("the key is declared");
            let other_key = [OwnerGrant { grant: id("grant for mail"), keys: vec![Name::new("mail.fetch.every_ms")] }];
            let naming = [OwnerGrant { grant: id("grant for the cap"), keys: vec![KEY_CAP] }];
            let caller = |is_owner, owner_grants| core_setting::Caller { is_owner, owner_grants };
            prop_assert!(may_change(&KEY_CAP, mark, &caller(false, &[])).is_err(), "nobody else relaxes a cap");
            prop_assert!(may_change(&KEY_CAP, mark, &caller(false, &other_key)).is_err(), "a Grant naming another key does not");
            prop_assert_eq!(may_change(&KEY_CAP, mark, &caller(true, &[])).expect("the Owner"), MayChange::Owner);
            prop_assert_eq!(
                may_change(&KEY_CAP, mark, &caller(false, &naming)).expect("his Grant naming it"),
                MayChange::UnderOwnerGrant(id("grant for the cap"))
            );
        }
        w.put_cap(&line, new);
        prop_assert_eq!(w.cap(&line), new.map_or(Cap::Uncapped, |c| Cap::AtMost(c as u64)));
    }
}

/// A cap switched on below what is held stops new holds and frees nothing: money already held
/// stays held, an unknown outcome stays held, and a settle still charges at most what was held.
/// A cap entry that is not a whole number reads as zero, never as no cap.
#[test]
fn a_cap_switched_on_below_what_is_held_keeps_held_money_held() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    let first = w.hold_act(&line, 300).expect("no cap yet");
    let second = w.hold_act(&line, 200).expect("no cap yet");
    w.set_cap(&line, 100);
    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
    let a = w.a;
    let still = w.with(a, |view, _| on_unknown_outcome(view, &first.hold)).expect("an unknown outcome stays held");
    assert_eq!(still.state, HoldState::Held);
    assert_eq!(w.count(&line), LineCount { held: 500, spent: 0 }, "held money stays held under a lower cap");
    let batch = w.with(a, |view, here| settle(view, here, &second.hold, Some(900))).expect("settles");
    w.apply(batch, a).expect("lands");
    assert_eq!(w.count(&line), LineCount { held: 300, spent: 200 }, "a settle charges at most what was held");
    let not_a_number = set(&w.view(), &w.keys, &KEY_CAP, cap_place(&line), Value::Text("lots".into()));
    assert!(not_a_number.is_err(), "a cap that is not a whole number is never written; a row holding one reads zero");
    assert_eq!(w.cap(&line), Cap::AtMost(100));
}

// ---------------------------------------------------------------------------------------------
// A cap somebody switched on that cannot be read is zero, never "no cap" (no cap by default)
// ---------------------------------------------------------------------------------------------

/// A cap switched on at zero refuses every hold on its line: zero is a cap, not "no cap".
#[test]
fn a_cap_switched_on_at_zero_refuses_every_hold() {
    let mut w = World::new();
    let line = w.open(credit(), None);
    w.set_cap(&line, 0);
    assert_eq!(w.cap(&line), Cap::AtMost(0));
    assert_eq!(word(w.hold_act(&line, 1)), words::OVER_CAP);
}

/// The door the vault's place opens: a row of the cap at the vault caps every line, met with each line's own row, so it
/// only tightens: a line's lower cap stands under a higher vault row, and no value shows as a relaxed risky Setting.
#[test]
fn a_cap_at_the_vault_binds_every_line_and_only_tightens() {
    let mut w = World::new();
    let (own, none) = (w.open(usd(), None), w.open(credit(), None));
    w.set_cap(&own, 50);
    w.put_cap_at(core_setting::SettingPlace::Vault, Some(30));
    assert_eq!((w.cap(&own), w.cap(&none)), (Cap::AtMost(30), Cap::AtMost(30)));
    w.put_cap_at(core_setting::SettingPlace::Vault, Some(100));
    assert_eq!((w.cap(&own), w.cap(&none)), (Cap::AtMost(50), Cap::AtMost(100)));
    assert!(core_setting::relaxed_risky(&w.view(), &w.keys).is_empty());
}

/// Folds signed acts on `line`'s slot of the cap through Setting's own fold, and lands the rows its projection writes.
/// Each act is (name, the cap it switches on or `None` for a clear, the acts it saw).
fn fold_cap_acts(w: &mut World, line: &LineId, acts: &[(&str, Option<i64>, &[&str])]) {
    use core_setting::{ACT_SET, ActProofs, Actor, Doubt, Kin, SettingActPayload, SettingFold, SettingHanded, SettingPart, SlotWrite, projection};
    let proofs = ActProofs { decider: Some(Actor::Person(id("owner"))), power_live: true, doubt: Doubt::None, kin: Kin::default() };
    let mut part = SettingPart::new();
    for (name, cap, seen) in acts {
        let seen = seen.iter().map(|s| id(s)).collect();
        let write = match cap {
            Some(cap) => SlotWrite::set(KEY_CAP, cap_place(line), &Value::Int(*cap), seen),
            None => SlotWrite::clear(KEY_CAP, cap_place(line), seen),
        };
        let payload = SettingActPayload { writes: vec![write] }.encode();
        let act = core_rows::act::ActParts { id: id(name), vault: None, kind: ACT_SET, signer: id("key of the owner"), seq: 1, parents: Vec::new(), at: Moment(1), payload };
        let handed = SettingHanded { keys: &w.keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &Default::default(), rows: &Default::default(), rootings_batch: false };
        core_rows::act::FoldRule::fold_act(&SettingFold, &mut part, &act, &handed).expect("folds");
    }
    let batch = projection(&w.view(), &part, &w.keys);
    let a = w.a;
    w.apply(batch, a).expect("the projection lands");
}

/// Two Owners change one line's cap on two machines that did not see each other. The key's order settles it the same
/// on every machine (the stricter stands): two caps switched on read the smaller, with or without an earlier value
/// both saw; a cap switched on beside a clear stands. Never "no cap".
#[test]
fn two_caps_switched_on_at_once_read_the_stricter_never_no_cap() {
    let cases: [(&str, &[(&str, Option<i64>, &[&str])], u64); 3] = [
        ("with a common earlier value", &[("m0", Some(80), &[]), ("m1", Some(50), &["m0"]), ("m2", Some(20), &["m0"])], 20),
        ("with no common earlier value", &[("m1", Some(50), &[]), ("m2", Some(20), &[])], 20),
        ("a cap beside a clear", &[("m0", Some(80), &[]), ("m1", Some(30), &["m0"]), ("m2", None, &["m0"])], 30),
    ];
    for (what, acts, stricter) in cases {
        let mut w = World::new();
        let line = w.open(usd(), None);
        fold_cap_acts(&mut w, &line, acts);
        assert_eq!(w.cap(&line), Cap::AtMost(stricter), "{what}");
        assert_eq!(word(w.hold_act(&line, stricter + 1)), words::OVER_CAP, "{what}");
        w.hold_act(&line, stricter).expect("within the stricter cap");
    }
}

/// The accepted default of the cap is lost: every line reads zero.
#[test]
fn a_lost_default_reads_zero_never_no_cap() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    let a = w.a;
    w.apply(Batch::new().delete(core_setting::default_row_key(&KEY_CAP)), a).expect("the default row is lost");
    let in_force = value_in_force(&w.view(), &w.keys, &KEY_CAP, &ReadAt::item(line.0)).expect("reads");
    assert_eq!(in_force.source, core_setting::Source::DefaultLost);
    assert_eq!(w.cap(&line), Cap::AtMost(0));
}

/// A line's row of the cap cannot be read (it does not decode, the fold marked it so, or it holds no whole number), or
/// it holds the key's strictest value, as the rooting signs it for a row that could not be read: the line reads zero.
#[test]
fn an_unreadable_row_reads_zero_never_no_cap() {
    use core_setting::{RowValue, SlotStanding, ValueRow};
    let unreadable = |value: RowValue, standing| move |line: &LineId| ValueRow { key: KEY_CAP, place: cap_place(line), value, standing };
    let rows: [(&str, Box<dyn Fn(&LineId) -> core_rows::store::Draft>); 3] = [
        ("a row that does not decode", Box::new(|line| cap_row_at(cap_place(line), &"not a row of Setting"))),
        ("a row the fold marks unreadable", Box::new(move |line| cap_row_at(cap_place(line), &unreadable(RowValue::Unreadable, SlotStanding::Unreadable)(line)))),
        ("a row that holds no whole number", Box::new(move |line| cap_row_at(cap_place(line), &unreadable(RowValue::Set(Value::Text("lots".into())), SlotStanding::Settled)(line)))),
    ];
    for (what, row) in rows {
        let mut w = World::new();
        let line = w.open(usd(), None);
        let a = w.a;
        w.apply(Batch::new().put(row(&line)), a).expect("lands");
        assert_eq!(w.cap(&line), Cap::AtMost(0), "{what}");
    }
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, cap_key().strictest.as_int().expect("an Int"));
    let in_force = value_in_force(&w.view(), &w.keys, &KEY_CAP, &ReadAt::item(line.0)).expect("reads");
    assert_eq!(in_force.source, core_setting::Source::Row(cap_place(&line)), "the line's own row gives the value");
    assert_eq!(w.cap(&line), Cap::AtMost(0), "the strictest value is zero");
}

/// A row of Setting's table at `place`'s slot of the cap, with any body: only the deliberately malformed rows are made
/// here; a valid row is written through Setting's `set`.
fn cap_row_at<T: serde::Serialize>(place: core_setting::SettingPlace, body: &T) -> core_rows::store::Draft {
    core_rows::store::Draft::of(core_setting::value_row_key(&KEY_CAP, &place), core_setting::KIND_VALUE, core_setting::store_place(&place), body)
}

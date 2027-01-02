//! A signed write can enter the log and still have no effect on a setting.

use crate::laboratory::*;
use crate::limits::{key_power, set_limits};
use core_base::register::Name;
use core_decls::grant::{EndChoice, GrantId, GrantKind, Reach, roles};
use core_decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, Slot, SlotRevision, SlotStanding, SlotValue, Value,
    ValueInForce,
};
use core_gate::core_body::part_a::setting::{self, Change};
use core_gate::core_body::part_a::words::OUTSIDE_THE_PLACE;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::open::vault_place;
use core_gate::{Gate, Ports};
use core_grant::words::MISSING_POWER;
use core_project::ProjectId;
use core_rows::scope::Place;
use core_setting::words::{ACT_UNREADABLE, RISKY_NEEDS_OWNER};
use core_setting::{
    ACT_BATCH, ACT_SET, MarkMove, SettingActPayload, SettingPlace, SlotId, SlotWrite, Source,
};
use core_vault::Verdict;
use serde::Serialize;

const PACK: Name = Name::new("projset");
const READ_PING: Name = Name::new("projset.ping");
const NORMAL_KEY: Name = Name::new("projset.choice");
const RISKY_KEY: Name = Name::new("projset.guard");

fn projset_pack() -> Pack {
    let mut d = declared(PACK, &[READ_PING]);
    d.keys.push(
        KeyDecl::new(
            NORMAL_KEY,
            text("default"),
            text("default"),
            CompareRule::NotComparable,
        )
        .at(&[
            PlaceKind::Vault,
            PlaceKind::Project,
            PlaceKind::Person,
            PlaceKind::Machine,
        ]),
    );
    d.keys.push(
        KeyDecl::new(
            RISKY_KEY,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
    );
    pack_of(d, |_| Ok(says(&())))
}

fn paired(pack: Pack) -> (Lab, Gate) {
    let mut lab = Lab::with_packs(vec![pack]);
    let mut peer = lab.pair_in_full_with_ports(Ports::default());
    lab.exchange(&mut peer);
    (lab, peer)
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

#[derive(Clone, Copy, Debug)]
struct Target {
    place: Place,
    slot: SettingPlace,
}

fn vault() -> Target {
    Target {
        place: vault_place(),
        slot: SettingPlace::Vault,
    }
}

fn project((id, place): (ProjectId, Place)) -> Target {
    Target {
        place,
        slot: SettingPlace::Project(id.0),
    }
}

fn signed(lab: &mut Lab, actor: &Device, kind: Name, writes: Vec<SlotWrite>) -> Verdict {
    let act = lab.sign(actor, kind, SettingActPayload { writes }.encode(), None);
    lab.receive(act)
}

impl Target {
    fn at(self, key: Name) -> Slot {
        Slot {
            key,
            place: self.slot,
        }
    }

    fn value(self, key: Name, value: Value) -> SlotValue {
        SlotValue {
            key,
            place: self.slot,
            value,
        }
    }

    fn read(self, lab: &mut Lab, key: Name) -> ValueInForce {
        lab.read_at(OWNER, setting::READ, &key, self.place)
    }

    fn peer_read(self, lab: &mut Lab, peer: &mut Gate, key: Name) -> ValueInForce {
        done_as(lab.call_on_peer_at(peer, OWNER, setting::READ, &key, self.place))
    }

    fn revision(self, lab: &mut Lab, key: Name) -> SlotRevision {
        lab.read_at(OWNER, setting::READ_SLOT, &self.at(key), self.place)
    }

    fn matches_peer(self, lab: &mut Lab, peer: &mut Gate, key: Name) {
        let slot = self.at(key.clone());
        let rev: SlotRevision =
            done_as(lab.call_on_peer_at(peer, OWNER, setting::READ_SLOT, &slot, self.place));
        assert_eq!(rev, self.revision(lab, key.clone()));
        assert_eq!(self.peer_read(lab, peer, key.clone()), self.read(lab, key));
    }

    fn set(self, lab: &mut Lab, who: Option<&Device>, key: Name, value: Value) {
        let args = self.value(key, value);
        let change: Change = lab.read_at(who, setting::SET, &args, self.place);
        assert!(change.signed);
    }

    fn clear(self, lab: &mut Lab, who: &Device, key: Name) {
        let args = self.at(key);
        let change: Change = lab.read_at(who, setting::CLEAR, &args, self.place);
        assert!(change.signed);
    }

    fn settled(self, lab: &mut Lab, expected: Option<&str>) -> SlotRevision {
        let rev = self.revision(lab, NORMAL_KEY);
        assert_eq!(rev.standing, SlotStanding::Settled);
        assert_eq!(rev.value, expected.map(text));
        let read = self.read(lab, NORMAL_KEY);
        assert_eq!(read.value, text(expected.unwrap_or("default")));
        if expected.is_some() {
            assert_eq!(read.source, Source::Row(self.slot));
            assert_eq!(read.standing, SlotStanding::Settled);
        } else {
            assert_eq!(read.source, Source::Default);
        }
        rev
    }

    fn pending(self, lab: &mut Lab, key: Name, expected: Value) {
        let rev = self.revision(lab, key.clone());
        assert_eq!(
            (rev.value, rev.standing),
            (None, SlotStanding::Pending),
            "{self:?}"
        );
        assert_eq!(self.read(lab, key).value, expected);
    }

    fn propose(self, lab: &mut Lab, actor: &Device, key: Name, value: Value, expected: Value) {
        let write = SlotWrite::set(key.clone(), self.slot, &value, vec![]);
        assert_eq!(signed(lab, actor, ACT_SET, vec![write]), Verdict::Counted);
        self.pending(lab, key, expected);
    }

    #[track_caller]
    fn ask_for_edits(
        self,
        lab: &mut Lab,
        actor: &Device,
        set: &impl Serialize,
        clear: &impl Serialize,
    ) {
        let asked = lab.call_at(actor, setting::SET, set, self.place);
        lab.assert_asks_an_owner(asked, &setting::SET);
        let asked = lab.call_at(actor, setting::CLEAR, clear, self.place);
        lab.assert_asks_an_owner(asked, &setting::CLEAR);
    }

    fn outside(self, lab: &mut Lab, actor: &Device, allowed: &[Target]) {
        let set = self.value(NORMAL_KEY, text("outside"));
        self.ask_for_edits(lab, actor, &set, &self.at(NORMAL_KEY));
        for target in allowed {
            assert_eq!(
                refused(lab.call_at(actor, setting::SET, &set, target.place)).word,
                OUTSIDE_THE_PLACE
            );
        }
        self.propose(lab, actor, NORMAL_KEY, set.value, text("default"));
    }

    fn risky(self, lab: &mut Lab, actor: &Device, key: Name, value: Value, expected: Value) {
        let set = self.value(key.clone(), value);
        let asked = lab.call_at(actor, setting::SET, &set, self.place);
        lab.assert_asks_an_owner(asked, &setting::SET);
        self.propose(lab, actor, key, set.value, expected);
    }
}

fn isolated(lab: &mut Lab, others: &[Target]) {
    for &other in others {
        let read = other.read(lab, NORMAL_KEY);
        assert_eq!(
            (read.value, read.source),
            (text("default"), Source::Default),
            "{other:?}"
        );
    }
}

fn exercise_writes(
    mut lab: Lab,
    peer: &mut Gate,
    actor: &Device,
    target: Target,
    others: &[Target],
    label: &str,
) -> Lab {
    let first = format!("plan-{label}");
    let last = format!("refold-{label}");
    target.set(&mut lab, Some(actor), NORMAL_KEY, text(&first));
    target.settled(&mut lab, Some(&first));
    isolated(&mut lab, others);
    lab.exchange(peer);
    target.matches_peer(&mut lab, peer, NORMAL_KEY);
    for other in others {
        let read = other.peer_read(&mut lab, peer, NORMAL_KEY);
        assert_eq!(
            (read.value, read.source),
            (text("default"), Source::Default)
        );
    }

    target.clear(&mut lab, actor, NORMAL_KEY);
    target.settled(&mut lab, None);
    lab.exchange(peer);
    target.matches_peer(&mut lab, peer, NORMAL_KEY);

    target.set(&mut lab, Some(actor), NORMAL_KEY, text(&last));
    lab.exchange(peer);
    lab = lab.reopen();
    target.settled(&mut lab, Some(&last));
    isolated(&mut lab, others);
    target.matches_peer(&mut lab, peer, NORMAL_KEY);
    lab
}

fn grant_in_a(lab: &mut Lab) -> (Target, Target, Device, GrantId) {
    let [a, b] = ["A", "B"].map(|name| project(lab.start_project(name, None)));
    let bob = lab.let_in("Bob", &[]);
    let grant = lab.give_at(bob.holder(), &[setting::SET], a.place);
    (a, b, bob, grant)
}

#[test]
fn case_i_and_v_project_a_set_clear_count_locally_on_peer_and_read_scoping() {
    let (mut lab, mut peer) = paired(projset_pack());
    let (a, b, bob, _) = grant_in_a(&mut lab);
    exercise_writes(lab, &mut peer, &bob, a, &[b, vault()], "direct");
}

#[test]
fn case_ii_project_b_vault_and_proposal_grant_stay_refused_and_uncounted() {
    let mut lab = Lab::with_packs(vec![projset_pack()]);
    let (a, b, bob, _) = grant_in_a(&mut lab);
    for target in [b, vault()] {
        target.outside(&mut lab, &bob, &[a]);
    }
    isolated(&mut lab, &[a]);

    let carol = lab.let_in_agent("Carol", &[]);
    let mut proposal = grant_of(carol.holder(), &[setting::SET]);
    proposal.reach = Reach::At(a.place);
    proposal.kind = GrantKind::Proposal {
        end: EndChoice::Never,
    };
    lab.owner(GIVE, &proposal);
    a.propose(
        &mut lab,
        &carol,
        NORMAL_KEY,
        text("proposal-only"),
        text("default"),
    );
}

#[test]
fn case_iii_risky_key_at_project_a_stays_untouched() {
    use core_checkin::keys::RUNG_WAIT_MS;
    let mut lab = Lab::with_packs(vec![projset_pack()]);
    let a = project(lab.start_project("A", None));
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], a.place);
    a.risky(
        &mut lab,
        &bob,
        RISKY_KEY,
        Value::Bool(false),
        Value::Bool(true),
    );
    let wait = a.read(&mut lab, RUNG_WAIT_MS).value;
    a.risky(&mut lab, &bob, RUNG_WAIT_MS, Value::Int(1), wait);
    lab.owner(
        setting::MOVE_MARK,
        &MarkMove {
            key: NORMAL_KEY,
            to: SetBy::Risky,
        },
    );
    a.risky(
        &mut lab,
        &bob,
        NORMAL_KEY,
        text("after-mark-risky"),
        text("default"),
    );
}

#[test]
fn case_iv_grant_revocation_timing() {
    let (mut lab, mut peer) = paired(projset_pack());
    let (a, b, bob, grant_a) = grant_in_a(&mut lab);
    let grant_b = lab.give_at(bob.holder(), &[setting::SET], b.place);
    a.set(&mut lab, Some(&bob), NORMAL_KEY, text("before"));
    let before = a.settled(&mut lab, Some("before"));
    assert_eq!(before.heads.len(), 1);

    lab.take_back(grant_a);
    lab.take_back(grant_b);
    assert_eq!(a.settled(&mut lab, Some("before")), before);
    lab.exchange(&mut peer);
    a.matches_peer(&mut lab, &mut peer, NORMAL_KEY);
    let mut lab = lab.reopen();
    assert_eq!(a.settled(&mut lab, Some("before")), before);

    let set = a.value(NORMAL_KEY, text("after"));
    a.ask_for_edits(&mut lab, &bob, &set, &a.at(NORMAL_KEY));
    let direct = SlotWrite::set(NORMAL_KEY, a.slot, &set.value, before.heads);
    assert_eq!(
        signed(&mut lab, &bob, ACT_SET, vec![direct]),
        Verdict::Counted
    );
    let rev = a.revision(&mut lab, NORMAL_KEY);
    assert_eq!(
        (rev.standing, rev.value),
        (SlotStanding::Pending, Some(text("before")))
    );
    assert_eq!(a.read(&mut lab, NORMAL_KEY).value, text("before"));
    b.propose(&mut lab, &bob, NORMAL_KEY, text("after-b"), text("default"));
    lab.exchange(&mut peer);
    for target in [a, b] {
        target.matches_peer(&mut lab, &mut peer, NORMAL_KEY);
    }
}

fn outside_write() -> (Name, Value, Value) {
    (NORMAL_KEY, text("outside"), text("default"))
}

fn mixed_writes(
    lab: &mut Lab,
    actor: &Device,
    allowed: Target,
    other: Target,
    (key, value, default): (Name, Value, Value),
) {
    let writes = vec![
        SlotWrite::set(NORMAL_KEY, allowed.slot, &text("allowed"), vec![]),
        SlotWrite::set(key.clone(), other.slot, &value, vec![]),
    ];
    let before = [
        allowed.revision(lab, NORMAL_KEY),
        other.revision(lab, key.clone()),
    ];
    assert_eq!(
        signed(lab, actor, ACT_SET, writes.clone()),
        Verdict::CountsForNothing(ACT_UNREADABLE)
    );
    for ((target, k, expected), rev) in [
        (allowed, NORMAL_KEY, text("default")),
        (other, key.clone(), default.clone()),
    ]
    .into_iter()
    .zip(before)
    {
        assert_eq!(rev.value, None);
        assert_eq!(target.revision(lab, k.clone()), rev);
        assert_eq!(target.read(lab, k).value, expected);
    }
    assert_eq!(signed(lab, actor, ACT_BATCH, writes), Verdict::Counted);
    allowed.pending(lab, NORMAL_KEY, text("default"));
    other.pending(lab, key, default);
}

#[test]
fn multi_write_negative_never_counts_beyond_reach() {
    let mut lab = Lab::with_packs(vec![projset_pack()]);
    let (a, b, bob, _) = grant_in_a(&mut lab);
    for other in [b, vault()] {
        mixed_writes(&mut lab, &bob, a, other, outside_write());
    }
    mixed_writes(
        &mut lab,
        &bob,
        a,
        a,
        (RISKY_KEY, Value::Bool(false), Value::Bool(true)),
    );
}

struct Tree {
    parent: Target,
    child: Target,
    sibling: Target,
    unrelated: Target,
    direct: Device,
    steward: Device,
}

fn tree(lab: &mut Lab) -> Tree {
    let (id, place) = lab.start_project("Parent", None);
    let child = lab.start_project_under("Child", id, None);
    let chain = core_project::parent_chain(&lab.rows(), child.0).unwrap();
    assert!(chain.nearest_first().contains(&place));
    let sibling = project(lab.start_project_under("Sibling", id, None));
    let unrelated = project(lab.start_project("Unrelated", None));
    let direct = lab.let_in("Bob", &[]);
    lab.give_at(direct.holder(), &[setting::SET], place);
    lab.add_role_powers(roles::STEWARD, &[setting::SET]);
    let steward = lab.let_in("Cara", &[]);
    lab.give_role_at(steward.holder(), roles::STEWARD, place);
    Tree {
        parent: project((id, place)),
        child: project(child),
        sibling,
        unrelated,
        direct,
        steward,
    }
}

#[test]
fn nested_parent_grant_direct_and_role_set_clear_count_at_child_across_sync_and_refold() {
    let (mut lab, mut peer) = paired(projset_pack());
    let t = tree(&mut lab);
    let others = [t.parent, t.sibling, t.unrelated, vault()];
    for (label, actor) in [("direct", &t.direct), ("role", &t.steward)] {
        lab = exercise_writes(lab, &mut peer, actor, t.child, &others, label);
    }
}

#[test]
fn nested_parent_grant_direct_and_role_negative_boundaries() {
    let (mut lab, mut peer) = paired(projset_pack());
    let t = tree(&mut lab);
    for actor in [&t.direct, &t.steward] {
        t.unrelated.outside(&mut lab, actor, &[t.parent, t.child]);
        vault().outside(&mut lab, actor, &[t.parent, t.child]);
        t.child.risky(
            &mut lab,
            actor,
            RISKY_KEY,
            Value::Bool(false),
            Value::Bool(true),
        );
        mixed_writes(&mut lab, actor, t.child, t.unrelated, outside_write());
    }
    lab.exchange(&mut peer);
    let mut lab = lab.reopen();
    for target in [t.child, t.unrelated, vault()] {
        target.pending(&mut lab, NORMAL_KEY, text("default"));
        target.matches_peer(&mut lab, &mut peer, NORMAL_KEY);
    }
    t.child.pending(&mut lab, RISKY_KEY, Value::Bool(true));
    t.child.matches_peer(&mut lab, &mut peer, RISKY_KEY);
}

const BUDGET: Name = Name::new("pinset.budget");
const CAP: Name = Name::new("pinset.guard_cap");

fn ordered_pin_pack() -> Pack {
    let mut d = declared(Name::new("pinset"), &[Name::new("pinset.ping")]);
    let key = |name| {
        KeyDecl::new(
            name,
            Value::Int(1200),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person])
    };
    d.keys.extend([key(BUDGET), key(CAP).risky()]);
    pack_of(d, |_| Ok(says(&())))
}

fn ceilings(lab: &mut Lab) {
    for key in [BUDGET, CAP] {
        vault().set(lab, OWNER, key, Value::Int(1000));
    }
}

impl Target {
    fn expect(self, lab: &mut Lab, key: Name, number: i64, source: Source) -> ValueInForce {
        let read = self.read(lab, key);
        assert_eq!(read.value, Value::Int(number), "{self:?}");
        assert_eq!(read.source, source, "{self:?}");
        read
    }

    fn pending_pin(self, gate: &Gate, key: Name) {
        let id = SlotId {
            key,
            place: self.slot,
        };
        let rev = gate
            .folded
            .setting
            .pin_revision(&id, &gate.tables.keys)
            .unwrap();
        assert_eq!((rev.value, rev.standing), (None, SlotStanding::Pending));
    }

    fn signed_pin_stays_pending(self, lab: &mut Lab, actor: &Device, key: Name, value: Value) {
        let write = SlotWrite::pin_set(key.clone(), self.slot, &value, vec![]);
        assert_eq!(signed(lab, actor, ACT_SET, vec![write]), Verdict::Counted);
        self.pending_pin(&lab.gate, key);
    }
}

#[test]
fn strict_ordered_ceilings_and_project_holder_refused_pin_on_normal_and_risky_keys() {
    let (mut lab, mut peer) = paired(ordered_pin_pack());
    let (id, place) = lab.start_project("A", None);
    let a = project((id, place));
    let c = project(lab.start_project_under("Child", id, None));
    ceilings(&mut lab);
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place);

    a.set(&mut lab, Some(&bob), BUDGET, Value::Int(5000));
    a.expect(&mut lab, BUDGET, 1000, Source::Row(SettingPlace::Vault));
    a.set(&mut lab, OWNER, BUDGET, Value::Int(700));
    c.set(&mut lab, OWNER, BUDGET, Value::Int(900));
    c.expect(&mut lab, BUDGET, 700, Source::Row(a.slot));
    a.set(&mut lab, OWNER, CAP, Value::Int(5000));
    a.expect(&mut lab, CAP, 1000, Source::Row(SettingPlace::Vault));
    for key in [BUDGET, CAP] {
        let value = Value::Int(8000);
        let set = SlotValue::pin(key.clone(), a.slot, value.clone());
        let clear = Slot::pin(key.clone(), a.slot);
        a.ask_for_edits(&mut lab, &bob, &set, &clear);
        a.signed_pin_stays_pending(&mut lab, &bob, key, value);
    }

    let check = |lab: &mut Lab| {
        a.expect(lab, BUDGET, 700, Source::Row(a.slot));
        a.expect(lab, CAP, 1000, Source::Row(SettingPlace::Vault));
    };
    check(&mut lab);
    lab.exchange(&mut peer);
    for key in [BUDGET, CAP] {
        a.pending_pin(&peer, key.clone());
        a.matches_peer(&mut lab, &mut peer, key);
    }
    check(&mut lab.reopen());
}

#[test]
fn vault_holder_and_once_yes_normal_pin_narrowing_and_clear_restore_ceiling() {
    use core_gate_read::opening::OpeningChoice::ApproveOnce;

    let (mut lab, mut peer) = paired(ordered_pin_pack());
    lab.set(core_checkin::keys::OPENING_REASK_MS, Value::Int(0));
    let (id, place) = lab.start_project("A", None);
    let a = project((id, place));
    let b = project(lab.start_project("B", None));
    let c = project(lab.start_project_under("Child", id, None));
    vault().set(&mut lab, OWNER, BUDGET, Value::Int(1000));
    let alice = lab.let_in("Alice", &[setting::SET]);

    let pin = SlotValue::pin(BUDGET, a.slot, Value::Int(5000));
    let change: Change = lab.read_at(&alice, setting::SET, &pin, place);
    assert!(change.signed);
    assert_eq!(change.direction, core_setting::Direction::Loosens);
    let pinned = Source::Pin(a.slot);
    let ceiling = Source::Row(SettingPlace::Vault);
    for target in [a, c] {
        target.expect(&mut lab, BUDGET, 5000, pinned);
    }
    for target in [b, vault()] {
        target.expect(&mut lab, BUDGET, 1000, ceiling);
    }
    lab.exchange(&mut peer);
    a.matches_peer(&mut lab, &mut peer, BUDGET);

    c.set(&mut lab, Some(&alice), BUDGET, Value::Int(3000));
    c.expect(&mut lab, BUDGET, 3000, Source::Row(c.slot));
    a.expect(&mut lab, BUDGET, 5000, pinned);
    a.set(&mut lab, Some(&alice), BUDGET, Value::Int(2500));
    for target in [a, c] {
        target.expect(&mut lab, BUDGET, 2500, Source::Row(a.slot));
    }

    for target in [a, c] {
        target.clear(&mut lab, &alice, BUDGET);
    }
    a.expect(&mut lab, BUDGET, 5000, pinned);
    done(lab.call_at(&alice, setting::CLEAR, &Slot::pin(BUDGET, a.slot), place));
    a.expect(&mut lab, BUDGET, 1000, ceiling);
    lab.exchange(&mut peer);
    a.matches_peer(&mut lab, &mut peer, BUDGET);

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place);
    let pin = SlotValue::pin(BUDGET, a.slot, Value::Int(4000));
    let asked = lab.call_at(&bob, setting::SET, &pin, place);
    lab.assert_asks_an_owner(asked, &setting::SET);
    let (req, _) = lab.hold_direct_power_at(&bob, setting::SET, &pin, place);
    let asked = lab.asked_for_verb(OWNER, &setting::SET);
    assert_eq!(asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    lab.tick_ok();
    let (_, receipt) = done(lab.tell(&bob, &req));
    let yes = lab.gate.folded.once_yes.for_ask(&asked.ask).unwrap();
    assert_eq!(yes.spent_by, Some(receipt.acts[0].0));
    let read = a.expect(&mut lab, BUDGET, 4000, pinned);
    lab.exchange(&mut peer);
    assert_eq!(a.peer_read(&mut lab, &mut peer, BUDGET), read);
    assert_eq!(a.read(&mut lab.reopen(), BUDGET), read);
}

#[test]
fn risky_pin_owner_and_exact_key_holder_requires_checkin_and_rejects_project_key_grant() {
    let (mut lab, mut peer) = paired(ordered_pin_pack());
    let a = project(lab.start_project("A", None));
    let set = SlotValue::pin(CAP, a.slot, Value::Int(6000));
    let clear = Slot::pin(CAP, a.slot);
    let pin = (6000, Source::Pin(a.slot));
    let ceiling = (1000, Source::Row(SettingPlace::Vault));

    vault().set(&mut lab, OWNER, CAP, Value::Int(1000));
    done(lab.call_at(OWNER, setting::SET, &set, a.place));
    a.expect(&mut lab, CAP, pin.0, pin.1);
    done(lab.call_at(OWNER, setting::CLEAR, &clear, a.place));
    a.expect(&mut lab, CAP, ceiling.0, ceiling.1);

    let dave = lab.let_in("Dave", &[setting::SET]);
    lab.give_at(dave.holder(), &[key_power(CAP)], a.place);
    assert_eq!(
        refused(lab.call_at(&dave, setting::SET, &set, a.place)).word,
        RISKY_NEEDS_OWNER
    );

    let eve = lab.let_in("Eve", &[setting::SET, key_power(CAP)]);
    for (verb, args, before, after) in [
        (setting::SET, encode(&set), ceiling, pin),
        (setting::CLEAR, encode(&clear), pin, ceiling),
    ] {
        let frame = lab.frame(&verb, args, a.place);
        let req = lab.request(verb, frame, a.place);
        let (ask, _) = held(lab.tell(&eve, &req));
        a.expect(&mut lab, CAP, before.0, before.1);
        done(lab.answer(OWNER, ask, core_checkin::Reply::ApproveOnce));
        lab.tick_ok();
        done(lab.tell(&eve, &req));
        let read = a.expect(&mut lab, CAP, after.0, after.1);
        lab.exchange(&mut peer);
        assert_eq!(a.peer_read(&mut lab, &mut peer, CAP), read);
    }
}

#[test]
fn pin_limits_suppress_live_and_fold_and_corrupt_pin_fails_closed() {
    use core_rows::store::{Batch, Draft};
    let mut lab = Lab::with_packs(vec![ordered_pin_pack()]);
    let a = project(lab.start_project("A", None));
    ceilings(&mut lab);
    let alice = lab.let_in("Alice", &[setting::SET]);
    let eve = lab.let_in("Eve", &[setting::SET, key_power(CAP)]);
    let owner = lab.second_owner("Owner2");

    let mut number = 2000;
    for (who, key) in [(&alice, BUDGET), (&eve, CAP), (&owner, CAP)] {
        for reach in [Reach::At(a.place), Reach::Vault] {
            for kind in set_limits(key.clone()) {
                number += 10;
                let limit = lab.block(who.holder(), reach, kind);
                let value = Value::Int(number);
                let set = SlotValue::pin(key.clone(), a.slot, value.clone());
                let clear = Slot::pin(key.clone(), a.slot);
                assert_eq!(
                    refused(lab.call_at(who, setting::SET, &set, a.place)).word,
                    MISSING_POWER
                );
                assert_eq!(
                    refused(lab.call_at(who, setting::CLEAR, &clear, a.place)).word,
                    MISSING_POWER
                );
                a.signed_pin_stays_pending(&mut lab, who, key.clone(), value);
                a.expect(
                    &mut lab,
                    key.clone(),
                    1000,
                    Source::Row(SettingPlace::Vault),
                );
                lab.release(limit);
            }
        }
    }
    for (actor, key) in [(&alice, BUDGET), (&owner, CAP)] {
        let pin = SlotValue::pin(key.clone(), a.slot, Value::Int(4500));
        done(lab.call_at(actor, setting::SET, &pin, a.place));
        a.expect(&mut lab, key, 4500, Source::Pin(a.slot));
    }

    lab.plant(Batch::new().put(Draft {
        key: core_setting::pin_value_row_key(&BUDGET, &a.slot),
        kind: core_setting::KIND_VALUE,
        place: core_setting::store_place(&a.slot),
        body: vec![0xff, 0, 0xde, 0xad],
        readers: None,
    }));
    let bad = a.expect(&mut lab, BUDGET, 0, Source::Unreadable(Some(a.slot)));
    assert_eq!(bad.standing, SlotStanding::Unreadable);
}

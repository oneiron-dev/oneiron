use crate::laboratory::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::{Holder, pack_holder, powers};
use core_decls::pack::keys::ASK_ON_EVERY_UPGRADE;
use core_decls::schedule::{JobDecl, LapseAfter, When};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_gate::core_body::part_a::pack::{
    AcceptNonWideningUpgradesAnswer, AcceptNonWideningUpgradesArgs, CatalogueAnswer,
    CatalogueEntry, CatalogueListing, LIST_CATALOGUE, LandedUpgrade, Nothing, RECORD_VERDICT,
    UpgradeSkipReason, VerdictArgs, WaitingCompiledUpgrade,
};
use core_gate::open::{plan_of, vault_place};
use core_gate::words::{INPUT_UNREADABLE, NO_SUCH_VERB, NOT_AVAILABLE_HERE};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, ReceiptEnd};
use core_gate_read::opening::{
    PackBatchOnceClose, PackBatchOnceWitness, canonical_batch_upgrade_pins,
    encode_pack_batch_once_close_payload, encode_pack_install_payload,
};
use core_grant::Giver;
use core_pack::verbs::{
    ACCEPT_NON_WIDENING_UPGRADES, ACCEPT_UPGRADE, REMOVE, SWITCH_OFF, SWITCH_ON, UPGRADE,
};
use core_pack::words::{DECLARATION_UNREADABLE, UPGRADE_WAITS, VERSION_NOT_NEWER};
use core_pack::{
    ACT_BATCH_ONCE_CLOSE, ACT_INSTALL, AutoLanded, CatalogueRow, PackState, Verdict, WORK_TEST_RUN,
    grant_counts, read_row,
};
use core_pack_api::{FileDecl, Pin, Version, shipped_texts};
use core_rows::store::{Batch, Draft, ReaderRule, Row, RowKey, View};
use core_schedule::{DueKey, DueRow, Trigger};
use core_setting::{DefaultRead, read_default};
use std::collections::BTreeSet;

const LANTERN: Name = Name::new("lantern");
const LIT: Name = Name::new("lantern.lit");

fn version(minor: u32) -> Version {
    Version::new(1, minor, 0)
}

fn build(pack: Name, verb: Name, minor: u32, asks: &[Name]) -> Pack {
    let mut d = declared(pack, &[verb]);
    d.version = version(minor);
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.extend(asks.iter().cloned());
    pack_of(d, move |_| Ok(says(&minor)))
}

fn lantern(minor: u32, asks: &[Name]) -> Pack {
    build(LANTERN, LIT, minor, asks)
}

fn first_lantern() -> Lab {
    Lab::with_packs(vec![lantern(1, &[])])
}

fn lantern_with_reader() -> (Lab, Device) {
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[LIT, powers::READ]);
    (lab, mina)
}

fn read_u32(lab: &mut Lab, who: &Device, verb: Name) -> Option<u32> {
    match lab.call(who, verb, &()) {
        CallAnswer::Refused { refusal, .. } if refusal.word == NOT_AVAILABLE_HERE => None,
        answer => Some(done_as(answer)),
    }
}

fn lit(lab: &mut Lab, who: &Device) -> Option<u32> {
    read_u32(lab, who, LIT)
}

fn catalogue(lab: &Lab, pack: &Name) -> CatalogueRow {
    read_row(&lab.rows(), pack).unwrap().unwrap().1
}

fn row(lab: &Lab) -> CatalogueRow {
    catalogue(lab, &LANTERN)
}

fn raw_row(lab: &Lab) -> Row {
    lab.rows().get(&core_pack::row_key(&LANTERN)).unwrap()
}

fn request(lab: &mut Lab, verb: Name, args: Vec<u8>) -> CallReq {
    let input = lab.frame(&verb, args, vault_place());
    lab.request(verb, input, vault_place())
}

fn accept(lab: &mut Lab, pack: &Pack) -> CallReq {
    request(lab, ACCEPT_UPGRADE, pack.0.encode())
}

fn stage(lab: &mut Lab, pack: &Pack) {
    let req = request(lab, UPGRADE, pack.0.encode());
    let answer = lab.tell(OWNER, &req);
    lab.settled(answer);
}

fn deny(lab: &mut Lab, who: &Device, req: &CallReq) {
    let (pending, _) = held(lab.tell(who, req));
    let ask = lab.pending(pending).ask;
    assert_eq!(lab.asks(OWNER)[0].ask, ask);
    lab.deny_ask(ask);
}

fn accepted(answer: CallAnswer) -> (CatalogueAnswer, usize) {
    let (output, receipt) = done(answer);
    (decode(&output), receipt.acts.len())
}

fn link_and_accept(lab: Lab, owner: &Device, pack: &Pack) -> Lab {
    let mut lab = lab.reopen_with(vec![pack.clone()]);
    let req = accept(&mut lab, pack);
    accepted(lab.tell(owner, &req));
    lab
}

fn landed(from: u32, to: u32) -> [AutoLanded; 1] {
    [AutoLanded {
        pack: LANTERN,
        from: version(from),
        to: version(to),
    }]
}

fn passed(pack: &Pack) -> Verdict {
    Verdict {
        hash: pack.0.content_hash(),
        passed: true,
    }
}

fn assert_pin(lab: &Lab, pack: &Pack) {
    let row = row(lab);
    assert!(row.apart.is_none());
    assert_eq!(row.pin_in_force(), Some(pack.0.pin()));
}

fn assert_stopped(lab: &mut Lab, who: &Device, state: PackState) {
    assert_eq!(lantern_entry(lab, Some(who)).state, state);
    assert_eq!(refused(lab.call(who, LIT, &())).word, NO_SUCH_VERB);
}

fn sole_grant(lab: &Lab, pack: &Name) -> Id {
    let standing = lab.gate.folded.grant.standing_of(&pack_holder(pack));
    assert_eq!(standing.len(), 1, "{pack}");
    standing[0].id.0
}

fn assert_owed(lab: &Lab, pack: &Name, grant: Id) {
    assert_eq!(sole_grant(lab, pack), grant);
    assert!(grant_counts(&catalogue(lab, pack), grant));
    let markers = lab.gate.store.markers(&WORK_TEST_RUN);
    assert!(
        markers.iter().any(|m| m.key == pack.as_str().as_bytes()),
        "{pack}"
    );
}
fn givers(lab: &Lab) -> Vec<Giver> {
    let standing = lab.gate.folded.grant.standing_of(&pack_holder(&LANTERN));
    standing.into_iter().map(|grant| grant.giver).collect()
}

fn listed_packs(lab: &mut Lab, who: Option<&Device>) -> Vec<CatalogueEntry> {
    let listing: CatalogueListing = lab.read(who, LIST_CATALOGUE, &Nothing);
    assert!(listing.unreadable.is_empty());
    listing.packs
}

fn lantern_entry(lab: &mut Lab, who: Option<&Device>) -> CatalogueEntry {
    listed_packs(lab, who)
        .into_iter()
        .find(|p| p.name == LANTERN)
        .expect("lantern is in the catalogue")
}

fn signed_act_count(lab: &Lab) -> usize {
    lab.rows().scan(&core_vault::log::TABLE_ACT, b"").len()
}

#[test]
fn owner_key_upgrade() {
    let work = [powers::WORK];
    let mut lab = first_lantern();
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mina = lab.let_in("Mina", &[ACCEPT_UPGRADE, LIT]);
    let mut lab = lab.reopen_with(vec![lantern(2, &[])]);
    assert_eq!(lab.gate.changed_packs().len(), 1);
    assert_eq!(lit(&mut lab, &mina), None);

    let before = lab.footprint();
    let unreadable = request(&mut lab, ACCEPT_UPGRADE, vec![9, 8, 7]);
    assert_eq!(
        refused(lab.tell(&mina, &unreadable)).word,
        DECLARATION_UNREADABLE
    );
    assert_eq!(lab.footprint(), before);
    let second = accept(&mut lab, &lantern(2, &[]));
    deny(&mut lab, &mina, &second);
    assert_eq!(lit(&mut lab, &mina), None);

    let second = accept(&mut lab, &lantern(2, &[]));
    let (answer, acts) = accepted(lab.tell(OWNER, &second));
    assert_eq!(
        (answer.give_asked, answer.waits.len(), acts),
        (vec![], 0, 1)
    );
    let again = accept(&mut lab, &lantern(2, &[]));
    assert_eq!(refused(lab.tell(OWNER, &again)).word, VERSION_NOT_NEWER);
    let mut lab = lab.reopen();
    assert_eq!((lit(&mut lab, &mina), givers(&lab).len()), (Some(2), 1));

    let mut lab = lab.reopen_with(vec![lantern(3, &work)]);
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    let third = accept(&mut lab, &lantern(3, &work));
    let (answer, acts) = accepted(lab.tell(&mina, &third));
    assert_eq!((answer.give_asked, acts), (work.to_vec(), 1));
    assert_eq!((lit(&mut lab, &mina), givers(&lab).len()), (Some(3), 1));
}

#[test]
fn an_upgrade_that_asks_for_more_is_given_by_who_accepts_it() {
    let work = [powers::WORK];
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[ACCEPT_UPGRADE, LIT, powers::GIVE, powers::WORK]);
    lab.asks_first(mina.person, true);
    let mut lab = lab.reopen_with(vec![lantern(2, &work)]);
    let closed = accept(&mut lab, &lantern(2, &work));
    deny(&mut lab, &mina, &closed);
    assert!(lab.asks(OWNER).is_empty());

    for stands in [false, true] {
        let opening = lab.open_to(&mina, &ACCEPT_UPGRADE);
        let accepts = accept(&mut lab, &lantern(2, &work));
        let (waits, _) = held(lab.tell(&mina, &accepts));
        if !stands {
            lab.take_back(opening);
        }
        done(lab.answer(OWNER, waits, Reply::ApproveOnce));
        let answer = lab.tell(&mina, &accepts);
        if !stands {
            assert_eq!(refused(answer).word, core_grant::words::MISSING_POWER);
            assert_eq!(givers(&lab).len(), 1);
            continue;
        }
        let (answer, acts) = accepted(answer);
        assert_eq!((answer.give_asked, acts), (vec![], 2));
    }
    let mut lab = lab.reopen();
    assert_eq!(lit(&mut lab, &mina), Some(2));
    let [first, more] = givers(&lab).try_into().unwrap();
    let [owner, mina] = [lab.owner, mina.person].map(Giver::Person);
    assert!([[&owner, &mina], [&mina, &owner]].contains(&[&first, &more]));

    let scout = lab.let_in_agent("Scout", &[ACCEPT_UPGRADE, powers::GIVE, powers::ARCHIVE]);
    lab.open_to(&scout, &ACCEPT_UPGRADE);
    let asks = [powers::WORK, powers::ARCHIVE];
    let mut lab = lab.reopen_with(vec![lantern(3, &asks)]);
    let accepts = accept(&mut lab, &lantern(3, &asks));
    held(lab.tell(&scout, &accepts));
}

#[test]
fn non_widening_upgrade_auto_lands_and_is_readable_by_owner() {
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[LIT]);
    assert_eq!(lit(&mut lab, &mina), Some(1));
    let old = sole_grant(&lab, &LANTERN);
    let before = signed_act_count(&lab);
    let v2 = lantern(2, &[]);
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(signed_act_count(&lab), before);
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert_pin(&lab, &v2);
    assert_owed(&lab, &LANTERN, old);
    let entry = lantern_entry(&mut lab, OWNER);
    assert_eq!(entry.pin_in_force, Some(v2.0.pin()));
    assert_eq!(entry.verdict, None);
    assert_eq!(entry.auto_landed, landed(1, 2));
    lab.tick_ok();
    assert!(lab.gate.store.markers(&WORK_TEST_RUN).is_empty());
    let entry = lantern_entry(&mut lab, OWNER);
    assert_eq!(entry.verdict, Some(passed(&v2)));
    assert_eq!(entry.auto_landed, landed(1, 2));
    let seq = lab.gate.seq();
    let mut lab = lab.reopen();
    assert_eq!(lab.gate.seq(), seq);
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert_eq!(lantern_entry(&mut lab, OWNER).auto_landed, landed(1, 2));
}

fn check_waits(strict: bool, asks: &[Name]) -> (Lab, Device) {
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[LIT]);
    if strict {
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    }
    let v2 = lantern(2, asks);
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    let changed = lab.gate.changed_packs();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].asks.is_empty(), asks.is_empty());
    assert_eq!(lit(&mut lab, &mina), None);
    let entry = lantern_entry(&mut lab, OWNER);
    assert_eq!(entry.pin_in_force, Some(lantern(1, &[]).0.pin()));
    assert!(entry.auto_landed.is_empty());
    let req = accept(&mut lab, &v2);
    accepted(lab.tell(OWNER, &req));
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert!(lantern_entry(&mut lab, OWNER).auto_landed.is_empty());
    (lab, mina)
}

#[test]
fn widening_upgrade_still_waits_for_accept() {
    check_waits(false, &[powers::WORK]);
}

#[test]
fn strict_pack_setting_holds_non_widening_upgrade_until_accept() {
    let (mut lab, mina) = check_waits(true, &[]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(false));
    let mut lab = lab.reopen_with(vec![lantern(3, &[])]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(3));
    assert_eq!(lantern_entry(&mut lab, OWNER).auto_landed, landed(2, 3));
}

#[test]
fn older_linked_declaration_never_downgrades_pin() {
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[LIT]);
    let v2 = lantern(2, &[]);
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut lab, &mina), Some(2));
    let mut lab = lab.reopen_with(vec![lantern(1, &[])]);
    let changed = lab.gate.changed_packs();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].in_force, version(2));
    assert_eq!(changed[0].linked, version(1));
    assert_eq!(lit(&mut lab, &mina), None);
    let entry = lantern_entry(&mut lab, OWNER);
    assert_eq!(entry.pin_in_force, Some(v2.0.pin()));
    assert_eq!(entry.auto_landed, landed(1, 2));
    let mut lab = lab.reopen_with(vec![v2]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert_eq!(lantern_entry(&mut lab, OWNER).auto_landed, landed(1, 2));
}

#[test]
fn two_machines_opening_same_new_build_converge_to_same_pin() {
    let (mut a, mina) = lantern_with_reader();
    let mut b = a.pair_in_folder();
    for lab in [&mut a, &mut b] {
        assert_eq!(lit(lab, &mina), Some(1));
    }
    let next = lantern(2, &[]);
    let mut a = a.reopen_with(vec![next.clone()]);
    a.exchange(&mut b.gate);
    assert_eq!(lit(&mut a, &mina), Some(2));
    assert_eq!(lit(&mut b, &mina), Some(1));
    let mut b = b.reopen_with(vec![next.clone()]);
    a.exchange(&mut b.gate);
    for (side, who) in [(&mut a, OWNER), (&mut b, Some(&mina))] {
        assert!(side.gate.changed_packs().is_empty());
        assert_eq!(lit(side, &mina), Some(2));
        let entry = lantern_entry(side, who);
        assert_eq!(entry.pin_in_force, Some(next.0.pin()));
        assert_eq!(entry.auto_landed, landed(1, 2));
    }
}

#[test]
fn switch_off_and_remove_after_auto_land_replicate_to_peer() {
    use PackState::{Active, Off, Removed};
    let (mut first, mina) = lantern_with_reader();
    let mut a = first.pair_in_folder();
    let mut b = first.pair_in_folder();
    for side in [&mut first, &mut a, &mut b] {
        assert_eq!(lit(side, &mina), Some(1));
    }
    let v2 = lantern(2, &[]);
    let mut first = first.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut first, &mina), Some(2));
    let v3 = lantern(3, &[powers::WORK]);
    stage(&mut first, &v3);
    first.owner(
        RECORD_VERDICT,
        &VerdictArgs {
            pack: LANTERN,
            hash: v3.0.content_hash(),
            passed: true,
        },
    );
    first.owner(SWITCH_OFF, &LANTERN);
    assert_eq!(refused(first.call(&mina, LIT, &())).word, NO_SUCH_VERB);
    assert_eq!(lantern_entry(&mut first, OWNER).state, Off);

    b.clock = first.clock + 5000;
    let mut b = b.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut b, &mina), Some(2));
    for peer in [&mut a, &mut b] {
        first.exchange(&mut peer.gate);
        assert_stopped(peer, &mina, Off);
        let upgrade = row(peer).upgrade.unwrap();
        assert_eq!(upgrade.pin, v3.0.pin());
        assert_eq!(upgrade.verdict, Some(passed(&v3)));
    }
    assert_eq!(
        lantern_entry(&mut b, Some(&mina)).pin_in_force,
        Some(v2.0.pin())
    );
    first.owner(SWITCH_ON, &LANTERN);
    for (peer, version) in [(&mut a, 1), (&mut b, 2)] {
        first.exchange(&mut peer.gate);
        assert_eq!(lantern_entry(peer, Some(&mina)).state, Active);
        assert_eq!(lit(peer, &mina), Some(version));
    }
    for (verb, state) in [(SWITCH_OFF, Off), (REMOVE, Removed)] {
        first.owner(verb, &LANTERN);
        assert_eq!(lantern_entry(&mut first, OWNER).state, state);
        for peer in [&mut a, &mut b] {
            first.exchange(&mut peer.gate);
            assert_stopped(peer, &mina, state);
        }
    }
}

#[test]
fn owner_accepted_v3_on_peer_converges_without_split_pin_after_auto_land() {
    let (mut a, mina) = lantern_with_reader();
    let owner = a.next_owner_device();
    let b = a.pair_in_folder();
    let mut c = a.pair_in_folder();
    let v2 = lantern(2, &[]);
    let v3 = lantern(3, &[powers::WORK]);
    let mut a = a.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut a, &mina), Some(2));
    let mut b = b.reopen_with(vec![v3.clone()]);
    assert_eq!(lit(&mut b, &mina), None);
    let req = accept(&mut b, &v3);
    accepted(b.tell(&owner, &req));
    assert_eq!(lit(&mut b, &mina), Some(3));
    assert!(!row(&b).choice.saw.contains(&v2.0.pin()));
    a.exchange(&mut b.gate);
    for side in [&a, &b] {
        assert_pin(side, &v3);
    }
    let mut a = a.reopen_with(vec![v3.clone()]);
    assert!(a.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut a, &mina), Some(3));
    c.clock = b.clock + 5000;
    let mut c = c.reopen_with(vec![v2]);
    assert_eq!(lit(&mut c, &mina), Some(2));
    b.exchange(&mut c.gate);
    assert_pin(&c, &v3);
}

#[test]
fn auto_land_with_new_setting_key_and_job_opens_cleanly() {
    const CADENCE: Name = Name::new("lantern.cadence");
    const LAPSE: Name = Name::new("lantern.lapse");
    const SWEEP: Name = Name::new("lantern.sweep");
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[LIT]);
    assert_eq!(lit(&mut lab, &mina), Some(1));
    let keys = [(CADENCE, 60_000, 0), (LAPSE, 30_000, -1)].map(|(name, value, min)| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(min),
            CompareRule::SmallerIsStricter,
        )
    });
    let mut d = lantern(2, &[]).0;
    d.keys.extend(keys.clone());
    d.jobs
        .push(JobDecl::new(SWEEP, When::Setting(CADENCE)).lapse_after(LapseAfter::Setting(LAPSE)));
    let v2 = pack_of(d, |_| Ok(says(&2u32)));
    assert!(core_pack::can_auto_land(&lantern(1, &[]).0, &v2.0));
    let check = |lab: &mut Lab| {
        assert!(lab.gate.changed_packs().is_empty());
        assert_eq!(lit(lab, &mina), Some(2));
        let rows = lab.rows();
        for (key, n) in keys.iter().zip([60_000, 30_000]) {
            assert_eq!(
                read_default(&rows, key),
                DefaultRead::Accepted(Value::Int(n))
            );
        }
        let due = rows.get(&DueKey::new(SWEEP, None).row_key()).unwrap();
        assert_eq!(
            *DueRow::from_row(&due).unwrap().trigger(),
            Trigger::Every {
                period_ms: 60_000,
                first: None
            }
        );
    };
    let mut lab = lab.reopen_with(vec![v2]);
    check(&mut lab);
    check(&mut lab.reopen());
}

fn proved_catalogue_key(pack: &Name) -> RowKey {
    let mut key = b"proved_catalogue/".to_vec();
    key.extend_from_slice(pack.as_str().as_bytes());
    RowKey::new(core_gate::kinds::TABLE_LOCAL, key)
}

fn saved(lab: &Lab) -> Option<Row> {
    let entry = lab.rows().get(&proved_catalogue_key(&LANTERN))?;
    Some(Row::from_stored(&entry.body).expect("saved pin must be a readable stored row"))
}

fn proved(lab: &Lab) -> CatalogueRow {
    core_pack::read_body(&saved(lab).unwrap().body).unwrap()
}

fn deliver_one_way(from: &mut Lab, to: &mut Lab) {
    let from_t = from.next();
    let units = from.gate.units_for(to.machine(), from_t);
    let to_t = to.next();
    let report = to.gate.receive(from.machine(), units, to_t);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

#[test]
fn auto_landed_tick_verdict_does_not_revert_peer_switch_off_or_remove() {
    let (mut first, mina) = lantern_with_reader();
    let mut peer = first.pair_in_folder();
    assert!(
        row(&first)
            .gives
            .contains_key(&lantern(1, &[]).0.content_hash())
    );
    let staged = lantern(5, &[powers::WORK]);
    stage(&mut first, &staged);
    first.exchange(&mut peer.gate);

    for (n, verb, state) in [
        (2, SWITCH_OFF, PackState::Off),
        (3, REMOVE, PackState::Removed),
    ] {
        let next = lantern(n, &[]);
        peer = peer.reopen_with(vec![next.clone()]);
        assert_eq!(lit(&mut peer, &mina), Some(n));
        let before = saved(&peer).unwrap();
        first.owner(verb, &LANTERN);
        assert_eq!(lantern_entry(&mut first, OWNER).state, state);
        peer.clock = first.clock + 5000;
        peer.tick_ok();
        assert_eq!(row(&peer).verdict, Some(passed(&next)));
        assert_eq!(saved(&peer), Some(before));
        first.exchange(&mut peer.gate);
        for side in [&mut first, &mut peer] {
            assert_stopped(side, &mina, state);
            if state == PackState::Off {
                assert_eq!(row(side).upgrade.unwrap().pin, staged.0.pin());
            }
        }
        if state == PackState::Off {
            first.owner(SWITCH_ON, &LANTERN);
            first.exchange(&mut peer.gate);
        }
    }
}

#[test]
fn local_owner_mutation_on_auto_landed_peer_advances_stamp_past_peer_winner() {
    let (mut first, mina) = lantern_with_reader();
    let owner = first.next_owner_device();
    let mut peer = first.pair_in_folder().reopen_with(vec![lantern(2, &[])]);
    assert_eq!(lit(&mut peer, &mina), Some(2));
    let ahead = peer.clock + 50_000;
    for (i, verb) in [SWITCH_OFF, SWITCH_ON, SWITCH_OFF].into_iter().enumerate() {
        let call = CallId::of(&[b"same-tick-peer-a", &(i as u64).to_le_bytes()]);
        let input = first.frame(&verb, encode(&LANTERN), vault_place());
        let t = at(ahead);
        let req = CallReq {
            call,
            verb,
            input,
            presented: first.proof(OWNER, call, t),
            for_whom: None,
            place: vault_place(),
        };
        done(first.gate.call(req, t));
    }
    first.clock = ahead + 100;
    let winner = raw_row(&first).stamp.when;
    assert!(winner.0 >= ahead + 2);
    assert!(peer.clock < winner.0);
    deliver_one_way(&mut first, &mut peer);
    assert_eq!(lantern_entry(&mut peer, Some(&mina)).state, PackState::Off);
    assert!(raw_row(&peer).stamp.when > winner);
    assert!(peer.clock < winner.0);
    let answer = peer.call(&owner, SWITCH_ON, &LANTERN);
    peer.settled_by(&owner, answer);
    let after = saved(&peer).unwrap().stamp.when;
    assert!(after > winner);
    first.exchange(&mut peer.gate);
    assert_eq!(lantern_entry(&mut first, OWNER).state, PackState::Active);
    assert_eq!(
        lantern_entry(&mut peer, Some(&mina)).state,
        PackState::Active
    );
    assert_eq!(lit(&mut first, &mina), Some(1));
    assert_eq!(lit(&mut peer, &mina), Some(2));
    let next = lantern(3, &[powers::WORK]);
    let req = request(&mut peer, UPGRADE, next.0.encode());
    let answer = peer.tell(&owner, &req);
    peer.settled_by(&owner, answer);
    let answer = peer.call(&owner, SWITCH_OFF, &LANTERN);
    peer.settled_by(&owner, answer);
    assert!(saved(&peer).unwrap().stamp.when > after);
    first.exchange(&mut peer.gate);
    for side in [&first, &peer] {
        let r = row(side);
        assert_eq!(r.state, PackState::Off);
        assert_eq!(r.upgrade.unwrap().pin, next.0.pin());
    }
}

fn assert_split(a: &Lab, b: &Lab) {
    let a = row(a);
    let b = row(b);
    for side in [&a, &b] {
        assert!(side.apart.is_some());
        assert_eq!(side.pin_in_force(), Some(lantern(1, &[]).0.pin()));
    }
    assert_eq!(a.choice, b.choice);
    assert_eq!(a.apart, b.apart);
}

#[test]
fn split_pin_preserved_when_receiving_descendant_of_one_branch() {
    let mut root = first_lantern();
    let [owner_a, owner_b, owner_c] = [(); 3].map(|_| root.next_owner_device());
    let [a, b, mut c, mut other] = [(); 4].map(|_| root.pair_in_folder());
    let mut a = link_and_accept(a, &owner_a, &lantern(2, &[powers::WORK]));
    a.exchange(&mut c.gate);
    a.exchange(&mut other.gate);
    let mut c = link_and_accept(c, &owner_c, &lantern(4, &[powers::WORK, powers::ARCHIVE]));
    c.exchange(&mut other.gate);
    let mut b = link_and_accept(b, &owner_b, &lantern(3, &[powers::WORK, powers::DERIVE]));
    a.exchange(&mut b.gate);
    assert_split(&a, &b);
    deliver_one_way(&mut c, &mut a);
    deliver_one_way(&mut b, &mut other);
    assert_split(&a, &other);
}

#[test]
fn auto_landed_peer_enters_same_split_pin_on_concurrent_proved_pin() {
    let (mut root, mina) = lantern_with_reader();
    let [owner_a, owner_c] = [(); 2].map(|_| root.next_owner_device());
    let [a, mut b, c] = [(); 3].map(|_| root.pair_in_folder());
    let mut a = link_and_accept(a, &owner_a, &lantern(2, &[powers::WORK]));
    a.exchange(&mut b.gate);
    let mut b = b.reopen_with(vec![lantern(3, &[powers::WORK])]);
    assert_eq!(lit(&mut b, &mina), Some(3));
    assert!(saved(&b).is_some());
    let mut c = link_and_accept(c, &owner_c, &lantern(4, &[powers::WORK, powers::DERIVE]));
    deliver_one_way(&mut c, &mut a);
    deliver_one_way(&mut c, &mut b);
    assert_split(&a, &b);
    assert!(saved(&b).is_none());
}

fn commit(lab: &mut Lab, verb: Name, who: Holder, end: ReceiptEnd, batch: Batch) {
    let t = lab.next();
    let call = CallId::of(&[verb.as_str().as_bytes(), &lab.clock.to_le_bytes()]);
    let plan = plan_of(call, verb, who, Origin::Host, end, batch);
    core_gate::commit::commit_at(&mut lab.gate, plan, t).unwrap();
}

#[test]
fn reinstall_after_forget_cleans_stale_proved_catalogue_and_allows_auto_land() {
    let (mut first, mina) = lantern_with_reader();
    let mut peer = first.pair_in_folder().reopen_with(vec![lantern(2, &[])]);
    let old = raw_row(&first);
    assert_eq!(lit(&mut peer, &mina), Some(2));
    assert!(saved(&peer).is_some());
    first.owner(REMOVE, &LANTERN);
    first.exchange(&mut peer.gate);
    assert_eq!(
        lantern_entry(&mut peer, Some(&mina)).state,
        PackState::Removed
    );

    let source = Holder::machine(first.gate.machine());
    for (lab, verb, end) in [
        (&mut first, Name::new("pack.forget"), ReceiptEnd::Applied),
        (&mut peer, Name::new("gate.receive"), ReceiptEnd::Received),
    ] {
        let forget = core_pack::forget(&lab.rows(), &LANTERN).unwrap();
        commit(lab, verb, source, end, forget);
    }
    assert!(saved(&peer).is_none());
    let stale = Draft::new(
        proved_catalogue_key(&LANTERN),
        core_gate::kinds::KIND_LOCAL,
        vault_place(),
        old.to_stored(),
    );
    let local = Holder::machine(peer.gate.machine());
    commit(
        &mut peer,
        Name::new("test.seed"),
        local,
        ReceiptEnd::Applied,
        Batch::new().put(stale),
    );
    assert!(saved(&peer).is_some());
    let v3 = lantern(3, &[powers::WORK]);
    let mut first = first.reopen_with(vec![v3.clone()]);
    first.install(&v3.0);
    assert_eq!(lit(&mut first, &mina), Some(3));
    first.exchange(&mut peer.gate);
    assert!(saved(&peer).is_none());
    assert_pin(&peer, &v3);
    let mut peer = peer.reopen_with(vec![lantern(4, &[powers::WORK])]);
    assert!(peer.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut peer, &mina), Some(4));
    assert_eq!(proved(&peer).pin_in_force(), Some(v3.0.pin()));
}

#[test]
fn drop_upgrade_on_auto_landed_peer_replicates_for_lower_version_staged_upgrade() {
    let v1 = lantern(0, &[]);
    let staged = lantern(1, &[powers::WORK]);
    let v2 = lantern(2, &[]);
    let mut first = Lab::with_packs(vec![v1.clone()]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let mut peer = first.pair_in_folder().reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer, &mina), Some(2));
    assert_eq!(proved(&peer).choice.pin, v1.0.pin());
    stage(&mut first, &staged);
    first.exchange(&mut peer.gate);
    assert_pin(&peer, &v2);
    for entry in [row(&peer), proved(&peer)] {
        assert_eq!(entry.upgrade.unwrap().pin, staged.0.pin());
    }
    let before = saved(&peer).unwrap().stamp.when;
    let batch = core_pack::drop_upgrade(&peer.rows(), &LANTERN, vault_place()).unwrap();
    let owner = Holder::person(peer.owner);
    commit(
        &mut peer,
        Name::new("pack.drop_upgrade"),
        owner,
        ReceiptEnd::Applied,
        batch,
    );
    assert!(proved(&peer).upgrade.is_none());
    assert!(saved(&peer).unwrap().stamp.when > before);
    deliver_one_way(&mut peer, &mut first);
    assert!(row(&first).upgrade.is_none());
    first.exchange(&mut peer.gate);
    deliver_one_way(&mut first, &mut peer);
    first.exchange(&mut peer.gate);
    for entry in [row(&first), row(&peer), proved(&peer)] {
        assert!(entry.upgrade.is_none());
    }
    assert_eq!(lit(&mut first, &mina), Some(0));
    assert_eq!(lit(&mut peer, &mina), Some(2));
}

#[test]
fn auto_landed_peer_preserves_choice_saw_union_in_both_stamp_directions() {
    let v2 = lantern(2, &[powers::WORK]);
    let v3 = lantern(3, &[powers::WORK, powers::DERIVE]);
    let v4 = lantern(4, &[powers::WORK, powers::DERIVE]);
    for newer_last in [true, false] {
        let (mut root, mina) = lantern_with_reader();
        let [owner_a, owner_c, owner_d] = [(); 3].map(|_| root.next_owner_device());
        let [mut a, mut b, mut c, mut d] = [(); 4].map(|_| root.pair_in_folder());
        for peer in [&mut a, &mut b, &mut c, &mut d] {
            root.exchange(&mut peer.gate);
        }
        let mut d = link_and_accept(d, &owner_d, &v2);
        deliver_one_way(&mut d, &mut c);
        let mut c = link_and_accept(c, &owner_c, &v3);
        let mut a = a.reopen_with(vec![v3.clone()]);
        a.clock = c.clock + 10_000;
        let req = accept(&mut a, &v3);
        accepted(a.tell(&owner_a, &req));
        let newer = raw_row(&a).stamp;
        let older = raw_row(&c).stamp;
        assert!(newer.when > older.when);

        // Only the older v3 choice has seen v2. Both orders must retain that knowledge.
        let (early, late) = if newer_last {
            (&mut c, &mut a)
        } else {
            (&mut a, &mut c)
        };
        deliver_one_way(early, &mut b);
        let mut b = b.reopen_with(vec![v4.clone()]);
        assert_eq!(lit(&mut b, &mina), Some(4));
        assert_eq!(
            saved(&b).unwrap().stamp,
            if newer_last { older } else { newer }
        );
        assert_eq!(proved(&b).choice.saw.contains(&v2.0.pin()), newer_last);
        deliver_one_way(late, &mut b);
        assert_eq!(saved(&b).unwrap().stamp, newer);
        let winner = proved(&b);
        assert!(winner.apart.is_none());
        assert_eq!(winner.choice.pin, v3.0.pin());
        assert!(winner.choice.saw.contains(&v2.0.pin()));
        assert_eq!(lit(&mut b, &mina), Some(4));
        b.exchange(&mut d.gate);
        assert_pin(&b, &v4);
        assert_pin(&d, &v3);
        assert!(proved(&b).choice.saw.contains(&v2.0.pin()));
        assert_eq!(lit(&mut b, &mina), Some(4));
    }
}

const BEACON: Name = Name::new("beacon");
const COMPASS: Name = Name::new("compass");
const HARBOR: Name = Name::new("harbor");
const ANCHOR: Name = Name::new("anchor");
const VERBS: [Name; 4] = [
    Name::new("beacon.ver"),
    Name::new("compass.ver"),
    Name::new("harbor.ver"),
    Name::new("anchor.ver"),
];

fn series(n: usize, minor: u32) -> Vec<Pack> {
    [BEACON, COMPASS, HARBOR, ANCHOR]
        .into_iter()
        .zip(VERBS)
        .take(n)
        .map(|(pack, verb)| build(pack, verb, minor, &[]))
        .collect()
}

fn assert_versions(lab: &mut Lab, who: &Device, expected: &[Option<u32>]) {
    for (verb, value) in VERBS.into_iter().zip(expected) {
        assert_eq!(read_u32(lab, who, verb.clone()), *value, "{verb}");
    }
}

fn batch_accept_req(lab: &mut Lab, upgrades: Vec<Pin>) -> CallReq {
    lab.request_at(
        ACCEPT_NON_WIDENING_UPGRADES,
        &AcceptNonWideningUpgradesArgs { upgrades },
        vault_place(),
    )
}

type BatchAnswer = AcceptNonWideningUpgradesAnswer;

#[track_caller]
fn batch_result(answer: CallAnswer, counts: (usize, usize, usize)) -> BatchAnswer {
    let (output, receipt) = done(answer);
    let result: BatchAnswer = decode(&output);
    assert_eq!(
        (
            result.landed.len(),
            result.skipped.len(),
            receipt.acts.len()
        ),
        counts,
        "{result:?}"
    );
    result
}

fn owner_batch(lab: &mut Lab, pins: Vec<Pin>, landed: usize, skipped: usize) -> BatchAnswer {
    let req = batch_accept_req(lab, pins);
    batch_result(lab.tell(OWNER, &req), (landed, skipped, landed))
}

fn waiting(lab: &mut Lab) -> Vec<WaitingCompiledUpgrade> {
    listed_packs(lab, OWNER)
        .into_iter()
        .filter_map(|pack| {
            let waiting = pack.waiting_compiled_upgrade?;
            assert_eq!(pack.name, waiting.pin.name);
            Some(waiting)
        })
        .collect()
}

fn reason(result: &BatchAnswer, name: Name) -> &UpgradeSkipReason {
    &result
        .skipped
        .iter()
        .find(|s| s.pack == name)
        .unwrap()
        .reason
}

#[test]
fn batch_accept_lands_three_non_widening_upgrades_in_one_act_preserving_grants_and_test_runs() {
    let mut lab = Lab::with_packs(series(4, 1));
    let mina = reader(&mut lab, 4);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let peer = lab.pair_in_folder();
    let names = [BEACON, COMPASS, HARBOR, ANCHOR];
    let old = names.each_ref().map(|name| sole_grant(&lab, name));
    let next = series(4, 2);
    let mut lab = lab.reopen_with(next.clone());
    assert_eq!(lab.gate.changed_packs().len(), 4);
    assert_versions(&mut lab, &mina, &[None; 4]);
    let listed = waiting(&mut lab);
    assert_eq!(listed.len(), 4);
    assert!(listed.iter().all(|w| w.can_auto_land));
    let three = listed
        .into_iter()
        .filter(|w| w.pin.name != ANCHOR)
        .map(|w| w.pin)
        .collect();
    let result = owner_batch(&mut lab, three, 3, 0);
    for (i, landed) in result.landed.iter().enumerate() {
        assert_eq!(
            *landed,
            LandedUpgrade {
                pack: names[i].clone(),
                from: version(1),
                to: version(2),
                pin: next[i].0.pin()
            }
        );
        assert_owed(&lab, &names[i], old[i]);
    }
    let expected = [Some(2), Some(2), Some(2), None];
    assert_versions(&mut lab, &mina, &expected);
    let pending = lab.gate.changed_packs();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].pack, ANCHOR);
    lab.tick_ok();
    assert!(lab.gate.store.markers(&WORK_TEST_RUN).is_empty());
    let listing = listed_packs(&mut lab, OWNER);
    for pack in &next[..3] {
        let entry = listing.iter().find(|p| p.name == pack.0.name).unwrap();
        assert_eq!(entry.pin_in_force, Some(pack.0.pin()));
        assert_eq!(entry.waiting_compiled_upgrade, None);
        assert!(entry.auto_landed.is_empty());
        assert_eq!(entry.verdict, Some(passed(pack)));
    }
    let mut peer = peer.reopen_with(next);
    lab.exchange(&mut peer.gate);
    assert_versions(&mut peer, &mina, &expected);
    owner_batch(&mut lab, vec![pending[0].linked_pin.clone()], 1, 0);
    assert!(lab.gate.changed_packs().is_empty());
    assert!(waiting(&mut lab).is_empty());
}

#[test]
fn batch_accept_toctou_pin_mismatch_and_not_waiting_stay_unlanded() {
    use UpgradeSkipReason::*;
    let mut lab = Lab::with_packs(series(3, 1));
    let mina = reader(&mut lab, 3);
    let owner = lab.next_owner_device();
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut peer = lab.pair_in_folder();
    let mut next = series(3, 2);
    let mut lab = lab.reopen_with(next.clone());
    let listed = waiting(&mut lab);
    let [a, b, c] = [BEACON, COMPASS, HARBOR].map(|name| {
        listed
            .iter()
            .find(|w| w.pin.name == name)
            .unwrap()
            .pin
            .clone()
    });

    next[0] = build(BEACON, VERBS[0].clone(), 3, &[]);
    let mut alternate = next[1].0.clone();
    alternate.kinds.push(table(&Name::new("compass.extra")));
    next[1] = pack_of(alternate, |_| Ok(says(&2u32)));
    assert_eq!(next[1].0.version, b.version);
    assert_ne!(next[1].0.pin().hash, b.hash);
    let mut lab = lab.reopen_with(next.clone());
    let ghost = Pin {
        name: Name::new("ghost"),
        version: version(2),
        hash: c.hash,
    };
    let pins = vec![a.clone(), b.clone(), c.clone(), c.clone(), ghost.clone()];
    let result = owner_batch(&mut lab, pins, 1, 4);
    assert_eq!(
        result.landed[0],
        LandedUpgrade {
            pack: HARBOR,
            from: version(1),
            to: version(2),
            pin: c.clone()
        }
    );
    for i in [0, 1] {
        let pack = &next[i].0;
        assert_eq!(
            reason(&result, pack.name.clone()),
            &PinMismatch {
                waiting: pack.pin()
            }
        );
    }
    assert_eq!(reason(&result, HARBOR), &Duplicate);
    assert_eq!(reason(&result, ghost.name), &NotInstalled);
    assert_versions(&mut lab, &mina, &[None, None, Some(2)]);
    for (lab, who, pin) in [(&mut lab, OWNER, c), (&mut peer, Some(&owner), a)] {
        let req = batch_accept_req(lab, vec![pin]);
        let result = batch_result(lab.tell(who, &req), (0, 1, 0));
        assert_eq!(result.skipped[0].reason, NotWaiting);
    }
    assert_versions(&mut peer, &mina, &[Some(1)]);
}

fn text_pack(name: Name, verb: Name, key: Name, minor: u32, body: &'static [u8]) -> Pack {
    let kind = Name::parse(&format!("{name}.text")).unwrap();
    let mut d = build(name, verb, minor, &[]).0;
    let (text, definition) = shipped_texts(kind, &[]);
    d.kinds.push(text);
    d.definitions.push(definition.for_owners(key, "rules.txt"));
    d.files.push(FileDecl::of("rules.txt", body));
    pack_of(d, move |_| Ok(says(&minor)))
}

#[test]
fn batch_accept_leaves_all_four_widening_kinds_waiting_with_asks() {
    const SAFE: Name = Name::new("safe");
    const POWER: Name = Name::new("wpower");
    const READER: Name = Name::new("wreader");
    const TEXT: Name = Name::new("wtext");
    const SURFACE: Name = Name::new("wsurface");
    let verb = |name: Name| Name::parse(&format!("{name}.ver")).unwrap();
    let suite = |n: u32| {
        let mut reader = build(READER, verb(READER), n, &[]).0;
        let mut kind = table(&Name::new("wreader.note"));
        kind.readers = if n == 1 {
            ReaderRule::ReadersOfSources
        } else {
            ReaderRule::AnyoneInThePlace
        };
        reader.kinds.push(kind);
        let mut surface = build(SURFACE, verb(SURFACE), n, &[]).0;
        if n == 1 {
            surface.direct_only.push(verb(SURFACE));
        }
        let work = [powers::WORK];
        vec![
            build(SAFE, verb(SAFE), n, &[]),
            build(POWER, verb(POWER), n, if n == 1 { &[] } else { &work }),
            pack_of(reader, move |_| Ok(says(&n))),
            text_pack(
                TEXT,
                verb(TEXT),
                Name::new("wtext.policy.rules"),
                n,
                if n == 1 { b"v1\n" } else { b"v2\n" },
            ),
            pack_of(surface, move |_| Ok(says(&n))),
        ]
    };
    let mut lab = Lab::with_packs(suite(1));
    let mut rights = [SAFE, POWER, READER, TEXT, SURFACE].map(verb).to_vec();
    rights.push(powers::READ);
    let mina = lab.let_in("Mina", &rights);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let next = suite(2);
    let mut lab = lab.reopen_with(next.clone());
    let listed = waiting(&mut lab);
    assert_eq!(listed.len(), 5);
    let result = owner_batch(&mut lab, listed.into_iter().map(|w| w.pin).collect(), 1, 4);
    assert_eq!(result.landed[0].pack, SAFE);
    assert_eq!(read_u32(&mut lab, &mina, verb(SAFE)), Some(2));
    let asks = |pack| match reason(&result, pack) {
        UpgradeSkipReason::Widening { asks } => asks,
        other => panic!("expected widening, got {other:?}"),
    };
    assert!(asks(POWER).widening.powers.contains(&powers::WORK));
    assert_eq!(
        asks(READER).kind_readers_widened,
        [Name::new("wreader.note")]
    );
    assert_eq!(asks(TEXT).owner_only_texts_changed, ["rules.txt"]);
    assert!(!asks(SURFACE).surface_widened.is_empty());
    assert!(result.skipped.iter().all(|s| !s.why.is_empty()));
    assert_eq!(lab.gate.changed_packs().len(), 4);
    for pack in [POWER, READER, TEXT, SURFACE] {
        assert_eq!(read_u32(&mut lab, &mina, verb(pack)), None);
    }
    let single = accept(&mut lab, &next[1]);
    accepted(lab.tell(OWNER, &single));
    assert_eq!(read_u32(&mut lab, &mina, verb(POWER)), Some(2));
    assert_eq!(lab.gate.changed_packs().len(), 3);
}

#[test]
fn batch_accept_and_auto_land_judge_exact_same_set_via_can_auto_land() {
    const NAMES: [Name; 5] = [
        Name::new("okone"),
        Name::new("oktwo"),
        Name::new("wider"),
        Name::new("older"),
        Name::new("turnedoff"),
    ];
    let suite = |versions: [u32; 5]| {
        NAMES
            .into_iter()
            .zip(versions)
            .map(|(name, n)| {
                let verb = Name::parse(&format!("{name}.ver")).unwrap();
                let work = [powers::WORK];
                let wider = name == NAMES[2] && n == 2;
                build(name, verb, n, if wider { &work } else { &[] })
            })
            .collect()
    };
    let [auto, batch] = [false, true].map(|strict| {
        let mut lab = Lab::with_packs(suite([1, 1, 1, 3, 1]));
        lab.owner(SWITCH_OFF, &NAMES[4]);
        if strict {
            lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
        }
        let mut lab = lab.reopen_with(suite([2; 5]));
        if strict {
            let pins = waiting(&mut lab)
                .into_iter()
                .map(|w| w.pin)
                .collect::<Vec<_>>();
            assert_eq!(pins.len(), 5);
            owner_batch(&mut lab, pins, 2, 3);
        }
        let listing = listed_packs(&mut lab, OWNER);
        for (name, expected) in NAMES.into_iter().zip([2, 2, 1, 3, 1]) {
            let entry = listing.iter().find(|p| p.name == name).unwrap();
            assert_eq!(
                entry.pin_in_force.as_ref().unwrap().version,
                version(expected),
                "{name}"
            );
        }
        lab.gate
            .changed_packs()
            .into_iter()
            .map(|c| c.pack)
            .collect::<BTreeSet<_>>()
    });
    assert_eq!(auto, batch);
}

fn relayed_upgrade() -> (Lab, Device, Pack) {
    let mut lab = Lab::with_packs(vec![lantern(1, &[]), probe()]);
    let mina = lab.let_in("Mina", &[LIT, RELAY]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let v2 = lantern(2, &[]);
    (lab.reopen_with(vec![v2.clone(), probe()]), mina, v2)
}

fn assert_nested_waits(lab: &mut Lab, who: Option<&Device>, pack: &Pack) {
    lab.give(
        pack_holder(&PROBE),
        &[ACCEPT_UPGRADE, opening_of(&ACCEPT_UPGRADE).1],
    );
    let frame = lab.frame(&ACCEPT_UPGRADE, pack.0.encode(), vault_place());
    let nested: Inner = lab.read(who, RELAY, &(ACCEPT_UPGRADE.as_str(), frame));
    assert_eq!(nested, Inner::Refused(UPGRADE_WAITS));
}

#[test]
fn batch_accept_authorization_matches_accept_upgrade_identically() {
    let (mut lab, mina, v2) = relayed_upgrade();
    let before = lab.footprint();
    let verb = ACCEPT_NON_WIDENING_UPGRADES;
    let unreadable = request(&mut lab, verb.clone(), vec![9, 8, 7]);
    assert_eq!(refused(lab.tell(&mina, &unreadable)).word, INPUT_UNREADABLE);
    assert_eq!(lab.footprint(), before);
    let args = AcceptNonWideningUpgradesArgs {
        upgrades: vec![v2.0.pin()],
    };
    held(lab.call(&mina, verb.clone(), &args));
    let ask = lab.asks(OWNER)[0].ask;
    lab.deny_ask(ask);
    assert_eq!(lit(&mut lab, &mina), None);
    assert_nested_waits(&mut lab, OWNER, &v2);
    assert_eq!(
        lab.through_a_pack(OWNER, verb.clone(), &args),
        Inner::Refused(UPGRADE_WAITS)
    );
    assert_eq!(lit(&mut lab, &mina), None);
    let other = lab.call_for(&mina, Holder::person(lab.owner), verb.clone(), &args);
    assert_eq!(refused(other).word, core_grant::words::MISSING_POWER);
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    batch_result(lab.call(&mina, verb, &args), (1, 0, 1));
    assert_eq!(lit(&mut lab, &mina), Some(2));
}

const GUARD: Name = Name::new("guard");
const KEEP: Name = Name::new("guard.keep");
const SENSITIVE: Name = Name::new("guard.sensitive");

// v2 omits the sensitive verb entirely. A v3 reintroduction must still respect v1.
fn guard_upgrade(core_only: bool) -> (Lab, Pack) {
    let [v1, v2, v3] = [1, 2, 3].map(|n| {
        let verbs = [KEEP, SENSITIVE];
        let mut d = declared(GUARD, if n == 2 { &verbs[..1] } else { &verbs });
        d.version = version(n);
        if n == 1 {
            d.direct_only.push(SENSITIVE);
            if core_only {
                d.verbs[1].callers = core_pack_api::Callers::CoreOnly;
            }
        }
        pack_of(d, move |_| Ok(says(&n)))
    });
    assert!(core_pack::can_auto_land(&v1.0, &v2.0));
    assert!(core_pack::can_auto_land(&v2.0, &v3.0));
    assert!(!core_pack::can_auto_land(&v1.0, &v3.0));
    let mut lab = Lab::with_packs(vec![v1]).reopen_with(vec![v2]);
    assert!(lab.gate.changed_packs().is_empty());
    assert!(lab.rows().get(&proved_catalogue_key(&GUARD)).is_some());
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut lab = lab.reopen_with(vec![v3.clone()]);
    assert_eq!(lab.gate.changed_packs().len(), 1);
    let result = owner_batch(&mut lab, vec![v3.0.pin()], 0, 1);
    assert!(matches!(
        result.skipped[0].reason,
        UpgradeSkipReason::Widening { .. }
    ));
    assert_eq!(lab.gate.changed_packs().len(), 1);
    (lab, v3)
}

#[test]
fn batch_accept_refuses_to_smuggle_widening_past_last_owner_proved_declaration() {
    guard_upgrade(false);
}

#[test]
fn list_catalogue_and_changed_packs_honour_proved_catalogue() {
    use core_rows::store::Expected;
    let (mut lab, v3) = guard_upgrade(true);
    let changed = lab.gate.changed_packs();
    assert_eq!(changed[0].pack, GUARD);
    assert!(!changed[0].can_auto_land);
    assert!(!changed[0].asks.is_empty());
    assert!(changed[0].asks.callers.contains(&SENSITIVE));
    let listing = listed_packs(&mut lab, OWNER);
    let guard = listing.into_iter().find(|e| e.name == GUARD).unwrap();
    let waiting = guard.waiting_compiled_upgrade.unwrap();
    assert_eq!(waiting.pin, v3.0.pin());
    assert!(!waiting.can_auto_land);
    assert!(!waiting.asks.is_empty());
    assert!(waiting.asks.widening.callers.contains(&SENSITIVE));
    assert!(!waiting.asks.surface_widened.is_empty());

    let mut lab = first_lantern().reopen_with(vec![lantern(2, &[])]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let next = lantern(3, &[]);
    let mut lab = lab.reopen_with(vec![next.clone()]);
    assert!(lab.gate.changed_packs()[0].can_auto_land);
    let key = proved_catalogue_key(&LANTERN);
    let old = lab.rows().get(&key).unwrap();
    let bad = Draft::new(
        key.clone(),
        old.kind.clone(),
        old.place,
        vec![0xde, 0xad, 0xbe, 0xef],
    );
    lab.plant(
        Batch::new()
            .expect(key, Expected::Version(old.version()))
            .put(bad),
    );
    assert!(!lab.gate.changed_packs()[0].can_auto_land);
    assert!(
        !lantern_entry(&mut lab, OWNER)
            .waiting_compiled_upgrade
            .unwrap()
            .can_auto_land
    );
    let result = owner_batch(&mut lab, vec![next.0.pin()], 0, 1);
    assert_eq!(result.skipped[0].reason, UpgradeSkipReason::RowUnreadable);
}

#[test]
fn batch_accept_rejects_mutually_incompatible_non_widening_upgrades_keeping_catalogue_valid() {
    use core_pack_api::{HookAt, OutcomeKind, VerbPattern, VerbSelector};

    const PACK_A: Name = Name::new("hookguard");
    const PACK_B: Name = Name::new("targetb");
    const A_VER: Name = Name::new("hookguard.ver");
    const B_V1: Name = Name::new("targetb.v1");
    const B_V2: Name = Name::new("targetb.v2");

    let [(a_v1, b_v1), (a_v2, b_v2)] = [1, 2].map(|n| {
        let mut a = declared(PACK_A, &[A_VER]);
        a.version = version(n);
        let selector = VerbSelector {
            verbs: vec![VerbPattern::Under(PACK_B)],
            keys: vec![],
        };
        a.hooks.push(hook_decl(
            "hookguard.watch_b",
            HookAt::Before(selector),
            &[OutcomeKind::Skip],
        ));
        a.grant_asked.powers.insert(B_V1);
        let verbs = [B_V1, B_V2];
        if n == 1 {
            a.grant_asked
                .powers
                .insert(core_pack::hooks::run_before(&B_V2));
        }
        let mut b = declared(PACK_B, &verbs[..n as usize]);
        b.version = version(n);
        let reply = move |_: Run| Ok(says(&n));
        (pack_of(a, reply), pack_of(b, reply))
    });
    assert!(core_pack::can_auto_land(&a_v1.0, &a_v2.0));
    assert!(core_pack::can_auto_land(&b_v1.0, &b_v2.0));

    let mut lab = Lab::with_packs(vec![b_v1, a_v1.clone()]);
    let mina = lab.let_in("Mina", &[A_VER, B_V1, B_V2]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

    let mut lab = lab.reopen_with(vec![b_v2.clone(), a_v2.clone()]);
    let ans = owner_batch(&mut lab, vec![b_v2.0.pin(), a_v2.0.pin()], 1, 1);
    assert_eq!(ans.landed[0].pack, PACK_B);
    assert_eq!(ans.skipped[0].pack, PACK_A);
    assert_eq!(ans.skipped[0].reason, UpgradeSkipReason::CheckFailed);
    assert!(
        ans.skipped[0].why.contains("targetb.v2") || ans.skipped[0].why.contains("hook"),
        "expected CheckFailed citing blocking hook / targetb.v2, got: {}",
        ans.skipped[0].why
    );

    let listing = listed_packs(&mut lab, OWNER);
    for expected in [&b_v2, &a_v1] {
        let entry = listing.iter().find(|p| p.name == expected.0.name).unwrap();
        assert_eq!(entry.pin_in_force, Some(expected.0.pin()));
    }
    assert_eq!(read_u32(&mut lab, &mina, B_V2), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, A_VER), None);

    let mut lab = lab.reopen_with(vec![b_v2, a_v2]);
    assert_eq!(read_u32(&mut lab, &mina, B_V2), Some(2));
    let waiting = lab.gate.changed_packs();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].pack, PACK_A);
}

fn reader(lab: &mut Lab, n: usize) -> Device {
    let mut powers = VERBS[..n].to_vec();
    powers.push(powers::READ);
    lab.let_in("Mina", &powers)
}

fn proposed(lab: &mut Lab, label: &str, verbs: &[Name]) -> Device {
    let agent = lab.let_in_agent(label, verbs);
    lab.give_proposal(agent.holder(), &[opening_of(&ACCEPT_UPGRADE).1]);
    agent
}

fn assert_pinned(gate: &Gate, pin: &Pin, expected: bool) {
    let known = gate
        .folded
        .pins
        .get(&pin.name)
        .is_some_and(|hashes| hashes.contains(&pin.hash.0));
    assert_eq!(known, expected, "{pin:?}");
}

fn paired(lab: &mut Lab, packs: &[Pack]) -> Gate {
    let mut peer = lab.pair_in_full_with_packs(packs);
    lab.exchange(&mut peer);
    peer
}

struct Approval {
    req: CallReq,
    once: Id,
}

fn approve(lab: &mut Lab, who: &Device, pins: Vec<Pin>) -> Approval {
    let req = batch_accept_req(lab, pins);
    let (held, _) = held(lab.tell(who, &req));
    let ask = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
    done(lab.choose(OWNER, &ask, Reply::ApproveOnce));
    let approval = lab.gate.folded.once_yes.for_ask(&ask.ask).unwrap();
    assert_eq!(approval.yes.held_act, held.0);
    Approval {
        req,
        once: approval.act,
    }
}

fn approve_proposal(lab: &mut Lab, who: &Device, pins: Vec<Pin>) -> Approval {
    let req = batch_accept_req(lab, pins);
    let (held, _) = held(lab.tell(who, &req));
    done(lab.answer(OWNER, held, Reply::ApproveOnce));
    let once = lab.gate.folded.once_yes.for_held(&held.0).unwrap().act;
    Approval { req, once }
}

impl Approval {
    fn assert_spent(&self, gate: &Gate) {
        let once = gate
            .folded
            .once_yes
            .get(&self.once)
            .expect("recorded approval");
        assert!(once.spent_by.is_some(), "unspent approval {:?}", self.once);
    }
    fn finish(&self, lab: &mut Lab, who: &Device, counts: (usize, usize, usize)) -> BatchAnswer {
        lab.tick_ok();
        let result = batch_result(lab.tell(who, &self.req), counts);
        self.assert_spent(&lab.gate);
        result
    }
}

#[track_caller]
fn unproved(lab: &mut Lab, who: &Device, kind: Name, payload: Vec<u8>) {
    let act = lab.sign(who, kind, payload, None);
    let denied = core_vault::Verdict::CountsForNothing(core_pack::words::NOT_PROVED);
    assert_eq!(lab.receive(act), denied);
}

// Every nonempty subset of the named pins is a distinct possible witness.
fn witnesses(pins: &[Pin]) -> Vec<Vec<Pin>> {
    (1..1usize << pins.len())
        .map(|mask| {
            let selected = pins
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, pin)| pin.clone())
                .collect::<Vec<_>>();
            canonical_batch_upgrade_pins(&selected)
        })
        .collect()
}

fn reject_installs(lab: &mut Lab, who: &Device, targets: &[&Pin], ids: &[Id], sets: &[Vec<Pin>]) {
    for &target in targets {
        for &once_id in ids {
            for pins in sets {
                for close in [false, true] {
                    let witness = PackBatchOnceWitness {
                        once_id,
                        pins: pins.clone(),
                        close,
                    };
                    let payload = encode_pack_install_payload(target.clone(), Some(&witness));
                    let act = lab.sign(who, ACT_INSTALL, payload, None);
                    let denied =
                        core_vault::Verdict::CountsForNothing(core_pack::words::NOT_PROVED);
                    assert_eq!(lab.receive(act), denied, "{target:?} {witness:?}");
                }
            }
        }
        unproved(
            lab,
            who,
            ACT_INSTALL,
            encode_pack_install_payload(target.clone(), None),
        );
    }
}

fn reject_replay(lab: &mut Lab, who: &Device, pins: &[Pin], ids: &[Id]) {
    let sets = witnesses(pins);
    let targets = pins.iter().collect::<Vec<_>>();
    reject_installs(lab, who, &targets, ids, &sets);
    for &once_id in ids {
        for pins in &sets {
            let close = PackBatchOnceClose {
                once_id,
                pins: pins.clone(),
            };
            unproved(
                lab,
                who,
                ACT_BATCH_ONCE_CLOSE,
                encode_pack_batch_once_close_payload(&close),
            );
        }
    }
}

fn waiting_lantern() -> (Lab, Device, Pack) {
    let mut lab = first_lantern();
    let mina = lab.let_in("Mina", &[LIT]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let v2 = lantern(2, &[]);
    (lab.reopen_with(vec![v2.clone()]), mina, v2)
}

#[test]
fn batch_accept_approve_once_single_multi_proposal_replay_and_no_reuse() {
    let (mut lab, mina, next) = waiting_lantern();
    let single = approve(&mut lab, &mina, vec![next.0.pin()]);
    single.finish(&mut lab, &mina, (1, 0, 1));
    assert_eq!(lit(&mut lab, &mina), Some(2));
    let mut lab = lab.reopen_with(vec![next]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(2));
    single.assert_spent(&lab.gate);

    let mut lab = Lab::with_packs(series(3, 1));
    let mina = lab.let_in("Mina", &VERBS[..3]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let next = series(3, 2);
    let mut lab = lab.reopen_with(next.clone());
    let mut peer = paired(&mut lab, &next);
    let pins = next.iter().map(|p| p.0.pin()).collect::<Vec<_>>();
    let approval = approve(&mut lab, &mina, pins[..2].to_vec());
    approval.finish(&mut lab, &mina, (2, 0, 2));
    let expected = [Some(2), Some(2), None];
    assert_versions(&mut lab, &mina, &expected);
    lab.exchange(&mut peer);
    approval.assert_spent(&peer);
    for (i, pin) in pins.iter().enumerate() {
        assert_pinned(&peer, pin, i < 2);
    }
    reject_replay(&mut lab, &mina, &pins, &[approval.once]);

    let batch = batch_accept_req(&mut lab, vec![pins[2].clone()]);
    deny(&mut lab, &mina, &batch);
    lab.clock += 86_400_001;
    let single = accept(&mut lab, &next[2]);
    deny(&mut lab, &mina, &single);
    assert_eq!(read_u32(&mut lab, &mina, VERBS[2].clone()), None);
    let mut lab = lab.reopen_with(next);
    assert_versions(&mut lab, &mina, &expected);
    assert_eq!(lab.gate.changed_packs().len(), 1);
    assert_eq!(lab.gate.changed_packs()[0].pack, HARBOR);
}

#[test]
fn a_mixed_batch_only_authorizes_eligible_named_pins() {
    let mut lab = Lab::with_packs(series(3, 1));
    let mina = lab.let_in("Mina", &VERBS[..3]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut next = series(3, 2);
    next[1] = build(COMPASS, VERBS[1].clone(), 2, &[powers::WORK]);
    let mut lab = lab.reopen_with(next.clone());
    let mut peer = paired(&mut lab, &next);
    let [a, b, c] = [0, 1, 2].map(|i| next[i].0.pin());
    let absent = Pin {
        name: Name::new("phantom"),
        version: version(2),
        hash: core_pack_api::ContentHash([0xcc; 32]),
    };
    let named = vec![a.clone(), b.clone(), absent.clone()];
    let sets = witnesses(&named);
    let approval = approve(&mut lab, &mina, named);
    let bad = [&b, &absent];
    reject_installs(&mut lab, &mina, &bad, &[approval.once], &sets);
    lab.exchange(&mut peer);
    for gate in [&lab.gate, &peer] {
        for pin in bad {
            assert_pinned(gate, pin, false);
        }
    }
    let result = approval.finish(&mut lab, &mina, (1, 2, 1));
    assert_eq!(result.landed[0].pack, BEACON);
    assert!(matches!(
        reason(&result, COMPASS),
        UpgradeSkipReason::Widening { .. }
    ));
    assert_eq!(
        reason(&result, absent.name.clone()),
        &UpgradeSkipReason::NotInstalled
    );
    reject_installs(
        &mut lab,
        &mina,
        &[&a, &b, &absent, &c],
        &[approval.once],
        &sets,
    );
    lab.exchange(&mut peer);
    for gate in [&lab.gate, &peer] {
        approval.assert_spent(gate);
        assert_pinned(gate, &a, true);
        for pin in [&b, &absent, &c] {
            assert_pinned(gate, pin, false);
        }
    }

    let ineligible = vec![b.clone(), absent.clone()];
    let req = batch_accept_req(&mut lab, ineligible.clone());
    let (pending, _) = held(lab.tell(&mina, &req));
    let ask = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
    assert!(!ask.choices.iter().any(|c| c.choice == Reply::ApproveOnce));
    refused(lab.answer(OWNER, pending, Reply::ApproveOnce));
    assert!(lab.gate.folded.once_yes.for_ask(&ask.ask).is_none());
    for pin in bad {
        unproved(
            &mut lab,
            &mina,
            ACT_INSTALL,
            encode_pack_install_payload(pin.clone(), None),
        );
    }
    done(lab.choose(OWNER, &ask, Reply::Deny));

    let agent = proposed(&mut lab, "PropAgent", &VERBS[..3]);
    let req = batch_accept_req(&mut lab, ineligible);
    let (pending, _) = held(lab.tell(&agent, &req));
    refused(lab.answer(OWNER, pending, Reply::ApproveOnce));
    done(lab.answer(OWNER, pending, Reply::Deny));
    let named = vec![c.clone(), b.clone(), absent.clone()];
    let sets = witnesses(&named);
    let proposal = approve_proposal(&mut lab, &agent, named);
    reject_installs(&mut lab, &agent, &bad, &[proposal.once], &sets);
    let result = proposal.finish(&mut lab, &agent, (1, 2, 1));
    assert_eq!(result.landed[0].pack, HARBOR);
}

#[test]
fn a_proposal_can_apply_both_pins_with_one_approval() {
    let mut lab = Lab::with_packs(series(2, 1));
    let agent = proposed(&mut lab, "Eve", &VERBS[..2]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let next = series(2, 2);
    let mut lab = lab.reopen_with(next.clone());
    let pins = next.iter().map(|p| p.0.pin()).collect();
    let proposal = approve_proposal(&mut lab, &agent, pins);
    proposal.finish(&mut lab, &agent, (2, 0, 2));
    assert_versions(&mut lab, &agent, &[Some(2); 2]);
    let mut lab = lab.reopen_with(next);
    assert!(lab.gate.changed_packs().is_empty());
    assert_versions(&mut lab, &agent, &[Some(2); 2]);
}

#[test]
fn batch_accept_approve_once_partial_batch_spends_and_blocks_second_approve_once_collision() {
    use UpgradeSkipReason::{BodyNotHere, NotWaiting};
    let mut lab = Lab::with_packs(series(2, 1));
    let mina = lab.let_in("Mina", &VERBS[..2]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let next = series(2, 2);
    let mut lab = lab.reopen_with(next.clone());
    let mut peer = paired(&mut lab, &next);
    let pins = [next[0].0.pin(), next[1].0.pin()];
    let first = approve(&mut lab, &mina, pins.to_vec());
    let mut lab = lab.reopen_without_bodies(next.clone(), &[COMPASS]);
    let result = first.finish(&mut lab, &mina, (1, 1, 1));
    assert_eq!(result.landed[0].pack, BEACON);
    assert_eq!(reason(&result, COMPASS), &BodyNotHere);
    lab.exchange(&mut peer);
    first.assert_spent(&peer);
    assert_pinned(&peer, &pins[0], true);
    assert_pinned(&peer, &pins[1], false);
    reject_replay(&mut lab, &mina, &pins, &[first.once]);

    let mut lab = lab.reopen_with(next);
    let second = approve(&mut lab, &mina, pins.to_vec());
    assert_ne!(first.once, second.once);
    let ids = [first.once, second.once];
    reject_installs(&mut lab, &mina, &[&pins[0]], &ids, &witnesses(&pins));
    let result = second.finish(&mut lab, &mina, (1, 1, 1));
    assert_eq!(result.landed[0].pack, COMPASS);
    assert_eq!(reason(&result, BEACON), &NotWaiting);
    assert_versions(&mut lab, &mina, &[Some(2); 2]);
    lab.exchange(&mut peer);
    for approval in [&first, &second] {
        approval.assert_spent(&lab.gate);
        approval.assert_spent(&peer);
    }
    reject_replay(&mut lab, &mina, &pins, &ids);
    lab.exchange(&mut peer);
    for pin in &pins {
        assert_pinned(&peer, pin, true);
    }
    for approval in [&first, &second] {
        approval.assert_spent(&peer);
    }
}

#[test]
fn batch_accept_approve_once_zero_landed_single_pack_spends_and_blocks_replay() {
    use UpgradeSkipReason::{BodyNotHere, NotWaiting};
    for reason_expected in [BodyNotHere, NotWaiting] {
        let (mut lab, mina, next) = waiting_lantern();
        let mut peer = paired(&mut lab, std::slice::from_ref(&next));
        let pins = [next.0.pin()];
        let first = approve(&mut lab, &mina, pins.to_vec());
        if reason_expected == BodyNotHere {
            lab = lab.reopen_without_bodies(vec![next.clone()], &[LANTERN]);
        } else {
            owner_batch(&mut lab, pins.to_vec(), 1, 0);
        }
        let result = first.finish(&mut lab, &mina, (0, 1, 1));
        assert_eq!(reason(&result, LANTERN), &reason_expected);
        lab.exchange(&mut peer);
        first.assert_spent(&peer);
        for gate in [&lab.gate, &peer] {
            assert_pinned(gate, &pins[0], reason_expected == NotWaiting);
        }
        reject_replay(&mut lab, &mina, &pins, &[first.once]);
        if reason_expected == NotWaiting {
            continue;
        }
        let mut lab = lab.reopen_with(vec![next]);
        let second = approve(&mut lab, &mina, pins.to_vec());
        assert_ne!(first.once, second.once);
        second.finish(&mut lab, &mina, (1, 0, 1));
        assert_eq!(lit(&mut lab, &mina), Some(2));
        lab.exchange(&mut peer);
        for approval in [&first, &second] {
            approval.assert_spent(&lab.gate);
            approval.assert_spent(&peer);
        }
        reject_replay(&mut lab, &mina, &pins, &[first.once, second.once]);
        lab.exchange(&mut peer);
        assert_pinned(&peer, &pins[0], true);
    }
}

const RULES: Name = Name::new("rules");
const RULES_V: Name = Name::new("rules.ver");

fn rules_pack(minor: u32, body: &'static [u8]) -> Pack {
    text_pack(RULES, RULES_V, Name::new("rules.policy.words"), minor, body)
}

#[test]
fn a_holder_of_pack_power_accept_upgrade_takes_a_changed_text_kept_for_the_owners() {
    for as_agent in [false, true] {
        let mut lab = Lab::with_packs(vec![rules_pack(1, b"v1\n")]);
        let holder = if as_agent {
            lab.let_in_agent("Cora", &[RULES_V, powers::READ])
        } else {
            lab.let_in("Mina", &[RULES_V, powers::READ])
        };
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
        let v2 = rules_pack(2, b"v2\n");
        let mut lab = lab.reopen_with(vec![v2.clone()]);
        assert_eq!(lab.gate.changed_packs().len(), 1, "agent {as_agent}");
        assert_eq!(read_u32(&mut lab, &holder, RULES_V), None);

        let pin = |lab: &Lab| catalogue(lab, &RULES).pin_in_force();
        let before = pin(&lab);
        let req = accept(&mut lab, &v2);
        held(lab.tell(&holder, &req));
        assert_eq!(pin(&lab), before, "agent {as_agent}");

        lab.open_to(&holder, &ACCEPT_UPGRADE);
        let req = accept(&mut lab, &v2);
        let (answer, acts) = accepted(lab.tell(&holder, &req));
        assert_eq!((answer.waits.len(), acts), (0, 1), "agent {as_agent}");
        assert_eq!(pin(&lab), Some(v2.0.pin()), "agent {as_agent}");
        assert_eq!(
            read_u32(&mut lab, &holder, RULES_V),
            Some(2),
            "agent {as_agent}"
        );
        assert!(lab.gate.changed_packs().is_empty(), "agent {as_agent}");
    }
}

#[test]
fn the_refusal_of_a_nested_accept_names_the_grant_power_not_the_owner_alone() {
    let (mut lab, mina, v2) = relayed_upgrade();
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    assert_nested_waits(&mut lab, Some(&mina), &v2);
    let why = core_gate::core_body::part_a::pack::upgrade_waits_why(&LANTERN);
    assert!(
        why.contains("pack.power.accept_upgrade") && why.contains("anyone an Owner gave it to"),
        "{why}"
    );
    assert!(!why.contains("only the Owner"), "{why}");
    let batch_why = core_gate::core_body::part_a::pack::NON_WIDENING_UPGRADES_WAIT_WHY;
    assert!(
        batch_why.contains("pack.power.accept_upgrade") && !batch_why.contains("only the Owner"),
        "{batch_why}"
    );
    assert_eq!(lit(&mut lab, &mina), None, "nothing moved: v2 still waits");
}

//! `pack.accept_upgrade`: the version a build links runs once the Owner, or one he opened the verb to, accepts it;
//! what it asks beyond the version before is given by the one who accepts, as far as they may give it.

mod laboratory;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::{pack_holder, powers};
use core_decls::pack::keys::ASK_ON_EVERY_UPGRADE;
use core_decls::schedule::{JobDecl, LapseAfter, When};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_gate::core_body::part_a::pack::{
    CatalogueAnswer, CatalogueEntry, CatalogueListing, LIST_CATALOGUE, Nothing, RECORD_VERDICT,
    VerdictArgs,
};
use core_gate::words::{NO_SUCH_VERB, NOT_AVAILABLE_HERE};
use core_gate::{CallAnswer, CallReq};
use core_grant::Giver;
use core_pack::verbs::{ACCEPT_UPGRADE, REMOVE, SWITCH_OFF, SWITCH_ON, UPGRADE};
use core_pack::words::{DECLARATION_UNREADABLE, VERSION_NOT_NEWER};
use core_pack::{AutoLanded, PackState, Verdict, WORK_TEST_RUN, grant_counts, read_row};
use core_pack_api::{ActInput, Version};
use core_rows::store::View;
use core_schedule::{DueKey, DueRow, Trigger};
use core_setting::{DefaultRead, read_default};
use laboratory::*;

const LANTERN: Name = Name::new("lantern");
/// Says the version that runs.
const LIT: Name = Name::new("lantern.lit");

fn lantern(minor: u32, asks: &[Name]) -> Pack {
    let mut d = declared(LANTERN, &[LIT]);
    d.version = Version::new(1, minor, 0);
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.extend(asks.iter().cloned());
    pack_of(d, move |_| Ok(says(&minor)))
}

fn accept(lab: &mut Lab, version: &Pack) -> CallReq {
    let frame = ActInput {
        args: version.0.encode(),
        ..ActInput::default()
    };
    lab.request(
        ACCEPT_UPGRADE,
        frame.encode(),
        core_gate::open::vault_place(),
    )
}

fn accepted(answer: CallAnswer) -> (CatalogueAnswer, usize) {
    let (output, receipt) = done(answer);
    (decode(&output), receipt.acts.len())
}

/// Which version runs, if the pack is here at all.
fn lit(lab: &mut Lab, who: &Device) -> Option<u32> {
    match lab.call(who, LIT, &()) {
        CallAnswer::Refused { refusal, .. } if refusal.word == NOT_AVAILABLE_HERE => None,
        answer => Some(decode(&done(answer).0)),
    }
}

fn givers(lab: &Lab) -> Vec<Giver> {
    let standing = lab.gate.folded.grant.standing_of(&pack_holder(&LANTERN));
    standing.into_iter().map(|grant| grant.giver).collect()
}

fn lantern_entry(lab: &mut Lab, who: Option<&Device>) -> CatalogueEntry {
    let listing: CatalogueListing = lab.read(who, LIST_CATALOGUE, &Nothing);
    listing
        .packs
        .into_iter()
        .find(|p| p.name == LANTERN)
        .expect("lantern is in the catalogue")
}

fn signed_act_count(lab: &Lab) -> usize {
    lab.gate
        .store
        .snapshot()
        .scan(&core_vault::log::TABLE_ACT, b"")
        .len()
}

#[test]
fn owner_key_upgrade() {
    let work = [powers::WORK];
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mina = lab.let_in("Mina", &[ACCEPT_UPGRADE, LIT]);
    let mut lab = lab.reopen_with(vec![lantern(2, &[])]);
    assert_eq!(lab.gate.changed_packs().len(), 1);
    assert_eq!(lit(&mut lab, &mina), None);

    // closed: unreadable input is refused before any hold; a valid upgrade holds for the missing act power, and denying it leaves the old version standing
    let before = lab.footprint();
    let mut unreadable = accept(&mut lab, &lantern(2, &[]));
    unreadable.input = ActInput {
        args: vec![9, 8, 7],
        ..ActInput::default()
    }
    .encode();
    assert_eq!(
        refused(lab.tell(&mina, &unreadable)).word,
        DECLARATION_UNREADABLE
    );
    assert_eq!(lab.footprint(), before);
    let second = accept(&mut lab, &lantern(2, &[]));
    let _ = held(lab.tell(&mina, &second));
    let ask_id = lab.asks(OWNER)[0].ask;
    lab.deny_ask(ask_id);
    assert_eq!(lit(&mut lab, &mina), None);

    // the Owner's yes runs it, once, over a reopen, and the first Grant counts on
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

    // hers runs one that asks for more, and says what nobody gave: she may not give it
    let mut lab = lab.reopen_with(vec![lantern(3, &work)]);
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    let third = accept(&mut lab, &lantern(3, &work));
    let (answer, acts) = accepted(lab.tell(&mina, &third));
    assert_eq!((answer.give_asked, acts), (work.to_vec(), 1));
    assert_eq!((lit(&mut lab, &mina), givers(&lab).len()), (Some(3), 1));
}

/// Who may give what the new version asks gives it with their yes; a yes that waited is nothing once the opening is
/// taken back; and an agent's yes that widens a pack waits whatever the modes say.
#[test]
fn an_upgrade_that_asks_for_more_is_given_by_who_accepts_it() {
    let work = [powers::WORK];
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[ACCEPT_UPGRADE, LIT, powers::GIVE, powers::WORK]);
    lab.asks_first(mina.person, true);
    let mut lab = lab.reopen_with(vec![lantern(2, &work)]);
    let closed = accept(&mut lab, &lantern(2, &work));
    let _ = held(lab.tell(&mina, &closed));
    let ask_id = lab.asks(OWNER)[0].ask;
    lab.deny_ask(ask_id);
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

/// Cases 1, 2, 7: a newer non-widening compiled pack auto-lands at open with no act of anybody,
/// keeps the old pin's Grant (PK-6) with no new Grant given, owes its test run (`WORK_TEST_RUN`)
/// whose verdict lands on the active row, and is readable afterwards by the Owner in
/// `pack.list_catalogue`.
#[test]
fn non_widening_upgrade_auto_lands_and_is_readable_by_owner() {
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[LIT]);
    assert_eq!(lit(&mut lab, &mina), Some(1));

    let standing_before = lab.gate.folded.grant.standing_of(&pack_holder(&LANTERN));
    assert_eq!(standing_before.len(), 1);
    let old_grant_id = standing_before[0].id.0;
    let acts_before = signed_act_count(&lab);

    let v2 = lantern(2, &[]);
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(
        signed_act_count(&lab),
        acts_before,
        "no signed act is written by auto-land"
    );
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert_eq!(givers(&lab).len(), 1, "no new Grant is given");

    let (_, row) = read_row(&lab.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert_eq!(row.pin_in_force(), Some(v2.0.pin()));
    assert!(
        grant_counts(&row, old_grant_id),
        "Grant that came with old pin counts under auto-landed pin (PK-6)"
    );

    // Test run is owed right after auto-land and records its verdict on the active row on tick.
    let owed = lab.gate.store.markers(&WORK_TEST_RUN);
    assert!(
        owed.iter().any(|m| m.key == LANTERN.as_str().as_bytes()),
        "auto-landed code owes WORK_TEST_RUN"
    );
    let before_tick = lantern_entry(&mut lab, OWNER);
    assert_eq!(before_tick.pin_in_force, Some(v2.0.pin()));
    assert_eq!(before_tick.verdict, None);
    let expected_record = vec![AutoLanded {
        pack: LANTERN,
        from: Version::new(1, 1, 0),
        to: Version::new(1, 2, 0),
    }];
    assert_eq!(before_tick.auto_landed, expected_record);

    let ticked = lab.tick();
    assert!(ticked.refused.is_empty(), "{:?}", ticked.refused);
    assert!(
        lab.gate.store.markers(&WORK_TEST_RUN).is_empty(),
        "test run marker drained"
    );
    let after_tick = lantern_entry(&mut lab, OWNER);
    assert_eq!(
        after_tick.verdict,
        Some(Verdict {
            hash: v2.0.content_hash(),
            passed: true,
        })
    );
    assert_eq!(after_tick.auto_landed, expected_record);

    // Reopening under the same build is idempotent and preserves Owner visibility.
    let seq_before = lab.gate.seq();
    let mut lab = lab.reopen();
    assert_eq!(lab.gate.seq(), seq_before);
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert_eq!(lantern_entry(&mut lab, OWNER).auto_landed, expected_record);
}

/// Case 3: a widening declaration (`!Widening::is_empty()`) still waits for `pack.accept_upgrade`
/// even under the default setting.
#[test]
fn widening_upgrade_still_waits_for_accept() {
    let work = [powers::WORK];
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[LIT]);

    let v2 = lantern(2, &work);
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    let changed = lab.gate.changed_packs();
    assert_eq!(changed.len(), 1);
    assert!(!changed[0].asks.is_empty());
    assert_eq!(lit(&mut lab, &mina), None);

    let entry = lantern_entry(&mut lab, OWNER);
    assert_eq!(entry.pin_in_force, Some(lantern(1, &[]).0.pin()));
    assert!(entry.auto_landed.is_empty());

    let req = accept(&mut lab, &v2);
    accepted(lab.tell(OWNER, &req));
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert!(lantern_entry(&mut lab, OWNER).auto_landed.is_empty());
}

/// Case 4: a build linking an older declaration than the one in force takes nothing, so pins never
/// downgrade or oscillate across builds.
#[test]
fn older_linked_declaration_never_downgrades_pin() {
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[LIT]);
    let v1 = lantern(1, &[]);
    let v2 = lantern(2, &[]);

    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut lab, &mina), Some(2));

    // Reopening with the older build takes nothing and leaves the newer pin in force.
    let mut lab = lab.reopen_with(vec![v1.clone()]);
    let changed = lab.gate.changed_packs();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].in_force, Version::new(1, 2, 0));
    assert_eq!(changed[0].linked, Version::new(1, 1, 0));
    assert_eq!(lit(&mut lab, &mina), None);
    let entry = lantern_entry(&mut lab, OWNER);
    assert_eq!(entry.pin_in_force, Some(v2.0.pin()));
    assert_eq!(
        entry.auto_landed,
        vec![AutoLanded {
            pack: LANTERN,
            from: Version::new(1, 1, 0),
            to: Version::new(1, 2, 0),
        }]
    );

    // Moving back to the newer build runs immediately with no second auto-land.
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert_eq!(lantern_entry(&mut lab, OWNER).auto_landed.len(), 1);
}

/// Case 5: two machines opening the vault with the same new build converge to the same pin and run
/// the pack on both, with clean bidirectional exchange.
#[test]
fn two_machines_opening_same_new_build_converge_to_same_pin() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let mut second = first.pair_in_folder();
    assert_eq!(lit(&mut first, &mina), Some(1));
    assert_eq!(lit(&mut second, &mina), Some(1));

    let v2 = lantern(2, &[]);
    let mut first = first.reopen_with(vec![v2.clone()]);
    // Exchanging while the second machine is still on the older build neither breaks nor downgrades.
    first.exchange(&mut second.gate);
    assert_eq!(lit(&mut first, &mina), Some(2));
    assert_eq!(lit(&mut second, &mina), Some(1));

    let mut second = second.reopen_with(vec![v2.clone()]);
    first.exchange(&mut second.gate);

    let expected = vec![AutoLanded {
        pack: LANTERN,
        from: Version::new(1, 1, 0),
        to: Version::new(1, 2, 0),
    }];
    assert!(first.gate.changed_packs().is_empty());
    assert!(second.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut first, &mina), Some(2));
    assert_eq!(lit(&mut second, &mina), Some(2));

    let first_entry = lantern_entry(&mut first, OWNER);
    let second_entry = lantern_entry(&mut second, Some(&mina));
    assert_eq!(first_entry.pin_in_force, Some(v2.0.pin()));
    assert_eq!(second_entry.pin_in_force, Some(v2.0.pin()));
    assert_eq!(first_entry.auto_landed, expected);
    assert_eq!(second_entry.auto_landed, expected);
}

/// Case 6: setting `pack.ask_on_every_upgrade` to `true` holds even a non-widening upgrade until
/// `pack.accept_upgrade`; relaxing it back to `false` restores auto-landing.
#[test]
fn strict_pack_setting_holds_non_widening_upgrade_until_accept() {
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[LIT]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

    let v2 = lantern(2, &[]);
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    let changed = lab.gate.changed_packs();
    assert_eq!(changed.len(), 1);
    assert!(changed[0].asks.is_empty());
    assert_eq!(lit(&mut lab, &mina), None);
    assert!(lantern_entry(&mut lab, OWNER).auto_landed.is_empty());

    let req = accept(&mut lab, &v2);
    accepted(lab.tell(OWNER, &req));
    assert_eq!(lit(&mut lab, &mina), Some(2));
    assert!(lantern_entry(&mut lab, OWNER).auto_landed.is_empty());

    // Relaxing back to the default restores automatic non-widening landing.
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(false));
    let v3 = lantern(3, &[]);
    let mut lab = lab.reopen_with(vec![v3.clone()]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(3));
    assert_eq!(
        lantern_entry(&mut lab, OWNER).auto_landed,
        vec![AutoLanded {
            pack: LANTERN,
            from: Version::new(1, 2, 0),
            to: Version::new(1, 3, 0),
        }]
    );
}

fn assert_lit_stopped(lab: &mut Lab, who: &Device) {
    assert_eq!(refused(lab.call(who, LIT, &())).word, NO_SUCH_VERB);
}

fn upgrade_req(lab: &mut Lab, version: &Pack) -> CallReq {
    let frame = ActInput {
        args: version.0.encode(),
        ..ActInput::default()
    };
    lab.request(UPGRADE, frame.encode(), core_gate::open::vault_place())
}

/// Defect 1 (fix-hold): after Machine A auto-lands `v2` in a rooted vault, two-step `pack.upgrade`,
/// `pack.record_verdict`, `pack.switch_off`, `pack.switch_on`, and `pack.remove` all replicate
/// cleanly to peers on both `v1` and `v2`, without reverting peers to stale `PackState::Active`.
#[test]
fn switch_off_and_remove_after_auto_land_replicate_to_peer() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let mut peer_v1 = first.pair_in_folder();
    let mut peer_v2 = first.pair_in_folder();
    assert_eq!(lit(&mut first, &mina), Some(1));
    assert_eq!(lit(&mut peer_v1, &mina), Some(1));
    assert_eq!(lit(&mut peer_v2, &mina), Some(1));

    let v2 = lantern(2, &[]);
    let mut first = first.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut first, &mina), Some(2));

    // Two-step `pack.upgrade(v3)` + `pack.record_verdict(v3)` after auto-land replicate to peers.
    let v3 = lantern(3, &[powers::WORK]);
    let req = upgrade_req(&mut first, &v3);
    let answer = first.tell(OWNER, &req);
    first.settled(answer);
    first.owner(
        RECORD_VERDICT,
        &VerdictArgs {
            pack: LANTERN,
            hash: v3.0.content_hash(),
            passed: true,
        },
    );

    // Switch off on Machine A BEFORE `peer_v2` opens `v2` (so `peer_v2`'s local auto-land has a
    // strictly later timestamp than Machine A's `switch_off`).
    first.owner(SWITCH_OFF, &LANTERN);
    assert_lit_stopped(&mut first, &mina);
    assert_eq!(lantern_entry(&mut first, OWNER).state, PackState::Off);

    peer_v2.clock = first.clock + 5_000;
    let mut peer_v2 = peer_v2.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer_v2, &mina), Some(2));

    // Sync with both the `v1` peer and the `v2` peer: both observe `Off`, stopped verbs, and the
    // staged `v3` upgrade with its recorded verdict.
    first.exchange(&mut peer_v1.gate);
    first.exchange(&mut peer_v2.gate);
    for peer in [&mut peer_v1, &mut peer_v2] {
        assert_eq!(lantern_entry(peer, Some(&mina)).state, PackState::Off);
        assert_lit_stopped(peer, &mina);
        let (_, row) = read_row(&peer.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert_eq!(row.state, PackState::Off);
        assert_eq!(row.upgrade.as_ref().map(|u| &u.pin), Some(&v3.0.pin()));
        assert_eq!(
            row.upgrade.as_ref().and_then(|u| u.verdict),
            Some(Verdict {
                hash: v3.0.content_hash(),
                passed: true,
            })
        );
    }
    assert_eq!(
        lantern_entry(&mut peer_v2, Some(&mina)).pin_in_force,
        Some(v2.0.pin()),
        "v2 peer keeps its auto-landed pin while observing Off"
    );

    // Switching back on replicates cleanly and resumes the right version on each peer.
    first.owner(SWITCH_ON, &LANTERN);
    first.exchange(&mut peer_v1.gate);
    first.exchange(&mut peer_v2.gate);
    assert_eq!(
        lantern_entry(&mut peer_v1, Some(&mina)).state,
        PackState::Active
    );
    assert_eq!(
        lantern_entry(&mut peer_v2, Some(&mina)).state,
        PackState::Active
    );
    assert_eq!(lit(&mut peer_v1, &mina), Some(1));
    assert_eq!(lit(&mut peer_v2, &mina), Some(2));

    // Switch off again and remove on Machine A -> both peers observe `Removed`, never stale `Active`.
    first.owner(SWITCH_OFF, &LANTERN);
    first.exchange(&mut peer_v1.gate);
    first.exchange(&mut peer_v2.gate);
    assert_lit_stopped(&mut peer_v1, &mina);
    assert_lit_stopped(&mut peer_v2, &mina);

    first.owner(REMOVE, &LANTERN);
    assert_eq!(lantern_entry(&mut first, OWNER).state, PackState::Removed);
    first.exchange(&mut peer_v1.gate);
    first.exchange(&mut peer_v2.gate);
    for peer in [&mut peer_v1, &mut peer_v2] {
        assert_eq!(lantern_entry(peer, Some(&mina)).state, PackState::Removed);
        assert_lit_stopped(peer, &mina);
        let (_, row) = read_row(&peer.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert_eq!(row.state, PackState::Removed);
    }
}

/// Defect 1 (fix-hold): when Machine A auto-lands `v2` and peer Machine B runs an Owner-accepted
/// `pack.accept_upgrade(v3)` (with `ACT_INSTALL(v3)`), syncing A and B converges Machine A cleanly
/// to `v3` (`apart.is_none()` and `pin_in_force() == Some(v3)`), never split-pinning or regressing
/// to `v1`, regardless of timestamp order.
#[test]
fn owner_accepted_v3_on_peer_converges_without_split_pin_after_auto_land() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let owner_dev = first.next_owner_device();
    let peer_b = first.pair_in_folder();
    let mut peer_c = first.pair_in_folder();

    let v2 = lantern(2, &[]);
    let v3 = lantern(3, &[powers::WORK]);

    // Machine A auto-lands `v2` (locally `{ pin: v2, saw: {v1} }`).
    let mut first = first.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut first, &mina), Some(2));

    // Peer B (still at pin `v1` in catalogue) reopens with widening `v3` and runs Owner-accepted
    // `pack.accept_upgrade(v3)`, producing `{ pin: v3, saw: {v1} }` without `v2` in `saw`.
    let mut peer_b = peer_b.reopen_with(vec![v3.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), None);
    let req = accept(&mut peer_b, &v3);
    accepted(peer_b.tell(&owner_dev, &req));
    assert_eq!(lit(&mut peer_b, &mina), Some(3));
    let (_, b_row) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(!b_row.choice.saw.contains(&v2.0.pin()));

    // Syncing A and B converges both cleanly to `v3` with no split-pin.
    first.exchange(&mut peer_b.gate);
    for side in [&first, &peer_b] {
        let (_, row) = read_row(&side.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert!(row.apart.is_none(), "must not enter split-pin");
        assert_eq!(row.pin_in_force(), Some(v3.0.pin()));
    }
    let mut first = first.reopen_with(vec![v3.clone()]);
    assert!(first.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut first, &mina), Some(3));

    // Reverse clock order: Peer C auto-lands `v2` at a strictly LATER timestamp than Peer B's
    // `accept_upgrade(v3)` and then syncs with Peer B -> Peer C still converges cleanly to `v3`.
    peer_c.clock = peer_b.clock + 5_000;
    let mut peer_c = peer_c.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer_c, &mina), Some(2));
    peer_b.exchange(&mut peer_c.gate);
    let (_, c_row) = read_row(&peer_c.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(c_row.apart.is_none(), "late auto-land must not split-pin");
    assert_eq!(c_row.pin_in_force(), Some(v3.0.pin()));
}

/// Defect 2 (fix-hold): a non-widening compiled pack upgrade that adds a new `KeyDecl` and a new
/// `JobDecl` (`When::Setting` and `Late::Lapse(LapseAfter::Setting)`) referencing those keys
/// auto-lands cleanly at `Gate::open`, commits defaults, arms the job, and reopens cleanly.
#[test]
fn auto_land_with_new_setting_key_and_job_opens_cleanly() {
    const LANTERN_CADENCE: Name = Name::new("lantern.cadence");
    const LANTERN_LAPSE: Name = Name::new("lantern.lapse");
    const LANTERN_SWEEP: Name = Name::new("lantern.sweep");

    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[LIT]);
    assert_eq!(lit(&mut lab, &mina), Some(1));

    let cadence_key = KeyDecl::new(
        LANTERN_CADENCE,
        Value::Int(60_000),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    );
    let lapse_key = KeyDecl::new(
        LANTERN_LAPSE,
        Value::Int(30_000),
        Value::Int(-1),
        CompareRule::SmallerIsStricter,
    );
    let mut d2 = lantern(2, &[]).0;
    d2.keys.push(cadence_key.clone());
    d2.keys.push(lapse_key.clone());
    d2.jobs.push(
        JobDecl::new(LANTERN_SWEEP, When::Setting(LANTERN_CADENCE))
            .lapse_after(LapseAfter::Setting(LANTERN_LAPSE)),
    );
    let v2 = pack_of(d2, |_| Ok(says(&2u32)));
    assert!(
        core_pack::can_auto_land(&lantern(1, &[]).0, &v2.0),
        "adding a Setting key and Job is non-widening"
    );

    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(2));
    {
        let snap = lab.gate.store.snapshot();
        assert_eq!(
            read_default(&snap, &cadence_key),
            DefaultRead::Accepted(Value::Int(60_000))
        );
        assert_eq!(
            read_default(&snap, &lapse_key),
            DefaultRead::Accepted(Value::Int(30_000))
        );
        let due_key = DueKey::new(LANTERN_SWEEP, None).row_key();
        let stored_due = snap.get(&due_key).expect("new job must be armed at open");
        let due = DueRow::from_row(&stored_due).expect("due row decodes");
        assert_eq!(
            *due.trigger(),
            Trigger::Every {
                period_ms: 60_000,
                first: None,
            }
        );
    }

    // A second reopen succeeds cleanly with the defaults and armed job intact.
    let mut lab = lab.reopen();
    assert!(lab.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut lab, &mina), Some(2));
    let snap = lab.gate.store.snapshot();
    assert_eq!(
        read_default(&snap, &cadence_key),
        DefaultRead::Accepted(Value::Int(60_000))
    );
    assert!(
        snap.get(&DueKey::new(LANTERN_SWEEP, None).row_key())
            .is_some()
    );
}

fn settled_by(lab: &mut Lab, who: &Device, answer: CallAnswer) -> core_gate::types::Receipt {
    let CallAnswer::Held { held, receipt } = answer else {
        return done(answer).1;
    };
    done(lab.answer(who, held, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report
        .receipts
        .into_iter()
        .find(|r| r.call == receipt.call)
        .unwrap()
}

fn proved_catalogue_key(pack: &Name) -> core_rows::store::RowKey {
    let mut key = b"proved_catalogue/".to_vec();
    key.extend_from_slice(pack.as_str().as_bytes());
    core_rows::store::RowKey::new(core_gate::kinds::TABLE_LOCAL, key)
}

fn read_proved_catalogue_row(lab: &Lab, pack: &Name) -> Option<core_rows::store::Row> {
    let entry = lab.gate.store.snapshot().get(&proved_catalogue_key(pack))?;
    core_rows::store::Row::from_stored(&entry.body)
        .ok()
        .or_else(|| entry.read())
}

fn deliver_one_way(from: &mut Lab, to: &mut Lab) {
    let from_t = from.next();
    let units = from.gate.units_for(to.machine(), from_t);
    let to_t = to.next();
    let report = to.gate.receive(from.machine(), units, to_t);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

/// Finding 1: after installing `v1` with `carry_give` and a staged widening upgrade, an
/// auto-landed peer running `tick()` (`pack.record_verdict(v2)`) at `t2 > t1` must NOT spuriously
/// rewrite `proved_catalogue/<pack>`, so Peer A's earlier `pack.switch_off` and `pack.remove` win
/// on both peers after sync (never reverted to `Active`).
#[test]
fn auto_landed_tick_verdict_does_not_revert_peer_switch_off_or_remove() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let mut peer_b = first.pair_in_folder();

    // Confirm `v1` carries `gives[v1]` on both peers (because `lantern` asks `powers::READ`).
    let v1 = lantern(1, &[]);
    let (_, initial_row) = read_row(&first.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(initial_row.gives.contains_key(&v1.0.content_hash()));

    // Stage widening `v5` on Peer A and sync to Peer B so `saved_body` ALSO carries `upgrade = Some(v5)`.
    let v5 = lantern(5, &[powers::WORK]);
    let up_req = upgrade_req(&mut first, &v5);
    let up_answer = first.tell(OWNER, &up_req);
    first.settled(up_answer);
    first.exchange(&mut peer_b.gate);

    // Peer B opens `v2` (non-widening over `v1`), auto-lands `v2`, and owes `WORK_TEST_RUN`.
    let v2 = lantern(2, &[]);
    let mut peer_b = peer_b.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), Some(2));
    let proved_before_tick =
        read_proved_catalogue_row(&peer_b, &LANTERN).expect("auto-land saved proved_catalogue");

    // Peer A switches off at `t1`.
    first.owner(SWITCH_OFF, &LANTERN);
    assert_eq!(lantern_entry(&mut first, OWNER).state, PackState::Off);

    // Auto-landed Peer B runs `tick()` (`record_verdict(v2)`) at strictly later `t2 > t1`.
    peer_b.clock = first.clock + 5_000;
    let tick_report = peer_b.tick();
    assert!(tick_report.refused.is_empty(), "{:?}", tick_report.refused);
    let (_, b_after_tick) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert_eq!(
        b_after_tick.verdict,
        Some(Verdict {
            hash: v2.0.content_hash(),
            passed: true,
        })
    );
    assert_eq!(
        read_proved_catalogue_row(&peer_b, &LANTERN),
        Some(proved_before_tick),
        "tick verdict on auto-landed v2 must not rewrite proved_catalogue"
    );

    // Sync: BOTH peers converge to `Off` (never reverted to `Active`) and preserve staged `v5`.
    first.exchange(&mut peer_b.gate);
    for side in [&mut first, &mut peer_b] {
        assert_eq!(lantern_entry(side, Some(&mina)).state, PackState::Off);
        assert_lit_stopped(side, &mina);
        let (_, row) = read_row(&side.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert_eq!(row.state, PackState::Off);
        assert_eq!(row.upgrade.as_ref().map(|u| &u.pin), Some(&v5.0.pin()));
    }

    // Switch back on and repeat the race with `pack.remove` at `t3` vs `tick()` on a fresh
    // auto-land `v3` at `t4 > t3`.
    first.owner(SWITCH_ON, &LANTERN);
    first.exchange(&mut peer_b.gate);
    let v3 = lantern(3, &[]);
    let mut peer_b = peer_b.reopen_with(vec![v3.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), Some(3));

    first.owner(REMOVE, &LANTERN);
    assert_eq!(lantern_entry(&mut first, OWNER).state, PackState::Removed);

    peer_b.clock = first.clock + 5_000;
    let tick_report = peer_b.tick();
    assert!(tick_report.refused.is_empty(), "{:?}", tick_report.refused);

    first.exchange(&mut peer_b.gate);
    for side in [&mut first, &mut peer_b] {
        assert_eq!(lantern_entry(side, Some(&mina)).state, PackState::Removed);
        assert_lit_stopped(side, &mina);
        let (_, row) = read_row(&side.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert_eq!(row.state, PackState::Removed);
    }
}

/// Finding 2: when Peer A commits with its clock far ahead (and multiple commits on the same tick)
/// and syncs `winner` to auto-landed Peer B, Peer B's `pack.catalogue` stamp advances past
/// `winner.stamp`, and subsequent local Owner mutations on Peer B (`switch_on`, `upgrade`,
/// `switch_off`) strictly advance `stamp` past `winner.stamp` and win on BOTH peers.
#[test]
fn local_owner_mutation_on_auto_landed_peer_advances_stamp_past_peer_winner() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let owner_dev = first.next_owner_device();
    let peer_b = first.pair_in_folder();

    let v2 = lantern(2, &[]);
    let mut peer_b = peer_b.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), Some(2));

    // Peer A's clock jumps far ahead of Peer B and executes multiple commits on the same tick.
    let ahead_ms = peer_b.clock + 50_000;
    for (idx, verb) in [SWITCH_OFF, SWITCH_ON, SWITCH_OFF].into_iter().enumerate() {
        let call =
            core_gate::types::CallId::of(&[b"same-tick-peer-a", &(idx as u64).to_le_bytes()]);
        let input = first.frame(&verb, encode(&LANTERN), core_gate::open::vault_place());
        let t = at(ahead_ms);
        let req = CallReq {
            call,
            verb,
            input,
            presented: first.proof(OWNER, call, t),
            for_whom: None,
            place: core_gate::open::vault_place(),
        };
        done(first.gate.call(req, t));
    }
    first.clock = ahead_ms + 100;

    let cat_key = core_pack::row_key(&LANTERN);
    let winner_stamp = first.gate.store.snapshot().get(&cat_key).unwrap().stamp;
    assert!(winner_stamp.when.0 >= ahead_ms + 2);
    assert!(peer_b.clock < winner_stamp.when.0);

    // Sync Peer A -> Peer B: Peer B observes `Off` and its `pack.catalogue` stamp advances past `winner.stamp`.
    deliver_one_way(&mut first, &mut peer_b);
    assert_eq!(
        lantern_entry(&mut peer_b, Some(&mina)).state,
        PackState::Off
    );
    let b_cat_after_recv = peer_b.gate.store.snapshot().get(&cat_key).unwrap();
    assert!(
        b_cat_after_recv.stamp.when > winner_stamp.when,
        "settle_catalogue must advance pack.catalogue past winner.stamp"
    );

    // Peer B (clock still way behind Peer A!) commits local Owner `switch_on`.
    assert!(peer_b.clock < winner_stamp.when.0);
    let on_ans = peer_b.call(&owner_dev, SWITCH_ON, &LANTERN);
    settled_by(&mut peer_b, &owner_dev, on_ans);
    let b_proved_after_on = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
    assert!(
        b_proved_after_on.stamp.when > winner_stamp.when,
        "local switch_on must stamp proved_catalogue strictly past winner.stamp"
    );

    // Sync back to Peer A: Peer B's `switch_on` wins on BOTH peers!
    first.exchange(&mut peer_b.gate);
    assert_eq!(lantern_entry(&mut first, OWNER).state, PackState::Active);
    assert_eq!(
        lantern_entry(&mut peer_b, Some(&mina)).state,
        PackState::Active
    );
    assert_eq!(lit(&mut first, &mina), Some(1));
    assert_eq!(lit(&mut peer_b, &mina), Some(2));

    // Also verify local Owner `upgrade` + `switch_off` on Peer B win on BOTH peers.
    let v3 = lantern(3, &[powers::WORK]);
    let up_req = upgrade_req(&mut peer_b, &v3);
    let up_ans = peer_b.tell(&owner_dev, &up_req);
    settled_by(&mut peer_b, &owner_dev, up_ans);
    let off_ans = peer_b.call(&owner_dev, SWITCH_OFF, &LANTERN);
    settled_by(&mut peer_b, &owner_dev, off_ans);
    let b_final_proved = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
    assert!(b_final_proved.stamp.when > b_proved_after_on.stamp.when);

    first.exchange(&mut peer_b.gate);
    for side in [&mut first, &mut peer_b] {
        let (_, row) = read_row(&side.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert_eq!(row.state, PackState::Off);
        assert_eq!(row.upgrade.as_ref().map(|u| &u.pin), Some(&v3.0.pin()));
    }
}

/// Finding 3a: when a peer is in C76 split-pin (`v2` vs `v3` over `v1`) and receives `v4` that saw
/// only `{v1, v2}`, `apart` is NOT dropped and `v4` is NOT activated without seeing `v3` — and the
/// symmetric case where arriving holds `apart` converges to the exact same split-pin row.
#[test]
fn split_pin_preserved_when_receiving_descendant_of_one_branch() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let owner_a = first.next_owner_device();
    let owner_b = first.next_owner_device();
    let owner_c = first.next_owner_device();
    let peer_a = first.pair_in_folder();
    let peer_b = first.pair_in_folder();
    let mut peer_c = first.pair_in_folder();
    let mut peer_c_sym = first.pair_in_folder();

    let v1 = lantern(1, &[]);
    let v2 = lantern(2, &[powers::WORK]);
    let v3 = lantern(3, &[powers::WORK, powers::DERIVE]);
    let v4 = lantern(4, &[powers::WORK, powers::ARCHIVE]);

    // Peer A accepts `v2` (`{v1}`), shares with Peer C and Peer C_sym; Peer C accepts `v4` (`{v1, v2}`).
    let mut peer_a = peer_a.reopen_with(vec![v2.clone()]);
    let req_v2 = accept(&mut peer_a, &v2);
    accepted(peer_a.tell(&owner_a, &req_v2));
    peer_a.exchange(&mut peer_c.gate);
    peer_a.exchange(&mut peer_c_sym.gate);

    let mut peer_c = peer_c.reopen_with(vec![v4.clone()]);
    let req_v4 = accept(&mut peer_c, &v4);
    accepted(peer_c.tell(&owner_c, &req_v4));
    peer_c.exchange(&mut peer_c_sym.gate);

    // Peer B (never saw `v2` or `v4`) accepts concurrent `v3` (`{v1}`).
    let mut peer_b = peer_b.reopen_with(vec![v3.clone()]);
    let req_v3 = accept(&mut peer_b, &v3);
    accepted(peer_b.tell(&owner_b, &req_v3));

    // Sync Peer A and Peer B -> both enter split-pin (`v2` vs `v3` over `v1`).
    peer_a.exchange(&mut peer_b.gate);
    for side in [&peer_a, &peer_b] {
        let (_, row) = read_row(&side.gate.store.snapshot(), &LANTERN)
            .unwrap()
            .unwrap();
        assert!(
            row.apart.is_some(),
            "concurrent v2 and v3 must enter split-pin"
        );
        assert_eq!(row.pin_in_force(), Some(v1.0.pin()));
    }

    // Direction 1: local holds split-pin `(v2, v3)`, receives `v4 {v1, v2}` (never saw `v3`).
    deliver_one_way(&mut peer_c, &mut peer_a);
    let (_, a_after) = read_row(&peer_a.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(
        a_after.apart.is_some(),
        "descendant v4 that never saw v3 must not drop apart"
    );
    assert_eq!(
        a_after.pin_in_force(),
        Some(v1.0.pin()),
        "v4 must not be activated without seeing v3"
    );

    // Direction 2 (symmetric): local holds `v4 {v1, v2}`, receives split-pin `(v2, v3)`.
    deliver_one_way(&mut peer_b, &mut peer_c_sym);
    let (_, c_sym_after) = read_row(&peer_c_sym.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(
        c_sym_after.apart.is_some(),
        "arriving split-pin must not be dropped by v4 that never saw v3"
    );
    assert_eq!(c_sym_after.pin_in_force(), Some(v1.0.pin()));
    assert_eq!(a_after.choice, c_sym_after.choice);
    assert_eq!(a_after.apart, c_sym_after.apart);
}

/// Finding 3b: an auto-landed peer over `v1a` that receives a concurrent Owner-proved `v1b` drops
/// its local auto-land and enters the exact same C76 split-pin (`v1a` / `v1b`) as a non-auto-landed
/// peer holding `v1a`.
#[test]
fn auto_landed_peer_enters_same_split_pin_on_concurrent_proved_pin() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let owner_a = first.next_owner_device();
    let owner_c = first.next_owner_device();
    let peer_a = first.pair_in_folder();
    let mut peer_b = first.pair_in_folder();
    let peer_c = first.pair_in_folder();

    let v1 = lantern(1, &[]);
    let v1a = lantern(2, &[powers::WORK]);
    let v2a = lantern(3, &[powers::WORK]);
    let v1b = lantern(4, &[powers::WORK, powers::DERIVE]);

    // Peer A accepts `v1a`, syncs to Peer B (not Peer C); Peer B auto-lands non-widening `v2a` over `v1a`.
    let mut peer_a = peer_a.reopen_with(vec![v1a.clone()]);
    let req_v1a = accept(&mut peer_a, &v1a);
    accepted(peer_a.tell(&owner_a, &req_v1a));
    peer_a.exchange(&mut peer_b.gate);

    let mut peer_b = peer_b.reopen_with(vec![v2a.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), Some(3));
    assert!(read_proved_catalogue_row(&peer_b, &LANTERN).is_some());

    // Peer C (still at `v1`) accepts concurrent `v1b`.
    let mut peer_c = peer_c.reopen_with(vec![v1b.clone()]);
    let req_v1b = accept(&mut peer_c, &v1b);
    accepted(peer_c.tell(&owner_c, &req_v1b));

    // Deliver concurrent `v1b` to both non-auto-landed Peer A and auto-landed Peer B.
    deliver_one_way(&mut peer_c, &mut peer_a);
    deliver_one_way(&mut peer_c, &mut peer_b);

    let (_, a_row) = read_row(&peer_a.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    let (_, b_row) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(a_row.apart.is_some());
    assert_eq!(a_row.pin_in_force(), Some(v1.0.pin()));
    assert_eq!(b_row.choice, a_row.choice);
    assert_eq!(b_row.apart, a_row.apart);
    assert_eq!(b_row.pin_in_force(), Some(v1.0.pin()));
    assert!(
        read_proved_catalogue_row(&peer_b, &LANTERN).is_none(),
        "auto-landed peer must drop proved_catalogue when entering split-pin"
    );
}

/// Finding 4: after a pack is auto-landed on Peer B, removed + forgotten on Peer A, deleted on
/// Peer B, and re-installed with wider powers on Peer A, syncing clears any stale
/// `proved_catalogue/<pack>` on Peer B and reopening Peer B with a non-widening update over the
/// new install auto-lands cleanly.
#[test]
fn reinstall_after_forget_cleans_stale_proved_catalogue_and_allows_auto_land() {
    let mut first = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let peer_b = first.pair_in_folder();

    let v1_row = first
        .gate
        .store
        .snapshot()
        .get(&core_pack::row_key(&LANTERN))
        .unwrap();

    // Auto-land `v2` (narrow `[READ]`) on Peer B -> saves `proved_catalogue/lantern` holding `v1`.
    let v2 = lantern(2, &[]);
    let mut peer_b = peer_b.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), Some(2));
    assert!(read_proved_catalogue_row(&peer_b, &LANTERN).is_some());

    // Remove on Peer A and sync `Removed` to Peer B.
    first.owner(REMOVE, &LANTERN);
    first.exchange(&mut peer_b.gate);
    assert_eq!(
        lantern_entry(&mut peer_b, Some(&mina)).state,
        PackState::Removed
    );

    // Forget on Peer A, and apply the arriving delete on Peer B (`ReceiptEnd::Received`):
    // `proved_catalogue/lantern` must be deleted immediately.
    let forget_a = core_pack::forget(&first.gate.store.snapshot(), &LANTERN).unwrap();
    let first_machine = first.gate.machine();
    let t_forget_a = first.next();
    core_gate::commit::commit_at(
        &mut first.gate,
        core_gate::open::plan_of(
            core_gate::types::CallId::of(&[b"forget-a"]),
            Name::new("pack.forget"),
            core_decls::grant::Holder::machine(first_machine),
            core_gate::types::Origin::Host,
            core_gate::types::ReceiptEnd::Applied,
            forget_a,
        ),
        t_forget_a,
    )
    .unwrap();
    let forget_b = core_pack::forget(&peer_b.gate.store.snapshot(), &LANTERN).unwrap();
    let t_forget_b = peer_b.next();
    core_gate::commit::commit_at(
        &mut peer_b.gate,
        core_gate::open::plan_of(
            core_gate::types::CallId::of(&[b"forget-b-received"]),
            Name::new("gate.receive"),
            core_decls::grant::Holder::machine(first_machine),
            core_gate::types::Origin::Host,
            core_gate::types::ReceiptEnd::Received,
            forget_b,
        ),
        t_forget_b,
    )
    .unwrap();
    assert!(
        read_proved_catalogue_row(&peer_b, &LANTERN).is_none(),
        "replicated delete of pack.catalogue must delete proved_catalogue"
    );

    // Also test stale `proved_catalogue` left behind before fresh `Unit::Catalogue` arrives:
    let stale_draft = core_rows::store::Draft::new(
        proved_catalogue_key(&LANTERN),
        core_gate::kinds::KIND_LOCAL,
        core_gate::open::vault_place(),
        v1_row.to_stored(),
    );
    let peer_b_machine = peer_b.gate.machine();
    let t_seed = peer_b.next();
    core_gate::commit::commit_at(
        &mut peer_b.gate,
        core_gate::open::plan_of(
            core_gate::types::CallId::of(&[b"seed-stale-proved"]),
            Name::new("test.seed"),
            core_decls::grant::Holder::machine(peer_b_machine),
            core_gate::types::Origin::Host,
            core_gate::types::ReceiptEnd::Applied,
            core_rows::store::Batch::new().put(stale_draft),
        ),
        t_seed,
    )
    .unwrap();
    assert!(read_proved_catalogue_row(&peer_b, &LANTERN).is_some());

    // Re-install `lantern` on Peer A with WIDER powers (`[READ, WORK]`) and sync to Peer B.
    let v3 = lantern(3, &[powers::WORK]);
    let mut first = first.reopen_with(vec![v3.clone()]);
    first.install(&v3.0);
    assert_eq!(lit(&mut first, &mina), Some(3));

    first.exchange(&mut peer_b.gate);
    assert!(
        read_proved_catalogue_row(&peer_b, &LANTERN).is_none(),
        "fresh Unit::Catalogue arrival must clear stale proved_catalogue"
    );
    let (_, b_reinstalled) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert_eq!(b_reinstalled.pin_in_force(), Some(v3.0.pin()));

    // Reopen Peer B with `v4` (non-widening over `v3` `[READ, WORK]`, widening over forgotten `v1`):
    // valid non-widening auto-land must succeed!
    let v4 = lantern(4, &[powers::WORK]);
    let mut peer_b = peer_b.reopen_with(vec![v4.clone()]);
    assert!(peer_b.gate.changed_packs().is_empty());
    assert_eq!(lit(&mut peer_b, &mina), Some(4));
    let new_proved = read_proved_catalogue_row(&peer_b, &LANTERN)
        .expect("auto-land over v3 saves v3 as new proved_catalogue");
    assert_eq!(
        core_pack::read_body(&new_proved.body)
            .unwrap()
            .pin_in_force(),
        Some(v3.0.pin())
    );
}

/// Fix-hold-3 Finding 1: Peer B auto-lands non-widening `1.2.0` over `1.0.0`, receives Peer A's
/// legal widening `1.1.0` staged via `pack.upgrade`, and Owner runs `drop_upgrade` on Peer B.
/// `proved_catalogue/<pack>` must update with `upgrade: None`, the drop must replicate to Peer A,
/// and re-syncing must NOT resurrect `1.1.0`.
#[test]
fn drop_upgrade_on_auto_landed_peer_replicates_for_lower_version_staged_upgrade() {
    let v1 = lantern(0, &[]); // 1.0.0
    let v1_1 = lantern(1, &[powers::WORK]); // 1.1.0 (widening over 1.0.0, <= 1.2.0)
    let v2 = lantern(2, &[]); // 1.2.0 (non-widening over 1.0.0)

    let mut first = Lab::with_packs(vec![v1.clone()]);
    let mina = first.let_in("Mina", &[LIT, powers::READ]);
    let peer_b = first.pair_in_folder();

    // Peer B auto-lands `1.2.0` over Owner-proved `1.0.0`.
    let mut peer_b = peer_b.reopen_with(vec![v2.clone()]);
    assert_eq!(lit(&mut peer_b, &mina), Some(2));
    let initial_proved = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
    assert_eq!(
        core_pack::read_body(&initial_proved.body)
            .unwrap()
            .choice
            .pin,
        v1.0.pin()
    );

    // Peer A stages legal widening `1.1.0` (`1.1.0 > 1.0.0`) via `pack.upgrade` and syncs to Peer B.
    let up_req = upgrade_req(&mut first, &v1_1);
    let up_answer = first.tell(OWNER, &up_req);
    first.settled(up_answer);
    first.exchange(&mut peer_b.gate);

    let (_, b_with_up) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert_eq!(b_with_up.pin_in_force(), Some(v2.0.pin()));
    assert_eq!(
        b_with_up.upgrade.as_ref().map(|u| &u.pin),
        Some(&v1_1.0.pin()),
        "apply_proved_to_auto_landed must copy v1_1 onto Peer B's v2 row"
    );
    let proved_with_up = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
    assert_eq!(
        core_pack::read_body(&proved_with_up.body)
            .unwrap()
            .upgrade
            .as_ref()
            .map(|u| &u.pin),
        Some(&v1_1.0.pin())
    );

    // Owner runs `drop_upgrade` on Peer B (`previous.upgrade == Some(v1_1)` -> `None`).
    let drop_batch = core_pack::drop_upgrade(
        &peer_b.gate.store.snapshot(),
        &LANTERN,
        core_gate::open::vault_place(),
    )
    .unwrap();
    let owner_person = peer_b.gate.folded.people.first_person().unwrap();
    let t_drop = peer_b.next();
    core_gate::commit::commit_at(
        &mut peer_b.gate,
        core_gate::open::plan_of(
            core_gate::types::CallId::of(&[b"owner-drop-upgrade-peer-b"]),
            Name::new("pack.drop_upgrade"),
            core_decls::grant::Holder::person(owner_person),
            core_gate::types::Origin::Host,
            core_gate::types::ReceiptEnd::Applied,
            drop_batch,
        ),
        t_drop,
    )
    .unwrap();

    // `proved_catalogue/lantern` on Peer B must update with `upgrade: None`.
    let proved_after_drop = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
    let proved_after_body = core_pack::read_body(&proved_after_drop.body).unwrap();
    assert!(
        proved_after_body.upgrade.is_none(),
        "drop_upgrade must project upgrade: None onto proved_catalogue even when 1.1.0 <= 1.2.0"
    );
    assert!(
        proved_after_drop.stamp.when > proved_with_up.stamp.when,
        "projected drop_upgrade must advance stamp past staged winner"
    );

    // Replicate to Peer A and re-sync in both directions: `1.1.0` must stay dropped and never resurrect.
    deliver_one_way(&mut peer_b, &mut first);
    let (_, a_after_drop) = read_row(&first.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    assert!(
        a_after_drop.upgrade.is_none(),
        "drop_upgrade must replicate to Peer A"
    );

    first.exchange(&mut peer_b.gate);
    deliver_one_way(&mut first, &mut peer_b);
    first.exchange(&mut peer_b.gate);

    let (_, a_final) = read_row(&first.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    let (_, b_final) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
        .unwrap()
        .unwrap();
    let b_proved_final =
        core_pack::read_body(&read_proved_catalogue_row(&peer_b, &LANTERN).unwrap().body).unwrap();
    assert!(
        a_final.upgrade.is_none(),
        "re-sync must not resurrect v1_1 on Peer A"
    );
    assert!(
        b_final.upgrade.is_none(),
        "re-sync must not resurrect v1_1 on Peer B"
    );
    assert!(
        b_proved_final.upgrade.is_none(),
        "re-sync must not resurrect v1_1 in proved_catalogue"
    );
    assert_eq!(lit(&mut first, &mina), Some(0));
    assert_eq!(lit(&mut peer_b, &mina), Some(2));
}

/// Fix-hold-3 Finding 2: on an auto-landed peer (`v4` over `v3`), same-pin arriving rows with
/// differing `choice.saw` sets MUST take the union of `choice.saw` in BOTH stamp-order directions
/// (arriving `v3 {v1}` newer than `saved = v3 {v1, v2}`, AND `saved = v3 {v1}` newer than arriving
/// `v3 {v1, v2}`) while keeping `v4` in force, so later sync with a peer holding `v2 {v1}` never
/// re-opens split-pin `(v3, v2)`.
#[test]
fn auto_landed_peer_preserves_choice_saw_union_in_both_stamp_directions() {
    let v1 = lantern(1, &[]);
    let v2 = lantern(2, &[powers::WORK]);
    let v3 = lantern(3, &[powers::WORK, powers::DERIVE]);
    let v4 = lantern(4, &[powers::WORK, powers::DERIVE]);

    for arriving_is_smaller_and_newer in [true, false] {
        let mut first = Lab::with_packs(vec![v1.clone()]);
        let mina = first.let_in("Mina", &[LIT, powers::READ]);
        let owner_a = first.next_owner_device();
        let owner_c = first.next_owner_device();
        let owner_d = first.next_owner_device();
        let mut peer_a = first.pair_in_folder();
        let mut peer_b = first.pair_in_folder();
        let mut peer_c = first.pair_in_folder();
        let mut peer_d = first.pair_in_folder();
        // Sync vault membership so every peer knows every other peer's machine carriage.
        for peer in [&mut peer_a, &mut peer_b, &mut peer_c, &mut peer_d] {
            first.exchange(&mut peer.gate);
        }

        // Peer D upgrades `v1 -> v2` (`v2 {v1}`).
        let mut peer_d = peer_d.reopen_with(vec![v2.clone()]);
        let req_v2 = accept(&mut peer_d, &v2);
        accepted(peer_d.tell(&owner_d, &req_v2));

        // Peer C receives `v2 {v1}` and accepts `v3`, producing `v3 {v1, v2}` at an earlier stamp.
        deliver_one_way(&mut peer_d, &mut peer_c);
        let mut peer_c = peer_c.reopen_with(vec![v3.clone()]);
        let req_v3_c = accept(&mut peer_c, &v3);
        accepted(peer_c.tell(&owner_c, &req_v3_c));

        // Peer A (never saw `v2`) accepts `v3` at a strictly LATER stamp, producing `v3 {v1}`.
        let mut peer_a = peer_a.reopen_with(vec![v3.clone()]);
        peer_a.clock = peer_c.clock + 10_000;
        let req_v3_a = accept(&mut peer_a, &v3);
        accepted(peer_a.tell(&owner_a, &req_v3_a));

        let cat_key = core_pack::row_key(&LANTERN);
        let a_stamp = peer_a.gate.store.snapshot().get(&cat_key).unwrap().stamp;
        let c_stamp = peer_c.gate.store.snapshot().get(&cat_key).unwrap().stamp;
        assert!(a_stamp.when > c_stamp.when);

        if arriving_is_smaller_and_newer {
            // Direction 1: Peer B holds `saved = v3 {v1, v2}` (older), auto-lands `v4`, then
            // receives newer `v3 {v1}` from Peer A.
            deliver_one_way(&mut peer_c, &mut peer_b);
            let mut peer_b = peer_b.reopen_with(vec![v4.clone()]);
            assert_eq!(lit(&mut peer_b, &mina), Some(4));

            let proved_before = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
            assert_eq!(proved_before.stamp, c_stamp);

            deliver_one_way(&mut peer_a, &mut peer_b);

            let proved_after = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
            assert_eq!(
                proved_after.stamp, a_stamp,
                "Direction 1: newer arriving v3 {{v1}} must actually arrive and advance proved stamp"
            );
            let proved = core_pack::read_body(&proved_after.body).unwrap();
            assert!(proved.apart.is_none());
            assert_eq!(proved.choice.pin, v3.0.pin());
            assert!(
                proved.choice.saw.contains(&v2.0.pin()),
                "Direction 1: v2 must stay in proved_catalogue choice.saw"
            );
            assert_eq!(
                lit(&mut peer_b, &mina),
                Some(4),
                "Direction 1: v4 must stay in force"
            );

            // Now sync with Peer D (`v2 {v1}`): no split-pin re-opens and `v4` stays in force.
            peer_b.exchange(&mut peer_d.gate);
            let (_, b_row) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
                .unwrap()
                .unwrap();
            let (_, d_row) = read_row(&peer_d.gate.store.snapshot(), &LANTERN)
                .unwrap()
                .unwrap();
            let b_proved =
                core_pack::read_body(&read_proved_catalogue_row(&peer_b, &LANTERN).unwrap().body)
                    .unwrap();
            assert!(b_row.apart.is_none(), "Direction 1: no split-pin on Peer B");
            assert_eq!(b_row.pin_in_force(), Some(v4.0.pin()));
            assert!(b_proved.choice.saw.contains(&v2.0.pin()));
            assert_eq!(lit(&mut peer_b, &mina), Some(4));
            assert!(d_row.apart.is_none(), "Direction 1: no split-pin on Peer D");
            assert_eq!(d_row.pin_in_force(), Some(v3.0.pin()));
        } else {
            // Direction 2: Peer B holds `saved = v3 {v1}` (newer), auto-lands `v4`, then receives
            // older `v3 {v1, v2}` from Peer C.
            deliver_one_way(&mut peer_a, &mut peer_b);
            let mut peer_b = peer_b.reopen_with(vec![v4.clone()]);
            assert_eq!(lit(&mut peer_b, &mina), Some(4));

            let proved_before = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
            assert_eq!(proved_before.stamp, a_stamp);
            assert!(
                !core_pack::read_body(&proved_before.body)
                    .unwrap()
                    .choice
                    .saw
                    .contains(&v2.0.pin())
            );

            deliver_one_way(&mut peer_c, &mut peer_b);

            let proved_after = read_proved_catalogue_row(&peer_b, &LANTERN).unwrap();
            assert_eq!(
                proved_after.stamp, a_stamp,
                "Direction 2: newer saved stamp must stand while joining arriving choice.saw"
            );
            let proved = core_pack::read_body(&proved_after.body).unwrap();
            assert!(proved.apart.is_none());
            assert_eq!(proved.choice.pin, v3.0.pin());
            assert!(
                proved.choice.saw.contains(&v2.0.pin()),
                "Direction 2: v2 must be joined into proved_catalogue choice.saw"
            );
            assert_eq!(
                lit(&mut peer_b, &mina),
                Some(4),
                "Direction 2: v4 must stay in force"
            );

            // Now sync with Peer D (`v2 {v1}`): no split-pin re-opens and `v4` stays in force.
            peer_b.exchange(&mut peer_d.gate);
            let (_, b_row) = read_row(&peer_b.gate.store.snapshot(), &LANTERN)
                .unwrap()
                .unwrap();
            let (_, d_row) = read_row(&peer_d.gate.store.snapshot(), &LANTERN)
                .unwrap()
                .unwrap();
            let b_proved =
                core_pack::read_body(&read_proved_catalogue_row(&peer_b, &LANTERN).unwrap().body)
                    .unwrap();
            assert!(b_row.apart.is_none(), "Direction 2: no split-pin on Peer B");
            assert_eq!(b_row.pin_in_force(), Some(v4.0.pin()));
            assert!(b_proved.choice.saw.contains(&v2.0.pin()));
            assert_eq!(lit(&mut peer_b, &mina), Some(4));
            assert!(d_row.apart.is_none(), "Direction 2: no split-pin on Peer D");
            assert_eq!(d_row.pin_in_force(), Some(v3.0.pin()));
        }
    }
}

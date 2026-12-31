//! `pack.accept_upgrade`: the version a build links runs once the Owner, or one he opened the verb to, accepts it;
//! what it asks beyond the version before is given by the one who accepts, as far as they may give it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::{pack_holder, powers};
use core_decls::pack::keys::ASK_ON_EVERY_UPGRADE;
use core_decls::schedule::{JobDecl, LapseAfter, When};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_gate::core_body::part_a::pack::{
    AcceptNonWideningUpgradesAnswer, AcceptNonWideningUpgradesArgs, CatalogueAnswer,
    CatalogueEntry, CatalogueListing, LIST_CATALOGUE, LandedUpgrade, Nothing, RECORD_VERDICT,
    UpgradeSkipReason, VerdictArgs,
};
use core_gate::words::{INPUT_UNREADABLE, NO_SUCH_VERB, NOT_AVAILABLE_HERE};
use core_gate::{CallAnswer, CallReq};
use core_grant::Giver;
use core_pack::verbs::{
    ACCEPT_NON_WIDENING_UPGRADES, ACCEPT_UPGRADE, REMOVE, SWITCH_OFF, SWITCH_ON, UPGRADE,
};
use core_pack::words::{DECLARATION_UNREADABLE, UPGRADE_WAITS, VERSION_NOT_NEWER};
use core_pack::{AutoLanded, PackState, Verdict, WORK_TEST_RUN, grant_counts, read_row};
use core_pack_api::{ActInput, FileDecl, Pin, Version, shipped_texts};
use core_rows::store::{KindDecl, ReaderRule, Shape, View};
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

// ---------------------------------------------------------------------------------------------
// Obj 47 Row 3 Edge 2: one act takes every named waiting non-widening pack upgrade
// ---------------------------------------------------------------------------------------------

fn named_pack(pack: &'static str, verb: &'static str, minor: u32, asks: &[Name]) -> Pack {
    let mut d = declared(Name::new(pack), &[Name::new(verb)]);
    d.version = Version::new(1, minor, 0);
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.extend(asks.iter().cloned());
    pack_of(d, move |_| Ok(says(&minor)))
}

fn read_u32(lab: &mut Lab, who: &Device, verb: Name) -> Option<u32> {
    match lab.call(who, verb, &()) {
        CallAnswer::Refused { refusal, .. } if refusal.word == NOT_AVAILABLE_HERE => None,
        answer => Some(decode(&done(answer).0)),
    }
}

fn batch_accept_req(lab: &mut Lab, upgrades: Vec<Pin>) -> CallReq {
    let args = AcceptNonWideningUpgradesArgs { upgrades };
    let frame = ActInput {
        args: encode(&args),
        ..ActInput::default()
    };
    lab.request(
        ACCEPT_NON_WIDENING_UPGRADES,
        frame.encode(),
        core_gate::open::vault_place(),
    )
}

fn batch_accepted(answer: CallAnswer) -> (AcceptNonWideningUpgradesAnswer, usize) {
    let (output, receipt) = done(answer);
    (decode(&output), receipt.acts.len())
}

fn waiting_pins_from_catalogue(lab: &mut Lab, who: Option<&Device>) -> Vec<(Name, Pin, bool)> {
    let listing: CatalogueListing = lab.read(who, LIST_CATALOGUE, &Nothing);
    listing
        .packs
        .into_iter()
        .filter_map(|entry| {
            let waiting = entry.waiting_compiled_upgrade?;
            Some((entry.name, waiting.pin, waiting.can_auto_land))
        })
        .collect()
}

/// MUST PROVE 1 & 6: with `pack.ask_on_every_upgrade` on and three+ newer non-widening compiled
/// packs, ONE act takes all named packs (leaving any unnamed waiting pack untouched), names each
/// pack with the version it left and took, keeps each pack's Grant (no new Grant given), owes
/// `WORK_TEST_RUN` whose verdict lands on each active row on tick, and replicates cleanly to peers.
#[test]
fn batch_accept_lands_three_non_widening_upgrades_in_one_act_preserving_grants_and_test_runs() {
    const P1: Name = Name::new("beacon");
    const V1: Name = Name::new("beacon.ver");
    const P2: Name = Name::new("compass");
    const V2: Name = Name::new("compass.ver");
    const P3: Name = Name::new("harbor");
    const V3: Name = Name::new("harbor.ver");
    const P4: Name = Name::new("anchor");
    const V4: Name = Name::new("anchor.ver");

    let initial = vec![
        named_pack("beacon", "beacon.ver", 1, &[]),
        named_pack("compass", "compass.ver", 1, &[]),
        named_pack("harbor", "harbor.ver", 1, &[]),
        named_pack("anchor", "anchor.ver", 1, &[]),
    ];
    let mut lab = Lab::with_packs(initial);
    let mina = lab.let_in("Mina", &[V1, V2, V3, V4, powers::READ]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let peer = lab.pair_in_folder();

    let old_grants: Vec<(Name, core_base::fingerprint::Id)> = [P1, P2, P3, P4]
        .into_iter()
        .map(|pack| {
            let standing = lab.gate.folded.grant.standing_of(&pack_holder(&pack));
            assert_eq!(standing.len(), 1);
            (pack, standing[0].id.0)
        })
        .collect();

    let next_build = vec![
        named_pack("beacon", "beacon.ver", 2, &[]),
        named_pack("compass", "compass.ver", 2, &[]),
        named_pack("harbor", "harbor.ver", 2, &[]),
        named_pack("anchor", "anchor.ver", 2, &[]),
    ];
    let mut lab = lab.reopen_with(next_build.clone());
    assert_eq!(lab.gate.changed_packs().len(), 4);
    for verb in [V1, V2, V3, V4] {
        assert_eq!(read_u32(&mut lab, &mina, verb), None);
    }

    // Read the exact (pack, pin) entries from `pack.list_catalogue`.
    let listed = waiting_pins_from_catalogue(&mut lab, OWNER);
    assert_eq!(listed.len(), 4);
    assert!(listed.iter().all(|(_, _, ok)| *ok));

    // Name only three of the four packs (leave `anchor` unnamed to verify strict naming).
    let named_three: Vec<Pin> = listed
        .iter()
        .filter(|(name, _, _)| *name != P4)
        .map(|(_, pin, _)| pin.clone())
        .collect();
    assert_eq!(named_three.len(), 3);

    let req = batch_accept_req(&mut lab, named_three.clone());
    let (ans, acts) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!(
        acts, 3,
        "one Owner-signed ACT_INSTALL per landed pack in the one commit"
    );
    assert!(
        ans.skipped.is_empty(),
        "expected no skipped: {:?}",
        ans.skipped
    );
    assert_eq!(
        ans.landed,
        vec![
            LandedUpgrade {
                pack: P1,
                from: Version::new(1, 1, 0),
                to: Version::new(1, 2, 0),
                pin: next_build[0].0.pin(),
            },
            LandedUpgrade {
                pack: P2,
                from: Version::new(1, 1, 0),
                to: Version::new(1, 2, 0),
                pin: next_build[1].0.pin(),
            },
            LandedUpgrade {
                pack: P3,
                from: Version::new(1, 1, 0),
                to: Version::new(1, 2, 0),
                pin: next_build[2].0.pin(),
            },
        ]
    );

    // All three named packs run at v2 immediately; unnamed `anchor` stays waiting at v1.
    assert_eq!(read_u32(&mut lab, &mina, V1), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, V2), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, V3), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, V4), None);
    let still_waiting = lab.gate.changed_packs();
    assert_eq!(still_waiting.len(), 1);
    assert_eq!(still_waiting[0].pack, P4);

    // Grants preserved (PK-6, no new Grant given) and WORK_TEST_RUN owed for each landed pack.
    let markers = lab.gate.store.markers(&WORK_TEST_RUN);
    for (pack, old_grant_id) in &old_grants[..3] {
        let standing = lab.gate.folded.grant.standing_of(&pack_holder(pack));
        assert_eq!(standing.len(), 1, "{pack}: no new Grant given");
        let (_, row) = read_row(&lab.gate.store.snapshot(), pack).unwrap().unwrap();
        assert!(
            grant_counts(&row, *old_grant_id),
            "{pack}: old pin Grant counts under new pin"
        );
        assert!(
            markers.iter().any(|m| m.key == pack.as_str().as_bytes()),
            "{pack}: owes WORK_TEST_RUN"
        );
    }

    // Tick runs owed tests and records passing verdicts on all three active rows.
    let ticked = lab.tick();
    assert!(ticked.refused.is_empty(), "{:?}", ticked.refused);
    assert!(lab.gate.store.markers(&WORK_TEST_RUN).is_empty());
    let listing: CatalogueListing = lab.read(OWNER, LIST_CATALOGUE, &Nothing);
    for (idx, pack) in [P1, P2, P3].into_iter().enumerate() {
        let entry = listing.packs.iter().find(|p| p.name == pack).unwrap();
        assert_eq!(entry.pin_in_force, Some(next_build[idx].0.pin()));
        assert_eq!(entry.waiting_compiled_upgrade, None);
        assert!(entry.auto_landed.is_empty());
        assert_eq!(
            entry.verdict,
            Some(Verdict {
                hash: next_build[idx].0.content_hash(),
                passed: true,
            })
        );
    }

    // Replicates cleanly to a peer opening the same build with no split-pins.
    let mut peer = peer.reopen_with(next_build.clone());
    lab.exchange(&mut peer.gate);
    assert_eq!(read_u32(&mut peer, &mina, V1), Some(2));
    assert_eq!(read_u32(&mut peer, &mina, V2), Some(2));
    assert_eq!(read_u32(&mut peer, &mina, V3), Some(2));
    assert_eq!(read_u32(&mut peer, &mina, V4), None);

    // Accepting the 4th waiting pack leaves nothing waiting anywhere.
    let anchor_pin = still_waiting[0].linked_pin.clone();
    let req4 = batch_accept_req(&mut lab, vec![anchor_pin]);
    let (ans4, acts4) = batch_accepted(lab.tell(OWNER, &req4));
    assert_eq!((ans4.landed.len(), ans4.skipped.len(), acts4), (1, 0, 1));
    assert!(lab.gate.changed_packs().is_empty());
    assert!(waiting_pins_from_catalogue(&mut lab, OWNER).is_empty());
}

/// MUST PROVE 2: exact `(pack, pin)` TOCTOU safety — version mismatch (newer build opened in
/// between), same-version different-hash mismatch, another machine running another build,
/// not-waiting pack, uninstalled pack, and duplicate pack entries are NEVER landed and are each
/// named in the answer with why.
#[test]
fn batch_accept_toctou_pin_mismatch_and_not_waiting_stay_unlanded() {
    const P1: Name = Name::new("beacon");
    const V1: Name = Name::new("beacon.ver");
    const P2: Name = Name::new("compass");
    const V2: Name = Name::new("compass.ver");
    const P3: Name = Name::new("harbor");
    const V3: Name = Name::new("harbor.ver");
    const GHOST: Name = Name::new("ghost");

    let build_v1 = vec![
        named_pack("beacon", "beacon.ver", 1, &[]),
        named_pack("compass", "compass.ver", 1, &[]),
        named_pack("harbor", "harbor.ver", 1, &[]),
    ];
    let mut lab = Lab::with_packs(build_v1.clone());
    let mina = lab.let_in("Mina", &[V1, V2, V3, powers::READ]);
    let owner_dev = lab.next_owner_device();
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut peer_on_v1 = lab.pair_in_folder();

    // Machine A opens build_v2: Owner reads waiting pins for beacon@1.2, compass@1.2, harbor@1.2.
    let build_v2 = vec![
        named_pack("beacon", "beacon.ver", 2, &[]),
        named_pack("compass", "compass.ver", 2, &[]),
        named_pack("harbor", "harbor.ver", 2, &[]),
    ];
    let mut lab = lab.reopen_with(build_v2.clone());
    let saw_at_v2 = waiting_pins_from_catalogue(&mut lab, OWNER);
    let pin_p1_v2 = saw_at_v2
        .iter()
        .find(|(n, _, _)| *n == P1)
        .unwrap()
        .1
        .clone();
    let pin_p2_v2 = saw_at_v2
        .iter()
        .find(|(n, _, _)| *n == P2)
        .unwrap()
        .1
        .clone();
    let pin_p3_v2 = saw_at_v2
        .iter()
        .find(|(n, _, _)| *n == P3)
        .unwrap()
        .1
        .clone();

    // Before the act lands, Machine A reopens with a NEW build:
    // - beacon moved on to 1.3 (version mismatch against named 1.2)
    // - compass stayed at 1.2 but has a DIFFERENT declaration hash (same version, different hash)
    // - harbor is still the exact 1.2 pin the Owner saw
    let mut compass_v2_alt_decl = build_v2[1].0.clone();
    compass_v2_alt_decl.kinds.push(KindDecl::new(
        Name::new("compass.extra"),
        Name::new("compass.extra"),
        Shape::Table,
    ));
    let compass_v2_alt = pack_of(compass_v2_alt_decl, |_| Ok(says(&2u32)));
    assert_eq!(compass_v2_alt.0.version, pin_p2_v2.version);
    assert_ne!(compass_v2_alt.0.pin().hash, pin_p2_v2.hash);

    let build_v3 = vec![
        named_pack("beacon", "beacon.ver", 3, &[]),
        compass_v2_alt.clone(),
        build_v2[2].clone(),
    ];
    let mut lab = lab.reopen_with(build_v3.clone());

    let ghost_pin = Pin {
        name: GHOST,
        version: Version::new(1, 2, 0),
        hash: pin_p3_v2.hash,
    };
    let req = batch_accept_req(
        &mut lab,
        vec![
            pin_p1_v2.clone(),
            pin_p2_v2.clone(),
            pin_p3_v2.clone(),
            pin_p3_v2.clone(), // duplicate
            ghost_pin.clone(),
        ],
    );
    let (ans, acts) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!(acts, 1, "only exact-matching harbor@1.2 lands");
    assert_eq!(ans.landed.len(), 1);
    assert_eq!(ans.landed[0].pack, P3);
    assert_eq!(ans.landed[0].from, Version::new(1, 1, 0));
    assert_eq!(ans.landed[0].to, Version::new(1, 2, 0));

    // Check every skipped reason.
    assert_eq!(ans.skipped.len(), 4);
    let skip_of = |pack: Name| ans.skipped.iter().find(|s| s.pack == pack).unwrap();
    assert_eq!(
        skip_of(P1).reason,
        UpgradeSkipReason::PinMismatch {
            waiting: build_v3[0].0.pin()
        }
    );
    assert_eq!(
        skip_of(P2).reason,
        UpgradeSkipReason::PinMismatch {
            waiting: compass_v2_alt.0.pin()
        }
    );
    assert_eq!(skip_of(P3).reason, UpgradeSkipReason::Duplicate);
    assert_eq!(skip_of(GHOST).reason, UpgradeSkipReason::NotInstalled);

    // harbor runs at 2; beacon & compass stay waiting at v1.
    assert_eq!(read_u32(&mut lab, &mina, V3), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, V1), None);
    assert_eq!(read_u32(&mut lab, &mina, V2), None);

    // Naming harbor@1.2 again now reports NotWaiting.
    let again = batch_accept_req(&mut lab, vec![pin_p3_v2.clone()]);
    let (ans_again, acts_again) = batch_accepted(lab.tell(OWNER, &again));
    assert_eq!((ans_again.landed.len(), acts_again), (0, 0));
    assert_eq!(ans_again.skipped.len(), 1);
    assert_eq!(ans_again.skipped[0].reason, UpgradeSkipReason::NotWaiting);

    // Another machine running the older build (v1, not waiting) lands nothing when handed v2 pins.
    let peer_req = batch_accept_req(&mut peer_on_v1, vec![pin_p1_v2.clone()]);
    let (peer_ans, peer_acts) = batch_accepted(peer_on_v1.tell(&owner_dev, &peer_req));
    assert_eq!((peer_ans.landed.len(), peer_acts), (0, 0));
    assert_eq!(peer_ans.skipped.len(), 1);
    assert_eq!(peer_ans.skipped[0].reason, UpgradeSkipReason::NotWaiting);
    assert_eq!(read_u32(&mut peer_on_v1, &mina, V1), Some(1));
}

/// MUST PROVE 3: widening upgrades of ALL four `can_auto_land` classes (new power, looser reader
/// rule, changed Owner-only shipped text, wider surface) stay waiting and are named in the answer
/// with what they ask, while non-widening packs in the same batch land cleanly; `pack.accept_upgrade`
/// lands a widening upgrade as today.
#[test]
fn batch_accept_leaves_all_four_widening_kinds_waiting_with_asks() {
    const SAFE: Name = Name::new("safe");
    const SAFE_V: Name = Name::new("safe.ver");
    const WPOWER: Name = Name::new("wpower");
    const WPOWER_V: Name = Name::new("wpower.ver");
    const WREADER: Name = Name::new("wreader");
    const WREADER_V: Name = Name::new("wreader.ver");
    const WTEXT: Name = Name::new("wtext");
    const WTEXT_V: Name = Name::new("wtext.ver");
    const WSURFACE: Name = Name::new("wsurface");
    const WSURFACE_V: Name = Name::new("wsurface.ver");

    let make_wreader = |minor: u32, rule: ReaderRule| {
        let mut d = declared(WREADER, &[WREADER_V]);
        d.version = Version::new(1, minor, 0);
        d.grant_asked.powers.insert(powers::READ);
        let mut kind = KindDecl::new(
            Name::new("wreader.note"),
            Name::new("wreader.note"),
            Shape::Table,
        );
        kind.readers = rule;
        d.kinds.push(kind);
        pack_of(d, move |_| Ok(says(&minor)))
    };
    let make_wtext = |minor: u32, body: &'static [u8]| {
        let mut d = declared(WTEXT, &[WTEXT_V]);
        d.version = Version::new(1, minor, 0);
        d.grant_asked.powers.insert(powers::READ);
        let (text_kind, text_def) = shipped_texts(Name::new("wtext.text"), &[]);
        d.kinds.push(text_kind);
        d.definitions
            .push(text_def.for_owners(Name::new("wtext.policy.rules"), "rules.txt"));
        d.files.push(FileDecl::of("rules.txt", body));
        pack_of(d, move |_| Ok(says(&minor)))
    };
    let make_wsurface = |minor: u32, direct_only: bool| {
        let mut d = declared(WSURFACE, &[WSURFACE_V]);
        d.version = Version::new(1, minor, 0);
        d.grant_asked.powers.insert(powers::READ);
        if direct_only {
            d.direct_only.push(WSURFACE_V);
        }
        pack_of(d, move |_| Ok(says(&minor)))
    };

    let build_v1 = vec![
        named_pack("safe", "safe.ver", 1, &[]),
        named_pack("wpower", "wpower.ver", 1, &[]),
        make_wreader(1, ReaderRule::ReadersOfSources),
        make_wtext(
            1, b"v1
",
        ),
        make_wsurface(1, true),
    ];
    let mut lab = Lab::with_packs(build_v1);
    let mina = lab.let_in(
        "Mina",
        &[
            SAFE_V,
            WPOWER_V,
            WREADER_V,
            WTEXT_V,
            WSURFACE_V,
            powers::READ,
        ],
    );
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

    let wpower_v2 = named_pack("wpower", "wpower.ver", 2, &[powers::WORK]);
    let build_v2 = vec![
        named_pack("safe", "safe.ver", 2, &[]),
        wpower_v2.clone(),
        make_wreader(2, ReaderRule::AnyoneInThePlace),
        make_wtext(
            2, b"v2
",
        ),
        make_wsurface(2, false),
    ];
    let mut lab = lab.reopen_with(build_v2.clone());

    let listed = waiting_pins_from_catalogue(&mut lab, OWNER);
    assert_eq!(listed.len(), 5);
    let all_pins: Vec<Pin> = listed.iter().map(|(_, pin, _)| pin.clone()).collect();

    let req = batch_accept_req(&mut lab, all_pins);
    let (ans, acts) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (1, 4, 1));
    assert_eq!(ans.landed[0].pack, SAFE);
    assert_eq!(read_u32(&mut lab, &mina, SAFE_V), Some(2));

    let skip_asks = |pack: Name| match &ans.skipped.iter().find(|s| s.pack == pack).unwrap().reason
    {
        UpgradeSkipReason::Widening { asks } => asks.clone(),
        other => panic!("{pack}: expected Widening, got {other:?}"),
    };
    assert!(skip_asks(WPOWER).widening.powers.contains(&powers::WORK));
    assert_eq!(
        skip_asks(WREADER).kind_readers_widened,
        vec![Name::new("wreader.note")]
    );
    assert_eq!(
        skip_asks(WTEXT).owner_only_texts_changed,
        vec!["rules.txt".to_string()]
    );
    assert!(!skip_asks(WSURFACE).surface_widened.is_empty());
    for s in &ans.skipped {
        assert!(
            !s.why.is_empty(),
            "{}: why must describe what it asks",
            s.pack
        );
    }

    // All 4 widening packs are still waiting; `pack.accept_upgrade` lands `wpower` as today.
    assert_eq!(lab.gate.changed_packs().len(), 4);
    for verb in [WPOWER_V, WREADER_V, WTEXT_V, WSURFACE_V] {
        assert_eq!(read_u32(&mut lab, &mina, verb), None);
    }
    let single = accept(&mut lab, &wpower_v2);
    accepted(lab.tell(OWNER, &single));
    assert_eq!(read_u32(&mut lab, &mina, WPOWER_V), Some(2));
    assert_eq!(lab.gate.changed_packs().len(), 3);
}

/// MUST PROVE 4: ONE judge (`core_pack::can_auto_land`) — for the exact same suite of pack
/// upgrades (non-widening, all widening categories, older/downgrade, switched-off pack), the
/// batch act (Setting on) and automatic landing (Setting off) land the exact same set of packs.
#[test]
fn batch_accept_and_auto_land_judge_exact_same_set_via_can_auto_land() {
    const OK1: Name = Name::new("okone");
    const OK2: Name = Name::new("oktwo");
    const WIDER: Name = Name::new("wider");
    const OLDER: Name = Name::new("older");
    const TURNED_OFF: Name = Name::new("turnedoff");

    let make_suite_v1 = || {
        let mut old_pack = named_pack("older", "older.ver", 3, &[]);
        old_pack.0.version = Version::new(1, 3, 0);
        vec![
            named_pack("okone", "okone.ver", 1, &[]),
            named_pack("oktwo", "oktwo.ver", 1, &[]),
            named_pack("wider", "wider.ver", 1, &[]),
            old_pack,
            named_pack("turnedoff", "turnedoff.ver", 1, &[]),
        ]
    };
    let make_suite_v2 = || {
        vec![
            named_pack("okone", "okone.ver", 2, &[]),
            named_pack("oktwo", "oktwo.ver", 2, &[]),
            named_pack("wider", "wider.ver", 2, &[powers::WORK]),
            named_pack("older", "older.ver", 2, &[]),
            named_pack("turnedoff", "turnedoff.ver", 2, &[]),
        ]
    };

    // Vault A: Setting OFF -> automatic landing at open.
    let mut vault_auto = Lab::with_packs(make_suite_v1());
    vault_auto.owner(SWITCH_OFF, &TURNED_OFF);
    let vault_auto = vault_auto.reopen_with(make_suite_v2());

    // Vault B: Setting ON -> ONE batch accept act naming all waiting packs from `pack.list_catalogue`.
    let mut vault_batch = Lab::with_packs(make_suite_v1());
    vault_batch.owner(SWITCH_OFF, &TURNED_OFF);
    vault_batch.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut vault_batch = vault_batch.reopen_with(make_suite_v2());
    let waiting_pins: Vec<Pin> = waiting_pins_from_catalogue(&mut vault_batch, OWNER)
        .into_iter()
        .map(|(_, pin, _)| pin)
        .collect();
    assert_eq!(waiting_pins.len(), 5);
    let req = batch_accept_req(&mut vault_batch, waiting_pins);
    batch_accepted(vault_batch.tell(OWNER, &req));

    // Compare the exact set of packs at v2 (landed) vs still waiting across both vaults.
    let landed_set = |lab: &Lab| -> std::collections::BTreeSet<Name> {
        let snap = lab.gate.store.snapshot();
        [OK1, OK2, WIDER, OLDER, TURNED_OFF]
            .into_iter()
            .filter(|pack| {
                read_row(&snap, pack)
                    .unwrap()
                    .unwrap()
                    .1
                    .pin_in_force()
                    .is_some_and(|p| p.version == Version::new(1, 2, 0))
            })
            .collect()
    };
    let expected: std::collections::BTreeSet<Name> = [OK1, OK2].into_iter().collect();
    assert_eq!(landed_set(&vault_auto), expected);
    assert_eq!(landed_set(&vault_batch), expected);
    assert_eq!(
        vault_auto
            .gate
            .changed_packs()
            .iter()
            .map(|c| c.pack.clone())
            .collect::<std::collections::BTreeSet<_>>(),
        vault_batch
            .gate
            .changed_packs()
            .iter()
            .map(|c| c.pack.clone())
            .collect::<std::collections::BTreeSet<_>>(),
    );
}

/// MUST PROVE 5: authorization of `pack.accept_non_widening_upgrades` is IDENTICAL to
/// `pack.accept_upgrade` (unreadable input refused before hold; ungranted non-Owner holds for
/// `pack.power.accept_upgrade`; holder of `pack.power.accept_upgrade` alone succeeds even without
/// ordinary `pack.accept_upgrade`; nested call from a pack is refused with `UPGRADE_WAITS`, even
/// when invoked by Owner).
#[test]
fn batch_accept_authorization_matches_accept_upgrade_identically() {
    let mut lab = Lab::with_packs(vec![lantern(1, &[]), probe()]);
    // Notice Mina holds ONLY `LIT` (not even ordinary `pack.accept_upgrade`) and `RELAY`.
    let mina = lab.let_in("Mina", &[LIT, RELAY]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

    let v2 = lantern(2, &[]);
    let mut lab = lab.reopen_with(vec![v2.clone(), probe()]);
    let v2_pin = v2.0.pin();

    // 1. Unreadable input by non-Owner is refused before any hold (zero state change).
    let before = lab.footprint();
    let mut unreadable = batch_accept_req(&mut lab, vec![v2_pin.clone()]);
    unreadable.input = ActInput {
        args: vec![9, 8, 7],
        ..ActInput::default()
    }
    .encode();
    assert_eq!(refused(lab.tell(&mina, &unreadable)).word, INPUT_UNREADABLE);
    assert_eq!(lab.footprint(), before);

    // 2. Non-Owner without `pack.power.accept_upgrade` holds for missing power; denying lands nothing.
    let closed_req = batch_accept_req(&mut lab, vec![v2_pin.clone()]);
    let _ = held(lab.tell(&mina, &closed_req));
    let ask_id = lab.asks(OWNER)[0].ask;
    lab.deny_ask(ask_id);
    assert_eq!(lit(&mut lab, &mina), None);

    // 3. Nested call through a pack (`called_by.is_some()`), EVEN by Owner and even if the probe
    // pack holds `pack.accept_upgrade` and its opening, is refused with `UPGRADE_WAITS` — exact
    // same refusal word as `pack.accept_upgrade`.
    lab.give(
        pack_holder(&PROBE),
        &[ACCEPT_UPGRADE, opening_of(&ACCEPT_UPGRADE).1],
    );
    let single_frame = ActInput {
        args: v2.0.encode(),
        ..ActInput::default()
    }
    .encode();
    let nested_single: Inner = lab.read(
        OWNER,
        RELAY,
        &(ACCEPT_UPGRADE.as_str().to_string(), single_frame),
    );
    let nested_batch = lab.through_a_pack(
        OWNER,
        ACCEPT_NON_WIDENING_UPGRADES,
        &AcceptNonWideningUpgradesArgs {
            upgrades: vec![v2_pin.clone()],
        },
    );
    assert_eq!(nested_single, Inner::Refused(UPGRADE_WAITS));
    assert_eq!(nested_batch, Inner::Refused(UPGRADE_WAITS));
    assert_eq!(lit(&mut lab, &mina), None);

    // 4. For-another call (`call_for`) fails with the exact same refusal word as `pack.accept_upgrade`.
    let for_other_batch = lab.call_for(
        &mina,
        core_decls::grant::Holder::person(lab.owner),
        ACCEPT_NON_WIDENING_UPGRADES,
        &AcceptNonWideningUpgradesArgs {
            upgrades: vec![v2_pin.clone()],
        },
    );
    assert_eq!(
        refused(for_other_batch).word,
        core_grant::words::MISSING_POWER
    );

    // 5. Opening `pack.accept_upgrade`'s exact act power (`pack.power.accept_upgrade`) to Mina
    // lets her call `pack.accept_non_widening_upgrades` and fold `ACT_INSTALL` in a rooted vault.
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    let opened_req = batch_accept_req(&mut lab, vec![v2_pin.clone()]);
    let (ans, acts) = batch_accepted(lab.tell(&mina, &opened_req));
    assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (1, 0, 1));
    assert_eq!(lit(&mut lab, &mina), Some(2));
}

/// Security invariant (parity with `auto_land_candidate`): after a local unproved auto-land
/// (`v1 -> v2`, where `v2` dropped a `direct_only` verb `V`), turning `pack.ask_on_every_upgrade`
/// on and invoking `pack.accept_non_widening_upgrades` for `v3` (which re-adds `V` WITHOUT
/// `direct_only` — non-widening over `v2` but widening over last Owner-proved `v1`) MUST keep `v3`
/// waiting as `Widening` against `v1`.
#[test]
fn batch_accept_refuses_to_smuggle_widening_past_last_owner_proved_declaration() {
    const GUARD: Name = Name::new("guard");
    const KEEP: Name = Name::new("guard.keep");
    const SENSITIVE: Name = Name::new("guard.sensitive");

    let mut d1 = declared(GUARD, &[KEEP, SENSITIVE]);
    d1.version = Version::new(1, 1, 0);
    d1.direct_only.push(SENSITIVE);
    let v1 = pack_of(d1, |_| Ok(says(&1u32)));

    let mut d2 = declared(GUARD, &[KEEP]);
    d2.version = Version::new(1, 2, 0);
    let v2 = pack_of(d2, |_| Ok(says(&2u32)));

    let mut d3 = declared(GUARD, &[KEEP, SENSITIVE]);
    d3.version = Version::new(1, 3, 0);
    // `SENSITIVE` is NOT in `direct_only` in v3!
    let v3 = pack_of(d3, |_| Ok(says(&3u32)));

    assert!(core_pack::can_auto_land(&v1.0, &v2.0));
    assert!(core_pack::can_auto_land(&v2.0, &v3.0));
    assert!(
        !core_pack::can_auto_land(&v1.0, &v3.0),
        "v3 removes direct_only on SENSITIVE relative to Owner-proved v1"
    );

    // 1. Start on v1 (Owner-proved), auto-land v2 with Setting off (saves proved_catalogue = v1).
    let lab = Lab::with_packs(vec![v1]);
    let mut lab = lab.reopen_with(vec![v2]);
    assert!(lab.gate.changed_packs().is_empty());

    // 2. Turn Setting ON and open v3.
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut lab = lab.reopen_with(vec![v3.clone()]);
    assert_eq!(lab.gate.changed_packs().len(), 1);

    let req = batch_accept_req(&mut lab, vec![v3.0.pin()]);
    let (ans, acts) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!((ans.landed.len(), acts), (0, 0));
    assert_eq!(ans.skipped.len(), 1);
    assert!(
        matches!(ans.skipped[0].reason, UpgradeSkipReason::Widening { .. }),
        "expected Widening against Owner-proved v1, got {:?}",
        ans.skipped[0]
    );
    assert_eq!(lab.gate.changed_packs().len(), 1);
}

/// Defect 1 proof: `Reply::ApproveOnce` on a held `pack.accept_non_widening_upgrades` call
/// succeeds for single-pack batches, multi-pack batches, and `GrantKind::Proposal` callers,
/// converges identically on reopen and cross-machine replay, and enforces strict single-use
/// exact-pin bounds (no replay of an installed pin, no 3rd unapproved pin, no cross-verb reuse).
#[test]
fn batch_accept_approve_once_single_multi_proposal_replay_and_no_reuse() {
    use core_decls::grant::{EndChoice, GrantKind};
    use core_gate::core_body::part_b::grant::GIVE;
    use core_gate_read::opening::{
        PackBatchOnceClose, PackBatchOnceWitness, canonical_batch_upgrade_pins,
        encode_pack_batch_once_close_payload, encode_pack_install_payload,
    };
    use core_vault::log::Verdict as LogVerdict;

    const P1: Name = Name::new("beacon");
    const P2: Name = Name::new("compass");
    const P3: Name = Name::new("harbor");
    const V1: Name = Name::new("beacon.ver");
    const V2: Name = Name::new("compass.ver");
    const V3: Name = Name::new("harbor.ver");

    // --- 1. Single-pack ApproveOnce (non-Owner without `pack.power.accept_upgrade`) ---
    {
        let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
        let mina = lab.let_in("Mina", &[LIT]);
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

        let v2 = lantern(2, &[]);
        let mut lab = lab.reopen_with(vec![v2.clone()]);
        let v2_pin = v2.0.pin();

        let req = batch_accept_req(&mut lab, vec![v2_pin.clone()]);
        let _held_id = held(lab.tell(&mina, &req)).0;
        let asked = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
        let report = lab.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let (ans, acts) = batch_accepted(lab.tell(&mina, &req));
        assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (1, 0, 1));
        assert_eq!(lit(&mut lab, &mina), Some(2));
        assert!(
            lab.gate
                .folded
                .once_yes
                .for_ask(&asked.ask)
                .and_then(|e| e.spent_by)
                .is_some(),
            "single-pack batch once-yes must be marked spent after landing"
        );

        let mut lab = lab.reopen_with(vec![v2]);
        assert!(lab.gate.changed_packs().is_empty());
        assert_eq!(lit(&mut lab, &mina), Some(2));
        assert!(
            lab.gate
                .folded
                .once_yes
                .for_ask(&asked.ask)
                .and_then(|e| e.spent_by)
                .is_some(),
            "spent state must survive reopen/log replay"
        );
    }

    // --- 2. Multi-pack [P1, P2] ApproveOnce + cross-machine replay + strict no-reuse / no-P3 ---
    {
        let v1_packs = vec![
            named_pack("beacon", "beacon.ver", 1, &[]),
            named_pack("compass", "compass.ver", 1, &[]),
            named_pack("harbor", "harbor.ver", 1, &[]),
        ];
        let mut lab = Lab::with_packs(v1_packs);
        let mina = lab.let_in("Mina", &[V1, V2, V3]);
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

        let v2_packs = vec![
            named_pack("beacon", "beacon.ver", 2, &[]),
            named_pack("compass", "compass.ver", 2, &[]),
            named_pack("harbor", "harbor.ver", 2, &[]),
        ];
        let mut lab = lab.reopen_with(v2_packs.clone());
        let mut peer = lab.pair_in_full_with_packs(&v2_packs);
        lab.exchange(&mut peer);

        let p1 = v2_packs[0].0.pin();
        let p2 = v2_packs[1].0.pin();
        let p3 = v2_packs[2].0.pin();

        // Mina requests [P1, P2] (leaving P3 unnamed) -> holds -> Owner approves ONCE.
        let req = batch_accept_req(&mut lab, vec![p1.clone(), p2.clone()]);
        let _held_id = held(lab.tell(&mina, &req)).0;
        let asked = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
        let report = lab.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let (ans, acts) = batch_accepted(lab.tell(&mina, &req));
        assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (2, 0, 2));
        assert_eq!(read_u32(&mut lab, &mina, V1), Some(2));
        assert_eq!(read_u32(&mut lab, &mina, V2), Some(2));
        assert_eq!(read_u32(&mut lab, &mina, V3), None);
        assert!(
            lab.gate
                .folded
                .once_yes
                .for_ask(&asked.ask)
                .and_then(|e| e.spent_by)
                .is_some(),
            "multi-pack batch once-yes must be spent once all named pins land"
        );

        // Cross-machine replay on peer verifies both ACT_INSTALL acts and spent once-yes.
        lab.exchange(&mut peer);
        assert!(
            peer.folded
                .pins
                .get(&P1)
                .is_some_and(|s| s.contains(&p1.hash.0))
        );
        assert!(
            peer.folded
                .pins
                .get(&P2)
                .is_some_and(|s| s.contains(&p2.hash.0))
        );
        assert!(
            !peer
                .folded
                .pins
                .get(&P3)
                .is_some_and(|s| s.contains(&p3.hash.0))
        );
        assert!(
            peer.folded
                .once_yes
                .for_ask(&asked.ask)
                .and_then(|e| e.spent_by)
                .is_some(),
            "peer replay must also see the batch once-yes spent"
        );

        // Security: forged replay of P1 or forged install of unapproved P3 cannot reuse ApproveOnce.
        let once_id = lab
            .gate
            .folded
            .once_yes
            .for_ask(&asked.ask)
            .expect("counted once-yes")
            .act;
        let canon_p1_p2 = canonical_batch_upgrade_pins(&[p1.clone(), p2.clone()]);
        let canon_p1_p2_p3 = canonical_batch_upgrade_pins(&[p1.clone(), p2.clone(), p3.clone()]);
        for forged_payload in [
            encode_pack_install_payload(
                p1.clone(),
                Some(&PackBatchOnceWitness {
                    once_id,
                    pins: canon_p1_p2.clone(),
                    close: false,
                }),
            ),
            encode_pack_install_payload(
                p1.clone(),
                Some(&PackBatchOnceWitness {
                    once_id,
                    pins: canon_p1_p2.clone(),
                    close: true,
                }),
            ),
            encode_pack_install_payload(p1.clone(), None),
            encode_pack_install_payload(
                p3.clone(),
                Some(&PackBatchOnceWitness {
                    once_id,
                    pins: canon_p1_p2.clone(),
                    close: true,
                }),
            ),
            encode_pack_install_payload(
                p3.clone(),
                Some(&PackBatchOnceWitness {
                    once_id,
                    pins: canon_p1_p2_p3,
                    close: true,
                }),
            ),
            encode_pack_install_payload(p3.clone(), None),
        ] {
            let forged_act = lab.sign(&mina, core_pack::ACT_INSTALL, forged_payload, None);
            assert_eq!(
                lab.receive(forged_act),
                LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                "forged or replayed ACT_INSTALL must never reuse a spent batch ApproveOnce"
            );
        }
        let forged_close = lab.sign(
            &mina,
            core_pack::ACT_BATCH_ONCE_CLOSE,
            encode_pack_batch_once_close_payload(&PackBatchOnceClose {
                once_id,
                pins: canon_p1_p2,
            }),
            None,
        );
        assert_eq!(
            lab.receive(forged_close),
            LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
            "replaying batch close on spent once_id must fail"
        );

        // Security: a second call naming P3 (or unrelated pack.accept_upgrade) MUST hold again.
        let second_batch = batch_accept_req(&mut lab, vec![p3.clone()]);
        let _ = held(lab.tell(&mina, &second_batch));
        let second_ask = lab.asks(OWNER)[0].ask;
        lab.deny_ask(second_ask);
        lab.clock += 86_400_001;
        let single_accept = accept(&mut lab, &v2_packs[2]);
        let _ = held(lab.tell(&mina, &single_accept));
        let single_ask = lab.asks(OWNER)[0].ask;
        lab.deny_ask(single_ask);
        assert_eq!(read_u32(&mut lab, &mina, V3), None);

        // Reopen replay preserves both landed packs and spent once-yes.
        let mut lab = lab.reopen_with(v2_packs);
        assert_eq!(read_u32(&mut lab, &mina, V1), Some(2));
        assert_eq!(read_u32(&mut lab, &mina, V2), Some(2));
        assert_eq!(read_u32(&mut lab, &mina, V3), None);
        assert_eq!(lab.gate.changed_packs().len(), 1);
        assert_eq!(lab.gate.changed_packs()[0].pack, P3);
    }

    // --- 3. Finding 1 fix: widening & unlinked pins are NEVER authorized (before OR after tick) ---
    {
        let v1_packs = vec![
            named_pack("beacon", "beacon.ver", 1, &[]),
            named_pack("compass", "compass.ver", 1, &[]),
            named_pack("harbor", "harbor.ver", 1, &[]),
        ];
        let mut lab = Lab::with_packs(v1_packs);
        let mina = lab.let_in("Mina", &[V1, V2, V3]);
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

        let v2_packs = vec![
            named_pack("beacon", "beacon.ver", 2, &[]),
            named_pack("compass", "compass.ver", 2, &[powers::WORK]), // widening!
            named_pack("harbor", "harbor.ver", 2, &[]),
        ];
        let mut lab = lab.reopen_with(v2_packs.clone());
        let mut peer = lab.pair_in_full_with_packs(&v2_packs);
        lab.exchange(&mut peer);

        let p1 = v2_packs[0].0.pin();
        let p2 = v2_packs[1].0.pin();
        let p3 = v2_packs[2].0.pin();
        let unlinked = Pin {
            name: Name::new("phantom"),
            version: Version::new(1, 2, 0),
            hash: core_pack_api::ContentHash([0xCC; 32]),
        };

        let req = batch_accept_req(&mut lab, vec![p1.clone(), p2.clone(), unlinked.clone()]);
        let _held_id = held(lab.tell(&mina, &req)).0;
        let asked = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
        let once_id = lab
            .gate
            .folded
            .once_yes
            .for_ask(&asked.ask)
            .expect("once_yes recorded for eligible p1")
            .act;

        let witness_sets = [
            canonical_batch_upgrade_pins(&[p1.clone(), p2.clone(), unlinked.clone()]),
            canonical_batch_upgrade_pins(&[p1.clone(), p2.clone()]),
            canonical_batch_upgrade_pins(&[p1.clone(), unlinked.clone()]),
            canonical_batch_upgrade_pins(&[p1.clone()]),
            canonical_batch_upgrade_pins(&[p2.clone()]),
            canonical_batch_upgrade_pins(&[unlinked.clone()]),
        ];
        let assert_forged_rejected = |lab: &mut Lab,
                                      signer: &Device,
                                      target_pin: &Pin,
                                      when: &str| {
            for pins in &witness_sets {
                for close in [false, true] {
                    let payload = encode_pack_install_payload(
                        target_pin.clone(),
                        Some(&PackBatchOnceWitness {
                            once_id,
                            pins: pins.clone(),
                            close,
                        }),
                    );
                    let act = lab.sign(signer, core_pack::ACT_INSTALL, payload, None);
                    assert_eq!(
                        lab.receive(act),
                        LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                        "forged ACT_INSTALL({}) ({when}, close={close}, witness_len={}) must fail",
                        target_pin.name,
                        pins.len()
                    );
                }
            }
            let plain_act = lab.sign(
                signer,
                core_pack::ACT_INSTALL,
                encode_pack_install_payload(target_pin.clone(), None),
                None,
            );
            assert_eq!(
                lab.receive(plain_act),
                LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                "forged plain ACT_INSTALL({}) ({when}) must fail",
                target_pin.name
            );
        };

        // BEFORE tick(): forging widening p2 or arbitrary unlinked pin MUST fail with NOT_PROVED
        // and NEVER enter f.pins locally or on peer!
        assert_forged_rejected(&mut lab, &mina, &p2, "before tick");
        assert_forged_rejected(&mut lab, &mina, &unlinked, "before tick");
        lab.exchange(&mut peer);
        for forbidden in [&p2, &unlinked] {
            assert!(
                !lab.gate
                    .folded
                    .pins
                    .get(&forbidden.name)
                    .is_some_and(|s| s.contains(&forbidden.hash.0)),
                "{} must never enter local pins before tick",
                forbidden.name
            );
            assert!(
                !peer
                    .folded
                    .pins
                    .get(&forbidden.name)
                    .is_some_and(|s| s.contains(&forbidden.hash.0)),
                "{} must never enter peer pins before tick",
                forbidden.name
            );
        }

        // tick() lands p1 only, reports p2 as Widening and unlinked as NotInstalled, and spends once_id.
        let report = lab.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let (ans, acts) = batch_accepted(lab.tell(&mina, &req));
        assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (1, 2, 1));
        assert_eq!(ans.landed[0].pack, P1);
        assert!(
            ans.skipped.iter().any(|s| {
                s.pack == P2 && matches!(s.reason, UpgradeSkipReason::Widening { .. })
            })
        );
        assert!(ans.skipped.iter().any(|s| {
            s.pack == unlinked.name && matches!(s.reason, UpgradeSkipReason::NotInstalled)
        }));
        assert!(
            lab.gate
                .folded
                .once_yes
                .for_ask(&asked.ask)
                .and_then(|e| e.spent_by)
                .is_some(),
            "mixed batch once_id must be spent after landing eligible p1"
        );

        // AFTER tick(): forging p1, widening p2, unlinked, or p3 MUST fail with NOT_PROVED.
        for pin in [&p1, &p2, &unlinked, &p3] {
            assert_forged_rejected(&mut lab, &mina, pin, "after tick");
        }
        lab.exchange(&mut peer);
        assert!(
            peer.folded
                .once_yes
                .for_ask(&asked.ask)
                .and_then(|e| e.spent_by)
                .is_some(),
            "peer must see mixed batch once_id spent"
        );
        assert!(
            peer.folded
                .pins
                .get(&P1)
                .is_some_and(|s| s.contains(&p1.hash.0))
        );
        for forbidden in [&p2, &unlinked, &p3] {
            assert!(
                !lab.gate
                    .folded
                    .pins
                    .get(&forbidden.name)
                    .is_some_and(|s| s.contains(&forbidden.hash.0))
            );
            assert!(
                !peer
                    .folded
                    .pins
                    .get(&forbidden.name)
                    .is_some_and(|s| s.contains(&forbidden.hash.0))
            );
        }

        // Batch containing ONLY widening / unlinked pins MUST NOT offer or accept ApproveOnce!
        let only_bad = batch_accept_req(&mut lab, vec![p2.clone(), unlinked.clone()]);
        let bad_held = held(lab.tell(&mina, &only_bad)).0;
        let bad_asked = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        assert!(
            !bad_asked
                .choices
                .iter()
                .any(|c| c.choice == Reply::ApproveOnce),
            "ApproveOnce must NOT be offered when zero named pins are eligible"
        );
        let _ = refused(lab.answer(OWNER, bad_held, Reply::ApproveOnce));
        assert!(
            lab.gate.folded.once_yes.for_ask(&bad_asked.ask).is_none(),
            "all-ineligible batch must never produce a checkin.once_yes"
        );
        for forbidden in [&p2, &unlinked] {
            let act = lab.sign(
                &mina,
                core_pack::ACT_INSTALL,
                encode_pack_install_payload(forbidden.clone(), None),
                None,
            );
            assert_eq!(
                lab.receive(act),
                LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED)
            );
        }
        done(lab.choose(OWNER, &bad_asked, Reply::Deny));

        // Proposal path: all-ineligible refuses ApproveOnce, and mixed never authorizes widening p2.
        let agent = lab.let_in_agent("PropAgent", &[V1, V2, V3]);
        let mut proposal = grant_of(agent.holder(), &[opening_of(&ACCEPT_UPGRADE).1]);
        proposal.kind = GrantKind::Proposal {
            end: EndChoice::Never,
        };
        lab.owner(GIVE, &proposal);

        let prop_bad = batch_accept_req(&mut lab, vec![p2.clone(), unlinked.clone()]);
        let prop_bad_held = held(lab.tell(&agent, &prop_bad)).0;
        let _ = refused(lab.answer(OWNER, prop_bad_held, Reply::ApproveOnce));
        done(lab.answer(OWNER, prop_bad_held, Reply::Deny));

        let prop_mixed = batch_accept_req(&mut lab, vec![p3.clone(), p2.clone(), unlinked.clone()]);
        let prop_held = held(lab.tell(&agent, &prop_mixed)).0;
        done(lab.answer(OWNER, prop_held, Reply::ApproveOnce));
        let prop_once = lab
            .gate
            .folded
            .once_yes
            .for_held(&prop_held.0)
            .expect("proposal once_yes for eligible p3")
            .act;
        for forbidden in [&p2, &unlinked] {
            for pins in [
                canonical_batch_upgrade_pins(&[p3.clone(), p2.clone(), unlinked.clone()]),
                canonical_batch_upgrade_pins(&[p3.clone()]),
                canonical_batch_upgrade_pins(&[forbidden.clone()]),
            ] {
                let act = lab.sign(
                    &agent,
                    core_pack::ACT_INSTALL,
                    encode_pack_install_payload(
                        forbidden.clone(),
                        Some(&PackBatchOnceWitness {
                            once_id: prop_once,
                            pins,
                            close: true,
                        }),
                    ),
                    None,
                );
                assert_eq!(
                    lab.receive(act),
                    LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                    "proposal ApproveOnce must never authorize {}",
                    forbidden.name
                );
            }
        }
        let prop_report = lab.tick();
        assert!(prop_report.refused.is_empty(), "{:?}", prop_report.refused);
        let (prop_ans, prop_acts) = batch_accepted(lab.tell(&agent, &prop_mixed));
        assert_eq!(
            (prop_ans.landed.len(), prop_ans.skipped.len(), prop_acts),
            (1, 2, 1)
        );
        assert_eq!(prop_ans.landed[0].pack, P3);
        assert!(
            lab.gate
                .folded
                .once_yes
                .get(&prop_once)
                .and_then(|e| e.spent_by)
                .is_some()
        );
    }

    // --- 4. GrantKind::Proposal agent + Reply::ApproveOnce on multi-pack [P1, P2] ---
    {
        let v1_packs = vec![
            named_pack("beacon", "beacon.ver", 1, &[]),
            named_pack("compass", "compass.ver", 1, &[]),
        ];
        let mut lab = Lab::with_packs(v1_packs);
        let agent = lab.let_in_agent("Eve", &[V1, V2]);
        let mut proposal = grant_of(agent.holder(), &[opening_of(&ACCEPT_UPGRADE).1]);
        proposal.kind = GrantKind::Proposal {
            end: EndChoice::Never,
        };
        lab.owner(GIVE, &proposal);
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

        let v2_packs = vec![
            named_pack("beacon", "beacon.ver", 2, &[]),
            named_pack("compass", "compass.ver", 2, &[]),
        ];
        let mut lab = lab.reopen_with(v2_packs.clone());
        let p1 = v2_packs[0].0.pin();
        let p2 = v2_packs[1].0.pin();

        let req = batch_accept_req(&mut lab, vec![p1, p2]);
        let held_id = held(lab.tell(&agent, &req)).0;
        done(lab.answer(OWNER, held_id, Reply::ApproveOnce));
        let report = lab.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let (ans, acts) = batch_accepted(lab.tell(&agent, &req));
        assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (2, 0, 2));
        assert_eq!(read_u32(&mut lab, &agent, V1), Some(2));
        assert_eq!(read_u32(&mut lab, &agent, V2), Some(2));

        let mut lab = lab.reopen_with(v2_packs);
        assert!(lab.gate.changed_packs().is_empty());
        assert_eq!(read_u32(&mut lab, &agent, V1), Some(2));
        assert_eq!(read_u32(&mut lab, &agent, V2), Some(2));
    }
}

/// Defect 2 proof: mutually incompatible non-widening upgrades in one batch (`B_v2` adds ordinary
/// verb `b.v2`; `A_v2` keeps a previously waiting blocking hook on `b.v2` and drops `b.v2` from
/// `grant_asked.powers`) MUST land `B_v2`, skip `A_v2` with `UpgradeSkipReason::CheckFailed`
/// citing the blocking hook check failure, and leave `rebuild_tables` and the persisted catalogue
/// valid including after reopen.
#[test]
fn batch_accept_rejects_mutually_incompatible_non_widening_upgrades_keeping_catalogue_valid() {
    use core_pack_api::{HookAt, HookDecl, OutcomeKind, VerbPattern, VerbSelector};

    const PACK_A: Name = Name::new("hookguard");
    const PACK_B: Name = Name::new("targetb");
    const A_VER: Name = Name::new("hookguard.ver");
    const B_V1: Name = Name::new("targetb.v1");
    const B_V2: Name = Name::new("targetb.v2");

    let blocking_hook = HookDecl {
        name: Name::new("hookguard.watch_b"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Under(PACK_B)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Skip],
    };
    let before_b_v2 = core_pack::hooks::run_before(&B_V2);

    let mut d_a1 = declared(PACK_A, &[A_VER]);
    d_a1.version = Version::new(1, 1, 0);
    d_a1.hooks.push(blocking_hook);
    d_a1.grant_asked.powers.insert(B_V1);
    d_a1.grant_asked.powers.insert(before_b_v2.clone());
    let a_v1 = pack_of(d_a1.clone(), |_| Ok(says(&1u32)));

    let mut d_b1 = declared(PACK_B, &[B_V1]);
    d_b1.version = Version::new(1, 1, 0);
    let b_v1 = pack_of(d_b1.clone(), |_| Ok(says(&1u32)));

    let mut d_a2 = d_a1;
    d_a2.version = Version::new(1, 2, 0);
    d_a2.grant_asked.powers.remove(&before_b_v2);
    let a_v2 = pack_of(d_a2, |_| Ok(says(&2u32)));

    let mut d_b2 = declared(PACK_B, &[B_V1, B_V2]);
    d_b2.version = Version::new(1, 2, 0);
    let b_v2 = pack_of(d_b2, |_| Ok(says(&2u32)));

    assert!(core_pack::can_auto_land(&a_v1.0, &a_v2.0));
    assert!(core_pack::can_auto_land(&b_v1.0, &b_v2.0));

    let mut lab = Lab::with_packs(vec![b_v1, a_v1.clone()]);
    let mina = lab.let_in("Mina", &[A_VER, B_V1, B_V2]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

    let mut lab = lab.reopen_with(vec![b_v2.clone(), a_v2.clone()]);
    let req = batch_accept_req(&mut lab, vec![b_v2.0.pin(), a_v2.0.pin()]);
    let (ans, acts) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!(acts, 1, "only B_v2 may commit an install act");
    assert_eq!(ans.landed.len(), 1);
    assert_eq!(ans.landed[0].pack, PACK_B);
    assert_eq!(ans.skipped.len(), 1);
    assert_eq!(ans.skipped[0].pack, PACK_A);
    assert_eq!(ans.skipped[0].reason, UpgradeSkipReason::CheckFailed);
    assert!(
        ans.skipped[0].why.contains("targetb.v2") || ans.skipped[0].why.contains("hook"),
        "expected CheckFailed citing blocking hook / targetb.v2, got: {}",
        ans.skipped[0].why
    );

    // Persisted catalogue & tables stay completely valid including across reopen.
    let (_, b_row) = read_row(&lab.gate.store.snapshot(), &PACK_B)
        .unwrap()
        .unwrap();
    let (_, a_row) = read_row(&lab.gate.store.snapshot(), &PACK_A)
        .unwrap()
        .unwrap();
    assert_eq!(b_row.pin_in_force(), Some(b_v2.0.pin()));
    assert_eq!(a_row.pin_in_force(), Some(a_v1.0.pin()));
    assert_eq!(read_u32(&mut lab, &mina, B_V2), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, A_VER), None);

    let mut lab = lab.reopen_with(vec![b_v2.clone(), a_v2.clone()]);
    assert_eq!(read_u32(&mut lab, &mina, B_V2), Some(2));
    let waiting = lab.gate.changed_packs();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].pack, PACK_A);
}

/// Defect 3 proof: `pack.list_catalogue` (`WaitingCompiledUpgrade`) and `Gate::changed_packs()`
/// both honour `proved_catalogue` on a rooted vault — reporting `can_auto_land == false` and
/// non-empty `asks` against the Owner-proved base `v1` when `v3` is non-widening over auto-landed
/// `v2` but widens over `v1`, and failing closed (`can_auto_land == false`) when `proved_catalogue`
/// is unreadable/corrupt.
#[test]
fn list_catalogue_and_changed_packs_honour_proved_catalogue() {
    use core_pack_api::Callers;
    use core_rows::store::{Batch, Draft, Expected};

    const GUARD: Name = Name::new("guard");
    const KEEP: Name = Name::new("guard.keep");
    const SENSITIVE: Name = Name::new("guard.sensitive");

    let mut d1 = declared(GUARD, &[KEEP, SENSITIVE]);
    d1.version = Version::new(1, 1, 0);
    d1.verbs
        .iter_mut()
        .find(|v| v.name == SENSITIVE)
        .unwrap()
        .callers = Callers::CoreOnly;
    d1.direct_only.push(SENSITIVE);
    let v1 = pack_of(d1, |_| Ok(says(&1u32)));

    let mut d2 = declared(GUARD, &[KEEP]);
    d2.version = Version::new(1, 2, 0);
    let v2 = pack_of(d2, |_| Ok(says(&2u32)));

    let mut d3 = declared(GUARD, &[KEEP, SENSITIVE]);
    d3.version = Version::new(1, 3, 0);
    // `guard.sensitive` widens both `callers` (CoreOnly -> HoldersOfPower) and `direct_only` vs v1,
    // while looking non-widening against v2 alone!
    let v3 = pack_of(d3, |_| Ok(says(&3u32)));

    assert!(core_pack::can_auto_land(&v1.0, &v2.0));
    assert!(core_pack::can_auto_land(&v2.0, &v3.0));
    assert!(!core_pack::can_auto_land(&v1.0, &v3.0));

    // 1. Rooted vault auto-lands v1 -> v2 (saving v1 in proved_catalogue), turns on setting, opens v3.
    let lab = Lab::with_packs(vec![v1]);
    let mut lab = lab.reopen_with(vec![v2]);
    assert!(lab.gate.changed_packs().is_empty());
    assert!(read_proved_catalogue_row(&lab, &GUARD).is_some());

    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mut lab = lab.reopen_with(vec![v3.clone()]);

    // Gate::changed_packs() reports can_auto_land == false and non-empty asks against v1.
    let changed = lab.gate.changed_packs();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].pack, GUARD);
    assert!(
        !changed[0].can_auto_land,
        "Gate::changed_packs() must report can_auto_land == false against proved_catalogue v1"
    );
    assert!(
        !changed[0].asks.is_empty() && changed[0].asks.callers.contains(&SENSITIVE),
        "Gate::changed_packs() asks must include widening against v1, got: {:?}",
        changed[0].asks
    );

    // pack.list_catalogue reports can_auto_land == false and non-empty asks matching v1 widening.
    let listing: CatalogueListing = lab.read(OWNER, LIST_CATALOGUE, &Nothing);
    let guard_entry = listing
        .packs
        .iter()
        .find(|e| e.name == GUARD)
        .expect("guard in catalogue");
    let waiting = guard_entry
        .waiting_compiled_upgrade
        .as_ref()
        .expect("waiting compiled upgrade");
    assert_eq!(waiting.pin, v3.0.pin());
    assert!(
        !waiting.can_auto_land,
        "pack.list_catalogue must report can_auto_land == false against proved_catalogue v1"
    );
    assert!(
        !waiting.asks.is_empty()
            && waiting.asks.widening.callers.contains(&SENSITIVE)
            && !waiting.asks.surface_widened.is_empty(),
        "pack.list_catalogue asks must include widening against v1, got: {:?}",
        waiting.asks
    );

    // Matches pack.accept_non_widening_upgrades skipping v3 as Widening.
    let req = batch_accept_req(&mut lab, vec![v3.0.pin()]);
    let (ans, acts) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!((ans.landed.len(), acts), (0, 0));
    assert!(matches!(
        ans.skipped[0].reason,
        UpgradeSkipReason::Widening { .. }
    ));

    // 2. Corrupt/unreadable proved_catalogue entry fails closed (can_auto_land == false) in BOTH.
    let lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mut lab = lab.reopen_with(vec![lantern(2, &[])]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let v3_clean = lantern(3, &[]);
    let mut lab = lab.reopen_with(vec![v3_clean.clone()]);
    assert!(lab.gate.changed_packs()[0].can_auto_land);

    let key = proved_catalogue_key(&LANTERN);
    let existing = lab.rows().get(&key).expect("proved_catalogue row exists");
    let corrupt_batch = Batch::new()
        .expect(key.clone(), Expected::Version(existing.version()))
        .put(Draft::new(
            key,
            existing.kind.clone(),
            existing.place,
            vec![0xDE, 0xAD, 0xBE, 0xEF],
        ));
    lab.plant(corrupt_batch);

    assert!(
        !lab.gate.changed_packs()[0].can_auto_land,
        "corrupt proved_catalogue must fail closed in Gate::changed_packs()"
    );
    let corrupt_waiting = lantern_entry(&mut lab, OWNER)
        .waiting_compiled_upgrade
        .expect("waiting compiled upgrade");
    assert!(
        !corrupt_waiting.can_auto_land,
        "corrupt proved_catalogue must fail closed in pack.list_catalogue"
    );
    let req = batch_accept_req(&mut lab, vec![v3_clean.0.pin()]);
    let (ans, _) = batch_accepted(lab.tell(OWNER, &req));
    assert_eq!(ans.landed.len(), 0);
    assert_eq!(ans.skipped[0].reason, UpgradeSkipReason::RowUnreadable);
}

/// Finding 2 proof (partial batch): Call 1 requests `[P1, P2]` with `ApproveOnce` (`once_id_1`),
/// lands `P1`, and skips `P2` (`BodyNotHere` after approval). `once_id_1` MUST be permanently
/// spent locally and on peer replay; Call 2 later requests `[P1, P2]` with `once_id_2`, skips
/// already-installed `P1`, and lands `P2`; BOTH `once_id_1` and `once_id_2` are spent locally and
/// on peer replay, and forging/replaying `ACT_INSTALL(P1)` or `ACT_INSTALL(P2)` under EITHER
/// `once_id_1` or `once_id_2` fails with `NOT_PROVED`.
#[test]
fn batch_accept_approve_once_partial_batch_spends_and_blocks_second_approve_once_collision() {
    use core_gate_read::opening::{
        PackBatchOnceClose, PackBatchOnceWitness, canonical_batch_upgrade_pins,
        encode_pack_batch_once_close_payload, encode_pack_install_payload,
    };
    use core_vault::log::Verdict as LogVerdict;

    const P1: Name = Name::new("beacon");
    const P2: Name = Name::new("compass");
    const V1: Name = Name::new("beacon.ver");
    const V2: Name = Name::new("compass.ver");

    let v1_packs = vec![
        named_pack("beacon", "beacon.ver", 1, &[]),
        named_pack("compass", "compass.ver", 1, &[]),
    ];
    let mut lab = Lab::with_packs(v1_packs);
    let mina = lab.let_in("Mina", &[V1, V2]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

    let v2_packs = vec![
        named_pack("beacon", "beacon.ver", 2, &[]),
        named_pack("compass", "compass.ver", 2, &[]),
    ];
    let mut lab = lab.reopen_with(v2_packs.clone());
    let mut peer = lab.pair_in_full_with_packs(&v2_packs);
    lab.exchange(&mut peer);

    let p1 = v2_packs[0].0.pin();
    let p2 = v2_packs[1].0.pin();
    let canon_both = canonical_batch_upgrade_pins(&[p1.clone(), p2.clone()]);
    let canon_p1 = canonical_batch_upgrade_pins(&[p1.clone()]);
    let canon_p2 = canonical_batch_upgrade_pins(&[p2.clone()]);

    // Call 1: both P1 and P2 are eligible at ApproveOnce time (`once_id_1`).
    let req1 = batch_accept_req(&mut lab, vec![p1.clone(), p2.clone()]);
    let _held1 = held(lab.tell(&mina, &req1)).0;
    let asked1 = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
    done(lab.choose(OWNER, &asked1, Reply::ApproveOnce));
    let once_id_1 = lab
        .gate
        .folded
        .once_yes
        .for_ask(&asked1.ask)
        .expect("once_id_1 recorded")
        .act;

    // Before tick(), P2's body disappears (`BodyNotHere`).
    let mut lab = lab.reopen_without_bodies(v2_packs.clone(), &[P2]);
    let report1 = lab.tick();
    assert!(report1.refused.is_empty(), "{:?}", report1.refused);
    let (ans1, acts1) = batch_accepted(lab.tell(&mina, &req1));
    assert_eq!((ans1.landed.len(), ans1.skipped.len(), acts1), (1, 1, 1));
    assert_eq!(ans1.landed[0].pack, P1);
    assert_eq!(ans1.skipped[0].pack, P2);
    assert_eq!(ans1.skipped[0].reason, UpgradeSkipReason::BodyNotHere);

    // once_id_1 MUST already be permanently spent locally AND on peer replay.
    assert!(
        lab.gate
            .folded
            .once_yes
            .get(&once_id_1)
            .and_then(|e| e.spent_by)
            .is_some(),
        "partial batch must permanently spend once_id_1 locally"
    );
    lab.exchange(&mut peer);
    assert!(
        peer.folded
            .once_yes
            .get(&once_id_1)
            .and_then(|e| e.spent_by)
            .is_some(),
        "partial batch must permanently spend once_id_1 on peer replay"
    );
    assert!(
        peer.folded
            .pins
            .get(&P1)
            .is_some_and(|s| s.contains(&p1.hash.0))
    );
    assert!(
        !peer
            .folded
            .pins
            .get(&P2)
            .is_some_and(|s| s.contains(&p2.hash.0))
    );

    let assert_all_forgeries_fail = |lab: &mut Lab,
                                     once_ids: &[core_base::fingerprint::Id],
                                     label: &str| {
        for target in [&p1, &p2] {
            for &oid in once_ids {
                for pins in [&canon_both, &canon_p1, &canon_p2] {
                    for close in [false, true] {
                        let act = lab.sign(
                            &mina,
                            core_pack::ACT_INSTALL,
                            encode_pack_install_payload(
                                target.clone(),
                                Some(&PackBatchOnceWitness {
                                    once_id: oid,
                                    pins: pins.clone(),
                                    close,
                                }),
                            ),
                            None,
                        );
                        assert_eq!(
                            lab.receive(act),
                            LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                            "{label}: forged ACT_INSTALL({}) under {:?} (close={close}) must fail",
                            target.name,
                            oid
                        );
                    }
                }
            }
            let plain = lab.sign(
                &mina,
                core_pack::ACT_INSTALL,
                encode_pack_install_payload(target.clone(), None),
                None,
            );
            assert_eq!(
                lab.receive(plain),
                LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                "{label}: plain forged ACT_INSTALL({}) must fail",
                target.name
            );
        }
        for &oid in once_ids {
            for pins in [&canon_both, &canon_p1, &canon_p2] {
                let close_act = lab.sign(
                    &mina,
                    core_pack::ACT_BATCH_ONCE_CLOSE,
                    encode_pack_batch_once_close_payload(&PackBatchOnceClose {
                        once_id: oid,
                        pins: pins.clone(),
                    }),
                    None,
                );
                assert_eq!(
                    lab.receive(close_act),
                    LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                    "{label}: replayed ACT_BATCH_ONCE_CLOSE under {:?} must fail",
                    oid
                );
            }
        }
    };

    assert_all_forgeries_fail(&mut lab, &[once_id_1], "after Call 1 partial batch");

    // Call 2: reopen with P2's body present, request [P1, P2] again with second ApproveOnce (`once_id_2`).
    let mut lab = lab.reopen_with(v2_packs);
    let req2 = batch_accept_req(&mut lab, vec![p1.clone(), p2.clone()]);
    let _held2 = held(lab.tell(&mina, &req2)).0;
    let asked2 = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
    done(lab.choose(OWNER, &asked2, Reply::ApproveOnce));
    let once_id_2 = lab
        .gate
        .folded
        .once_yes
        .for_ask(&asked2.ask)
        .expect("once_id_2 recorded")
        .act;
    assert_ne!(once_id_1, once_id_2);

    // Before Call 2 tick(): P1 is NotWaiting so once_id_2 must NOT authorize P1!
    for &oid in &[once_id_1, once_id_2] {
        for pins in [&canon_both, &canon_p1, &canon_p2] {
            for close in [false, true] {
                let forged_p1 = lab.sign(
                    &mina,
                    core_pack::ACT_INSTALL,
                    encode_pack_install_payload(
                        p1.clone(),
                        Some(&PackBatchOnceWitness {
                            once_id: oid,
                            pins: pins.clone(),
                            close,
                        }),
                    ),
                    None,
                );
                assert_eq!(
                    lab.receive(forged_p1),
                    LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED),
                    "before Call 2 tick: forged ACT_INSTALL(P1) under {:?} must fail",
                    oid
                );
            }
        }
    }

    let report2 = lab.tick();
    assert!(report2.refused.is_empty(), "{:?}", report2.refused);
    let (ans2, acts2) = batch_accepted(lab.tell(&mina, &req2));
    assert_eq!((ans2.landed.len(), ans2.skipped.len(), acts2), (1, 1, 1));
    assert_eq!(ans2.landed[0].pack, P2);
    assert_eq!(ans2.skipped[0].pack, P1);
    assert_eq!(ans2.skipped[0].reason, UpgradeSkipReason::NotWaiting);
    assert_eq!(read_u32(&mut lab, &mina, V1), Some(2));
    assert_eq!(read_u32(&mut lab, &mina, V2), Some(2));

    // BOTH once_id_1 and once_id_2 MUST be spent locally and on peer replay.
    lab.exchange(&mut peer);
    for &oid in &[once_id_1, once_id_2] {
        assert!(
            lab.gate
                .folded
                .once_yes
                .get(&oid)
                .and_then(|e| e.spent_by)
                .is_some(),
            "local fold must see {:?} spent after Call 2",
            oid
        );
        assert!(
            peer.folded
                .once_yes
                .get(&oid)
                .and_then(|e| e.spent_by)
                .is_some(),
            "peer fold must see {:?} spent after Call 2",
            oid
        );
    }

    // Replaying or forging P1 or P2 under EITHER once_id_1 or once_id_2 fails locally & on peer!
    assert_all_forgeries_fail(&mut lab, &[once_id_1, once_id_2], "after Call 2");
    lab.exchange(&mut peer);
    for &oid in &[once_id_1, once_id_2] {
        assert!(
            peer.folded
                .once_yes
                .get(&oid)
                .and_then(|e| e.spent_by)
                .is_some()
        );
    }
}

/// Finding 2 proof (zero-landed single-pack batch): Call 1 requests `[P1]` with `ApproveOnce`
/// (`once_id_1`), then skips `P1` at execution (0 packs landed via `BodyNotHere`, and separately
/// `NotWaiting`). `once_id_1` MUST be permanently spent via `ACT_BATCH_ONCE_CLOSE` (never left
/// open for forgery or collision with a later Call 2 `once_id_2`), both locally and on peer replay.
#[test]
fn batch_accept_approve_once_zero_landed_single_pack_spends_and_blocks_replay() {
    use core_gate_read::opening::{
        PackBatchOnceClose, PackBatchOnceWitness, canonical_batch_upgrade_pins,
        encode_pack_batch_once_close_payload, encode_pack_install_payload,
    };
    use core_vault::log::Verdict as LogVerdict;

    // --- A. BodyNotHere causes 0 landed in Call 1, then Call 2 lands P1 under once_id_2 ---
    {
        let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
        let mina = lab.let_in("Mina", &[LIT]);
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

        let v2 = lantern(2, &[]);
        let mut lab = lab.reopen_with(vec![v2.clone()]);
        let mut peer = lab.pair_in_full_with_packs(std::slice::from_ref(&v2));
        lab.exchange(&mut peer);
        let p1 = v2.0.pin();
        let canon = canonical_batch_upgrade_pins(std::slice::from_ref(&p1));

        // Call 1 approved while P1 is eligible.
        let req1 = batch_accept_req(&mut lab, vec![p1.clone()]);
        let _held1 = held(lab.tell(&mina, &req1)).0;
        let asked1 = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        done(lab.choose(OWNER, &asked1, Reply::ApproveOnce));
        let once_id_1 = lab
            .gate
            .folded
            .once_yes
            .for_ask(&asked1.ask)
            .expect("once_id_1 recorded")
            .act;

        // Before tick(), LANTERN's body is absent (`BodyNotHere` -> 0 packs landed).
        let mut lab = lab.reopen_without_bodies(vec![v2.clone()], &[LANTERN]);
        let report1 = lab.tick();
        assert!(report1.refused.is_empty(), "{:?}", report1.refused);
        let (ans1, acts1) = batch_accepted(lab.tell(&mina, &req1));
        assert_eq!((ans1.landed.len(), ans1.skipped.len(), acts1), (0, 1, 1));
        assert_eq!(ans1.skipped[0].pack, LANTERN);
        assert_eq!(ans1.skipped[0].reason, UpgradeSkipReason::BodyNotHere);

        // once_id_1 MUST be spent locally and on peer, with P1 NOT inserted into f.pins!
        lab.exchange(&mut peer);
        assert!(
            lab.gate
                .folded
                .once_yes
                .get(&once_id_1)
                .and_then(|e| e.spent_by)
                .is_some(),
            "zero-landed Call 1 must permanently spend once_id_1 locally"
        );
        assert!(
            peer.folded
                .once_yes
                .get(&once_id_1)
                .and_then(|e| e.spent_by)
                .is_some(),
            "zero-landed Call 1 must permanently spend once_id_1 on peer"
        );
        assert!(
            !lab.gate
                .folded
                .pins
                .get(&LANTERN)
                .is_some_and(|s| s.contains(&p1.hash.0))
        );
        assert!(
            !peer
                .folded
                .pins
                .get(&LANTERN)
                .is_some_and(|s| s.contains(&p1.hash.0))
        );

        // Forging ACT_INSTALL(P1) or replaying close under once_id_1 MUST fail.
        for close in [false, true] {
            let act = lab.sign(
                &mina,
                core_pack::ACT_INSTALL,
                encode_pack_install_payload(
                    p1.clone(),
                    Some(&PackBatchOnceWitness {
                        once_id: once_id_1,
                        pins: canon.clone(),
                        close,
                    }),
                ),
                None,
            );
            assert_eq!(
                lab.receive(act),
                LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED)
            );
        }
        let close_replay = lab.sign(
            &mina,
            core_pack::ACT_BATCH_ONCE_CLOSE,
            encode_pack_batch_once_close_payload(&PackBatchOnceClose {
                once_id: once_id_1,
                pins: canon.clone(),
            }),
            None,
        );
        assert_eq!(
            lab.receive(close_replay),
            LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED)
        );

        // Call 2: reopen WITH body, approve with once_id_2, land P1.
        let mut lab = lab.reopen_with(vec![v2]);
        let req2 = batch_accept_req(&mut lab, vec![p1.clone()]);
        let _held2 = held(lab.tell(&mina, &req2)).0;
        let asked2 = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        done(lab.choose(OWNER, &asked2, Reply::ApproveOnce));
        let once_id_2 = lab
            .gate
            .folded
            .once_yes
            .for_ask(&asked2.ask)
            .expect("once_id_2 recorded")
            .act;
        assert_ne!(once_id_1, once_id_2);

        let report2 = lab.tick();
        assert!(report2.refused.is_empty(), "{:?}", report2.refused);
        let (ans2, acts2) = batch_accepted(lab.tell(&mina, &req2));
        assert_eq!((ans2.landed.len(), ans2.skipped.len(), acts2), (1, 0, 1));
        assert_eq!(lit(&mut lab, &mina), Some(2));

        // Both once_id_1 and once_id_2 are SPENT locally and on peer, and no replay counts.
        lab.exchange(&mut peer);
        for &oid in &[once_id_1, once_id_2] {
            assert!(
                lab.gate
                    .folded
                    .once_yes
                    .get(&oid)
                    .and_then(|e| e.spent_by)
                    .is_some()
            );
            assert!(
                peer.folded
                    .once_yes
                    .get(&oid)
                    .and_then(|e| e.spent_by)
                    .is_some()
            );
            for close in [false, true] {
                let replay = lab.sign(
                    &mina,
                    core_pack::ACT_INSTALL,
                    encode_pack_install_payload(
                        p1.clone(),
                        Some(&PackBatchOnceWitness {
                            once_id: oid,
                            pins: canon.clone(),
                            close,
                        }),
                    ),
                    None,
                );
                assert_eq!(
                    lab.receive(replay),
                    LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED)
                );
            }
        }
        let plain_replay = lab.sign(
            &mina,
            core_pack::ACT_INSTALL,
            encode_pack_install_payload(p1.clone(), None),
            None,
        );
        assert_eq!(
            lab.receive(plain_replay),
            LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED)
        );
        lab.exchange(&mut peer);
        assert!(
            peer.folded
                .pins
                .get(&LANTERN)
                .is_some_and(|s| s.contains(&p1.hash.0))
        );
    }

    // --- B. NotWaiting after ApproveOnce (Owner landed P1 before tick) still spends once_id ---
    {
        let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
        let mina = lab.let_in("Mina", &[LIT]);
        lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));

        let v2 = lantern(2, &[]);
        let mut lab = lab.reopen_with(vec![v2.clone()]);
        let mut peer = lab.pair_in_full_with_packs(std::slice::from_ref(&v2));
        lab.exchange(&mut peer);
        let p1 = v2.0.pin();
        let canon = canonical_batch_upgrade_pins(std::slice::from_ref(&p1));

        let req = batch_accept_req(&mut lab, vec![p1.clone()]);
        let _held1 = held(lab.tell(&mina, &req)).0;
        let asked = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
        done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
        let once_id = lab
            .gate
            .folded
            .once_yes
            .for_ask(&asked.ask)
            .expect("once_id recorded")
            .act;

        // Owner lands P1 directly before tick(), so Mina's approved batch hits NotWaiting (0 landed).
        let owner_req = batch_accept_req(&mut lab, vec![p1.clone()]);
        let (owner_ans, _) = batch_accepted(lab.tell(OWNER, &owner_req));
        assert_eq!(owner_ans.landed.len(), 1);

        let report = lab.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let (ans, acts) = batch_accepted(lab.tell(&mina, &req));
        assert_eq!((ans.landed.len(), ans.skipped.len(), acts), (0, 1, 1));
        assert_eq!(ans.skipped[0].reason, UpgradeSkipReason::NotWaiting);

        lab.exchange(&mut peer);
        assert!(
            lab.gate
                .folded
                .once_yes
                .get(&once_id)
                .and_then(|e| e.spent_by)
                .is_some(),
            "NotWaiting zero-landed batch must permanently spend once_id locally"
        );
        assert!(
            peer.folded
                .once_yes
                .get(&once_id)
                .and_then(|e| e.spent_by)
                .is_some(),
            "NotWaiting zero-landed batch must permanently spend once_id on peer"
        );
        let replay = lab.sign(
            &mina,
            core_pack::ACT_INSTALL,
            encode_pack_install_payload(
                p1,
                Some(&PackBatchOnceWitness {
                    once_id,
                    pins: canon,
                    close: true,
                }),
            ),
            None,
        );
        assert_eq!(
            lab.receive(replay),
            LogVerdict::CountsForNothing(core_pack::words::NOT_PROVED)
        );
    }
}

const RULES: Name = Name::new("rules");
const RULES_V: Name = Name::new("rules.ver");

/// A pack that ships one text kept for the Owners (`rules.txt`), its words `body`.
fn rules_pack(minor: u32, body: &'static [u8]) -> Pack {
    let mut d = declared(RULES, &[RULES_V]);
    d.version = Version::new(1, minor, 0);
    d.grant_asked.powers.insert(powers::READ);
    let (text_kind, text_def) = shipped_texts(Name::new("rules.text"), &[]);
    d.kinds.push(text_kind);
    d.definitions
        .push(text_def.for_owners(Name::new("rules.policy.words"), "rules.txt"));
    d.files.push(FileDecl::of("rules.txt", body));
    pack_of(d, move |_| Ok(says(&minor)))
}

/// The pin of `pack` in force in the vault.
fn pin_in_force(lab: &Lab, pack: &Name) -> Option<Pin> {
    read_row(&lab.gate.store.snapshot(), pack)
        .ok()
        .flatten()
        .and_then(|(_, row)| row.pin_in_force())
}

/// The owner's ruling of 30 Dec 2026 ("everything owner only is owner grant, and I can give you the grant"): a person
/// or an agent who is NOT an Owner and who was given `pack.power.accept_upgrade` takes a changed declaration through
/// `pack.accept_upgrade` in one act, also where the change touches a text the pack keeps for the Owners (before, the
/// body asked "is the caller an Owner" a second time and refused `pack.text_owner_only`). Without the Grant the same
/// call waits for the power, as before.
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
        assert_eq!(
            lab.gate.changed_packs().len(),
            1,
            "agent {as_agent}: v2 waits"
        );
        assert_eq!(read_u32(&mut lab, &holder, RULES_V), None);

        // Without the Grant power the call waits for it (an ask to the Owners), and nothing moves.
        let before = pin_in_force(&lab, &RULES);
        let req = accept(&mut lab, &v2);
        let _ = held(lab.tell(&holder, &req));
        assert_eq!(pin_in_force(&lab, &RULES), before, "agent {as_agent}");

        // With the Grant power an Owner gave, the holder takes it, Owner-kept text and all.
        lab.open_to(&holder, &ACCEPT_UPGRADE);
        let req = accept(&mut lab, &v2);
        let (answer, acts) = accepted(lab.tell(&holder, &req));
        assert_eq!((answer.waits.len(), acts), (0, 1), "agent {as_agent}");
        assert_eq!(
            pin_in_force(&lab, &RULES),
            Some(v2.0.pin()),
            "agent {as_agent}"
        );
        assert_eq!(
            read_u32(&mut lab, &holder, RULES_V),
            Some(2),
            "agent {as_agent}"
        );
        assert!(lab.gate.changed_packs().is_empty(), "agent {as_agent}");
    }
}

/// A call of `pack.accept_upgrade` that another body makes is refused `pack.upgrade_waits`, by the Owner too, and the
/// refusal names the Grant power that takes the declaration (`pack.power.accept_upgrade`, which an Owner may give),
/// never "only the Owner".
#[test]
fn the_refusal_of_a_nested_accept_names_the_grant_power_not_the_owner_alone() {
    let mut lab = Lab::with_packs(vec![lantern(1, &[]), probe()]);
    let mina = lab.let_in("Mina", &[LIT, RELAY]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let v2 = lantern(2, &[]);
    let mut lab = lab.reopen_with(vec![v2.clone(), probe()]);
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    lab.give(
        pack_holder(&PROBE),
        &[ACCEPT_UPGRADE, opening_of(&ACCEPT_UPGRADE).1],
    );
    let frame = ActInput {
        args: v2.0.encode(),
        ..ActInput::default()
    }
    .encode();
    let nested: Inner = lab.read(&mina, RELAY, &(ACCEPT_UPGRADE.as_str().to_string(), frame));
    assert_eq!(nested, Inner::Refused(UPGRADE_WAITS));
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

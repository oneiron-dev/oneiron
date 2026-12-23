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
use core_pack::words::{DECLARATION_UNREADABLE, UPGRADE_WAITS, VERSION_NOT_NEWER};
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

    // closed: the old version stands, and nobody is asked; what is no declaration is refused as that
    let before = lab.footprint();
    let second = accept(&mut lab, &lantern(2, &[]));
    assert_eq!(refused(lab.tell(&mina, &second)).word, UPGRADE_WAITS);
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
    assert_eq!(refused(lab.tell(&mina, &closed)).word, UPGRADE_WAITS);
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
            assert_eq!(refused(answer).word, UPGRADE_WAITS);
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

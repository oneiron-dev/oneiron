//! Project-scoped `setting.set` Grants in Setting's fold and Gate (Design 23 Dec 2026 17:26, Rule 1b):
//! - Case (i): normal `Sync::Vault` key set and clear at `SettingPlace::Project(A)` count in full
//!   on both the signing machine and a synced second machine (and survive refold).
//! - Case (ii): `SettingPlace::Project(B)` and `SettingPlace::Vault` stay refused at the Gate and
//!   fold as `Proposal` with no effect when signed directly; proposal-only Grants stay uncounted.
//! - Case (iii): `SetBy::Risky` keys (declared or dynamically moved to `Risky`) stay untouched.
//! - Case (iv): Grant revocation timing — acts after revocation do not count; acts made while the
//!   Grant stood stay counted after later revocation and across sync/refold.
//! - Case (v): read scoping — values at Project A take effect only at Project A, never at Project B
//!   or Vault.
//! - Multi-write negative: a multi-write act touching Project A + Project B, Project A + Vault, or
//!   Project A + Risky key never counts as full for any write.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_decls::grant::{EndChoice, GrantKind, Reach, roles};
use core_decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, Slot, SlotRevision, SlotStanding, SlotValue, Value,
    ValueInForce,
};
use core_gate::Gate;
use core_gate::core_body::part_a::setting::{self, Change};
use core_gate::core_body::part_a::words::OUTSIDE_THE_PLACE;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::open::vault_place;
use core_grant::fold::Give;
use core_rows::scope::Place;
use core_setting::{
    ACT_BATCH, ACT_SET, MarkMove, SettingActPayload, SettingPlace, SlotId, SlotWrite, Source,
};
use core_vault::Verdict;
use laboratory::*;

const PACK: Name = Name::new("projset");
const READ_PING: Name = Name::new("projset.ping");
const NORMAL_KEY: Name = Name::new("projset.choice");
const RISKY_KEY: Name = Name::new("projset.guard");

fn projset_pack() -> Pack {
    let mut d = declared(PACK, &[READ_PING]);
    d.keys.push(
        KeyDecl::new(
            NORMAL_KEY,
            Value::Text("default".into()),
            Value::Text("default".into()),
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

fn read_in_force(lab: &mut Lab, place: Place, key: Name) -> ValueInForce {
    decode(&done(lab.call_at(OWNER, setting::READ, &key, place)).0)
}

fn read_in_force_on(lab: &mut Lab, peer: &mut Gate, place: Place, key: Name) -> ValueInForce {
    decode(&done(lab.call_on_peer_at(peer, OWNER, setting::READ, &key, place)).0)
}

fn slot_rev(gate: &Gate, key: Name, place: SettingPlace) -> SlotRevision {
    gate.folded
        .setting
        .slot_revision(&SlotId { key, place }, &gate.tables.keys)
        .expect("slot revision")
}

#[test]
fn case_i_and_v_project_a_set_clear_count_locally_on_peer_and_read_scoping() {
    let pack = projset_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_a, place_a) = lab.start_project("Project A", None);
    let (_proj_b, place_b) = lab.start_project("Project B", None);
    let slot_a = SettingPlace::Project(proj_a.0);

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_a);

    // 1. Bob sets the normal Sync::Vault key at Project A through the Gate.
    let set_args = SlotValue {
        key: NORMAL_KEY,
        place: slot_a,
        value: Value::Text("plan-alpha".into()),
    };
    let set_change: Change = decode(&done(lab.call_at(&bob, setting::SET, &set_args, place_a)).0);
    assert!(set_change.signed, "Vault-synced key produces a signed act");

    // Local machine folds it as CountsFor::Full (Settled).
    let local_rev = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(local_rev.value, Some(Value::Text("plan-alpha".into())));
    assert_eq!(local_rev.standing, SlotStanding::Settled);

    // Case (v): Read scoping on signing machine — in force ONLY at Project A.
    let read_a = read_in_force(&mut lab, place_a, NORMAL_KEY);
    assert_eq!(read_a.value, Value::Text("plan-alpha".into()));
    assert_eq!(read_a.source, Source::Row(slot_a));
    assert_eq!(read_a.standing, SlotStanding::Settled);

    let read_b = read_in_force(&mut lab, place_b, NORMAL_KEY);
    assert_eq!(read_b.value, Value::Text("default".into()));
    assert_eq!(read_b.source, Source::Default);

    let read_vault = read_in_force(&mut lab, vault_place(), NORMAL_KEY);
    assert_eq!(read_vault.value, Value::Text("default".into()));
    assert_eq!(read_vault.source, Source::Default);

    // Second machine syncs and folds the signed act identically.
    lab.exchange(&mut peer);
    let peer_rev = slot_rev(&peer, NORMAL_KEY, slot_a);
    assert_eq!(peer_rev.value, Some(Value::Text("plan-alpha".into())));
    assert_eq!(peer_rev.standing, SlotStanding::Settled);
    assert_eq!(peer_rev.heads, local_rev.heads);

    let peer_read_a = read_in_force_on(&mut lab, &mut peer, place_a, NORMAL_KEY);
    assert_eq!(peer_read_a.value, Value::Text("plan-alpha".into()));
    assert_eq!(peer_read_a.source, Source::Row(slot_a));
    assert_eq!(peer_read_a.standing, SlotStanding::Settled);

    let peer_read_b = read_in_force_on(&mut lab, &mut peer, place_b, NORMAL_KEY);
    assert_eq!(peer_read_b.value, Value::Text("default".into()));
    assert_eq!(peer_read_b.source, Source::Default);

    let peer_read_vault = read_in_force_on(&mut lab, &mut peer, vault_place(), NORMAL_KEY);
    assert_eq!(peer_read_vault.value, Value::Text("default".into()));
    assert_eq!(peer_read_vault.source, Source::Default);

    // 2. Bob clears the normal key at Project A through the Gate.
    let clear_args = Slot {
        key: NORMAL_KEY,
        place: slot_a,
    };
    let clear_change: Change =
        decode(&done(lab.call_at(&bob, setting::CLEAR, &clear_args, place_a)).0);
    assert!(clear_change.signed, "clear of Vault-synced key is signed");

    let local_cleared = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(local_cleared.value, None);
    assert_eq!(local_cleared.standing, SlotStanding::Settled);

    let read_a_after_clear = read_in_force(&mut lab, place_a, NORMAL_KEY);
    assert_eq!(read_a_after_clear.value, Value::Text("default".into()));
    assert_eq!(read_a_after_clear.source, Source::Default);

    // Sync clear to second machine -> identical cleared settled state.
    lab.exchange(&mut peer);
    let peer_cleared = slot_rev(&peer, NORMAL_KEY, slot_a);
    assert_eq!(peer_cleared.value, None);
    assert_eq!(peer_cleared.standing, SlotStanding::Settled);
    assert_eq!(peer_cleared.heads, local_cleared.heads);

    let peer_read_after_clear = read_in_force_on(&mut lab, &mut peer, place_a, NORMAL_KEY);
    assert_eq!(peer_read_after_clear.value, Value::Text("default".into()));
    assert_eq!(peer_read_after_clear.source, Source::Default);

    // 3. Re-set and reopen (full refold from signed log) preserves the settled value.
    let set_again = SlotValue {
        key: NORMAL_KEY,
        place: slot_a,
        value: Value::Text("plan-beta".into()),
    };
    done(lab.call_at(&bob, setting::SET, &set_again, place_a));
    let mut lab = lab.reopen();
    let refolded = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(refolded.value, Some(Value::Text("plan-beta".into())));
    assert_eq!(refolded.standing, SlotStanding::Settled);
    let read_after_reopen = read_in_force(&mut lab, place_a, NORMAL_KEY);
    assert_eq!(read_after_reopen.value, Value::Text("plan-beta".into()));
    assert_eq!(read_after_reopen.source, Source::Row(slot_a));
}

#[test]
fn case_ii_project_b_vault_and_proposal_grant_stay_refused_and_uncounted() {
    let mut lab = Lab::with_packs(vec![projset_pack()]);
    let (proj_a, place_a) = lab.start_project("Project A", None);
    let (proj_b, place_b) = lab.start_project("Project B", None);
    let slot_a = SettingPlace::Project(proj_a.0);
    let slot_b = SettingPlace::Project(proj_b.0);

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_a);

    // Call-side Gate checks: Project B and Vault are refused for both set and clear.
    let set_b = SlotValue {
        key: NORMAL_KEY,
        place: slot_b,
        value: Value::Text("rogue-b".into()),
    };
    let clear_b = Slot {
        key: NORMAL_KEY,
        place: slot_b,
    };
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_b, place_b)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.call_at(&bob, setting::CLEAR, &clear_b, place_b)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_b, place_a)).word,
        OUTSIDE_THE_PLACE
    );

    let set_vault = SlotValue {
        key: NORMAL_KEY,
        place: SettingPlace::Vault,
        value: Value::Text("rogue-vault".into()),
    };
    let clear_vault = Slot {
        key: NORMAL_KEY,
        place: SettingPlace::Vault,
    };
    assert_eq!(
        refused(lab.call(&bob, setting::SET, &set_vault)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.call(&bob, setting::CLEAR, &clear_vault)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_vault, place_a)).word,
        OUTSIDE_THE_PLACE
    );

    // Fold-side direct signed acts bypassing Gate fold as Proposal with no effect.
    let direct_b = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                NORMAL_KEY,
                slot_b,
                &Value::Text("rogue-b".into()),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_b), Verdict::Counted);
    let rev_b = slot_rev(&lab.gate, NORMAL_KEY, slot_b);
    assert_eq!(rev_b.value, None);
    assert_eq!(rev_b.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_b, NORMAL_KEY).value,
        Value::Text("default".into())
    );

    let direct_vault = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                NORMAL_KEY,
                SettingPlace::Vault,
                &Value::Text("rogue-vault".into()),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_vault), Verdict::Counted);
    let rev_vault = slot_rev(&lab.gate, NORMAL_KEY, SettingPlace::Vault);
    assert_eq!(rev_vault.value, None);
    assert_eq!(rev_vault.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, vault_place(), NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force(&mut lab, place_a, NORMAL_KEY).value,
        Value::Text("default".into())
    );

    // Proposal-only Grant at Project A does not grant full counting in the fold.
    let carol = lab.let_in_agent("Carol", &[]);
    let give_proposal = Give::new(
        carol.holder(),
        None,
        [setting::SET].into(),
        Reach::At(place_a),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    lab.owner(GIVE, &give_proposal);
    let carol_direct = lab.sign(
        &carol,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                NORMAL_KEY,
                slot_a,
                &Value::Text("proposal-only".into()),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(carol_direct), Verdict::Counted);
    let rev_a = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(rev_a.value, None);
    assert_eq!(rev_a.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_a, NORMAL_KEY).value,
        Value::Text("default".into())
    );
}

#[test]
fn case_iii_risky_key_at_project_a_stays_untouched() {
    let mut lab = Lab::with_packs(vec![projset_pack()]);
    let (proj_a, place_a) = lab.start_project("Project A", None);
    let slot_a = SettingPlace::Project(proj_a.0);

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_a);

    // 1. Declared Risky pack key: Gate refuses and direct signed act folds as Proposal.
    let set_risky = SlotValue {
        key: RISKY_KEY,
        place: slot_a,
        value: Value::Bool(false),
    };
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_risky, place_a)).word,
        core_setting::words::RISKY_NEEDS_OWNER
    );
    let direct_risky = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                RISKY_KEY,
                slot_a,
                &Value::Bool(false),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_risky), Verdict::Counted);
    let rev_risky = slot_rev(&lab.gate, RISKY_KEY, slot_a);
    assert_eq!(rev_risky.value, None);
    assert_eq!(rev_risky.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_a, RISKY_KEY).value,
        Value::Bool(true)
    );

    // 2. Built-in core Risky key (`checkin.rung_wait_ms`) at Project A stays untouched too.
    let core_risky = core_checkin::keys::RUNG_WAIT_MS;
    let default_wait = read_in_force(&mut lab, place_a, core_risky.clone()).value;
    let set_core_risky = SlotValue {
        key: core_risky.clone(),
        place: slot_a,
        value: Value::Int(1),
    };
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_core_risky, place_a)).word,
        core_setting::words::RISKY_NEEDS_OWNER
    );
    let direct_core_risky = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                core_risky.clone(),
                slot_a,
                &Value::Int(1),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_core_risky), Verdict::Counted);
    let rev_core_risky = slot_rev(&lab.gate, core_risky.clone(), slot_a);
    assert_eq!(rev_core_risky.value, None);
    assert_eq!(rev_core_risky.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_a, core_risky).value,
        default_wait
    );

    // 3. Normal key dynamically moved to Risky by the Owner: Bob's Project A Grant no longer counts.
    lab.owner(
        setting::MOVE_MARK,
        &MarkMove {
            key: NORMAL_KEY,
            to: SetBy::Risky,
        },
    );
    let set_now_risky = SlotValue {
        key: NORMAL_KEY,
        place: slot_a,
        value: Value::Text("after-mark-risky".into()),
    };
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_now_risky, place_a)).word,
        core_setting::words::RISKY_NEEDS_OWNER
    );
    let direct_now_risky = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                NORMAL_KEY,
                slot_a,
                &Value::Text("after-mark-risky".into()),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_now_risky), Verdict::Counted);
    let rev_moved = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(rev_moved.value, None);
    assert_eq!(rev_moved.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_a, NORMAL_KEY).value,
        Value::Text("default".into())
    );
}

#[test]
fn case_iv_grant_revocation_timing() {
    let pack = projset_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_a, place_a) = lab.start_project("Project A", None);
    let (proj_b, place_b) = lab.start_project("Project B", None);
    let slot_a = SettingPlace::Project(proj_a.0);
    let slot_b = SettingPlace::Project(proj_b.0);

    let bob = lab.let_in("Bob", &[]);
    let grant_a = lab.give_at(bob.holder(), &[setting::SET], place_a);
    let grant_b = lab.give_at(bob.holder(), &[setting::SET], place_b);

    // (b) Act made WHILE grant_a stood, then grant_a taken back AFTER -> earlier act STAYS counted.
    let set_standing = SlotValue {
        key: NORMAL_KEY,
        place: slot_a,
        value: Value::Text("while-standing".into()),
    };
    done(lab.call_at(&bob, setting::SET, &set_standing, place_a));
    let heads_a = slot_rev(&lab.gate, NORMAL_KEY, slot_a).heads;
    assert_eq!(heads_a.len(), 1);

    // Revoke both grants now.
    lab.take_back(grant_a);
    lab.take_back(grant_b);

    // Earlier act at Project A stays counted locally, on synced peer, and across reopen/refold.
    let rev_a_after_revoke = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(
        rev_a_after_revoke.value,
        Some(Value::Text("while-standing".into()))
    );
    assert_eq!(rev_a_after_revoke.standing, SlotStanding::Settled);

    lab.exchange(&mut peer);
    let peer_rev_a = slot_rev(&peer, NORMAL_KEY, slot_a);
    assert_eq!(peer_rev_a.value, Some(Value::Text("while-standing".into())));
    assert_eq!(peer_rev_a.standing, SlotStanding::Settled);
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_a, NORMAL_KEY).value,
        Value::Text("while-standing".into())
    );

    let mut lab = lab.reopen();
    let refolded_a = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(refolded_a.value, Some(Value::Text("while-standing".into())));
    assert_eq!(refolded_a.standing, SlotStanding::Settled);

    // (a) Acts made AFTER grant revocation do NOT count (refused at Gate, Proposal in fold).
    let set_after_revoke_a = SlotValue {
        key: NORMAL_KEY,
        place: slot_a,
        value: Value::Text("after-revoke-a".into()),
    };
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &set_after_revoke_a, place_a)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.call_at(
            &bob,
            setting::CLEAR,
            &Slot {
                key: NORMAL_KEY,
                place: slot_a,
            },
            place_a,
        ))
        .word,
        core_grant::words::MISSING_POWER
    );

    // Direct signed act on Project A after revocation folds as Proposal: effective value stays
    // "while-standing".
    let direct_after_a = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                NORMAL_KEY,
                slot_a,
                &Value::Text("after-revoke-a".into()),
                heads_a,
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_after_a), Verdict::Counted);
    let rev_a_post = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
    assert_eq!(rev_a_post.value, Some(Value::Text("while-standing".into())));
    assert_eq!(rev_a_post.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_a, NORMAL_KEY).value,
        Value::Text("while-standing".into())
    );

    // Direct signed act on Project B (whose grant was revoked before any write) folds as Proposal
    // with no effect locally and on peer.
    let direct_after_b = lab.sign(
        &bob,
        ACT_SET,
        SettingActPayload {
            writes: vec![SlotWrite::set(
                NORMAL_KEY,
                slot_b,
                &Value::Text("after-revoke-b".into()),
                Vec::new(),
            )],
        }
        .encode(),
        None,
    );
    assert_eq!(lab.receive(direct_after_b), Verdict::Counted);
    let rev_b_post = slot_rev(&lab.gate, NORMAL_KEY, slot_b);
    assert_eq!(rev_b_post.value, None);
    assert_eq!(rev_b_post.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force(&mut lab, place_b, NORMAL_KEY).value,
        Value::Text("default".into())
    );

    lab.exchange(&mut peer);
    let peer_rev_b = slot_rev(&peer, NORMAL_KEY, slot_b);
    assert_eq!(peer_rev_b.value, None);
    assert_eq!(peer_rev_b.standing, SlotStanding::Pending);
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_b, NORMAL_KEY).value,
        Value::Text("default".into())
    );
}

#[test]
fn multi_write_negative_never_counts_beyond_reach() {
    let mut lab = Lab::with_packs(vec![projset_pack()]);
    let (proj_a, place_a) = lab.start_project("Project A", None);
    let (proj_b, place_b) = lab.start_project("Project B", None);
    let slot_a = SettingPlace::Project(proj_a.0);
    let slot_b = SettingPlace::Project(proj_b.0);

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_a);

    let cases: [(&str, SlotWrite, Name, SettingPlace, Place, Value); 3] = [
        (
            "Project A + Project B",
            SlotWrite::set(
                NORMAL_KEY,
                slot_b,
                &Value::Text("sneak-b".into()),
                Vec::new(),
            ),
            NORMAL_KEY,
            slot_b,
            place_b,
            Value::Text("default".into()),
        ),
        (
            "Project A + Vault",
            SlotWrite::set(
                NORMAL_KEY,
                SettingPlace::Vault,
                &Value::Text("sneak-vault".into()),
                Vec::new(),
            ),
            NORMAL_KEY,
            SettingPlace::Vault,
            vault_place(),
            Value::Text("default".into()),
        ),
        (
            "Project A + Risky key",
            SlotWrite::set(RISKY_KEY, slot_a, &Value::Bool(false), Vec::new()),
            RISKY_KEY,
            slot_a,
            place_a,
            Value::Bool(true),
        ),
    ];

    // 1. Multi-write ACT_SET acts are rejected by Setting's fold AND never count either write.
    for (label, second_write, second_key, second_slot, second_place, expected_second) in &cases {
        let writes = vec![
            SlotWrite::set(
                NORMAL_KEY,
                slot_a,
                &Value::Text(format!("set-{label}")),
                Vec::new(),
            ),
            second_write.clone(),
        ];
        let act = lab.sign(&bob, ACT_SET, SettingActPayload { writes }.encode(), None);
        assert_eq!(
            lab.receive(act),
            Verdict::CountsForNothing(core_setting::words::ACT_UNREADABLE),
            "multi-write ACT_SET ({label}) must not count"
        );
        assert_eq!(slot_rev(&lab.gate, NORMAL_KEY, slot_a).value, None);
        assert_eq!(
            slot_rev(&lab.gate, second_key.clone(), *second_slot).value,
            None
        );
        assert_eq!(
            read_in_force(&mut lab, place_a, NORMAL_KEY).value,
            Value::Text("default".into())
        );
        assert_eq!(
            read_in_force(&mut lab, *second_place, second_key.clone()).value,
            *expected_second
        );
    }

    // 2. Multi-write ACT_BATCH acts fold with power_live == false so NEITHER write counts as full.
    for (label, second_write, second_key, second_slot, second_place, expected_second) in &cases {
        let writes = vec![
            SlotWrite::set(
                NORMAL_KEY,
                slot_a,
                &Value::Text(format!("batch-{label}")),
                Vec::new(),
            ),
            second_write.clone(),
        ];
        let act = lab.sign(&bob, ACT_BATCH, SettingActPayload { writes }.encode(), None);
        assert_eq!(
            lab.receive(act),
            Verdict::Counted,
            "multi-write ACT_BATCH ({label}) enters fold"
        );

        let rev_a = slot_rev(&lab.gate, NORMAL_KEY, slot_a);
        assert_eq!(
            rev_a.value, None,
            "Project A write in multi-write ACT_BATCH ({label}) must NOT count as full"
        );
        assert_eq!(rev_a.standing, SlotStanding::Pending);

        let rev_second = slot_rev(&lab.gate, second_key.clone(), *second_slot);
        assert_eq!(
            rev_second.value, None,
            "second write in multi-write ACT_BATCH ({label}) must NOT count as full"
        );
        assert_eq!(rev_second.standing, SlotStanding::Pending);

        assert_eq!(
            read_in_force(&mut lab, place_a, NORMAL_KEY).value,
            Value::Text("default".into())
        );
        assert_eq!(
            read_in_force(&mut lab, *second_place, second_key.clone()).value,
            *expected_second
        );
    }
}

#[test]
fn nested_parent_grant_direct_and_role_set_clear_count_at_child_across_sync_and_refold() {
    let pack = projset_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_p, place_p) = lab.start_project("Parent P", None);
    let (proj_c, place_c) = lab.start_project_under("Child C", proj_p, None);
    let (_proj_s, place_s) = lab.start_project_under("Sibling S", proj_p, None);
    let (_proj_u, place_u) = lab.start_project("Unrelated U", None);
    let slot_c = SettingPlace::Project(proj_c.0);

    let chain_c = core_project::parent_chain(&lab.rows(), proj_c).expect("child parent chain");
    assert!(
        chain_c.nearest_first().contains(&place_p),
        "child project chain must include parent project P"
    );

    // Non-Owner holder with direct standing `setting.set` Grant at parent project P.
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_p);

    // Non-Owner holder with role-based standing `setting.set` Grant at parent project P.
    lab.add_role_powers(roles::STEWARD, &[setting::SET]);
    let cara = lab.let_in("Cara", &[]);
    lab.give_role_at(cara.holder(), roles::STEWARD, place_p);

    for (label, actor, val_set, val_refold) in [
        ("direct", &bob, "child-direct", "refold-direct"),
        ("role", &cara, "child-role", "refold-role"),
    ] {
        // 1. Set normal Sync::Vault key at child project C.
        let set_args = SlotValue {
            key: NORMAL_KEY,
            place: slot_c,
            value: Value::Text(val_set.into()),
        };
        let set_change: Change =
            decode(&done(lab.call_at(actor, setting::SET, &set_args, place_c)).0);
        assert!(
            set_change.signed,
            "{label}: Vault-synced key at child produces signed act"
        );

        let local_rev = slot_rev(&lab.gate, NORMAL_KEY, slot_c);
        assert_eq!(
            local_rev.value,
            Some(Value::Text(val_set.into())),
            "{label}"
        );
        assert_eq!(local_rev.standing, SlotStanding::Settled, "{label}");

        // Value is in force at C and NOT at P, sibling S, unrelated U, or Vault.
        let read_c = read_in_force(&mut lab, place_c, NORMAL_KEY);
        assert_eq!(read_c.value, Value::Text(val_set.into()), "{label}");
        assert_eq!(read_c.source, Source::Row(slot_c), "{label}");
        assert_eq!(read_c.standing, SlotStanding::Settled, "{label}");
        for (other_label, other_place) in [
            ("parent P", place_p),
            ("sibling S", place_s),
            ("unrelated U", place_u),
            ("Vault", vault_place()),
        ] {
            let read_other = read_in_force(&mut lab, other_place, NORMAL_KEY);
            assert_eq!(
                read_other.value,
                Value::Text("default".into()),
                "{label}: {other_label} must stay at default"
            );
            assert_eq!(read_other.source, Source::Default, "{label}: {other_label}");
        }

        // Sync to second machine: folds identically as Settled with identical scoping.
        lab.exchange(&mut peer);
        let peer_rev = slot_rev(&peer, NORMAL_KEY, slot_c);
        assert_eq!(peer_rev.value, Some(Value::Text(val_set.into())), "{label}");
        assert_eq!(peer_rev.standing, SlotStanding::Settled, "{label}");
        assert_eq!(peer_rev.heads, local_rev.heads, "{label}");

        let peer_read_c = read_in_force_on(&mut lab, &mut peer, place_c, NORMAL_KEY);
        assert_eq!(peer_read_c.value, Value::Text(val_set.into()), "{label}");
        assert_eq!(peer_read_c.source, Source::Row(slot_c), "{label}");
        assert_eq!(peer_read_c.standing, SlotStanding::Settled, "{label}");
        for (other_label, other_place) in [
            ("parent P", place_p),
            ("sibling S", place_s),
            ("unrelated U", place_u),
            ("Vault", vault_place()),
        ] {
            let peer_other = read_in_force_on(&mut lab, &mut peer, other_place, NORMAL_KEY);
            assert_eq!(
                peer_other.value,
                Value::Text("default".into()),
                "{label}: peer {other_label} must stay at default"
            );
            assert_eq!(
                peer_other.source,
                Source::Default,
                "{label}: peer {other_label}"
            );
        }

        // 2. Clear normal key at child project C.
        let clear_args = Slot {
            key: NORMAL_KEY,
            place: slot_c,
        };
        let clear_change: Change =
            decode(&done(lab.call_at(actor, setting::CLEAR, &clear_args, place_c)).0);
        assert!(
            clear_change.signed,
            "{label}: clear of Vault-synced key at child is signed"
        );

        let local_cleared = slot_rev(&lab.gate, NORMAL_KEY, slot_c);
        assert_eq!(local_cleared.value, None, "{label}");
        assert_eq!(local_cleared.standing, SlotStanding::Settled, "{label}");
        let read_c_cleared = read_in_force(&mut lab, place_c, NORMAL_KEY);
        assert_eq!(
            read_c_cleared.value,
            Value::Text("default".into()),
            "{label}"
        );
        assert_eq!(read_c_cleared.source, Source::Default, "{label}");

        lab.exchange(&mut peer);
        let peer_cleared = slot_rev(&peer, NORMAL_KEY, slot_c);
        assert_eq!(peer_cleared.value, None, "{label}");
        assert_eq!(peer_cleared.standing, SlotStanding::Settled, "{label}");
        assert_eq!(peer_cleared.heads, local_cleared.heads, "{label}");
        let peer_read_cleared = read_in_force_on(&mut lab, &mut peer, place_c, NORMAL_KEY);
        assert_eq!(
            peer_read_cleared.value,
            Value::Text("default".into()),
            "{label}"
        );
        assert_eq!(peer_read_cleared.source, Source::Default, "{label}");

        // 3. Re-set, sync, and reopen (full refold from signed log) preserves Settled value.
        let set_refold = SlotValue {
            key: NORMAL_KEY,
            place: slot_c,
            value: Value::Text(val_refold.into()),
        };
        done(lab.call_at(actor, setting::SET, &set_refold, place_c));
        lab.exchange(&mut peer);
        lab = lab.reopen();

        let refolded = slot_rev(&lab.gate, NORMAL_KEY, slot_c);
        assert_eq!(
            refolded.value,
            Some(Value::Text(val_refold.into())),
            "{label}: refold value"
        );
        assert_eq!(
            refolded.standing,
            SlotStanding::Settled,
            "{label}: refold standing"
        );
        let peer_refolded = slot_rev(&peer, NORMAL_KEY, slot_c);
        assert_eq!(
            peer_refolded.value,
            Some(Value::Text(val_refold.into())),
            "{label}: peer refold value"
        );
        assert_eq!(peer_refolded.standing, SlotStanding::Settled, "{label}");
        assert_eq!(peer_refolded.heads, refolded.heads, "{label}");

        let read_after_reopen = read_in_force(&mut lab, place_c, NORMAL_KEY);
        assert_eq!(
            read_after_reopen.value,
            Value::Text(val_refold.into()),
            "{label}"
        );
        assert_eq!(read_after_reopen.source, Source::Row(slot_c), "{label}");
        for (other_label, other_place) in [
            ("parent P", place_p),
            ("sibling S", place_s),
            ("unrelated U", place_u),
            ("Vault", vault_place()),
        ] {
            let read_other = read_in_force(&mut lab, other_place, NORMAL_KEY);
            assert_eq!(
                read_other.value,
                Value::Text("default".into()),
                "{label}: post-refold {other_label} must stay at default"
            );
            assert_eq!(read_other.source, Source::Default, "{label}: {other_label}");
        }
    }
}

#[test]
fn nested_parent_grant_direct_and_role_negative_boundaries() {
    let pack = projset_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_p, place_p) = lab.start_project("Parent P", None);
    let (proj_c, place_c) = lab.start_project_under("Child C", proj_p, None);
    let (proj_u, place_u) = lab.start_project("Unrelated U", None);
    let slot_c = SettingPlace::Project(proj_c.0);
    let slot_u = SettingPlace::Project(proj_u.0);

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_p);

    lab.add_role_powers(roles::STEWARD, &[setting::SET]);
    let cara = lab.let_in("Cara", &[]);
    lab.give_role_at(cara.holder(), roles::STEWARD, place_p);

    for (label, actor) in [("direct", &bob), ("role", &cara)] {
        // 1. Normal key at unrelated project U (not under P): Gate refuses, direct act folds as Proposal.
        let set_u = SlotValue {
            key: NORMAL_KEY,
            place: slot_u,
            value: Value::Text(format!("rogue-u-{label}")),
        };
        let clear_u = Slot {
            key: NORMAL_KEY,
            place: slot_u,
        };
        assert_eq!(
            refused(lab.call_at(actor, setting::SET, &set_u, place_u)).word,
            core_grant::words::MISSING_POWER,
            "{label}: set at unrelated U must refuse"
        );
        assert_eq!(
            refused(lab.call_at(actor, setting::CLEAR, &clear_u, place_u)).word,
            core_grant::words::MISSING_POWER,
            "{label}: clear at unrelated U must refuse"
        );
        assert_eq!(
            refused(lab.call_at(actor, setting::SET, &set_u, place_p)).word,
            OUTSIDE_THE_PLACE,
            "{label}: set for U called at P must refuse"
        );
        assert_eq!(
            refused(lab.call_at(actor, setting::SET, &set_u, place_c)).word,
            OUTSIDE_THE_PLACE,
            "{label}: set for U called at C must refuse"
        );
        let direct_u = lab.sign(
            actor,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    NORMAL_KEY,
                    slot_u,
                    &Value::Text(format!("direct-u-{label}")),
                    Vec::new(),
                )],
            }
            .encode(),
            None,
        );
        assert_eq!(lab.receive(direct_u), Verdict::Counted, "{label}");
        let rev_u = slot_rev(&lab.gate, NORMAL_KEY, slot_u);
        assert_eq!(rev_u.value, None, "{label}: U must not count as full");
        assert_eq!(rev_u.standing, SlotStanding::Pending, "{label}");
        assert_eq!(
            read_in_force(&mut lab, place_u, NORMAL_KEY).value,
            Value::Text("default".into()),
            "{label}"
        );

        // 2. Normal key at Vault: Gate refuses, direct act folds as Proposal.
        let set_vault = SlotValue {
            key: NORMAL_KEY,
            place: SettingPlace::Vault,
            value: Value::Text(format!("rogue-vault-{label}")),
        };
        let clear_vault = Slot {
            key: NORMAL_KEY,
            place: SettingPlace::Vault,
        };
        assert_eq!(
            refused(lab.call(actor, setting::SET, &set_vault)).word,
            core_grant::words::MISSING_POWER,
            "{label}: set at Vault must refuse"
        );
        assert_eq!(
            refused(lab.call(actor, setting::CLEAR, &clear_vault)).word,
            core_grant::words::MISSING_POWER,
            "{label}: clear at Vault must refuse"
        );
        assert_eq!(
            refused(lab.call_at(actor, setting::SET, &set_vault, place_p)).word,
            OUTSIDE_THE_PLACE,
            "{label}: set for Vault called at P must refuse"
        );
        let direct_vault = lab.sign(
            actor,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    NORMAL_KEY,
                    SettingPlace::Vault,
                    &Value::Text(format!("direct-vault-{label}")),
                    Vec::new(),
                )],
            }
            .encode(),
            None,
        );
        assert_eq!(lab.receive(direct_vault), Verdict::Counted, "{label}");
        let rev_vault = slot_rev(&lab.gate, NORMAL_KEY, SettingPlace::Vault);
        assert_eq!(
            rev_vault.value, None,
            "{label}: Vault must not count as full"
        );
        assert_eq!(rev_vault.standing, SlotStanding::Pending, "{label}");
        assert_eq!(
            read_in_force(&mut lab, vault_place(), NORMAL_KEY).value,
            Value::Text("default".into()),
            "{label}"
        );

        // 3. Risky key at child project C: Gate refuses, direct act folds as Proposal.
        let set_risky_c = SlotValue {
            key: RISKY_KEY,
            place: slot_c,
            value: Value::Bool(false),
        };
        assert_eq!(
            refused(lab.call_at(actor, setting::SET, &set_risky_c, place_c)).word,
            core_setting::words::RISKY_NEEDS_OWNER,
            "{label}: Risky key at child C must refuse"
        );
        let direct_risky_c = lab.sign(
            actor,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    RISKY_KEY,
                    slot_c,
                    &Value::Bool(false),
                    Vec::new(),
                )],
            }
            .encode(),
            None,
        );
        assert_eq!(lab.receive(direct_risky_c), Verdict::Counted, "{label}");
        let rev_risky_c = slot_rev(&lab.gate, RISKY_KEY, slot_c);
        assert_eq!(
            rev_risky_c.value, None,
            "{label}: Risky key at child C must not count as full"
        );
        assert_eq!(rev_risky_c.standing, SlotStanding::Pending, "{label}");
        assert_eq!(
            read_in_force(&mut lab, place_c, RISKY_KEY).value,
            Value::Bool(true),
            "{label}"
        );

        // 4. Multi-write touching child C + unrelated project U: neither write counts as full.
        let multi_set = lab.sign(
            actor,
            ACT_SET,
            SettingActPayload {
                writes: vec![
                    SlotWrite::set(
                        NORMAL_KEY,
                        slot_c,
                        &Value::Text(format!("multi-set-c-{label}")),
                        Vec::new(),
                    ),
                    SlotWrite::set(
                        NORMAL_KEY,
                        slot_u,
                        &Value::Text(format!("multi-set-u-{label}")),
                        Vec::new(),
                    ),
                ],
            }
            .encode(),
            None,
        );
        assert_eq!(
            lab.receive(multi_set),
            Verdict::CountsForNothing(core_setting::words::ACT_UNREADABLE),
            "{label}: multi-write ACT_SET (child C + unrelated U) must not count"
        );
        assert_eq!(
            slot_rev(&lab.gate, NORMAL_KEY, slot_c).value,
            None,
            "{label}"
        );
        assert_eq!(
            slot_rev(&lab.gate, NORMAL_KEY, slot_u).value,
            None,
            "{label}"
        );
        assert_eq!(
            read_in_force(&mut lab, place_c, NORMAL_KEY).value,
            Value::Text("default".into()),
            "{label}"
        );
        assert_eq!(
            read_in_force(&mut lab, place_u, NORMAL_KEY).value,
            Value::Text("default".into()),
            "{label}"
        );

        let multi_batch = lab.sign(
            actor,
            ACT_BATCH,
            SettingActPayload {
                writes: vec![
                    SlotWrite::set(
                        NORMAL_KEY,
                        slot_c,
                        &Value::Text(format!("multi-batch-c-{label}")),
                        Vec::new(),
                    ),
                    SlotWrite::set(
                        NORMAL_KEY,
                        slot_u,
                        &Value::Text(format!("multi-batch-u-{label}")),
                        Vec::new(),
                    ),
                ],
            }
            .encode(),
            None,
        );
        assert_eq!(
            lab.receive(multi_batch),
            Verdict::Counted,
            "{label}: multi-write ACT_BATCH enters fold"
        );
        let rev_c_batch = slot_rev(&lab.gate, NORMAL_KEY, slot_c);
        assert_eq!(
            rev_c_batch.value, None,
            "{label}: child C write in multi-write ACT_BATCH must not count as full"
        );
        assert_eq!(rev_c_batch.standing, SlotStanding::Pending, "{label}");
        let rev_u_batch = slot_rev(&lab.gate, NORMAL_KEY, slot_u);
        assert_eq!(
            rev_u_batch.value, None,
            "{label}: unrelated U write in multi-write ACT_BATCH must not count as full"
        );
        assert_eq!(rev_u_batch.standing, SlotStanding::Pending, "{label}");
        assert_eq!(
            read_in_force(&mut lab, place_c, NORMAL_KEY).value,
            Value::Text("default".into()),
            "{label}"
        );
        assert_eq!(
            read_in_force(&mut lab, place_u, NORMAL_KEY).value,
            Value::Text("default".into()),
            "{label}"
        );
    }

    // Sync to second machine and refold: every negative boundary stays Proposal / default everywhere.
    lab.exchange(&mut peer);
    for (key, slot) in [
        (NORMAL_KEY, slot_c),
        (NORMAL_KEY, slot_u),
        (NORMAL_KEY, SettingPlace::Vault),
        (RISKY_KEY, slot_c),
    ] {
        let peer_rev = slot_rev(&peer, key.clone(), slot);
        assert_eq!(peer_rev.value, None, "peer slot {key} @ {slot:?}");
        assert_eq!(
            peer_rev.standing,
            SlotStanding::Pending,
            "peer slot {key} @ {slot:?}"
        );
    }
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_c, NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_u, NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, vault_place(), NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_c, RISKY_KEY).value,
        Value::Bool(true)
    );

    let mut lab = lab.reopen();
    for (key, slot) in [
        (NORMAL_KEY, slot_c),
        (NORMAL_KEY, slot_u),
        (NORMAL_KEY, SettingPlace::Vault),
        (RISKY_KEY, slot_c),
    ] {
        let refolded = slot_rev(&lab.gate, key.clone(), slot);
        assert_eq!(refolded.value, None, "refold slot {key} @ {slot:?}");
        assert_eq!(
            refolded.standing,
            SlotStanding::Pending,
            "refold slot {key} @ {slot:?}"
        );
    }
    assert_eq!(
        read_in_force(&mut lab, place_c, NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force(&mut lab, place_u, NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force(&mut lab, vault_place(), NORMAL_KEY).value,
        Value::Text("default".into())
    );
    assert_eq!(
        read_in_force(&mut lab, place_c, RISKY_KEY).value,
        Value::Bool(true)
    );
}

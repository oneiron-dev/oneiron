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

// =========================================================================
// Strict ordered ceilings & explicit WriteMode::Pin end-to-end Gate proofs
// =========================================================================

const PIN_PACK: Name = Name::new("pinset");
const PIN_PING: Name = Name::new("pinset.ping");
const ORDERED_NORMAL_KEY: Name = Name::new("pinset.budget");
const ORDERED_RISKY_KEY: Name = Name::new("pinset.guard_cap");

fn ordered_pin_pack() -> Pack {
    let mut d = declared(PIN_PACK, &[PIN_PING]);
    d.keys.push(
        KeyDecl::new(
            ORDERED_NORMAL_KEY,
            Value::Int(1_200),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
    );
    d.keys.push(
        KeyDecl::new(
            ORDERED_RISKY_KEY,
            Value::Int(1_200),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person])
        .risky(),
    );
    pack_of(d, |_| Ok(says(&())))
}

fn pin_rev(gate: &Gate, key: Name, place: SettingPlace) -> SlotRevision {
    gate.folded
        .setting
        .pin_revision(&SlotId { key, place }, &gate.tables.keys)
        .expect("pin revision")
}

#[test]
fn strict_ordered_ceilings_and_project_holder_refused_pin_on_normal_and_risky_keys() {
    let pack = ordered_pin_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_a, place_a) = lab.start_project("Project A", None);
    let (proj_c, place_c) = lab.start_project_under("Child C", proj_a, None);
    let slot_a = SettingPlace::Project(proj_a.0);
    let slot_c = SettingPlace::Project(proj_c.0);

    // Vault ceilings on both Normal and Risky ordered keys.
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: SettingPlace::Vault,
            value: Value::Int(1_000),
        },
        vault_place(),
    ));
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_RISKY_KEY,
            place: SettingPlace::Vault,
            value: Value::Int(1_000),
        },
        vault_place(),
    ));

    // Bob holds ONLY a Project-A `setting.set` Grant (NOT Reach::Vault).
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_a);

    // 1. Ordinary child Value writes wider than Vault/parent ceilings stay clamped on BOTH Normal
    //    and Risky ordered keys.
    done(lab.call_at(
        &bob,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: slot_a,
            value: Value::Int(5_000),
        },
        place_a,
    ));
    let read_norm_a = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (read_norm_a.value, read_norm_a.source),
        (Value::Int(1_000), Source::Row(SettingPlace::Vault)),
        "ordinary normal child Value stays clamped to Vault ceiling"
    );

    // Parent project A tightens to 700; child C ordinary Value 900 stays clamped to parent A (700).
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: slot_a,
            value: Value::Int(700),
        },
        place_a,
    ));
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: slot_c,
            value: Value::Int(900),
        },
        place_c,
    ));
    let read_norm_c = read_in_force(&mut lab, place_c, ORDERED_NORMAL_KEY);
    assert_eq!(
        (read_norm_c.value, read_norm_c.source),
        (Value::Int(700), Source::Row(slot_a)),
        "child Value 900 stays clamped to parent project ceiling 700"
    );

    // Risky ordered key: wider ordinary child Value stays clamped to Vault ceiling 1_000.
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_RISKY_KEY,
            place: slot_a,
            value: Value::Int(5_000),
        },
        place_a,
    ));
    let read_risky_a = read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY);
    assert_eq!(
        (read_risky_a.value, read_risky_a.source),
        (Value::Int(1_000), Source::Row(SettingPlace::Vault))
    );

    // 2. Project-only `setting.set` holder is refused `MISSING_POWER` when trying to write OR
    //    clear a Pin on BOTH Normal and Risky keys, leaving ceilings intact.
    for key in [ORDERED_NORMAL_KEY, ORDERED_RISKY_KEY] {
        let pin_set = SlotValue::pin(key.clone(), slot_a, Value::Int(8_000));
        assert_eq!(
            refused(lab.call_at(&bob, setting::SET, &pin_set, place_a)).word,
            core_grant::words::MISSING_POWER,
            "project-only holder must be refused MISSING_POWER on Pin set for {key}"
        );
        let pin_clear = Slot::pin(key.clone(), slot_a);
        assert_eq!(
            refused(lab.call_at(&bob, setting::CLEAR, &pin_clear, place_a)).word,
            core_grant::words::MISSING_POWER,
            "project-only holder must be refused MISSING_POWER on Pin clear for {key}"
        );

        // Direct signed PinSet by Project-only holder folds as Pending (no Pin row written).
        let forged_pin = lab.sign(
            &bob,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::pin_set(
                    key.clone(),
                    slot_a,
                    &Value::Int(8_000),
                    Vec::new(),
                )],
            }
            .encode(),
            None,
        );
        assert_eq!(lab.receive(forged_pin), Verdict::Counted);
        let rev = pin_rev(&lab.gate, key.clone(), slot_a);
        assert_eq!(
            rev.value, None,
            "project-only signed Pin must not count for {key}"
        );
        assert_eq!(rev.standing, SlotStanding::Pending);
    }

    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY).value,
        Value::Int(700)
    );
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY).value,
        Value::Int(1_000)
    );

    // Peer sync and reopen agree: Project-only signed Pins remain Pending and ceilings hold.
    lab.exchange(&mut peer);
    for key in [ORDERED_NORMAL_KEY, ORDERED_RISKY_KEY] {
        let peer_pin = pin_rev(&peer, key.clone(), slot_a);
        assert_eq!(
            (peer_pin.value, peer_pin.standing),
            (None, SlotStanding::Pending)
        );
    }
    let mut lab = lab.reopen();
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY).value,
        Value::Int(700)
    );
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY).value,
        Value::Int(1_000)
    );
}

#[test]
fn vault_holder_and_once_yes_normal_pin_narrowing_and_clear_restore_ceiling() {
    let pack = ordered_pin_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_a, place_a) = lab.start_project("Project A", None);
    let (_proj_b, place_b) = lab.start_project("Project B", None);
    let (proj_c, place_c) = lab.start_project_under("Child C", proj_a, None);
    let slot_a = SettingPlace::Project(proj_a.0);
    let slot_c = SettingPlace::Project(proj_c.0);

    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: SettingPlace::Vault,
            value: Value::Int(1_000),
        },
        vault_place(),
    ));

    // Alice holds `setting.set` at Reach::Vault.
    let alice = lab.let_in("Alice", &[]);
    lab.give(alice.holder(), &[setting::SET]);

    // 1. Alice writes a Normal Pin at Project A (5_000): widens A and child C (`Source::Pin`),
    //    while Vault and Project B keep 1_000.
    let pin_a = SlotValue::pin(ORDERED_NORMAL_KEY, slot_a, Value::Int(5_000));
    let pin_change: Change = decode(&done(lab.call_at(&alice, setting::SET, &pin_a, place_a)).0);
    assert!(pin_change.signed);
    assert_eq!(pin_change.direction, core_setting::Direction::Loosens);

    let read_a = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    let read_c = read_in_force(&mut lab, place_c, ORDERED_NORMAL_KEY);
    let read_b = read_in_force(&mut lab, place_b, ORDERED_NORMAL_KEY);
    let read_v = read_in_force(&mut lab, vault_place(), ORDERED_NORMAL_KEY);
    assert_eq!(
        (read_a.value, read_a.source),
        (Value::Int(5_000), Source::Pin(slot_a))
    );
    assert_eq!(
        (read_c.value, read_c.source),
        (Value::Int(5_000), Source::Pin(slot_a))
    );
    assert_eq!(
        (read_b.value, read_b.source),
        (Value::Int(1_000), Source::Row(SettingPlace::Vault))
    );
    assert_eq!(
        (read_v.value, read_v.source),
        (Value::Int(1_000), Source::Row(SettingPlace::Vault))
    );

    // Sync to peer: peer reads identical Pin.
    lab.exchange(&mut peer);
    let peer_a = read_in_force_on(&mut lab, &mut peer, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (peer_a.value, peer_a.source),
        (Value::Int(5_000), Source::Pin(slot_a))
    );

    // 2. Stricter child Value (3_000 at C) and stricter same-scope Value (2_500 at A) narrow the Pin
    //    (`Source::Row`), while clearing those Value rows restores the active Pin (`Source::Pin`).
    done(lab.call_at(
        &alice,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: slot_c,
            value: Value::Int(3_000),
        },
        place_c,
    ));
    let narrowed_c = read_in_force(&mut lab, place_c, ORDERED_NORMAL_KEY);
    assert_eq!(
        (narrowed_c.value, narrowed_c.source),
        (Value::Int(3_000), Source::Row(slot_c))
    );
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY).source,
        Source::Pin(slot_a)
    );

    done(lab.call_at(
        &alice,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: slot_a,
            value: Value::Int(2_500),
        },
        place_a,
    ));
    let narrowed_a = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (narrowed_a.value, narrowed_a.source),
        (Value::Int(2_500), Source::Row(slot_a))
    );
    let narrowed_c2 = read_in_force(&mut lab, place_c, ORDERED_NORMAL_KEY);
    assert_eq!(
        (narrowed_c2.value, narrowed_c2.source),
        (Value::Int(2_500), Source::Row(slot_a))
    );

    done(lab.call_at(
        &alice,
        setting::CLEAR,
        &Slot {
            key: ORDERED_NORMAL_KEY,
            place: slot_a,
        },
        place_a,
    ));
    done(lab.call_at(
        &alice,
        setting::CLEAR,
        &Slot {
            key: ORDERED_NORMAL_KEY,
            place: slot_c,
        },
        place_c,
    ));
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY).source,
        Source::Pin(slot_a)
    );

    // 3. Clearing the Pin restores the Vault ceiling (1_000) locally, on peer, and across reopen.
    done(lab.call_at(
        &alice,
        setting::CLEAR,
        &Slot::pin(ORDERED_NORMAL_KEY, slot_a),
        place_a,
    ));
    let restored = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (restored.value, restored.source),
        (Value::Int(1_000), Source::Row(SettingPlace::Vault))
    );
    lab.exchange(&mut peer);
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_a, ORDERED_NORMAL_KEY).value,
        Value::Int(1_000)
    );

    // 4. Non-Vault holder (Bob, Project-A `setting.set` only) obtains a Reach::Vault
    //    `checkin.once_yes` approved by the Owner to write a Normal Pin at Project A.
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[setting::SET], place_a);
    let bob_pin = SlotValue::pin(ORDERED_NORMAL_KEY, slot_a, Value::Int(4_000));
    assert_eq!(
        refused(lab.call_at(&bob, setting::SET, &bob_pin, place_a)).word,
        core_grant::words::MISSING_POWER
    );
    let (pin_req, _) = lab.hold_direct_power_at(&bob, setting::SET, &bob_pin, place_a);
    let asked = lab.asked_for_verb(OWNER, &setting::SET);
    assert_eq!(
        asked.choices[0].choice,
        core_gate_read::opening::OpeningChoice::ApproveOnce
    );
    done(lab.choose(
        OWNER,
        &asked,
        core_gate_read::opening::OpeningChoice::ApproveOnce,
    ));
    assert!(lab.tick().refused.is_empty());
    let (_, rec) = done(lab.tell(&bob, &pin_req));
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&asked.ask)
            .and_then(|e| e.spent_by),
        Some(rec.acts[0].0),
        "Reach::Vault checkin.once_yes must be spent by Bob's Normal Pin act"
    );
    let after_once = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (&after_once.value, after_once.source),
        (&Value::Int(4_000), Source::Pin(slot_a))
    );
    lab.exchange(&mut peer);
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_a, ORDERED_NORMAL_KEY),
        after_once
    );
    let mut lab = lab.reopen();
    let after_reopen = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (after_reopen.value, after_reopen.source),
        (Value::Int(4_000), Source::Pin(slot_a))
    );
}

#[test]
fn risky_pin_owner_and_exact_key_holder_requires_checkin_and_rejects_project_key_grant() {
    use core_checkin::Reply;

    let pack = ordered_pin_pack();
    let mut lab = Lab::with_packs(vec![pack.clone()]);
    let mut peer = lab.pair_in_full_with_packs(&[pack]);
    lab.exchange(&mut peer);

    let (proj_a, place_a) = lab.start_project("Project A", None);
    let slot_a = SettingPlace::Project(proj_a.0);
    let key_power = core_grant::judge::setting_key_power(&ORDERED_RISKY_KEY).expect("key power");

    // Vault ceiling on Risky ordered key.
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_RISKY_KEY,
            place: SettingPlace::Vault,
            value: Value::Int(1_000),
        },
        vault_place(),
    ));

    // 1. Owner writes and clears Risky Pin directly.
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue::pin(ORDERED_RISKY_KEY, slot_a, Value::Int(6_000)),
        place_a,
    ));
    let owner_pinned = read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY);
    assert_eq!(
        (owner_pinned.value, owner_pinned.source),
        (Value::Int(6_000), Source::Pin(slot_a))
    );
    done(lab.call_at(
        OWNER,
        setting::CLEAR,
        &Slot::pin(ORDERED_RISKY_KEY, slot_a),
        place_a,
    ));
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY).value,
        Value::Int(1_000)
    );

    // 2. Dave has `setting.set` at Reach::Vault, but `setting.key.<risky>` ONLY at Project A ->
    //    must be refused RISKY_NEEDS_OWNER for a Risky Pin.
    let dave = lab.let_in("Dave", &[]);
    lab.give(dave.holder(), &[setting::SET]);
    lab.give_at(dave.holder(), std::slice::from_ref(&key_power), place_a);
    assert_eq!(
        refused(lab.call_at(
            &dave,
            setting::SET,
            &SlotValue::pin(ORDERED_RISKY_KEY, slot_a, Value::Int(6_000)),
            place_a,
        ))
        .word,
        core_setting::words::RISKY_NEEDS_OWNER
    );

    // 3. Eve has BOTH `setting.set` at Reach::Vault AND exact-key Owner Grant (`setting.key.<risky>`)
    //    at Reach::Vault: writing AND clearing a Risky Pin MUST hold for Check-in (never silently
    //    granted SecurityControlOff)!
    let eve = lab.let_in("Eve", &[]);
    lab.give(eve.holder(), &[setting::SET, key_power]);

    let pin_set_frame = lab.frame(
        &setting::SET,
        encode(&SlotValue::pin(
            ORDERED_RISKY_KEY,
            slot_a,
            Value::Int(6_000),
        )),
        place_a,
    );
    let pin_set_req = lab.request(setting::SET, pin_set_frame, place_a);
    let (held_set, _) = held(lab.tell(&eve, &pin_set_req));
    // While held, Vault ceiling 1_000 remains intact.
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY).value,
        Value::Int(1_000)
    );
    done(lab.answer(OWNER, held_set, Reply::ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    done(lab.tell(&eve, &pin_set_req));
    let eve_pinned = read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY);
    assert_eq!(
        (&eve_pinned.value, eve_pinned.source),
        (&Value::Int(6_000), Source::Pin(slot_a))
    );
    lab.exchange(&mut peer);
    assert_eq!(
        read_in_force_on(&mut lab, &mut peer, place_a, ORDERED_RISKY_KEY),
        eve_pinned
    );

    // Clearing a Risky Pin by Eve ALSO classifies as Direction::Loosens -> requires Check-in!
    let pin_clear_frame = lab.frame(
        &setting::CLEAR,
        encode(&Slot::pin(ORDERED_RISKY_KEY, slot_a)),
        place_a,
    );
    let pin_clear_req = lab.request(setting::CLEAR, pin_clear_frame, place_a);
    let (held_clear, _) = held(lab.tell(&eve, &pin_clear_req));
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY).value,
        Value::Int(6_000)
    );
    done(lab.answer(OWNER, held_clear, Reply::ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    done(lab.tell(&eve, &pin_clear_req));
    let restored = read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY);
    assert_eq!(
        (restored.value, restored.source),
        (Value::Int(1_000), Source::Row(SettingPlace::Vault))
    );
}

#[test]
fn pin_limits_suppress_live_and_fold_and_corrupt_pin_fails_closed() {
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::Holder;
    use core_gate::core_body::part_b::grant::{BLOCK, RELEASE};
    use core_grant::{Change as Edit, ChangeSet, Limit, LimitKind};
    use core_rows::store::{Batch, Draft};

    let pack = ordered_pin_pack();
    let mut lab = Lab::with_packs(vec![pack]);
    let (proj_a, place_a) = lab.start_project("Project A", None);
    let slot_a = SettingPlace::Project(proj_a.0);

    let norm_key_power =
        core_grant::judge::setting_key_power(&ORDERED_NORMAL_KEY).expect("normal key power");
    let risky_key_power =
        core_grant::judge::setting_key_power(&ORDERED_RISKY_KEY).expect("risky key power");

    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_NORMAL_KEY,
            place: SettingPlace::Vault,
            value: Value::Int(1_000),
        },
        vault_place(),
    ));
    done(lab.call_at(
        OWNER,
        setting::SET,
        &SlotValue {
            key: ORDERED_RISKY_KEY,
            place: SettingPlace::Vault,
            value: Value::Int(1_000),
        },
        vault_place(),
    ));

    let alice = lab.let_in("Alice", &[]);
    lab.give(alice.holder(), &[setting::SET]);

    let eve = lab.let_in("Eve", &[]);
    lab.give(eve.holder(), &[setting::SET, risky_key_power.clone()]);

    let owner2_joined = lab.let_in("Owner2", &[]);
    let owner2 = lab.owner_device(&owner2_joined);

    let limit_purpose = Purpose::new("test.pin_limits");
    let mut seq = 0u64;
    let issue_limit =
        |lab: &mut Lab, seq: &mut u64, subject: Holder, reach: Reach, kind: LimitKind| -> Id {
            *seq += 1;
            let change_set_id = Id::of(limit_purpose, &[b"limit", &seq.to_le_bytes()]);
            let set = ChangeSet {
                change_set_id,
                authored_under: Some(lab.owner_grant()),
                change: Edit::Block(Limit {
                    subject,
                    reach,
                    kind,
                    expires: None,
                }),
            };
            lab.owner(BLOCK, &set);
            lab.gate
                .folded
                .grant
                .limits(subject)
                .find(|l| l.change_set_id == change_set_id)
                .expect("limit folded")
                .id
        };
    let release_limit = |lab: &mut Lab, seq: &mut u64, limit: Id| {
        *seq += 1;
        let change_set_id = Id::of(limit_purpose, &[b"release", &seq.to_le_bytes()]);
        let set = ChangeSet {
            change_set_id,
            authored_under: Some(lab.owner_grant()),
            change: Edit::ReleaseLimit(limit),
        };
        lab.owner(RELEASE, &set);
    };

    // 1. All 3 Limit kinds (Deny, Restrict(ACT_SET), Restrict(setting.key.<key>)) at BOTH
    //    slot_suppression_reach (Project A) AND Reach::Vault suppress Pin writes at BOTH live
    //    preflight AND historical signed fold — for Alice (Normal), Eve (Risky), and Owner2!
    let mut attempt_val = 2_000i64;
    for (subject_name, dev, key, key_power) in [
        ("alice-normal", &alice, ORDERED_NORMAL_KEY, &norm_key_power),
        ("eve-risky", &eve, ORDERED_RISKY_KEY, &risky_key_power),
        ("owner2-risky", &owner2, ORDERED_RISKY_KEY, &risky_key_power),
    ] {
        for reach in [Reach::At(place_a), Reach::Vault] {
            for kind in [
                LimitKind::Deny,
                LimitKind::Restrict {
                    removes: [ACT_SET].into(),
                },
                LimitKind::Restrict {
                    removes: [key_power.clone()].into(),
                },
            ] {
                attempt_val += 10;
                let lim = issue_limit(&mut lab, &mut seq, dev.holder(), reach, kind.clone());

                // Live preflight refuses (never lands, never holds).
                let live_ans = lab.call_at(
                    dev,
                    setting::SET,
                    &SlotValue::pin(key.clone(), slot_a, Value::Int(attempt_val)),
                    place_a,
                );
                assert_eq!(
                    refused(live_ans).word,
                    core_grant::words::MISSING_POWER,
                    "{subject_name} under {kind:?} @ {reach:?} must be refused at live preflight"
                );
                let live_clear = lab.call_at(
                    dev,
                    setting::CLEAR,
                    &Slot::pin(key.clone(), slot_a),
                    place_a,
                );
                assert_eq!(
                    refused(live_clear).word,
                    core_grant::words::MISSING_POWER,
                    "{subject_name} clear under {kind:?} @ {reach:?} refused live"
                );

                // Direct signed PinSet folds as Pending (no Pin row written).
                let direct = lab.sign(
                    dev,
                    ACT_SET,
                    SettingActPayload {
                        writes: vec![SlotWrite::pin_set(
                            key.clone(),
                            slot_a,
                            &Value::Int(attempt_val),
                            Vec::new(),
                        )],
                    }
                    .encode(),
                    None,
                );
                assert_eq!(lab.receive(direct), Verdict::Counted);
                let rev = pin_rev(&lab.gate, key.clone(), slot_a);
                assert_eq!(
                    rev.value, None,
                    "{subject_name} signed Pin under {kind:?} @ {reach:?} must not take effect"
                );
                assert_eq!(rev.standing, SlotStanding::Pending);
                assert_eq!(
                    read_in_force(&mut lab, place_a, key.clone()).value,
                    Value::Int(1_000)
                );

                release_limit(&mut lab, &mut seq, lim);
            }
        }
    }

    // After Limits are released, Alice and Owner2 write Pins cleanly again.
    done(lab.call_at(
        &alice,
        setting::SET,
        &SlotValue::pin(ORDERED_NORMAL_KEY, slot_a, Value::Int(4_500)),
        place_a,
    ));
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY).value,
        Value::Int(4_500)
    );
    done(lab.call_at(
        &owner2,
        setting::SET,
        &SlotValue::pin(ORDERED_RISKY_KEY, slot_a, Value::Int(4_500)),
        place_a,
    ));
    assert_eq!(
        read_in_force(&mut lab, place_a, ORDERED_RISKY_KEY).value,
        Value::Int(4_500)
    );

    // 2. Corrupt/unreadable Pin row fails closed to `strictest` (0) with Source::Unreadable
    //    and SlotStanding::Unreadable (`SG-2`).
    let corrupt_key = core_setting::pin_value_row_key(&ORDERED_NORMAL_KEY, &slot_a);
    let corrupt_draft = Draft {
        key: corrupt_key,
        kind: core_setting::KIND_VALUE,
        place: core_setting::store_place(&slot_a),
        body: vec![0xff, 0x00, 0xde, 0xad],
        readers: None,
    };
    lab.plant(Batch::new().put(corrupt_draft));

    let fail_closed = read_in_force(&mut lab, place_a, ORDERED_NORMAL_KEY);
    assert_eq!(
        (fail_closed.value, fail_closed.source, fail_closed.standing),
        (
            Value::Int(0),
            Source::Unreadable(Some(slot_a)),
            SlotStanding::Unreadable
        ),
        "corrupt Pin row must fail closed to strictest (0) with Source::Unreadable"
    );
}

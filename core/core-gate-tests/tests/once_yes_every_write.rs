//! Signed once-yes on every write across multi-machine vaults (`TO-THE-OPERATOR-20261223-0240`):
//! - Both pack writes and direct core writes (including `scope.add_to_room` and `machine.set_name`)
//!   offer ApproveOnce (default), ApproveAlways, and Deny on two-machine vaults.
//! - Answering once signs a `checkin.once_yes` act binding that single held act; both machines'
//!   folds read the `(once-yes, target-act)` pair and count that exact one act cleanly.
//! - Both the Owner (including a second Owner) and the next holder up the grant chain (on the
//!   Check-in ladder) can answer once, always/stop-asking, and deny.
//! - Strictly single-use and authority-bound: asking the same write again asks again; replaying
//!   or widening a spent once-yes or signing one without authority counts for nothing on every
//!   machine.

mod laboratory;

use core_base::fingerprint::Id;
use core_checkin::words::{ANSWERER_WOULD_ASK, NOT_ON_RUNG, OWN_ASK};
use core_checkin::{ACT_ONCE_YES, AskId, AskState, OnceYes, Reply, RungKind, read_ask};
use core_decls::grant::{EndChoice, GrantKind, Reach, powers};
use core_gate::Gate;
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd,
};
use core_gate::core_body::part_b::checkin::ANSWER;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::core_body::part_b::opening_request::OpeningOutcome;
use core_gate::open::vault_place;
use core_gate::words::OPENING_REQUIRED;
use core_gate_read::opening::OnceTarget;
use core_gate_read::opening::OpeningChoice::{ApproveAlways, ApproveOnce, Deny};
use core_machine::MachineId;
use core_people::words::NOT_OWNER_GRADE;
use core_replica::{Unit, encode as encode_unit};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{RowKey, View};
use core_scope::acts::{ACT_ROOM_LINE, line_payload};
use core_scope::room::{RoomRoster, RoomState};
use core_scope::words::NOT_A_MEMBER;
use core_scope::{Actor, ActorKind, TABLE_ROOM, VaultStanding};
use core_vault::{SignedAct, Verdict, log};
use laboratory::*;

fn room_place(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..vault_place()
    }
}

fn roster_on(gate: &Gate, room: Id) -> RoomRoster {
    let row = gate
        .store
        .snapshot()
        .get(&RowKey::by_id(TABLE_ROOM, room))
        .expect("room row");
    RoomRoster::from_bytes(&row.body).expect("valid room roster")
}

fn receive_on(gate: &mut Gate, act: SignedAct, ms: u64) -> Verdict {
    let act_id = act.id();
    let from = MachineId(id("peer-feed"));
    gate.receive(from, vec![encode_unit(&Unit::Act(act))], at(ms));
    log::verdict(&gate.store.snapshot(), &act_id).expect("verdict recorded")
}

/// On a two-machine vault, an agent asking for a pack write and a direct core write
/// (`scope.add_to_room`, plus `machine.set_name`) gets ApproveOnce (default), ApproveAlways, and
/// Deny offered to every Owner; answering once lands each act once, both machines' folds count
/// both cleanly (including after reopen), and asking again asks again.
#[test]
fn two_machine_once_yes_counts_for_pack_and_direct_core_writes_by_owner() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();
    let second_owner = lab.second_owner("Bea");
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let kael = lab.let_in("Kael", &[powers::READ]);
    let milo = lab.let_in("Milo", &[powers::READ]);
    let agent = lab.let_in_agent("Eve", &[WRITE, powers::WORK, SET_NAME]);

    let at_room = room_place("team-room");
    let room: Id = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, at_room)).0);

    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);

    // 1. Direct calls are closed without an Owner opening.
    assert_eq!(
        refused(lab.call(&agent, WRITE, &"pack-once")).word,
        OPENING_REQUIRED
    );
    let add_kael = RoomAdd {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: None,
    };
    assert_eq!(
        refused(lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room)).word,
        OPENING_REQUIRED
    );

    // 2. Agent requests openings for BOTH the pack write and the direct core write.
    let (pack_req, pack_held) = lab.asks_opening(&agent, &WRITE, Some("pack-once"));
    let (core_req, core_held) = lab.asks_opening_at(&agent, &ADD_TO_ROOM, &add_kael, at_room);

    // Both Owners see BOTH asks with ApproveOnce (default/first), ApproveAlways, and Deny.
    for who in [OWNER, Some(&second_owner)] {
        let asks = lab.openings_asked(who);
        assert_eq!(asks.len(), 2, "both asks visible to every Owner");
        for verb in [WRITE, ADD_TO_ROOM] {
            let key = opening_of(&verb).0;
            let asked = asks.iter().find(|p| p.key == key).expect("ask present");
            assert_eq!(
                asked.choices[0].choice, ApproveOnce,
                "ApproveOnce is offered first (default) for {verb}"
            );
            for choice in [ApproveOnce, ApproveAlways, Deny] {
                assert!(
                    asked.choices.iter().any(|c| c.choice == choice),
                    "{choice:?} offered for {verb}"
                );
            }
        }
    }

    // 3. First Owner approves the pack write once; second Owner approves the direct core write once.
    let pack_asked = lab.asked(&WRITE);
    let core_asked = lab
        .openings_asked(&second_owner)
        .into_iter()
        .find(|p| p.key == opening_of(&ADD_TO_ROOM).0)
        .unwrap();
    let grants_before = lab.gate.folded.grant.standing_of(&agent.holder()).len();

    done(lab.choose(OWNER, &pack_asked, ApproveOnce));
    done(lab.choose(&second_owner, &core_asked, ApproveOnce));

    // Both signed once-yes acts landed in the authority log, and no standing Grant was added.
    assert!(lab.gate.folded.once_yes.for_ask(&pack_asked.ask).is_some());
    assert!(lab.gate.folded.once_yes.for_ask(&core_asked.ask).is_some());
    assert_eq!(
        lab.gate.folded.grant.standing_of(&agent.holder()).len(),
        grants_before
    );

    // Tick runs the pack write immediately and stages the agent's device signature for the core act.
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(lab.marked("pack-once"), Some(agent.holder()));
    assert_eq!(
        read_ask(&lab.rows(), pack_asked.ask).unwrap().0.state,
        AskState::Spent
    );
    refused(lab.resume(pack_held));

    // Agent re-tells the direct core write request to sign `scope.room.line` with its own key.
    let (core_out, core_receipt) = done(lab.tell(&agent, &core_req));
    let OpeningOutcome::TargetDone { verb, grant, .. } = decode(&core_out) else {
        panic!("expected TargetDone for scope.add_to_room");
    };
    assert_eq!((verb, grant), (ADD_TO_ROOM, None));
    assert_eq!(core_receipt.actor, agent.holder());
    assert_eq!(core_receipt.acts.len(), 1);
    let room_line_act = core_receipt.acts[0];
    assert_eq!(
        roster_on(&lab.gate, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&core_asked.ask)
            .and_then(|e| e.spent_by),
        Some(room_line_act.0)
    );
    assert_eq!(
        read_ask(&lab.rows(), core_asked.ask).unwrap().0.state,
        AskState::Spent
    );
    refused(lab.resume(core_held));

    // Direct core write `machine.set_name` also works once on the two-machine vault.
    let rename = NameArgs {
        machine: lab.machine(),
        name: "Workshop".into(),
    };
    let (rename_req, _) = lab.asks_opening_at(&agent, &SET_NAME, &rename, vault_place());
    let rename_asked = lab.asked(&SET_NAME);
    assert_eq!(rename_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &rename_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (rename_out, rename_receipt) = done(lab.tell(&agent, &rename_req));
    assert!(matches!(
        decode::<OpeningOutcome>(&rename_out),
        OpeningOutcome::TargetDone { verb, grant: None, .. } if verb == SET_NAME
    ));
    assert_eq!(
        lab.gate.folded.machine.display_name(&lab.machine()),
        Some("Workshop")
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&rename_asked.ask)
            .and_then(|e| e.spent_by),
        Some(rename_receipt.acts[0].0)
    );

    // 4. Exchange with Machine 2: BOTH machines' folds count all three cleanly.
    lab.exchange(&mut peer);
    assert_eq!(
        peer.store
            .snapshot()
            .get(&marker("pack-once"))
            .and_then(|r| r.read::<core_decls::grant::Holder>()),
        Some(agent.holder())
    );
    assert_eq!(
        roster_on(&peer, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        peer.folded
            .scope
            .rooms
            .get(&room)
            .unwrap()
            .state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        peer.folded
            .once_yes
            .for_ask(&core_asked.ask)
            .and_then(|e| e.spent_by),
        Some(room_line_act.0)
    );
    assert_eq!(
        peer.folded.machine.display_name(&lab.machine()),
        Some("Workshop")
    );
    assert_eq!(
        peer.folded
            .once_yes
            .for_ask(&rename_asked.ask)
            .and_then(|e| e.spent_by),
        Some(rename_receipt.acts[0].0)
    );

    // Reopening Machine 1 refolds the full log identically.
    let mut lab = lab.reopen();
    assert_eq!(
        roster_on(&lab.gate, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        lab.gate.folded.machine.display_name(&lab.machine()),
        Some("Workshop")
    );
    assert_eq!(done(lab.tell(&agent, &pack_req)).0.len(), 0);
    assert_eq!(done(lab.tell(&agent, &core_req)).0.len(), 0);

    // 5. Asking the exact same writes again MUST ask again (strictly single-use).
    assert_eq!(
        refused(lab.call(&agent, WRITE, &"pack-once")).word,
        OPENING_REQUIRED
    );
    let add_milo = RoomAdd {
        room,
        who: milo.person.0,
        history: History::FromNow,
        role: None,
    };
    assert_eq!(
        refused(lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room)).word,
        OPENING_REQUIRED
    );
    assert_eq!(
        refused(lab.call_at(&agent, ADD_TO_ROOM, &add_milo, at_room)).word,
        OPENING_REQUIRED
    );
    assert_eq!(
        refused(lab.call(&agent, SET_NAME, &rename)).word,
        OPENING_REQUIRED
    );

    // New requests hold fresh asks.
    lab.asks_opening(&agent, &WRITE, Some("pack-again"));
    lab.asks_opening_at(&agent, &ADD_TO_ROOM, &add_milo, at_room);
    assert_eq!(lab.openings_asked(OWNER).len(), 2);
}

/// On a two-machine vault, a non-Owner next holder up the grant chain (`RungKind::Holders`) is
/// asked for both a pack write and a direct core write (`scope.add_to_room`) made by an agent
/// holding only proposal standing (no execution power), can choose ApproveOnce, StopAsking
/// (on unguarded asks), or Deny, lands each act once across both machines' folds, and a repeat
/// asks again.
#[test]
fn two_machine_once_yes_answered_by_next_holder_up_the_grant_chain() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();
    lab.open_to_all(&WRITE, true);
    lab.open_to_all(&ADD_TO_ROOM, true);

    // Hana is NOT an Owner; she holds the ordinary powers with NeverAsk (next holder up the chain).
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK, WRITE, ANSWER]);
    let outsider = lab.let_in("Dan", &[powers::READ, ANSWER]);
    let kael = lab.let_in("Kael", &[powers::READ]);
    let milo = lab.let_in("Milo", &[powers::READ]);

    let at_room = room_place("holder-room");
    let room: Id = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, at_room)).0);

    // Eve (agent) holds ONLY a Proposal grant (no autonomous execution power for either write).
    let agent = lab.let_in_agent("Eve", &[]);
    let mut proposal = grant_of(agent.holder(), &[WRITE, powers::WORK]);
    proposal.kind = GrantKind::Proposal {
        end: EndChoice::Never,
    };
    lab.owner(GIVE, &proposal);

    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);

    // Agent calls BOTH the pack write and `scope.add_to_room`: both hold on the ladder with Hana
    // on rung 0 (`RungKind::Holders`, next holder up the grant chain).
    let pack_frame = lab.frame(&WRITE, encode(&"chain-pack"), vault_place());
    let pack_req = lab.request(WRITE, pack_frame, vault_place());
    let pack_held = held(lab.tell(&agent, &pack_req)).0;

    let add_kael = RoomAdd {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: None,
    };
    let core_frame = lab.frame(&ADD_TO_ROOM, encode(&add_kael), at_room);
    let core_req = lab.request(ADD_TO_ROOM, core_frame, at_room);
    let core_held = held(lab.tell(&agent, &core_req)).0;

    // Hana sees BOTH asks on the Holders rung; outsider sees none and cannot answer.
    let hana_asks = lab.asks(&hana);
    assert_eq!(hana_asks.len(), 2);
    assert!(hana_asks.iter().all(|a| {
        let row = read_ask(&lab.rows(), a.ask).unwrap().0;
        row.rungs[a.rung as usize].kind == RungKind::Holders
    }));
    assert!(lab.asks(&outsider).is_empty());
    assert_eq!(
        refused(lab.answer(&outsider, pack_held, Reply::ApproveOnce)).word,
        NOT_ON_RUNG
    );

    // Deny works for Hana on a third write ask.
    let deny_held = held(lab.call(&agent, WRITE, &"chain-deny")).0;
    done(lab.answer(&hana, deny_held, Reply::Deny));
    assert!(lab.tick().refused.is_empty());
    assert_eq!(lab.marked("chain-deny"), None);

    // ApproveOnce by Hana (next holder up the grant chain) signs `checkin.once_yes` and lands BOTH
    // writes cleanly across both machines' folds.
    let pack_ask_id = core_gate::call::read_held(&lab.rows(), &pack_held)
        .unwrap()
        .0
        .ask;
    let core_ask_id = core_gate::call::read_held(&lab.rows(), &core_held)
        .unwrap()
        .0
        .ask;
    done(lab.answer(&hana, pack_held, Reply::ApproveOnce));
    done(lab.answer(&hana, core_held, Reply::ApproveOnce));
    let hana_pack_once = lab
        .gate
        .folded
        .once_yes
        .for_ask(&pack_ask_id)
        .expect("pack once_yes");
    assert_eq!(
        (hana_pack_once.approver, hana_pack_once.approver_is_owner),
        (hana.person, false)
    );
    let hana_core_once = lab
        .gate
        .folded
        .once_yes
        .for_ask(&core_ask_id)
        .expect("core once_yes");
    assert_eq!(
        (hana_core_once.approver, hana_core_once.approver_is_owner),
        (hana.person, false)
    );
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(lab.marked("chain-pack"), Some(agent.holder()));

    // Agent completes its device signature for `scope.room.line` and both machines fold & spend
    // Hana's signed `checkin.once_yes` cleanly.
    let (_, core_rec) = done(lab.tell(&agent, &core_req));
    assert_eq!(core_rec.acts.len(), 1);
    assert_eq!(
        roster_on(&lab.gate, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&core_ask_id)
            .and_then(|e| e.spent_by),
        Some(core_rec.acts[0].0)
    );

    lab.exchange(&mut peer);
    assert_eq!(
        peer.store
            .snapshot()
            .get(&marker("chain-pack"))
            .and_then(|r| r.read::<core_decls::grant::Holder>()),
        Some(agent.holder())
    );
    assert_eq!(
        roster_on(&peer, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        peer.folded
            .once_yes
            .for_ask(&core_ask_id)
            .and_then(|e| e.spent_by),
        Some(core_rec.acts[0].0)
    );

    // Asking the exact same writes again holds again (strictly single-use).
    let pack_again = held(lab.call(&agent, WRITE, &"chain-pack-2")).0;
    let add_milo = RoomAdd {
        room,
        who: milo.person.0,
        history: History::FromNow,
        role: None,
    };
    let core_again = held(lab.call_at(&agent, ADD_TO_ROOM, &add_milo, at_room)).0;
    assert_eq!(lab.asks(&hana).len(), 2);

    // Once Hana loses her standing Grant, she can no longer answer.
    let hana_grants: Vec<_> = lab
        .gate
        .folded
        .grant
        .standing_of(&hana.holder())
        .into_iter()
        .map(|g| g.id)
        .collect();
    for g in hana_grants {
        lab.take_back(g);
    }
    // Keep only `checkin.answer` so Hana reaches Check-in without holding the write powers.
    lab.give(hana.holder(), &[ANSWER]);
    assert_eq!(
        refused(lab.answer(&hana, pack_again, Reply::ApproveOnce)).word,
        ANSWERER_WOULD_ASK
    );
    assert_eq!(
        refused(lab.answer(&hana, core_again, Reply::ApproveOnce)).word,
        ANSWERER_WOULD_ASK
    );

    // StopAsking (approve-and-stop-asking) also works for an ordinary Mode::AlwaysAsk write
    // answered by the next holder up the grant chain.
    let helper = lab.let_in("Nora", &[WRITE, ANSWER]);
    let worker = lab.let_in_agent("Scout", &[WRITE]);
    lab.asks_first(worker.person, true);
    let stop_held = held(lab.call(&worker, WRITE, &"chain-always-1")).0;
    done(lab.answer(&helper, stop_held, Reply::StopAsking));
    assert!(lab.tick().refused.is_empty());
    assert_eq!(lab.marked("chain-always-1"), Some(worker.holder()));
    // Second call now runs without asking thanks to Nora's StopAsking settlement.
    done(lab.call(&worker, WRITE, &"chain-always-2"));
    assert_eq!(lab.marked("chain-always-2"), Some(worker.holder()));
}

/// Security invariants of signed once-yes in the fold on BOTH machines:
/// 1. A once-yes from a non-Owner or self-signer counts for nothing on every machine, and any
///    target act descending from it counts for nothing too.
/// 2. A valid Owner once-yes authorizes ONLY its exact bound `(verb, target_digest)` once:
///    reusing it for a different member, role, history, or verb, OR signing a second act with the
///    same once-yes, counts for nothing on every machine.
/// 3. If the approving Owner loses Owner standing before the target act is signed, the target act
///    counts for nothing on every machine.
#[test]
fn signed_once_yes_rejects_unauthorized_signers_widening_reuse_and_demoted_approver_on_both_machines()
 {
    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let outsider = lab.let_in("Mallory", &[powers::READ, powers::WORK]);
    let bea = lab.second_owner("Bea");
    let kael = lab.let_in("Kael", &[powers::READ]);
    let milo = lab.let_in("Milo", &[powers::READ]);
    let agent = lab.let_in_agent("Eve", &[powers::WORK]);

    let at_room = room_place("sec-room");
    let room: Id = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, at_room)).0);

    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);

    let eve_actor = Actor {
        who: agent.person.0,
        kind: ActorKind::Agent,
    };
    let add_power = core_grant::judge::setting_key_power(&opening_of(&ADD_TO_ROOM).0)
        .expect("setting key power for scope.add_to_room");
    let kael_digest = OnceTarget::ScopeAddToRoom {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: core_scope::roles::MEMBER,
    }
    .digest();

    // 1. Non-Owner (Mallory) and self-signer (Eve) signing `checkin.once_yes` are rejected on both.
    let forged_payload = OnceYes {
        ask: AskId(id("forged-ask")),
        held_act: id("forged-held"),
        effect: id("forged-effect"),
        requester: agent.person,
        verb: ADD_TO_ROOM,
        power: add_power.clone(),
        opening_key: Some(opening_of(&ADD_TO_ROOM).0),
        reach: Reach::At(at_room),
        target_digest: kael_digest,
        program: false,
    };
    let forged_by_mallory = lab.sign(&outsider, ACT_ONCE_YES, encode(&forged_payload), None);
    assert_eq!(
        lab.receive(forged_by_mallory.clone()),
        Verdict::CountsForNothing(NOT_OWNER_GRADE)
    );
    assert_eq!(
        receive_on(&mut peer, forged_by_mallory, lab.next().recording.0),
        Verdict::CountsForNothing(NOT_OWNER_GRADE)
    );

    let mut self_payload = forged_payload.clone();
    self_payload.ask = AskId(id("self-ask"));
    self_payload.held_act = id("self-held");
    let self_yes = lab.sign(&agent, ACT_ONCE_YES, encode(&self_payload), None);
    assert_eq!(
        lab.receive(self_yes.clone()),
        Verdict::CountsForNothing(NOT_OWNER_GRADE)
    );
    assert_eq!(
        receive_on(&mut peer, self_yes, lab.next().recording.0),
        Verdict::CountsForNothing(NOT_OWNER_GRADE)
    );

    // Even an Owner cannot sign a non-program opening once-yes for themself.
    let mut bea_self = forged_payload.clone();
    bea_self.ask = AskId(id("bea-self-ask"));
    bea_self.held_act = id("bea-self-held");
    bea_self.requester = bea.person;
    let bea_self_act = lab.sign(&bea, ACT_ONCE_YES, encode(&bea_self), None);
    assert_eq!(
        lab.receive(bea_self_act.clone()),
        Verdict::CountsForNothing(OWN_ASK)
    );
    assert_eq!(
        receive_on(&mut peer, bea_self_act, lab.next().recording.0),
        Verdict::CountsForNothing(OWN_ASK)
    );

    // 2. Valid Owner once-yes for adding Kael (FromNow, MEMBER) cannot authorize Milo, Admin role,
    //    Full history, or a different verb (remove/set_role), and cannot be reused after spending.
    let valid_once = OnceYes {
        ask: AskId(id("valid-ask-1")),
        held_act: id("valid-held-1"),
        effect: id("valid-effect-1"),
        requester: agent.person,
        verb: ADD_TO_ROOM,
        power: add_power.clone(),
        opening_key: Some(opening_of(&ADD_TO_ROOM).0),
        reach: Reach::At(at_room),
        target_digest: kael_digest,
        program: false,
    };
    let once_act = lab.sign(&bea, ACT_ONCE_YES, encode(&valid_once), None);
    assert_eq!(lab.receive(once_act.clone()), Verdict::Counted);
    assert_eq!(
        receive_on(&mut peer, once_act.clone(), lab.next().recording.0),
        Verdict::Counted
    );

    let r = roster_on(&lab.gate, room);
    let t0 = Moment(lab.next().authority.0);
    let wrong_member = r
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            milo.person.0,
            History::FromNow,
            None,
            t0,
        )
        .unwrap()
        .line;
    let wrong_role = r
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            kael.person.0,
            History::FromNow,
            Some(core_scope::roles::ADMIN),
            t0,
        )
        .unwrap()
        .line;
    let wrong_history = r
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            kael.person.0,
            History::Full,
            None,
            t0,
        )
        .unwrap()
        .line;
    let wrong_verb_role = r
        .set_role_by(
            &eve_actor,
            VaultStanding::Owner,
            hana.person.0,
            core_scope::roles::MEMBER,
            t0,
        )
        .unwrap()
        .line;
    let wrong_verb_remove = r
        .remove_by(&eve_actor, VaultStanding::Owner, hana.person.0, t0)
        .unwrap()
        .line;

    for bad_line in [
        wrong_member,
        wrong_role,
        wrong_history,
        wrong_verb_role,
        wrong_verb_remove,
    ] {
        let bad_act = lab.sign(&agent, ACT_ROOM_LINE, line_payload(room, &bad_line), None);
        assert_eq!(
            lab.receive(bad_act.clone()),
            Verdict::CountsForNothing(NOT_A_MEMBER)
        );
        assert_eq!(
            receive_on(&mut peer, bad_act, lab.next().recording.0),
            Verdict::CountsForNothing(NOT_A_MEMBER)
        );
    }

    // Now the exact bound act counts once on both machines and spends the once-yes.
    let exact_line = r
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            kael.person.0,
            History::FromNow,
            None,
            t0,
        )
        .unwrap()
        .line;
    let exact_act = lab.sign(&agent, ACT_ROOM_LINE, line_payload(room, &exact_line), None);
    assert_eq!(lab.receive(exact_act.clone()), Verdict::Counted);
    assert_eq!(
        receive_on(&mut peer, exact_act.clone(), lab.next().recording.0),
        Verdict::Counted
    );
    assert_eq!(
        roster_on(&lab.gate, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        roster_on(&peer, room).state_of(&kael.person.0),
        RoomState::In
    );

    // Reusing the spent once-yes on a second signed act (even after Kael is removed by Hana) fails.
    done(lab.call_at(
        &hana,
        REMOVE_FROM_ROOM,
        &core_gate::core_body::part_a::scope::RoomMember {
            room,
            who: kael.person.0,
        },
        at_room,
    ));
    lab.exchange(&mut peer);
    let r2 = roster_on(&lab.gate, room);
    let replay_line = r2
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            kael.person.0,
            History::FromNow,
            None,
            Moment(lab.next().authority.0),
        )
        .unwrap()
        .line;
    let replay_act = lab.sign(
        &agent,
        ACT_ROOM_LINE,
        line_payload(room, &replay_line),
        None,
    );
    assert_eq!(
        lab.receive(replay_act.clone()),
        Verdict::CountsForNothing(NOT_A_MEMBER)
    );
    assert_eq!(
        receive_on(&mut peer, replay_act, lab.next().recording.0),
        Verdict::CountsForNothing(NOT_A_MEMBER)
    );

    // 3. Approver demoted from Owner BEFORE the target act is signed: target act counts for nothing
    //    on BOTH machines!
    let milo_digest = OnceTarget::ScopeAddToRoom {
        room,
        who: milo.person.0,
        history: History::FromNow,
        role: core_scope::roles::MEMBER,
    }
    .digest();
    let bea_once = OnceYes {
        ask: AskId(id("bea-demoted-ask")),
        held_act: id("bea-demoted-held"),
        effect: id("bea-demoted-effect"),
        requester: agent.person,
        verb: ADD_TO_ROOM,
        power: add_power.clone(),
        opening_key: Some(opening_of(&ADD_TO_ROOM).0),
        reach: Reach::At(at_room),
        target_digest: milo_digest,
        program: false,
    };
    let bea_once_act = lab.sign(&bea, ACT_ONCE_YES, encode(&bea_once), None);
    assert_eq!(lab.receive(bea_once_act), Verdict::Counted);
    let bea_owner_grant = lab.gate.folded.grant.standing_of(&bea.holder())[0].id;
    lab.take_back(bea_owner_grant);
    lab.exchange(&mut peer);

    let r3 = roster_on(&lab.gate, room);
    let after_demotion_line = r3
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            milo.person.0,
            History::FromNow,
            None,
            Moment(lab.next().authority.0),
        )
        .unwrap()
        .line;
    let after_demotion_act = lab.sign(
        &agent,
        ACT_ROOM_LINE,
        line_payload(room, &after_demotion_line),
        None,
    );
    assert_eq!(
        lab.receive(after_demotion_act.clone()),
        Verdict::CountsForNothing(NOT_A_MEMBER)
    );
    assert_eq!(
        receive_on(&mut peer, after_demotion_act, lab.next().recording.0),
        Verdict::CountsForNothing(NOT_A_MEMBER)
    );
    assert_eq!(
        roster_on(&lab.gate, room).state_of(&milo.person.0),
        RoomState::NotIn
    );
    assert_eq!(
        roster_on(&peer, room).state_of(&milo.person.0),
        RoomState::NotIn
    );

    // 4. Concurrent double-spend attempt from two keys of the same requester descending from one
    //    valid Owner once-yes: in opposite arrival orders across the two machines, at most ONE
    //    act counts, both machines agree on the exact winner, and the second counts for nothing.
    let agent_dev2 = Device::new(agent.person);
    let enrol_draft = core_people::keys::enrol_key(
        &lab.gate.folded.people,
        agent.person,
        agent_dev2.public(),
        core_people::acts::KeyClass::Device,
        Some(agent_dev2.possession(&lab.gate, agent.person, core_people::acts::KeyClass::Device)),
    )
    .unwrap();
    let enrol_act = lab.sign(&agent, enrol_draft.kind, enrol_draft.payload, None);
    assert_eq!(lab.receive(enrol_act), Verdict::Counted);
    let race_once = OnceYes {
        ask: AskId(id("race-ask")),
        held_act: id("race-held"),
        effect: id("race-effect"),
        requester: agent.person,
        verb: ADD_TO_ROOM,
        power: add_power.clone(),
        opening_key: Some(opening_of(&ADD_TO_ROOM).0),
        reach: Reach::At(at_room),
        target_digest: milo_digest,
        program: false,
    };
    let race_once_act = lab.owner_signs(ACT_ONCE_YES, &race_once);
    lab.exchange(&mut peer);
    let shared_heads = log::heads(&lab.rows());
    let r4 = roster_on(&lab.gate, room);
    let line_a = r4
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            milo.person.0,
            History::FromNow,
            None,
            Moment(lab.next().authority.0),
        )
        .unwrap()
        .line;
    let line_b = r4
        .add_by(
            &eve_actor,
            VaultStanding::Owner,
            milo.person.0,
            History::FromNow,
            None,
            Moment(lab.next().authority.0),
        )
        .unwrap()
        .line;
    let act_a = lab.sign(
        &agent,
        ACT_ROOM_LINE,
        line_payload(room, &line_a),
        Some(shared_heads.clone()),
    );
    let act_b = lab.sign(
        &agent_dev2,
        ACT_ROOM_LINE,
        line_payload(room, &line_b),
        Some(shared_heads),
    );
    // Machine 1 receives A then B; Machine 2 receives B then A.
    let _ = lab.receive(act_a.clone());
    let _ = lab.receive(act_b.clone());
    let _ = receive_on(&mut peer, act_b.clone(), lab.next().recording.0);
    let _ = receive_on(&mut peer, act_a.clone(), lab.next().recording.0);
    let v1_a = log::verdict(&lab.rows(), &act_a.id()).unwrap();
    let v1_b = log::verdict(&lab.rows(), &act_b.id()).unwrap();
    let v2_a = log::verdict(&peer.store.snapshot(), &act_a.id()).unwrap();
    let v2_b = log::verdict(&peer.store.snapshot(), &act_b.id()).unwrap();
    assert_eq!(
        (&v1_a, &v1_b),
        (&v2_a, &v2_b),
        "both machines agree on the winner"
    );
    let counted = [v1_a, v1_b]
        .iter()
        .filter(|v| **v == Verdict::Counted)
        .count();
    let refused_count = [v2_a, v2_b]
        .iter()
        .filter(|v| **v == Verdict::CountsForNothing(NOT_A_MEMBER))
        .count();
    assert_eq!((counted, refused_count), (1, 1));
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .get(&race_once_act.0)
            .and_then(|e| e.spent_by),
        peer.folded
            .once_yes
            .get(&race_once_act.0)
            .and_then(|e| e.spent_by)
    );
}

/// On a hosted vault before an owner key is enrolled, the first Owner answering `ApproveOnce` by
/// fresh sign-in + sudo signs a `SudoMark` parent + `checkin.once_yes` via the host key, lands
/// the direct core write once across both machines' folds, and requires a fresh ask on repeat.
#[test]
fn hosted_owner_sign_in_sudo_signs_once_yes_for_direct_core_write() {
    let mut lab = Lab::hosted_with_door();
    lab.people_move_without_an_ask();
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let kael = lab.let_in("Kael", &[powers::READ]);
    let agent = lab.let_in_agent("Eve", &[powers::WORK]);
    let at_room = room_place("hosted-room");
    let room: Id = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, at_room)).0);
    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);

    let add_kael = RoomAdd {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: None,
    };
    let (core_req, _) = lab.asks_opening_at(&agent, &ADD_TO_ROOM, &add_kael, at_room);
    let asked = lab.asked(&ADD_TO_ROOM);
    assert_eq!(asked.choices[0].choice, ApproveOnce);

    lab.open_sudo();
    done(lab.choose(OWNER, &asked, ApproveOnce));
    assert!(lab.gate.folded.once_yes.for_ask(&asked.ask).is_some());
    assert!(lab.tick().refused.is_empty());

    let (core_out, _) = done(lab.tell(&agent, &core_req));
    assert!(matches!(
        decode::<OpeningOutcome>(&core_out),
        OpeningOutcome::TargetDone { verb, grant: None, .. } if verb == ADD_TO_ROOM
    ));
    lab.exchange(&mut peer);
    assert_eq!(
        roster_on(&peer, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        refused(lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room)).word,
        OPENING_REQUIRED
    );
}

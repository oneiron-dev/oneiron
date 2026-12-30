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

#[path = "../laboratory/mod.rs"]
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

    // 1. Direct calls without an act power enter missing-power Check-in directly.
    let w_closed = lab.call(&agent, WRITE, &"pack-once");
    lab.assert_held_for_power(w_closed, &WRITE);
    let add_kael = RoomAdd {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: None,
    };
    let a_closed = lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room);
    lab.assert_held_for_power(a_closed, &ADD_TO_ROOM);

    // 2. Agent requests openings for BOTH the pack write and the direct core write.
    let (pack_req, pack_held) = lab.asks_opening(&agent, &WRITE, Some("pack-once"));
    let (core_req, core_held) = lab.asks_opening_at(&agent, &ADD_TO_ROOM, &add_kael, at_room);

    // Both Owners see BOTH asks with ApproveOnce (default/first), ApproveAlways, and Deny.
    for who in [OWNER, Some(&second_owner)] {
        let asks = lab.openings_asked(who);
        assert_eq!(asks.len(), 2, "both asks visible to every Owner");
        for verb in [WRITE, ADD_TO_ROOM] {
            let key = opening_of(&verb).1;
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
        .find(|p| p.key == opening_of(&ADD_TO_ROOM).1)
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
    let w_again = lab.call(&agent, WRITE, &"pack-once");
    lab.assert_held_for_power(w_again, &WRITE);
    let add_milo = RoomAdd {
        room,
        who: milo.person.0,
        history: History::FromNow,
        role: None,
    };
    let k_again = lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room);
    lab.assert_held_for_power(k_again, &ADD_TO_ROOM);
    let m_again = lab.call_at(&agent, ADD_TO_ROOM, &add_milo, at_room);
    lab.assert_held_for_power(m_again, &ADD_TO_ROOM);
    let s_again = lab.call(&agent, SET_NAME, &rename);
    lab.assert_held_for_power(s_again, &SET_NAME);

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

    // Hana is NOT an Owner; she holds `MEMBER` + ordinary powers with NeverAsk (next holder up the chain).
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK, WRITE, ANSWER]);
    lab.give_role(hana.holder(), core_decls::grant::roles::MEMBER);
    let outsider = lab.let_in("Dan", &[powers::READ, ANSWER]);
    let kael = lab.let_in("Kael", &[powers::READ]);
    let milo = lab.let_in("Milo", &[powers::READ]);

    let at_room = room_place("holder-room");
    let room: Id = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, at_room)).0);

    // Eve (agent) holds ONLY a Proposal grant (no autonomous execution power).
    let agent = lab.let_in_agent("Eve", &[]);
    let mut proposal = grant_of(
        agent.holder(),
        &[
            WRITE,
            powers::WORK,
            opening_of(&WRITE).1,
            opening_of(&ADD_TO_ROOM).1,
        ],
    );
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
    lab.give_role(helper.holder(), core_decls::grant::roles::MEMBER);
    let worker = lab.let_in_agent("Scout", &[WRITE]);
    lab.give_role(worker.holder(), core_decls::grant::roles::MEMBER);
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
    let repeat = lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room);
    lab.assert_held_for_power(repeat, &ADD_TO_ROOM);
}
/// Finding 1 regression proof: when `owner_open == false` on `scope.add_to_room` and
/// `machine.set_name`, an ordinary Check-in `ApproveOnce` (producing `checkin.once_yes` with
/// `opening_key: None`) — whether signed by a live Owner OR by a non-Owner who holds a personal
/// `Named` opening grant — MUST NOT bypass the closed `owner_open` gate:
/// - Gate refuses resume with `OPENING_REQUIRED`, AND
/// - Directly signing and submitting `ACT_ROOM_LINE` / `KIND_NAME_SET` to BOTH machines'
///   `receive()` is rejected (`CountsForNothing`) and leaves `checkin.once_yes` unspent!
#[test]
fn closed_owner_open_gate_cannot_be_bypassed_by_ordinary_approve_once() {
    use core_machine::DisplayName;
    use core_machine::acts::{KIND_NAME_SET, NameSet};

    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();

    let kael = lab.let_in("Kael", &[powers::READ]);
    let milo = lab.let_in("Milo", &[powers::READ]);
    // Hana starts without `core.work` so Owner stands on rung 0 for the Owner-answered ask first;
    // then Hana receives `core.work` plus a personal `Named` opening for `scope.add_to_room`
    // (her personal `Named` grant must NEVER open the gate for Eve!).
    let hana = lab.let_in("Hana", &[powers::READ, ANSWER]);

    // Eve holds `MEMBER` + `SET_NAME` under `Mode::AlwaysAsk`, so opening `ADD_TO_ROOM` and
    // `SET_NAME` on `MEMBER` parks both as ordinary Check-in asks, and closing them on `MEMBER`
    // closes both gates before anyone answers.
    let agent = lab.let_in_agent("Eve", &[SET_NAME]);
    lab.give_role(agent.holder(), core_decls::grant::roles::MEMBER);
    lab.asks_first(agent.person, true);
    lab.mode(
        core_checkin::Whom::Person(agent.person),
        core_checkin::Subject::Class(core_checkin::classes::MEMBER_ADD),
        core_checkin::Mode::AlwaysAsk,
    );

    let at_room = room_place("closed-gate-room");
    let room: Id = decode(&done(lab.call_at(OWNER, MAKE_ROOM, &Nothing, at_room)).0);

    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);

    // Temporarily open both keys so Eve's calls pass `before_wait` and park as genuine ordinary
    // Check-in asks (`ask.is_power_ask() == false`), then close both keys (`owner_open == false`)
    // BEFORE anyone answers `ApproveOnce`.
    lab.open_to_all(&ADD_TO_ROOM, true);
    lab.open_to_all(&SET_NAME, true);

    let add_kael = RoomAdd {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: None,
    };
    let add_milo = RoomAdd {
        room,
        who: milo.person.0,
        history: History::FromNow,
        role: None,
    };
    let rename = NameArgs {
        machine: lab.machine(),
        name: "Hijacked".into(),
    };

    // With no non-Owner `core.work` holder yet, Owner stands on rung 0 for both `owner_add_held`
    // and `name_held`.
    let owner_add_held = held(lab.call_at(&agent, ADD_TO_ROOM, &add_kael, at_room)).0;
    let name_held = held(lab.call(&agent, SET_NAME, &rename)).0;

    // Now give Hana `core.work` + personal `Named` opening so Hana stands on rung 0 (`Holders`)
    // for `hana_add_held`.
    lab.give(hana.holder(), &[powers::WORK]);
    lab.open_to(&hana, &ADD_TO_ROOM);
    let hana_add_held = held(lab.call_at(&agent, ADD_TO_ROOM, &add_milo, at_room)).0;

    let owner_add_ask = core_gate::call::read_held(&lab.rows(), &owner_add_held)
        .unwrap()
        .0
        .ask;
    let hana_add_ask = core_gate::call::read_held(&lab.rows(), &hana_add_held)
        .unwrap()
        .0
        .ask;
    let name_ask = core_gate::call::read_held(&lab.rows(), &name_held)
        .unwrap()
        .0
        .ask;
    for ask_id in [owner_add_ask, hana_add_ask, name_ask] {
        assert!(
            !read_ask(&lab.rows(), ask_id).unwrap().0.is_power_ask(),
            "must be an ordinary Check-in ask"
        );
    }

    // Close both `owner_open` gates (`owner_open == false`).
    lab.open_to_all(&ADD_TO_ROOM, false);
    lab.open_to_all(&SET_NAME, false);

    // Owner answers `ApproveOnce` on `owner_add_held` and `name_held`; Hana (non-Owner holding a
    // personal `Named` opening grant) answers `ApproveOnce` on `hana_add_held`.
    done(lab.answer(OWNER, owner_add_held, Reply::ApproveOnce));
    done(lab.answer(&hana, hana_add_held, Reply::ApproveOnce));
    done(lab.answer(OWNER, name_held, Reply::ApproveOnce));

    // All three committed ordinary `checkin.once_yes` acts with `opening_key == None`.
    for (ask_id, expect_owner) in [
        (owner_add_ask, true),
        (hana_add_ask, false),
        (name_ask, true),
    ] {
        let entry = lab
            .gate
            .folded
            .once_yes
            .for_ask(&ask_id)
            .expect("ordinary once_yes committed");
        assert_eq!(entry.yes.opening_key, None);
        assert_eq!(entry.approver_is_owner, expect_owner);
        assert_eq!(entry.spent_by, None);
    }

    // Gate refuses every resume with `MISSING_POWER` because the act power was closed.
    assert_eq!(
        refused(lab.resume(owner_add_held)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.resume(hana_add_held)).word,
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        refused(lab.resume(name_held)).word,
        core_grant::words::MISSING_POWER
    );

    // Sync all `checkin.once_yes` acts to Machine 2.
    lab.exchange(&mut peer);

    // Directly signed `ACT_ROOM_LINE` (for both Owner-approved and Hana-approved ordinary once-yes)
    // and `KIND_NAME_SET` MUST be rejected (`CountsForNothing`) on BOTH machines and leave every
    // `checkin.once_yes` unspent!
    let eve_actor = Actor {
        who: agent.person.0,
        kind: ActorKind::Agent,
    };
    let r = roster_on(&lab.gate, room);
    for (who, ask_id) in [
        (kael.person.0, owner_add_ask),
        (milo.person.0, hana_add_ask),
    ] {
        let line = r
            .add_by(
                &eve_actor,
                VaultStanding::Owner,
                who,
                History::FromNow,
                None,
                Moment(lab.next().authority.0),
            )
            .unwrap()
            .line;
        let act = lab.sign(&agent, ACT_ROOM_LINE, line_payload(room, &line), None);
        assert_eq!(
            lab.receive(act.clone()),
            Verdict::CountsForNothing(NOT_A_MEMBER)
        );
        assert_eq!(
            receive_on(&mut peer, act, lab.next().recording.0),
            Verdict::CountsForNothing(NOT_A_MEMBER)
        );
        assert_eq!(roster_on(&lab.gate, room).state_of(&who), RoomState::NotIn);
        assert_eq!(roster_on(&peer, room).state_of(&who), RoomState::NotIn);
        assert_eq!(
            lab.gate
                .folded
                .once_yes
                .for_ask(&ask_id)
                .and_then(|e| e.spent_by),
            None
        );
        assert_eq!(
            peer.folded
                .once_yes
                .for_ask(&ask_id)
                .and_then(|e| e.spent_by),
            None
        );
    }

    let name_payload = encode(&NameSet {
        machine: lab.machine(),
        name: DisplayName::try_from("Hijacked".to_string()).unwrap(),
    });
    let name_act = lab.sign(&agent, KIND_NAME_SET, name_payload, None);
    assert_eq!(
        lab.receive(name_act.clone()),
        Verdict::CountsForNothing(core_machine::words::NOT_AN_OWNER)
    );
    assert_eq!(
        receive_on(&mut peer, name_act, lab.next().recording.0),
        Verdict::CountsForNothing(core_machine::words::NOT_AN_OWNER)
    );
    assert_eq!(lab.gate.folded.machine.display_name(&lab.machine()), None);
    assert_eq!(peer.folded.machine.display_name(&lab.machine()), None);
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&name_ask)
            .and_then(|e| e.spent_by),
        None
    );
    assert_eq!(
        peer.folded
            .once_yes
            .for_ask(&name_ask)
            .and_then(|e| e.spent_by),
        None
    );
}

/// Finding 2 regression proof (positive + negative):
/// - Positive: On a two-machine vault, direct core writes held via `hold_for_power` that ARE
///   fold-supported (`people.accept` admitting a person via `KIND_PERSON_ADMITTED`,
///   `people.enrol_key`, `people.remove_key`, `people.put_out` on a non-Owner,
///   `machine.name_agent`, normal-key `setting.set`, `pack.install`, and `grant.pact_disconnect`
///   lacking ordinary verb power with `owner_open` open) offer `ApproveOnce`, land once, count
///   cleanly on BOTH machines' folds (including after reopen), and ask again on repeat.
/// - Negative: Direct core writes whose `SignedAct` requires fold attenuation or Owner-grade
///   standing (`grant.give`, `grant.take_back`, risky `setting.set`, `setting.move_mark`,
///   `machine.remove`, `people.put_out` on an Owner, and `grant.pact_disconnect` with
///   `owner_open == false`) do NOT offer `ApproveOnce` (offer `ApproveAlways` + `Deny` only),
///   refuse `ApproveOnce`, and never draft a `CountsForNothing` act!
#[test]
fn direct_core_writes_hold_for_power_fold_supported_and_fail_closed() {
    use core_base::register::Name;
    use core_checkin::keys::{OPENING_REASK_MS, VETO_WINDOW_MS};
    use core_decls::grant::{GuestPower, PactState};
    use core_decls::setting::{SetBy, SlotStanding, SlotValue, Value};
    use core_gate::core_body::part_a::setting::{MOVE_MARK, MarkMove, SET as SETTING_SET};
    use core_gate::core_body::part_b::grant::{TAKE_BACK, TakeBack};
    use core_gate::core_body::part_b::grant_pact_disconnect::PACT_DISCONNECT;
    use core_gate::core_body::part_b::machine::{
        MachineArgs, NAME_AGENT, REMOVE as MACHINE_REMOVE,
    };
    use core_gate::core_body::part_b::people::{
        ACCEPT, ENROL_KEY, EnrolKeyArgs, INVITE, InvitationArgs, InviteArgs, Invited, PUT_OUT,
        PutOutArgs, REMOVE_KEY, RemoveKeyArgs,
    };
    use core_gate::tables::keys::HOLD_OUTSIDE_CLAIMS;
    use core_machine::acts::AgentNamed;
    use core_machine::{AgentReach, AgentReachDefault, agent_reach};
    use core_pack::verbs::INSTALL as PACK_INSTALL;
    use core_pack_api::{BodyForm, Declaration, Version};
    use core_people::PersonKind;
    use core_people::acts::{KeyClass, PutOutHow};
    use core_setting::{SettingPlace, SlotId, SlotRead};

    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();
    lab.set(OPENING_REASK_MS, Value::Int(0));

    let second_owner = lab.second_owner("Bea");
    let hana = lab.let_in("Hana", &[powers::READ, powers::INVITE]);
    let milo = lab.let_in("Milo", &[powers::READ]);
    let bot = lab.let_in_agent("Bot", &[powers::READ]);
    // Eve holds READ only — no write powers at all.
    let agent = lab.let_in_agent("Eve", &[powers::READ]);

    // Establish two live pacts against a remote vault: one for the open `owner_open` positive
    // test and one for the closed `owner_open` negative test.
    let remote = Lab::rooted();
    let pact_terms_open = terms(&lab, &remote, 1, vault_place(), &[GuestPower::Read]);
    let pact_open = lab.match_pact(&remote, &pact_terms_open);
    let remote2 = Lab::rooted();
    let pact_terms_closed = terms(&lab, &remote2, 1, vault_place(), &[GuestPower::Read]);
    let pact_closed = lab.match_pact(&remote2, &pact_terms_closed);
    lab.open_to_all(&PACT_DISCONNECT, true);

    let mut peer = lab.pair_in_full();
    let peer_machine = MachineId(peer.machine());
    lab.exchange(&mut peer);

    // --- POSITIVE 1: `people.accept` (`KIND_PERSON_ADMITTED` signed by non-Owner requester) ---
    let inv_out = done(lab.call(
        &hana,
        INVITE,
        &InviteArgs {
            kind: PersonKind::Human,
            label: "Carol".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        },
    ))
    .0;
    let invited: Invited = decode(&inv_out);
    let carol = invited.person;
    let accept_args = InvitationArgs {
        invitation: invited.invitation,
    };
    assert_eq!(
        refused(lab.call(&agent, ACCEPT, &accept_args)).word,
        core_grant::words::MISSING_POWER
    );
    let (accept_req, _) = lab.hold_direct_power(&agent, ACCEPT, &accept_args);
    let accept_asked = lab.asked_for_verb(OWNER, &ACCEPT);
    assert_eq!(accept_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &accept_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, accept_rec) = done(lab.tell(&agent, &accept_req));
    assert_eq!(accept_rec.acts.len(), 1);
    assert!(lab.gate.folded.people.is_in(&carol));
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&accept_asked.ask)
            .and_then(|e| e.spent_by),
        Some(accept_rec.acts[0].0)
    );
    // Repeat asks again (strictly single-use).
    let inv2: Invited = decode(
        &done(lab.call(
            &hana,
            INVITE,
            &InviteArgs {
                kind: PersonKind::Human,
                label: "Dina".into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            },
        ))
        .0,
    );
    assert_eq!(
        refused(lab.call(
            &agent,
            ACCEPT,
            &InvitationArgs {
                invitation: inv2.invitation,
            },
        ))
        .word,
        core_grant::words::MISSING_POWER
    );

    // --- POSITIVE 1b: `people.enrol_key`, `people.remove_key`, `people.put_out` (non-Owner) ---
    let carol_dev = Device::new(carol);
    let enrol_args = EnrolKeyArgs {
        person: carol,
        key: carol_dev.public(),
        class: KeyClass::Device,
        possession: Some(carol_dev.possession(&lab.gate, carol, KeyClass::Device)),
    };
    let (enrol_req, _) = lab.hold_direct_power(&agent, ENROL_KEY, &enrol_args);
    let enrol_asked = lab.asked_for_verb(OWNER, &ENROL_KEY);
    assert_eq!(enrol_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &enrol_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, enrol_rec) = done(lab.tell(&agent, &enrol_req));
    assert_eq!(
        lab.gate.folded.people.person_of_key(&carol_dev.public()),
        Some(carol)
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&enrol_asked.ask)
            .and_then(|e| e.spent_by),
        Some(enrol_rec.acts[0].0)
    );

    let rm_key_args = RemoveKeyArgs {
        person: carol,
        key: carol_dev.public(),
    };
    let (rm_key_req, _) = lab.hold_direct_power(&agent, REMOVE_KEY, &rm_key_args);
    let rm_key_asked = lab.asked_for_verb(OWNER, &REMOVE_KEY);
    assert_eq!(rm_key_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &rm_key_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, rm_key_rec) = done(lab.tell(&agent, &rm_key_req));
    assert_eq!(
        lab.gate.folded.people.person_of_key(&carol_dev.public()),
        None
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&rm_key_asked.ask)
            .and_then(|e| e.spent_by),
        Some(rm_key_rec.acts[0].0)
    );

    let put_out_milo = PutOutArgs {
        person: milo.person,
        how: PutOutHow::Remove,
    };
    let (put_out_req, _) = lab.hold_direct_power(&agent, PUT_OUT, &put_out_milo);
    let put_out_asked = lab.asked_for_verb(OWNER, &PUT_OUT);
    assert_eq!(put_out_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &put_out_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, put_out_rec) = done(lab.tell(&agent, &put_out_req));
    assert!(!lab.gate.folded.people.is_in(&milo.person));
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&put_out_asked.ask)
            .and_then(|e| e.spent_by),
        Some(put_out_rec.acts[0].0)
    );

    // --- POSITIVE 2: `machine.name_agent` ---
    let name_agent_args = AgentNamed {
        agent: bot.person,
        machine: peer_machine,
        moved_from: None,
    };
    assert_eq!(
        refused(lab.call(&agent, NAME_AGENT, &name_agent_args)).word,
        core_grant::words::MISSING_POWER
    );
    let (na_req, _) = lab.hold_direct_power(&agent, NAME_AGENT, &name_agent_args);
    let na_asked = lab.asked_for_verb(OWNER, &NAME_AGENT);
    assert_eq!(na_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &na_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, na_rec) = done(lab.tell(&agent, &na_req));
    assert_eq!(
        agent_reach(
            &lab.gate.folded.machine,
            &lab.gate.folded.people,
            &lab.gate.folded.rooting(),
            AgentReachDefault::NamedOnly,
            &bot.person,
            Some(peer_machine),
        ),
        AgentReach::Acts
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&na_asked.ask)
            .and_then(|e| e.spent_by),
        Some(na_rec.acts[0].0)
    );
    assert_eq!(
        refused(lab.call(&agent, NAME_AGENT, &name_agent_args)).word,
        core_grant::words::MISSING_POWER
    );

    // --- POSITIVE 3: normal-key `setting.set` (`HOLD_OUTSIDE_CLAIMS`) ---
    let set_normal = SlotValue {
        key: HOLD_OUTSIDE_CLAIMS,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    assert_eq!(
        refused(lab.call(&agent, SETTING_SET, &set_normal)).word,
        core_grant::words::MISSING_POWER
    );
    let (set_req, _) = lab.hold_direct_power(&agent, SETTING_SET, &set_normal);
    let set_asked = lab.asked_for_verb(OWNER, &SETTING_SET);
    assert_eq!(set_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &set_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, set_rec) = done(lab.tell(&agent, &set_req));
    let normal_slot = SlotId {
        key: HOLD_OUTSIDE_CLAIMS,
        place: SettingPlace::Vault,
    };
    assert_eq!(
        lab.gate.folded.setting.read(
            &normal_slot,
            &lab.gate.tables.keys,
            &SlotRead::Value(Value::Bool(false)),
        ),
        Some((SlotRead::Value(Value::Bool(true)), SlotStanding::Settled))
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&set_asked.ask)
            .and_then(|e| e.spent_by),
        Some(set_rec.acts[0].0)
    );
    assert_eq!(
        refused(lab.call(&agent, SETTING_SET, &set_normal)).word,
        core_grant::words::MISSING_POWER
    );

    // --- POSITIVE 4: `pack.install` ---
    let mut spark = Declaration::new(Name::new("spark"), Version::new(1, 0, 0));
    spark.body = BodyForm::None;
    let spark_pin = spark.pin();
    let (inst_req, _) =
        lab.hold_direct_power_raw(&agent, PACK_INSTALL, spark.encode(), vault_place());
    let inst_asked = lab.asked_for_verb(OWNER, &PACK_INSTALL);
    assert_eq!(inst_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &inst_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, inst_rec) = done(lab.tell(&agent, &inst_req));
    assert!(
        lab.gate
            .folded
            .pins
            .get(&spark_pin.name)
            .is_some_and(|set| set.contains(&spark_pin.hash.0))
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&inst_asked.ask)
            .and_then(|e| e.spent_by),
        Some(inst_rec.acts[0].0)
    );

    // --- POSITIVE 5: `grant.pact_disconnect` direct call holds for `grant.power.pact_disconnect` ---
    let pact_frame = lab.frame(&PACT_DISCONNECT, encode(&pact_open), vault_place());
    let pact_req = lab.request(PACT_DISCONNECT, pact_frame, vault_place());
    let _ = held(lab.tell(&agent, &pact_req));
    let pact_asked = lab.asked_for_verb(OWNER, &PACT_DISCONNECT);
    assert_eq!(pact_asked.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &pact_asked, ApproveOnce));
    assert!(lab.tick().refused.is_empty());
    let (_, pact_rec) = done(lab.tell(&agent, &pact_req));
    assert_eq!(
        lab.gate.folded.grant.pact_view(&pact_open).unwrap().state,
        PactState::Disconnected
    );
    assert_eq!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&pact_asked.ask)
            .and_then(|e| e.spent_by),
        Some(pact_rec.acts[0].0)
    );
    let repeat_pact = lab.call(&agent, PACT_DISCONNECT, &pact_closed);
    lab.assert_held_for_power(repeat_pact, &PACT_DISCONNECT);

    // Exchange with Machine 2 and verify EVERY positive write counted identically on Machine 2!
    lab.exchange(&mut peer);
    assert!(peer.folded.people.is_in(&carol));
    assert_eq!(peer.folded.people.person_of_key(&carol_dev.public()), None);
    assert!(!peer.folded.people.is_in(&milo.person));
    assert_eq!(
        agent_reach(
            &peer.folded.machine,
            &peer.folded.people,
            &peer.folded.rooting(),
            AgentReachDefault::NamedOnly,
            &bot.person,
            Some(peer_machine),
        ),
        AgentReach::Acts
    );
    assert_eq!(
        peer.folded.setting.read(
            &normal_slot,
            &peer.tables.keys,
            &SlotRead::Value(Value::Bool(false)),
        ),
        Some((SlotRead::Value(Value::Bool(true)), SlotStanding::Settled))
    );
    assert!(
        peer.folded
            .pins
            .get(&spark_pin.name)
            .is_some_and(|set| set.contains(&spark_pin.hash.0))
    );
    assert_eq!(
        peer.folded.grant.pact_view(&pact_open).unwrap().state,
        PactState::Disconnected
    );
    for (ask_id, act_id) in [
        (accept_asked.ask, accept_rec.acts[0].0),
        (enrol_asked.ask, enrol_rec.acts[0].0),
        (rm_key_asked.ask, rm_key_rec.acts[0].0),
        (put_out_asked.ask, put_out_rec.acts[0].0),
        (na_asked.ask, na_rec.acts[0].0),
        (set_asked.ask, set_rec.acts[0].0),
        (inst_asked.ask, inst_rec.acts[0].0),
        (pact_asked.ask, pact_rec.acts[0].0),
    ] {
        assert_eq!(
            peer.folded
                .once_yes
                .for_ask(&ask_id)
                .and_then(|e| e.spent_by),
            Some(act_id)
        );
    }

    // Reopen Machine 1: full refold keeps every positive write cleanly!
    let mut lab = lab.reopen();
    assert!(lab.gate.folded.people.is_in(&carol));
    assert!(!lab.gate.folded.people.is_in(&milo.person));
    assert_eq!(
        agent_reach(
            &lab.gate.folded.machine,
            &lab.gate.folded.people,
            &lab.gate.folded.rooting(),
            AgentReachDefault::NamedOnly,
            &bot.person,
            Some(peer_machine),
        ),
        AgentReach::Acts
    );
    assert_eq!(
        lab.gate.folded.setting.read(
            &normal_slot,
            &lab.gate.tables.keys,
            &SlotRead::Value(Value::Bool(false)),
        ),
        Some((SlotRead::Value(Value::Bool(true)), SlotStanding::Settled))
    );
    assert!(
        lab.gate
            .folded
            .pins
            .get(&spark_pin.name)
            .is_some_and(|set| set.contains(&spark_pin.hash.0))
    );
    assert_eq!(
        lab.gate.folded.grant.pact_view(&pact_open).unwrap().state,
        PactState::Disconnected
    );

    // --- NEGATIVE: Fail-closed boundary for non-fold-countable / attenuation / Owner-only core writes ---
    lab.open_to_all(&PACT_DISCONNECT, false);
    let hana_grant_id = lab.gate.folded.grant.standing_of(&hana.holder())[0].id;
    let negative_cases: Vec<(Name, Vec<u8>)> = vec![
        (GIVE, encode(&grant_of(agent.holder(), &[powers::WORK]))),
        (
            TAKE_BACK,
            encode(&TakeBack {
                grant: hana_grant_id,
            }),
        ),
        (
            SETTING_SET,
            encode(&SlotValue {
                key: VETO_WINDOW_MS,
                place: SettingPlace::Vault,
                value: Value::Int(1_000),
            }),
        ),
        (
            MOVE_MARK,
            encode(&MarkMove {
                key: HOLD_OUTSIDE_CLAIMS,
                to: SetBy::Risky,
            }),
        ),
        (
            MACHINE_REMOVE,
            encode(&MachineArgs {
                machine: peer_machine,
            }),
        ),
        (
            PUT_OUT,
            encode(&PutOutArgs {
                person: second_owner.person,
                how: PutOutHow::Remove,
            }),
        ),
    ];

    for (verb, raw_args) in negative_cases {
        let (_req, _held) =
            lab.hold_direct_power_raw(&agent, verb.clone(), raw_args, vault_place());
        let asked = lab.asked_for_verb(OWNER, &verb);
        assert!(
            asked.choices.iter().all(|c| c.choice != ApproveOnce),
            "ApproveOnce MUST NOT be offered for fail-closed direct core write {verb}"
        );
        assert!(
            asked.choices.iter().any(|c| c.choice == ApproveAlways),
            "ApproveAlways must still be offered for {verb}"
        );
        assert!(
            asked.choices.iter().any(|c| c.choice == Deny),
            "Deny must still be offered for {verb}"
        );
        // Attempting to submit `ApproveOnce` anyway is refused and commits NO `checkin.once_yes`.
        let forged_once = lab.answer_to(&asked, ApproveOnce);
        let deny_call = lab.offered(&asked, Deny, forged_once.proof);
        refused(lab.answer_by(OWNER, &asked, &forged_once, deny_call));
        assert!(lab.gate.folded.once_yes.for_ask(&asked.ask).is_none());
        // Cleanly deny so the slot is released before the next negative case.
        done(lab.choose(OWNER, &asked, Deny));
        assert!(lab.tick().refused.is_empty());
    }
    // Risky setting and Owner standing remain completely untouched.
    assert!(lab.gate.folded.people.is_in(&second_owner.person));
    assert_eq!(
        lab.gate.folded.grant.pact_view(&pact_closed).unwrap().state,
        PactState::Live
    );
}

/// Finding 3 regression proof (`quorum = 2`): on an ordinary Check-in ask with `quorum = 2` (two
/// live non-proposal holders), approver 1 answering `ApproveOnce` commits NO `checkin.once_yes`,
/// submitting the core act after vote 1 fails in the fold (`CountsForNothing`), and approver 2
/// answering `ApproveOnce` settles cleanly (NO `ALREADY_SETTLED` error!), commits ONE
/// `checkin.once_yes`, and lets the write execute and count across both machines!
#[test]
fn ordinary_approve_once_with_quorum_two_commits_once_yes_only_on_settlement() {
    use core_checkin::{KIND_ASK, Settlement, ask_key};
    use core_rows::store::{Batch, Draft, Expected};

    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();
    lab.open_to_all(&ADD_TO_ROOM, true);

    // Two live non-proposal holders on `RungKind::Holders`.
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK, ANSWER]);
    lab.give_role(hana.holder(), core_decls::grant::roles::MEMBER);
    let nora = lab.let_in("Nora", &[powers::READ, powers::WORK, ANSWER]);
    lab.give_role(nora.holder(), core_decls::grant::roles::MEMBER);
    let kael = lab.let_in("Kael", &[powers::READ]);

    // Eve holds only a `Proposal` grant for `core.work` and `scope.power.add_to_room`.
    let agent = lab.let_in_agent("Eve", &[]);
    let mut proposal = grant_of(agent.holder(), &[powers::WORK, opening_of(&ADD_TO_ROOM).1]);
    proposal.kind = GrantKind::Proposal {
        end: EndChoice::Never,
    };
    lab.owner(GIVE, &proposal);

    let at_room = room_place("quorum-room");
    let room: Id = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, at_room)).0);

    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);

    // Eve requests `scope.add_to_room` -> holds an ordinary Check-in ask on `RungKind::Holders`.
    let add_kael = RoomAdd {
        room,
        who: kael.person.0,
        history: History::FromNow,
        role: None,
    };
    let core_frame = lab.frame(&ADD_TO_ROOM, encode(&add_kael), at_room);
    let core_req = lab.request(ADD_TO_ROOM, core_frame, at_room);
    let core_held = held(lab.tell(&agent, &core_req)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &core_held)
        .unwrap()
        .0
        .ask;

    // Require quorum = 2 on the open ordinary ask.
    let (mut ask_row, ask_ver) = read_ask(&lab.rows(), ask_id).unwrap();
    assert!(!ask_row.is_power_ask());
    assert!(ask_row.rungs[0].people.contains(&hana.person));
    assert!(ask_row.rungs[0].people.contains(&nora.person));
    ask_row.proof.quorum = Some(2);
    let key = ask_key(ask_id);
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(ask_ver.version()))
        .put(Draft::of(key, KIND_ASK, ask_row.act.place, &ask_row));
    lab.plant(batch);
    assert_eq!(
        read_ask(&lab.rows(), ask_id).unwrap().0.proof.quorum,
        Some(2)
    );

    // Vote 1 (Hana answers `ApproveOnce`): ask stays waiting, NO `checkin.once_yes` committed!
    let (out1, rec1) = done(lab.answer(&hana, core_held, Reply::ApproveOnce));
    let settlement1: Option<Settlement> = decode(&out1);
    assert!(settlement1.is_none(), "vote 1 of 2 must not settle");
    assert!(
        rec1.acts.is_empty(),
        "vote 1 must not commit any signed act"
    );
    assert!(
        lab.gate.folded.once_yes.for_ask(&ask_id).is_none(),
        "vote 1 must not commit checkin.once_yes"
    );
    lab.exchange(&mut peer);
    assert!(peer.folded.once_yes.for_ask(&ask_id).is_none());

    // Directly submitting `ACT_ROOM_LINE` after vote 1 fails in the fold (`CountsForNothing`) on
    // BOTH machines because quorum has not settled and no `checkin.once_yes` exists.
    let eve_actor = Actor {
        who: agent.person.0,
        kind: ActorKind::Agent,
    };
    let r = roster_on(&lab.gate, room);
    let premature_line = r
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
    let premature_act = lab.sign(
        &agent,
        ACT_ROOM_LINE,
        line_payload(room, &premature_line),
        None,
    );
    assert_eq!(
        lab.receive(premature_act.clone()),
        Verdict::CountsForNothing(NOT_A_MEMBER)
    );
    assert_eq!(
        receive_on(&mut peer, premature_act, lab.next().recording.0),
        Verdict::CountsForNothing(NOT_A_MEMBER)
    );
    assert_eq!(
        roster_on(&lab.gate, room).state_of(&kael.person.0),
        RoomState::NotIn
    );

    // Vote 2 (Nora answers `ApproveOnce`): settles cleanly (NO `ALREADY_SETTLED` error!),
    // commits ONE `checkin.once_yes`, and lets the write execute and count across both machines!
    let (out2, rec2) = done(lab.answer(&nora, core_held, Reply::ApproveOnce));
    let settlement2: Option<Settlement> = decode(&out2);
    let settled = settlement2.expect("vote 2 of 2 settles quorum");
    assert_eq!(settled.reply, Reply::ApproveOnce);
    assert_eq!(settled.by.len(), 2);
    assert_eq!(rec2.acts.len(), 1);
    let once_entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_id)
        .expect("vote 2 commits exactly one checkin.once_yes");
    assert_eq!(once_entry.approver, nora.person);
    assert_eq!(once_entry.spent_by, None);

    assert!(lab.tick().refused.is_empty());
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
            .for_ask(&ask_id)
            .and_then(|e| e.spent_by),
        Some(core_rec.acts[0].0)
    );

    lab.exchange(&mut peer);
    assert_eq!(
        roster_on(&peer, room).state_of(&kael.person.0),
        RoomState::In
    );
    assert_eq!(
        peer.folded
            .once_yes
            .for_ask(&ask_id)
            .and_then(|e| e.spent_by),
        Some(core_rec.acts[0].0)
    );
}

const LEDGER: core_base::register::Name = core_base::register::Name::new("ledger");
const LEDGER_ROW: core_base::register::Name = core_base::register::Name::new("ledger.row");
const LEDGER_WRITE: core_base::register::Name = core_base::register::Name::new("ledger.write");

fn ledger_preset_pack(minor: u32, member_holds_write: bool) -> Pack {
    let mut d = declared(LEDGER, &[]);
    d.version = core_pack_api::Version::new(1, minor, 0);
    d.kinds = vec![table(&LEDGER_ROW)];
    d.verbs = vec![writes(&LEDGER, &LEDGER_WRITE)];
    if member_holds_write {
        d.words.role_presets = vec![core_pack_api::RolePreset {
            role: core_decls::grant::roles::MEMBER,
            powers: vec![LEDGER_WRITE],
        }];
    }
    pack_of(d, |run| Ok(run.put(&LEDGER_ROW, &())))
}

fn ledger_once_yes(
    lab: &Lab,
    held_id: core_gate::HeldId,
    requester: core_people::PersonId,
    reach: Reach,
) -> OnceYes {
    let (held_row, _) = core_gate::call::read_held(&lab.rows(), &held_id).expect("held act");
    let target_digest = OnceTarget::Frame {
        verb: held_row.verb.clone(),
        place: held_row.place,
        frame: held_row.input.clone(),
    }
    .digest();
    OnceYes {
        ask: held_row.ask,
        held_act: held_id.0,
        effect: held_row.effect,
        requester,
        verb: held_row.verb,
        power: LEDGER_WRITE,
        opening_key: None,
        reach: core_gate_read::opening::normalize_reach(reach),
        target_digest,
        program: false,
    }
}

#[test]
fn a_once_yes_by_a_pack_role_preset_folds_alike_on_a_peer_without_the_pack_and_after_its_removal() {
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger_preset_pack(0, true)]);

    // Lead and Builder hold ONLY `MEMBER` (never an explicit `ledger.write` Grant);
    // `ledger` gives `MEMBER` `ledger.write` only through its local pack `role_presets`.
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-preset", Some(lead.person));

    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;

    // G2: Gate refuses Lead's live answer and signs no `checkin.once_yes`.
    let _ = refused(lab.answer(&lead, held_id, Reply::ApproveOnce));
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_id), None);

    // G1: Even when a `checkin.once_yes` signed by the preset-only holder enters the log directly,
    // primary (with the pack in force), a peer without the pack (before pack catalogues arrive),
    // and primary after `pack.remove` + reopen all fold it identically.
    let once = ledger_once_yes(&lab, held_id, builder.person, Reach::At(project));
    let once_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once), None);
    let once_act_id = once_act.id();
    let primary_verdict = lab.receive(once_act);
    assert_eq!(
        primary_verdict,
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK),
        "primary with pack in force must read once_yes authority from the log alone"
    );
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_id), None);

    // 1. A joining peer WITHOUT `ledger` compiled receives the authority log BEFORE pack
    //    catalogues arrive: both machines fold alike.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    let log_only: Vec<Vec<u8>> = log::acts(&lab.rows())
        .into_iter()
        .map(|a| encode_unit(&Unit::Act(a)))
        .collect();
    let t = lab.next();
    peer.receive(lab.machine(), log_only, t);
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &once_act_id),
        Some(primary_verdict.clone()),
        "peer without pack (before pack.catalogue arrives) must fold pack-preset once_yes alike"
    );
    assert_eq!(
        peer.folded.once_yes.for_ask(&ask_id),
        lab.gate.folded.once_yes.for_ask(&ask_id),
        "peer without pack must match primary once_yes state"
    );

    // 2. Reopen after `pack.remove` must fold the historical once_yes identically.
    lab.owner(core_pack::verbs::REMOVE, &LEDGER);
    let removed = lab.tick();
    assert!(removed.refused.is_empty(), "{:?}", removed.refused);
    let lab = lab.reopen();
    assert_eq!(
        log::verdict(&lab.rows(), &once_act_id),
        Some(primary_verdict),
        "reopen after pack.remove must keep the same fold verdict"
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&ask_id),
        None,
        "reopen after pack.remove must fold historical once_yes identically"
    );
}

#[test]
fn a_pack_upgrade_that_changes_role_presets_does_not_change_how_a_past_once_yes_folds() {
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger_preset_pack(0, true)]);
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );

    let preset_lead = lab.let_in_agent("PresetLead", &[]);
    lab.give_role(preset_lead.holder(), core_decls::grant::roles::MEMBER);
    let granted_lead = lab.let_in_agent("GrantedLead", &[LEDGER_WRITE]);
    lab.give_role(granted_lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-upgrade", Some(granted_lead.person));

    // Under v1.0.0 (`MEMBER` holds `ledger.write` via preset):
    // - A once-yes signed by a preset-only holder counts for nothing on the log.
    // - A once-yes signed by a Grant holder counts on the log.
    let held_preset = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let preset_ask_id = core_gate::call::read_held(&lab.rows(), &held_preset)
        .expect("held act")
        .0
        .ask;
    let preset_once = ledger_once_yes(&lab, held_preset, builder.person, Reach::At(project));
    let preset_once_act = lab.sign(&preset_lead, ACT_ONCE_YES, encode(&preset_once), None);
    let preset_once_id = preset_once_act.id();
    assert_eq!(
        lab.receive(preset_once_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK)
    );
    let before_preset = lab.gate.folded.once_yes.for_ask(&preset_ask_id).cloned();
    assert_eq!(before_preset, None);

    let held_grant = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let grant_ask_id = core_gate::call::read_held(&lab.rows(), &held_grant)
        .expect("held act")
        .0
        .ask;
    done(lab.answer(&granted_lead, held_grant, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    let before_grant = lab
        .gate
        .folded
        .once_yes
        .for_ask(&grant_ask_id)
        .cloned()
        .expect("Grant-backed lead once_yes counted");
    let grant_once_id = core_vault::ActId(before_grant.act);
    assert_eq!(
        log::verdict(&lab.rows(), &grant_once_id),
        Some(Verdict::Counted)
    );

    // Upgrade `ledger` to v1.1.0 which REMOVES `ledger.write` from `MEMBER`'s role presets.
    let v2 = ledger_preset_pack(1, false);
    lab = lab.reopen_with(vec![v2.clone()]);
    let frame = core_pack_api::ActInput {
        args: v2.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let accept = lab.request(
        core_pack::verbs::ACCEPT_UPGRADE,
        frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &accept));
    let upgraded = lab.tick();
    assert!(upgraded.refused.is_empty(), "{:?}", upgraded.refused);

    // Reopen under v1.1.0: both past once_yes acts fold identically to before the upgrade.
    let mut lab = lab.reopen();
    assert_eq!(
        log::verdict(&lab.rows(), &preset_once_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&preset_ask_id),
        before_preset.as_ref(),
        "dropping role_presets on upgrade must not change how a past preset once_yes folds"
    );
    assert_eq!(
        log::verdict(&lab.rows(), &grant_once_id),
        Some(Verdict::Counted)
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&grant_ask_id),
        Some(&before_grant),
        "dropping role_presets on upgrade must not change how a past Grant-backed once_yes folds"
    );

    // Upgrade `ledger` to v1.2.0 which RE-ADDS `ledger.write` to `MEMBER`'s role presets.
    let v3 = ledger_preset_pack(2, true);
    lab = lab.reopen_with(vec![v3.clone()]);
    let frame = core_pack_api::ActInput {
        args: v3.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let accept = lab.request(
        core_pack::verbs::ACCEPT_UPGRADE,
        frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &accept));
    let upgraded = lab.tick();
    assert!(upgraded.refused.is_empty(), "{:?}", upgraded.refused);

    let lab = lab.reopen();
    assert_eq!(
        log::verdict(&lab.rows(), &preset_once_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&preset_ask_id),
        before_preset.as_ref(),
        "re-adding role_presets on upgrade must not retroactively count a past preset once_yes"
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&grant_ask_id),
        Some(&before_grant)
    );
}

#[test]
fn a_lead_who_holds_the_power_by_a_grant_answers_and_the_act_runs() {
    // Shipped vault with NO mode rows: Lead holds `MEMBER` (for NeverAsk role default) AND an
    // explicit Grant of `ledger.write`; Builder holds only `MEMBER` (its own call still uses
    // `ledger`'s role preset, and holds because Builder is unnamed on this machine).
    let pack = ledger_preset_pack(0, true);
    let pack_decl = pack.0.clone();
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack]);
    lab.install(&pack_decl);

    let lead = lab.let_in_agent("Lead", &[LEDGER_WRITE]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-grant-lead", Some(lead.person));

    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;
    let (ask_row, _) = read_ask(&lab.rows(), ask_id).expect("ask row");
    assert_eq!(ask_row.rung, 0);
    assert_eq!(ask_row.rungs[0].kind, RungKind::Lead);
    assert_eq!(ask_row.rungs[0].people, vec![lead.person]);

    let lead_asks = lab.asks(&lead);
    assert_eq!(lead_asks.len(), 1, "lead sees the ask on its rung");
    assert_eq!(lead_asks[0].ask, ask_id);
    assert!(lead_asks[0].reached);
    let owner_asks = lab.asks(OWNER);
    assert_eq!(owner_asks.len(), 1);
    assert!(
        !owner_asks[0].reached,
        "Owner not reached while Lead stands"
    );

    assert!(lab.rows().scan(&LEDGER_ROW, b"").is_empty());

    done(lab.answer(&lead, held_id, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    assert_eq!(
        lab.rows().scan(&LEDGER_ROW, b"").len(),
        1,
        "lead's Grant-backed answer ran the held act"
    );

    let entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_id)
        .cloned()
        .expect("once_yes counted on primary");
    assert_eq!(entry.approver, lead.person);
    assert_eq!(
        log::verdict(&lab.rows(), &core_vault::ActId(entry.act)),
        Some(Verdict::Counted)
    );

    // Peer without `ledger` compiled folds the Grant-backed once_yes identically before catalogues.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    let log_only: Vec<Vec<u8>> = log::acts(&lab.rows())
        .into_iter()
        .map(|a| encode_unit(&Unit::Act(a)))
        .collect();
    let t = lab.next();
    peer.receive(lab.machine(), log_only, t);
    assert_eq!(
        peer.folded.once_yes.for_ask(&ask_id),
        Some(&entry),
        "peer without pack folds Grant-backed lead once_yes identically"
    );
}

#[test]
fn a_lead_by_a_preset_alone_is_on_no_rung_and_the_ask_climbs_at_once() {
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger_preset_pack(0, true)]);

    // Lead holds `MEMBER` ONLY (no Grant of `ledger.write`, no `grant.role_scope` entry).
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let guest = lab.let_in("Guest", &[powers::READ]);
    let (_, project) =
        lab.start_project_with_board("agents-preset-skip", Some(lead.person), vec![]);

    // A call's own judgement by the presets in force stays as landed: Lead's own write runs.
    done(lab.call_at(&lead, LEDGER_WRITE, &(), project));
    assert_eq!(lab.rows().scan(&LEDGER_ROW, b"").len(), 1);

    // Builder's held write: Lead is on NO rung (`Lead` skipped), and the ask climbs to Owners AT ONCE.
    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;
    let (ask_row, _) = read_ask(&lab.rows(), ask_id).expect("ask row");
    assert!(
        ask_row
            .rungs
            .iter()
            .all(|r| !r.people.contains(&lead.person)),
        "preset-only lead must be on no rung: {:?}",
        ask_row.rungs
    );
    assert!(
        ask_row.skipped.contains(&RungKind::Lead),
        "Lead rung must be skipped at once: {:?}",
        ask_row.skipped
    );
    assert_eq!(ask_row.rung, 0);
    assert_eq!(ask_row.rungs[0].kind, RungKind::Owners);
    assert_eq!(ask_row.rungs[0].people, vec![lab.owner]);
    assert!(lab.asks(&lead).is_empty(), "lead sees no open ask");
    let owner_asks = lab.asks(OWNER);
    assert_eq!(owner_asks.len(), 1);
    assert_eq!(owner_asks[0].ask, ask_id);
    assert!(owner_asks[0].reached, "Owner reached at once with no wait");

    // Lead attempting to answer directly is refused and signs no `checkin.once_yes`.
    let acts_before = log::acts(&lab.rows()).len();
    let _ = refused(lab.answer(&lead, held_id, Reply::ApproveOnce));
    assert_eq!(log::acts(&lab.rows()).len(), acts_before);
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_id), None);

    // Owner answers immediately and the held act runs.
    done(lab.answer(OWNER, held_id, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);

    // Same G2 rule on a non-risky missing-power ask: preset-only Lead is on no rung, sees no
    // opening ask, and cannot sign a once-yes.
    let frame = lab.frame(&LEDGER_WRITE, encode(&()), project);
    let power_req = lab.request(LEDGER_WRITE, frame, project);
    let (power_held, _) = held(lab.hold_for_power(&guest, &power_req));
    let power_ask_id = core_gate::call::read_held(&lab.rows(), &power_held)
        .expect("power held")
        .0
        .ask;
    let (power_ask, _) = read_ask(&lab.rows(), power_ask_id).expect("power ask");
    assert!(
        power_ask
            .rungs
            .iter()
            .all(|r| !r.people.contains(&lead.person)),
        "preset-only lead must be on no missing-power rung: {:?}",
        power_ask.rungs
    );
    assert_eq!(power_ask.rungs[0].kind, RungKind::Owners);
    assert!(lab.openings_asked(&lead).is_empty());
    let acts_before = log::acts(&lab.rows()).len();
    let _ = refused(lab.answer(&lead, power_held, Reply::ApproveOnce));
    assert_eq!(log::acts(&lab.rows()).len(), acts_before);
}

#[test]
fn nobody_is_put_on_a_rung_whose_yes_the_fold_would_refuse() {
    use core_decls::grant::roles;
    use core_gate::core_body::part_b::people::{BIND_COMPANION, BindCompanionArgs};

    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger_preset_pack(0, true)]);

    // Non-authorizable candidates covering Grantor, Lead, Board, and Holders (preset-only and proposal-only):
    let preset_grantor = lab.let_in("PresetGrantor", &[]);
    lab.give_role(preset_grantor.holder(), roles::MEMBER);
    let preset_lead = lab.let_in_agent("PresetLead", &[]);
    lab.give_role(preset_lead.holder(), roles::MEMBER);
    let preset_board = lab.let_in("PresetBoard", &[]);
    lab.give_role(preset_board.holder(), roles::MEMBER);
    let proposal_holder = lab.let_in_agent("ProposalHolder", &[]);
    lab.give_proposal(proposal_holder.holder(), &[LEDGER_WRITE]);

    // Authorizable non-Owner candidates (log Grant and log `grant.role_scope` Setting):
    let grant_holder = lab.let_in("GrantHolder", &[LEDGER_WRITE, ANSWER, powers::READ]);
    let role_table_holder = lab.let_in("RoleTableHolder", &[ANSWER, powers::READ]);
    lab.give_role(role_table_holder.holder(), roles::ADMIN);
    lab.add_role_powers(roles::ADMIN, &[LEDGER_WRITE]);

    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), roles::MEMBER);
    let guest = lab.let_in("Guest", &[powers::READ]);

    let (_, project) = lab.start_project_with_board(
        "g2-guard",
        Some(preset_lead.person),
        vec![preset_board.person],
    );
    done(lab.call(
        OWNER,
        BIND_COMPANION,
        &BindCompanionArgs {
            agent: builder.person,
            behind: preset_grantor.person,
        },
    ));

    let devices: [(&str, &Device); 6] = [
        ("preset_grantor", &preset_grantor),
        ("preset_lead", &preset_lead),
        ("preset_board", &preset_board),
        ("proposal_holder", &proposal_holder),
        ("grant_holder", &grant_holder),
        ("role_table_holder", &role_table_holder),
    ];

    // Part A: Ordinary Check-in ladder.
    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;
    let (ask_row, _) = read_ask(&lab.rows(), ask_id).expect("ask row");

    for skipped in [RungKind::Grantor, RungKind::Lead, RungKind::Board] {
        assert!(
            ask_row.skipped.contains(&skipped),
            "{skipped:?} must be skipped when its candidate lacks log answer power: {:?}",
            ask_row.skipped
        );
    }
    assert_eq!(ask_row.rungs[0].kind, RungKind::Holders);
    assert!(ask_row.rungs[0].people.contains(&grant_holder.person));
    assert!(ask_row.rungs[0].people.contains(&role_table_holder.person));

    // G2 invariant over EVERY non-Owner put on ANY rung: the fold MUST count their `checkin.once_yes`.
    let base_once = ledger_once_yes(&lab, held_id, builder.person, Reach::At(project));
    let non_owner_rung_people: Vec<core_people::PersonId> = ask_row
        .rungs
        .iter()
        .filter(|r| r.kind != RungKind::Owners)
        .flat_map(|r| r.people.iter().copied())
        .collect();
    assert!(!non_owner_rung_people.is_empty());
    for (idx, person) in non_owner_rung_people.iter().enumerate() {
        let (label, dev) = devices
            .iter()
            .find(|(_, d)| d.person == *person)
            .expect("every non-Owner on a rung is in our candidate set");
        let mut probe = base_once.clone();
        probe.ask = AskId(id(&format!("g2-ord-on-{label}-{idx}")));
        probe.held_act = id(&format!("g2-ord-on-held-{label}-{idx}"));
        let act = lab.sign(dev, ACT_ONCE_YES, encode(&probe), None);
        assert_eq!(
            lab.receive(act),
            Verdict::Counted,
            "G2 violation: {label} was put on a rung whose once_yes the fold refused"
        );
    }

    // Every candidate whose once_yes the fold refuses is on NO rung and refused at `checkin.answer`.
    for (label, dev) in [
        ("preset_grantor", &preset_grantor),
        ("preset_lead", &preset_lead),
        ("preset_board", &preset_board),
        ("proposal_holder", &proposal_holder),
    ] {
        assert!(
            ask_row
                .rungs
                .iter()
                .all(|r| !r.people.contains(&dev.person)),
            "{label} must not be placed on any rung: {:?}",
            ask_row.rungs
        );
        let acts_before = log::acts(&lab.rows()).len();
        let _ = refused(lab.answer(dev, held_id, Reply::ApproveOnce));
        assert_eq!(
            log::acts(&lab.rows()).len(),
            acts_before,
            "Gate must sign no once_yes for {label}"
        );
        let mut probe = base_once.clone();
        probe.ask = AskId(id(&format!("g2-ord-off-{label}")));
        probe.held_act = id(&format!("g2-ord-off-held-{label}"));
        let act = lab.sign(dev, ACT_ONCE_YES, encode(&probe), None);
        assert_eq!(
            lab.receive(act),
            Verdict::CountsForNothing(ANSWERER_WOULD_ASK),
            "fold must refuse once_yes from {label}"
        );
    }

    // Part B: Non-risky missing-power ladder obeys the exact same G2 invariant.
    let frame = lab.frame(&LEDGER_WRITE, encode(&()), project);
    let power_req = lab.request(LEDGER_WRITE, frame, project);
    let (power_held, _) = held(lab.hold_for_power(&guest, &power_req));
    let power_ask_id = core_gate::call::read_held(&lab.rows(), &power_held)
        .expect("power held")
        .0
        .ask;
    let (power_ask, _) = read_ask(&lab.rows(), power_ask_id).expect("power ask");
    let power_base_once = ledger_once_yes(&lab, power_held, guest.person, Reach::At(project));
    let power_non_owners: Vec<core_people::PersonId> = power_ask
        .rungs
        .iter()
        .filter(|r| r.kind != RungKind::Owners)
        .flat_map(|r| r.people.iter().copied())
        .collect();
    assert!(power_non_owners.contains(&grant_holder.person));
    assert!(power_non_owners.contains(&role_table_holder.person));
    for (idx, person) in power_non_owners.iter().enumerate() {
        let (label, dev) = devices
            .iter()
            .find(|(_, d)| d.person == *person)
            .expect("missing-power non-Owner candidate");
        let mut probe = power_base_once.clone();
        probe.ask = AskId(id(&format!("g2-pow-on-{label}-{idx}")));
        probe.held_act = id(&format!("g2-pow-on-held-{label}-{idx}"));
        let act = lab.sign(dev, ACT_ONCE_YES, encode(&probe), None);
        assert_eq!(
            lab.receive(act),
            Verdict::Counted,
            "G2 violation on missing-power ladder: {label} was put on a rung whose once_yes the fold refused"
        );
    }
    for (label, dev) in [
        ("preset_grantor", &preset_grantor),
        ("preset_lead", &preset_lead),
        ("preset_board", &preset_board),
        ("proposal_holder", &proposal_holder),
    ] {
        assert!(
            power_ask
                .rungs
                .iter()
                .all(|r| !r.people.contains(&dev.person)),
            "{label} must not be on any missing-power rung: {:?}",
            power_ask.rungs
        );
        let acts_before = log::acts(&lab.rows()).len();
        let _ = refused(lab.answer(dev, power_held, Reply::ApproveOnce));
        assert_eq!(
            log::acts(&lab.rows()).len(),
            acts_before,
            "Gate must sign no missing-power once_yes for {label}"
        );
    }
}

const LEDGER_READ: core_base::register::Name = core_base::register::Name::new("ledger.read");

fn ledger_read_write_pack(minor: u32, member_presets: &[core_base::register::Name]) -> Pack {
    let mut d = declared(LEDGER, &[LEDGER_READ]);
    d.version = core_pack_api::Version::new(1, minor, 0);
    d.kinds = vec![table(&LEDGER_ROW)];
    d.verbs.push(writes(&LEDGER, &LEDGER_WRITE));
    if !member_presets.is_empty() {
        d.words.role_presets = vec![core_pack_api::RolePreset {
            role: core_decls::grant::roles::MEMBER,
            powers: member_presets.to_vec(),
        }];
    }
    pack_of(d, move |run| {
        if *run.verb == LEDGER_READ {
            Ok(says(&minor))
        } else {
            Ok(run.put(&LEDGER_ROW, &()))
        }
    })
}

fn batch_accept_req(lab: &mut Lab, upgrades: Vec<core_pack_api::Pin>) -> core_gate::CallReq {
    use core_gate::core_body::part_a::pack::AcceptNonWideningUpgradesArgs;
    let frame = core_pack_api::ActInput {
        args: encode(&AcceptNonWideningUpgradesArgs { upgrades }),
        ..core_pack_api::ActInput::default()
    };
    lab.request(
        core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES,
        frame.encode(),
        vault_place(),
    )
}

#[test]
fn a_once_yes_by_a_preset_an_admitted_install_carries_is_counted_alike_on_both_machines() {
    use core_checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
    use core_checkin::{Mode, Subject, Whom};

    // Start bare, pair an already-joined peer WITHOUT `ledger` compiled (so it holds core's
    // accepted role-table default and zero packs), THEN install `ledger` on primary.
    let pack = ledger_preset_pack(0, true);
    let pack_decl = pack.0.clone();
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack]);
    let mut joined_peer = lab.pair_in_full_with_packs(&[]);
    lab.exchange(&mut joined_peer);

    // Owner installs `ledger` via `pack.install`: the admitted `ACT_INSTALL` in the log carries
    // `MEMBER -> ledger.write`.
    lab.install(&pack_decl);
    for class in [REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
        lab.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
    }
    assert!(
        lab.gate
            .folded
            .install_presets_of(&LEDGER)
            .and_then(|m| m.get(&core_decls::grant::roles::MEMBER))
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "admitted install act must carry MEMBER -> ledger.write in the fold"
    );

    // Lead and Builder hold ONLY `MEMBER` (no explicit `ledger.write` Grant, no `grant.role_scope`
    // entry for `ledger.write`).
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-admitted-preset", Some(lead.person));

    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;

    // Lead answers by the preset carried in the admitted install act; primary counts it and runs the act.
    done(lab.answer(&lead, held_id, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    assert_eq!(lab.rows().scan(&LEDGER_ROW, b"").len(), 1);

    let counted = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_id)
        .cloned()
        .expect("once_yes counted on primary");
    let once_act_id = core_vault::ActId(counted.act);
    assert_eq!(counted.approver, lead.person);
    assert_eq!(
        log::verdict(&lab.rows(), &once_act_id),
        Some(Verdict::Counted)
    );

    // 1a. Already-joined peer WITHOUT `ledger` compiled receives STRICTLY `Unit::Act` log entries
    //     (zero row units, zero pack.catalogue rows): counts alike from the log alone.
    let log_only: Vec<Vec<u8>> = log::acts(&lab.rows())
        .into_iter()
        .map(|a| encode_unit(&Unit::Act(a)))
        .collect();
    let t = lab.next();
    joined_peer.receive(lab.machine(), log_only, t);
    assert!(
        joined_peer
            .store
            .snapshot()
            .get(&core_pack::row_key(&LEDGER))
            .is_none(),
        "already-joined peer holds no catalogue row for ledger"
    );
    assert_eq!(
        log::verdict(&joined_peer.store.snapshot(), &once_act_id),
        Some(Verdict::Counted),
        "already-joined peer without pack (log-only) must count once_yes from admitted install"
    );
    assert_eq!(joined_peer.folded.once_yes.for_ask(&ask_id), Some(&counted));
    assert_eq!(
        joined_peer.folded.install_presets_of(&LEDGER),
        lab.gate.folded.install_presets_of(&LEDGER)
    );

    // 1b. Brand-new joining peer WITHOUT `ledger` compiled receives units BEFORE any pack
    //     catalogue arrives: counts alike on both machines.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &once_act_id),
        Some(Verdict::Counted),
        "joining peer without pack (before pack.catalogue arrives) must count once_yes from admitted install"
    );
    assert_eq!(
        peer.folded.once_yes.for_ask(&ask_id),
        Some(&counted),
        "peer without pack must match primary once_yes state"
    );
    assert_eq!(
        peer.folded.install_presets_of(&LEDGER),
        lab.gate.folded.install_presets_of(&LEDGER),
        "peer without pack must fold identical install presets from the log"
    );

    // 2. After `pack.remove` and a reopen, the past once-yes still folds as counted identically.
    lab.owner(core_pack::verbs::REMOVE, &LEDGER);
    let removed = lab.tick();
    assert!(removed.refused.is_empty(), "{:?}", removed.refused);
    let lab = lab.reopen();
    assert_eq!(
        log::verdict(&lab.rows(), &once_act_id),
        Some(Verdict::Counted),
        "reopen after pack.remove must keep the counted verdict"
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&ask_id),
        Some(&counted),
        "reopen after pack.remove must fold the past preset once_yes identically"
    );
}

#[test]
fn after_an_admitted_upgrade_that_drops_a_preset_the_past_yes_counts_and_a_new_one_does_not() {
    let mut lab = Lab::open(Rooting::Rooted, vec![ledger_preset_pack(0, true)]);
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );

    // Lead holds ONLY `MEMBER` (never an explicit `ledger.write` Grant).
    // Builder holds explicit `ledger.write` so its own calls still enter Check-in after v1.1.0
    // drops `ledger.write` from `MEMBER`'s preset.
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[LEDGER_WRITE]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-drop-preset", Some(lead.person));

    // Under v1.0.0 (`MEMBER -> ledger.write` carried in admitted install): Lead's yes counts.
    let held_past = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_past = core_gate::call::read_held(&lab.rows(), &held_past)
        .expect("held past")
        .0
        .ask;
    done(lab.answer(&lead, held_past, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    let past_entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_past)
        .cloned()
        .expect("past once_yes counted under v1.0.0");
    let past_once_id = core_vault::ActId(past_entry.act);
    assert_eq!(
        log::verdict(&lab.rows(), &past_once_id),
        Some(Verdict::Counted)
    );

    // Admitted upgrade to v1.1.0 drops `MEMBER -> ledger.write`: replaces v1.0.0's presets in the log.
    let v2 = ledger_preset_pack(1, false);
    lab = lab.reopen_with(vec![v2.clone()]);
    let frame = core_pack_api::ActInput {
        args: v2.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let accept = lab.request(
        core_pack::verbs::ACCEPT_UPGRADE,
        frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &accept));
    let upgraded = lab.tick();
    assert!(upgraded.refused.is_empty(), "{:?}", upgraded.refused);
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);

    // After the upgrade: Lead is on NO rung for a new held write, `checkin.answer` is refused,
    // and a directly signed new `checkin.once_yes` counts for nothing.
    let held_new = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_new = core_gate::call::read_held(&lab.rows(), &held_new)
        .expect("held new")
        .0
        .ask;
    let (new_ask_row, _) = read_ask(&lab.rows(), ask_new).expect("new ask row");
    assert!(new_ask_row.skipped.contains(&RungKind::Lead));
    assert!(
        new_ask_row
            .rungs
            .iter()
            .all(|r| !r.people.contains(&lead.person))
    );
    let _ = refused(lab.answer(&lead, held_new, Reply::ApproveOnce));

    let new_once = ledger_once_yes(&lab, held_new, builder.person, Reach::At(project));
    let new_once_act = lab.sign(&lead, ACT_ONCE_YES, encode(&new_once), None);
    let new_once_id = new_once_act.id();
    assert_eq!(
        lab.receive(new_once_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK)
    );
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_new), None);
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&ask_past),
        Some(&past_entry)
    );

    // Peer without the pack (before pack.catalogue arrives) and reopen both keep the past yes counted and refuse the new one.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &past_once_id),
        Some(Verdict::Counted)
    );
    assert_eq!(peer.folded.once_yes.for_ask(&ask_past), Some(&past_entry));
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &new_once_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(peer.folded.once_yes.for_ask(&ask_new), None);

    let lab = lab.reopen();
    assert_eq!(
        log::verdict(&lab.rows(), &past_once_id),
        Some(Verdict::Counted)
    );
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&ask_past),
        Some(&past_entry)
    );
    assert_eq!(
        log::verdict(&lab.rows(), &new_once_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_new), None);
}

#[test]
fn a_lead_by_a_preset_an_admitted_install_carries_is_on_its_rung_and_its_answer_runs_the_act() {
    // Proof (g)'s twin with a lead holding ONLY `MEMBER` (no explicit `ledger.write` Grant):
    // `pack.install` carries `MEMBER -> ledger.write` in the admitted `ACT_INSTALL` act.
    let pack = ledger_preset_pack(0, true);
    let pack_decl = pack.0.clone();
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack]);
    lab.install(&pack_decl);

    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-preset-lead-g", Some(lead.person));

    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;
    let (ask_row, _) = read_ask(&lab.rows(), ask_id).expect("ask row");
    assert_eq!(ask_row.rung, 0);
    assert_eq!(ask_row.rungs[0].kind, RungKind::Lead);
    assert_eq!(ask_row.rungs[0].people, vec![lead.person]);

    let lead_asks = lab.asks(&lead);
    assert_eq!(lead_asks.len(), 1, "preset lead sees the ask on its rung");
    assert_eq!(lead_asks[0].ask, ask_id);
    assert!(lead_asks[0].reached);
    let owner_asks = lab.asks(OWNER);
    assert_eq!(owner_asks.len(), 1);
    assert!(
        !owner_asks[0].reached,
        "Owner not reached while Lead stands on its rung"
    );

    assert!(lab.rows().scan(&LEDGER_ROW, b"").is_empty());

    done(lab.answer(&lead, held_id, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    assert_eq!(
        lab.rows().scan(&LEDGER_ROW, b"").len(),
        1,
        "lead's preset-backed answer ran the held act"
    );

    let entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_id)
        .cloned()
        .expect("once_yes counted on primary");
    assert_eq!(entry.approver, lead.person);
    assert_eq!(
        log::verdict(&lab.rows(), &core_vault::ActId(entry.act)),
        Some(Verdict::Counted)
    );

    // Peer without `ledger` compiled folds the preset-backed lead once_yes identically before catalogues.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(
        peer.folded.once_yes.for_ask(&ask_id),
        Some(&entry),
        "peer without pack folds preset-backed lead once_yes identically"
    );
}

#[test]
fn a_batch_install_that_carries_a_wider_preset_counts_for_nothing_anywhere() {
    use core_decls::grant::roles;
    use core_gate_read::opening::{PackBatchOnceWitness, encode_pack_install_payload_with_presets};
    use std::collections::{BTreeMap, BTreeSet};

    // v1.0.0 installed by Owner carries ONLY `MEMBER -> ledger.read` (never `ledger.write`).
    let v1 = ledger_read_write_pack(0, &[LEDGER_READ]);
    let mut lab = Lab::open(Rooting::Rooted, vec![v1]);
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );

    let mina = lab.let_in("Mina", &[LEDGER_READ]);
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[LEDGER_WRITE]);
    lab.give_role(builder.holder(), roles::MEMBER);
    let (_, project) = lab.start_project("agents-batch-widen", Some(lead.person));

    // Reopen with non-widening v1.1.0 waiting and obtain a genuine Owner batch `ApproveOnce` for Mina.
    let v2 = ledger_read_write_pack(1, &[LEDGER_READ]);
    let v2_pin = v2.0.pin();
    let mut lab = lab.reopen_with(vec![v2]);

    let req = batch_accept_req(&mut lab, vec![v2_pin.clone()]);
    let _held_batch = held(lab.tell(&mina, &req)).0;
    let asked = lab.asked_for_verb(OWNER, &core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES);
    done(lab.choose(OWNER, &asked, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let once_id = lab
        .gate
        .folded
        .once_yes
        .for_ask(&asked.ask)
        .expect("batch once_yes counted")
        .act;
    let witness = PackBatchOnceWitness {
        once_id,
        pins: vec![v2_pin.clone()],
        close: true,
    };

    // 1. Batch install adding a wider power (`ledger.write`) to `MEMBER`: counts for nothing.
    let wider_power: BTreeMap<core_base::register::Name, BTreeSet<core_base::register::Name>> = [(
        roles::MEMBER,
        [LEDGER_READ, LEDGER_WRITE].into_iter().collect(),
    )]
    .into_iter()
    .collect();
    let wider_power_payload =
        encode_pack_install_payload_with_presets(v2_pin.clone(), Some(&witness), &wider_power);
    let wider_power_act = lab.sign(&mina, core_pack::ACT_INSTALL, wider_power_payload, None);
    let wider_power_id = wider_power_act.id();
    assert_eq!(
        lab.receive(wider_power_act),
        Verdict::CountsForNothing(core_pack::words::NOT_PROVED),
        "batch install widening a role's powers must count for nothing"
    );

    // 2. Batch install adding a new role (`DELEGATE -> ledger.read`): counts for nothing.
    let wider_role: BTreeMap<core_base::register::Name, BTreeSet<core_base::register::Name>> = [
        (roles::MEMBER, [LEDGER_READ].into_iter().collect()),
        (roles::DELEGATE, [LEDGER_READ].into_iter().collect()),
    ]
    .into_iter()
    .collect();
    let wider_role_payload =
        encode_pack_install_payload_with_presets(v2_pin.clone(), Some(&witness), &wider_role);
    let wider_role_act = lab.sign(&mina, core_pack::ACT_INSTALL, wider_role_payload, None);
    let wider_role_id = wider_role_act.id();
    assert_eq!(
        lab.receive(wider_role_act),
        Verdict::CountsForNothing(core_pack::words::NOT_PROVED),
        "batch install widening presets to another role must count for nothing"
    );

    // Neither wider act mutated `pins` or `install_presets`, nor granted `ledger.write` to `MEMBER`.
    assert!(
        !lab.gate
            .folded
            .pins
            .get(&LEDGER)
            .is_some_and(|ps| ps.contains(&v2_pin.hash.0))
    );
    assert_eq!(
        lab.gate.folded.install_presets_of(&LEDGER),
        Some(
            &[(roles::MEMBER, [LEDGER_READ].into_iter().collect())]
                .into_iter()
                .collect()
        )
    );

    let held_write = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_write = core_gate::call::read_held(&lab.rows(), &held_write)
        .expect("held write")
        .0
        .ask;
    let once_write = ledger_once_yes(&lab, held_write, builder.person, Reach::At(project));
    let once_write_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once_write), None);
    let once_write_id = once_write_act.id();
    assert_eq!(
        lab.receive(once_write_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK),
        "widened batch preset must never authorize a once_yes"
    );
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_write), None);

    // 3. The SAME batch witness with a narrowed preset (`{}`) counts cleanly (proving refusal above
    //    was strictly the widening check, and that narrowing on the batch road works).
    let narrowed_payload =
        encode_pack_install_payload_with_presets(v2_pin.clone(), Some(&witness), &BTreeMap::new());
    let narrowed_act = lab.sign(&mina, core_pack::ACT_INSTALL, narrowed_payload, None);
    let narrowed_id = narrowed_act.id();
    assert_eq!(
        lab.receive(narrowed_act),
        Verdict::Counted,
        "narrowing batch install under the same witness must count"
    );
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);

    // 4. Peer without `ledger` compiled (before catalogues) and reopen agree on every verdict.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    let reopened = lab.reopen();
    for (label, snap, folded) in [
        ("peer", peer.store.snapshot(), &peer.folded),
        ("reopen", reopened.rows(), &reopened.gate.folded),
    ] {
        assert_eq!(
            log::verdict(&snap, &wider_power_id),
            Some(Verdict::CountsForNothing(core_pack::words::NOT_PROVED)),
            "{label}: wider power batch install must count for nothing"
        );
        assert_eq!(
            log::verdict(&snap, &wider_role_id),
            Some(Verdict::CountsForNothing(core_pack::words::NOT_PROVED)),
            "{label}: wider role batch install must count for nothing"
        );
        assert_eq!(
            log::verdict(&snap, &once_write_id),
            Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK)),
            "{label}: once_yes relying on wider batch preset must count for nothing"
        );
        assert_eq!(
            log::verdict(&snap, &narrowed_id),
            Some(Verdict::Counted),
            "{label}: narrowed batch install must stay counted"
        );
        assert_eq!(folded.install_presets_of(&LEDGER), None);
    }
}

#[test]
fn an_install_act_written_before_this_row_carries_no_preset_and_counts_for_nothing() {
    use core_gate_read::opening::{PACK_INSTALL_PRESETS_MAGIC, PACK_INSTALL_PRESETS_VERSION};

    let pack = ledger_preset_pack(0, true);
    let pin = pack.0.pin();
    let old_bytes = postcard::to_allocvec(&core_pack::InstallAct { pin: pin.clone() }).unwrap();

    // Install using the exact pre-row-2 payload bytes (`InstallAct { pin }` alone, no presets).
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![pack]);
    let install_act = log::acts(&lab.rows())
        .into_iter()
        .find(|a| a.body.kind == core_pack::ACT_INSTALL)
        .expect("old-format ACT_INSTALL in log");
    assert_eq!(
        install_act.body.payload, old_bytes,
        "install act must hold the exact old bytes written before this row"
    );
    assert_eq!(
        log::verdict(&lab.rows(), &install_act.id()),
        Some(Verdict::Counted),
        "old-format install act itself still folds as Counted for PK-7"
    );
    assert!(
        lab.gate
            .folded
            .pins
            .get(&LEDGER)
            .is_some_and(|ps| ps.contains(&pin.hash.0))
    );
    assert_eq!(
        lab.gate.folded.install_presets_of(&LEDGER),
        None,
        "old-format install act carries no role presets"
    );

    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-old-install", Some(lead.person));

    let held_id = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_id = core_gate::call::read_held(&lab.rows(), &held_id)
        .expect("held act")
        .0
        .ask;
    let (ask_row, _) = read_ask(&lab.rows(), ask_id).expect("ask row");
    assert!(ask_row.skipped.contains(&RungKind::Lead));
    let _ = refused(lab.answer(&lead, held_id, Reply::ApproveOnce));

    let once = ledger_once_yes(&lab, held_id, builder.person, Reach::At(project));
    let once_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once), None);
    let once_id = once_act.id();
    assert_eq!(
        lab.receive(once_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK)
    );
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_id), None);

    // CONDITION NOT READ: an install act whose presets section cannot be decoded also carries
    // nothing (no power from it, no refusal of the install itself).
    let mut corrupt_payload = old_bytes;
    corrupt_payload.extend_from_slice(PACK_INSTALL_PRESETS_MAGIC);
    corrupt_payload.push(PACK_INSTALL_PRESETS_VERSION);
    corrupt_payload.extend_from_slice(&[0xFF, 0xFF, 0x05]);
    let corrupt_id = lab.this_machine_signs(core_pack::ACT_INSTALL, corrupt_payload);
    assert_eq!(
        log::verdict(&lab.rows(), &corrupt_id),
        Some(Verdict::Counted),
        "undecodable presets must not refuse the install act"
    );
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);

    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &once_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &corrupt_id),
        Some(Verdict::Counted)
    );
    assert_eq!(peer.folded.install_presets_of(&LEDGER), None);
}

#[test]
fn a_recount_from_the_log_alone_equals_the_running_fold() {
    use core_decls::grant::roles;
    use core_gate_read::folded::{FoldContext, Folded};
    use core_gate_read::opening::{
        PACK_INSTALL_PRESETS_MAGIC, PACK_INSTALL_PRESETS_VERSION,
        encode_pack_install_payload_with_presets,
    };
    use std::collections::{BTreeMap, BTreeSet};

    let mut lab = Lab::open(Rooting::Rooted, vec![ledger_preset_pack(0, true)]);
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );

    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[LEDGER_WRITE]);
    lab.give_role(builder.holder(), roles::MEMBER);
    let (_, project) = lab.start_project("agents-recount", Some(lead.person));

    // Step 1: Under v1.0.0 (`MEMBER -> ledger.write`), Lead's once_yes #1 counts.
    let held_1 = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_1 = core_gate::call::read_held(&lab.rows(), &held_1)
        .expect("held 1")
        .0
        .ask;
    let once_1 = ledger_once_yes(&lab, held_1, builder.person, Reach::At(project));
    let once_1_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once_1), None);
    let once_1_id = once_1_act.id();
    assert_eq!(lab.receive(once_1_act), Verdict::Counted);

    // Step 2: Owner upgrade v1.1.0 drops `MEMBER -> ledger.write`; once_yes #2 counts for nothing.
    let v2 = ledger_preset_pack(1, false);
    let v2_pin = v2.0.pin();
    let v2_payload = encode_pack_install_payload_with_presets(v2_pin, None, &BTreeMap::new());
    lab.this_machine_signs(core_pack::ACT_INSTALL, v2_payload);

    let held_2 = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let mut once_2 = ledger_once_yes(&lab, held_2, builder.person, Reach::At(project));
    once_2.ask = AskId(id("recount-ask-2"));
    once_2.held_act = id("recount-held-2");
    let once_2_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once_2), None);
    let once_2_id = once_2_act.id();
    assert_eq!(
        lab.receive(once_2_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK)
    );

    // Step 3: Owner upgrade v1.2.0 re-adds `MEMBER -> ledger.write`; once_yes #3 counts.
    let v3_pin = ledger_preset_pack(2, true).0.pin();
    let v3_presets: BTreeMap<core_base::register::Name, BTreeSet<core_base::register::Name>> =
        [(roles::MEMBER, [LEDGER_WRITE].into_iter().collect())]
            .into_iter()
            .collect();
    let v3_payload = encode_pack_install_payload_with_presets(v3_pin, None, &v3_presets);
    lab.this_machine_signs(core_pack::ACT_INSTALL, v3_payload);

    let mut once_3 = ledger_once_yes(&lab, held_2, builder.person, Reach::At(project));
    once_3.ask = AskId(id("recount-ask-3"));
    once_3.held_act = id("recount-held-3");
    let once_3_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once_3), None);
    let once_3_id = once_3_act.id();
    assert_eq!(lab.receive(once_3_act), Verdict::Counted);

    // Step 4: Owner install v1.3.0 with undecodable presets tail clears presets; once_yes #4 fails.
    let v4_pin = ledger_preset_pack(3, true).0.pin();
    let mut v4_payload = postcard::to_allocvec(&core_pack::InstallAct { pin: v4_pin }).unwrap();
    v4_payload.extend_from_slice(PACK_INSTALL_PRESETS_MAGIC);
    v4_payload.push(PACK_INSTALL_PRESETS_VERSION);
    v4_payload.extend_from_slice(&[0xFE, 0x01]);
    lab.this_machine_signs(core_pack::ACT_INSTALL, v4_payload);

    let mut once_4 = ledger_once_yes(&lab, held_2, builder.person, Reach::At(project));
    once_4.ask = AskId(id("recount-ask-4"));
    once_4.held_act = id("recount-held-4");
    let once_4_act = lab.sign(&lead, ACT_ONCE_YES, encode(&once_4), None);
    let once_4_id = once_4_act.id();
    assert_eq!(
        lab.receive(once_4_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK)
    );

    // Pair packless peer BEFORE snapshotting so peer and primary hold the exact same full log.
    let mut peer = lab.pair_in_full_with_packs(&[]);

    // Snapshot running fold state and every log verdict.
    let running_once_yes = lab.gate.folded.once_yes.clone();
    let running_pins = lab.gate.folded.pins.clone();
    let running_presets = lab.gate.folded.install_presets().clone();
    let all_acts = log::acts(&lab.rows());
    let running_verdicts: Vec<(core_vault::ActId, Option<Verdict>)> = all_acts
        .iter()
        .map(|a| (a.id(), log::verdict(&lab.rows(), &a.id())))
        .collect();
    assert!(running_once_yes.for_ask(&ask_1).is_some());
    assert_eq!(
        log::verdict(&lab.rows(), &once_1_id),
        Some(Verdict::Counted)
    );
    assert_eq!(
        log::verdict(&lab.rows(), &once_2_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(
        log::verdict(&lab.rows(), &once_3_id),
        Some(Verdict::Counted)
    );
    assert_eq!(
        log::verdict(&lab.rows(), &once_4_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );

    // 1. Recount on primary via `Folded::from_log` and `fold::refold`.
    let t = lab.next();
    let primary_read = lab.gate.read_state(t);
    let primary_from_log =
        Folded::from_log(&primary_read.snapshot, &FoldContext::of(&primary_read))
            .expect("primary from_log");
    assert_eq!(primary_from_log.once_yes, running_once_yes);
    assert_eq!(primary_from_log.pins, running_pins);
    assert_eq!(primary_from_log.install_presets(), &running_presets);
    let primary_refold = core_gate::fold::refold(&primary_read, 0).expect("primary refold");
    assert_eq!(primary_refold.next.once_yes, running_once_yes);
    assert_eq!(primary_refold.next.pins, running_pins);
    assert_eq!(primary_refold.next.install_presets(), &running_presets);

    // 2. Recount from the log ALONE on a packless peer (zero packs compiled, zero catalogue rows).
    lab.sync_without_catalogues(&mut peer);
    let peer_snap = peer.store.snapshot();
    for (act_id, expected_verdict) in &running_verdicts {
        assert_eq!(
            log::verdict(&peer_snap, act_id),
            *expected_verdict,
            "packless peer verdict mismatch for act {act_id:?}"
        );
    }
    assert_eq!(peer.folded.once_yes, running_once_yes);
    assert_eq!(peer.folded.pins, running_pins);
    assert_eq!(peer.folded.install_presets(), &running_presets);

    let t = lab.next();
    let peer_read = peer.read_state(t);
    let peer_from_log = Folded::from_log(&peer_read.snapshot, &FoldContext::of(&peer_read))
        .expect("packless peer from_log");
    assert_eq!(peer_from_log.once_yes, running_once_yes);
    assert_eq!(peer_from_log.pins, running_pins);
    assert_eq!(peer_from_log.install_presets(), &running_presets);

    // 3. Reopen primary from disk: full recount equals running fold.
    let lab = lab.reopen();
    assert_eq!(lab.gate.folded.once_yes, running_once_yes);
    assert_eq!(lab.gate.folded.pins, running_pins);
    assert_eq!(lab.gate.folded.install_presets(), &running_presets);
    for (act_id, expected_verdict) in &running_verdicts {
        assert_eq!(
            log::verdict(&lab.rows(), act_id),
            *expected_verdict,
            "reopen verdict mismatch for act {act_id:?}"
        );
    }
}

fn ledger_guarded_preset_pack(minor: u32, guarded: bool) -> Pack {
    let mut d = declared(LEDGER, &[]);
    d.version = core_pack_api::Version::new(1, minor, 0);
    d.effects[0].guarded = guarded;
    d.kinds = vec![table(&LEDGER_ROW)];
    d.verbs = vec![writes(&LEDGER, &LEDGER_WRITE)];
    d.words.role_presets = vec![core_pack_api::RolePreset {
        role: core_decls::grant::roles::MEMBER,
        powers: vec![LEDGER_WRITE],
    }];
    pack_of(d, |run| Ok(run.put(&LEDGER_ROW, &())))
}

fn install_act_presets_for_pin(
    lab: &Lab,
    pin: &core_pack_api::Pin,
) -> std::collections::BTreeMap<
    core_base::register::Name,
    std::collections::BTreeSet<core_base::register::Name>,
> {
    log::acts(&lab.rows())
        .into_iter()
        .filter(|act| act.body.kind == core_pack::ACT_INSTALL)
        .filter_map(|act| {
            core_gate_read::opening::decode_pack_install_payload_full(&act.body.payload).ok()
        })
        .find(|decoded| &decoded.act.pin == pin)
        .expect("signed ACT_INSTALL for pin in log")
        .role_presets
}

#[test]
fn an_upgrade_that_unguards_an_effect_carries_its_presets_in_the_install_act() {
    let v1 = ledger_guarded_preset_pack(0, true);
    let effect_name = v1.0.effects[0].name.clone();
    let mut lab = Lab::open(Rooting::Rooted, vec![v1.clone()]);
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| e.guarded),
        "pre-commit tables must hold v1's guarded effect"
    );
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);

    // Lead holds ONLY `MEMBER` (no explicit `ledger.write` Grant).
    // Builder holds explicit `ledger.write` so its calls enter Check-in under both v1 and v2/v3.
    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[LEDGER_WRITE]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-unguard-upgrade", Some(lead.person));

    // Under v1 (`guarded: true`), Lead is skipped on the Check-in ladder.
    let held_v1 = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_v1 = core_gate::call::read_held(&lab.rows(), &held_v1)
        .expect("held v1")
        .0
        .ask;
    let (v1_ask_row, _) = read_ask(&lab.rows(), ask_v1).expect("v1 ask row");
    assert!(v1_ask_row.skipped.contains(&RungKind::Lead));
    assert!(
        v1_ask_row
            .rungs
            .iter()
            .all(|r| !r.people.contains(&lead.person))
    );
    done(lab.answer(OWNER, held_v1, Reply::Deny));
    let _ = lab.tick();

    // Stage v1.1.0 via `pack.upgrade` while pre-commit `tables.effects` still holds v1's `guarded: true`.
    let v2 = ledger_guarded_preset_pack(1, false);
    let stage_frame = core_pack_api::ActInput {
        args: v2.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let stage = lab.request(
        core_pack::verbs::UPGRADE,
        stage_frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &stage));
    let staged = lab.tick();
    assert!(staged.refused.is_empty(), "{:?}", staged.refused);
    assert!(
        install_act_presets_for_pin(&lab, &v2.0.pin())
            .get(&core_decls::grant::roles::MEMBER)
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "pack.upgrade ACT_INSTALL must carry MEMBER -> ledger.write when the new declaration unguards its effect"
    );

    // Pre-commit tables STILL hold v1's `guarded: true` because `pack.upgrade` left v1 in force.
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| e.guarded),
        "pre-commit tables still hold v1's guarded effect before accept_upgrade"
    );

    // Land v1.2.0 via `pack.accept_upgrade` while pre-commit `tables.effects` holds v1's `guarded: true`.
    let v3 = ledger_guarded_preset_pack(2, false);
    let accept_frame = core_pack_api::ActInput {
        args: v3.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let accept = lab.request(
        core_pack::verbs::ACCEPT_UPGRADE,
        accept_frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &accept));
    let accepted = lab.tick();
    assert!(accepted.refused.is_empty(), "{:?}", accepted.refused);
    assert!(
        install_act_presets_for_pin(&lab, &v3.0.pin())
            .get(&core_decls::grant::roles::MEMBER)
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "pack.accept_upgrade ACT_INSTALL must carry MEMBER -> ledger.write when the new declaration unguards its effect"
    );
    assert!(
        lab.gate
            .folded
            .install_presets_of(&LEDGER)
            .and_then(|m| m.get(&core_decls::grant::roles::MEMBER))
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "folded install presets must carry MEMBER -> ledger.write after unguarding upgrade"
    );

    // Reopen with v3 compiled so the rebuilt Tables/VerbTable run v3, and confirm preset-only Lead
    // is back on its rung and its answer runs the held act.
    let mut lab = lab.reopen_with(vec![v3.clone()]);
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| !e.guarded),
        "post-upgrade tables must see v3's unguarded effect"
    );

    let held_v3 = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_v3 = core_gate::call::read_held(&lab.rows(), &held_v3)
        .expect("held v3")
        .0
        .ask;
    let (v3_ask_row, _) = read_ask(&lab.rows(), ask_v3).expect("v3 ask row");
    assert_eq!(v3_ask_row.rung, 0);
    assert_eq!(v3_ask_row.rungs[0].kind, RungKind::Lead);
    assert_eq!(v3_ask_row.rungs[0].people, vec![lead.person]);

    done(lab.answer(&lead, held_v3, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    assert_eq!(lab.rows().scan(&LEDGER_ROW, b"").len(), 1);
    let entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_v3)
        .cloned()
        .expect("lead's preset-backed once_yes counted after unguarding upgrade");
    assert_eq!(entry.approver, lead.person);
    assert_eq!(
        log::verdict(&lab.rows(), &core_vault::ActId(entry.act)),
        Some(Verdict::Counted)
    );

    // A peer without `ledger` compiled folds the unguarding upgrade's presets and once_yes identically.
    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(peer.folded.once_yes.for_ask(&ask_v3), Some(&entry));
}

#[test]
fn an_upgrade_that_guards_an_effect_drops_its_presets_from_the_install_act() {
    let v1 = ledger_guarded_preset_pack(0, false);
    let effect_name = v1.0.effects[0].name.clone();
    let mut lab = Lab::open(Rooting::Rooted, vec![v1.clone()]);
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| !e.guarded),
        "pre-commit tables must hold v1's unguarded effect"
    );
    assert!(
        lab.gate
            .folded
            .install_presets_of(&LEDGER)
            .and_then(|m| m.get(&core_decls::grant::roles::MEMBER))
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "v1 install act carries MEMBER -> ledger.write while effect is unguarded"
    );

    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[LEDGER_WRITE]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-guard-upgrade", Some(lead.person));

    // Under v1 (`guarded: false`), Lead answers by preset and the past yes counts.
    let held_past = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_past = core_gate::call::read_held(&lab.rows(), &held_past)
        .expect("held past")
        .0
        .ask;
    done(lab.answer(&lead, held_past, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    let past_entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_past)
        .cloned()
        .expect("past preset once_yes counted under v1");
    let past_once_id = core_vault::ActId(past_entry.act);
    assert_eq!(
        log::verdict(&lab.rows(), &past_once_id),
        Some(Verdict::Counted)
    );

    // Upgrade to v1.1.0 guarding `ledger.effect` (still listing `MEMBER -> ledger.write` in
    // `role_presets`) while pre-commit `tables.effects` still holds stale `guarded: false`.
    let v2 = ledger_guarded_preset_pack(1, true);
    let accept_frame = core_pack_api::ActInput {
        args: v2.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let accept = lab.request(
        core_pack::verbs::ACCEPT_UPGRADE,
        accept_frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &accept));
    let accepted = lab.tick();
    assert!(accepted.refused.is_empty(), "{:?}", accepted.refused);
    assert!(
        install_act_presets_for_pin(&lab, &v2.0.pin()).is_empty(),
        "stale unguarded entry in pre-commit tables must add nothing when v2 guards its effect"
    );
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);

    // Reopen with v2 compiled: Lead is skipped on the ladder, refused at `checkin.answer`, and a
    // directly signed `checkin.once_yes` counts for nothing while the past yes stays counted.
    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| e.guarded),
        "post-upgrade tables must see v2's guarded effect"
    );

    let held_new = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_new = core_gate::call::read_held(&lab.rows(), &held_new)
        .expect("held new")
        .0
        .ask;
    let (new_ask_row, _) = read_ask(&lab.rows(), ask_new).expect("new ask row");
    assert!(new_ask_row.skipped.contains(&RungKind::Lead));
    assert!(
        new_ask_row
            .rungs
            .iter()
            .all(|r| !r.people.contains(&lead.person))
    );
    let _ = refused(lab.answer(&lead, held_new, Reply::ApproveOnce));

    let new_once = ledger_once_yes(&lab, held_new, builder.person, Reach::At(project));
    let new_once_act = lab.sign(&lead, ACT_ONCE_YES, encode(&new_once), None);
    let new_once_id = new_once_act.id();
    assert_eq!(
        lab.receive(new_once_act),
        Verdict::CountsForNothing(ANSWERER_WOULD_ASK)
    );
    assert_eq!(lab.gate.folded.once_yes.for_ask(&ask_new), None);
    assert_eq!(
        lab.gate.folded.once_yes.for_ask(&ask_past),
        Some(&past_entry)
    );

    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &past_once_id),
        Some(Verdict::Counted)
    );
    assert_eq!(
        log::verdict(&peer.store.snapshot(), &new_once_id),
        Some(Verdict::CountsForNothing(ANSWERER_WOULD_ASK))
    );
    assert_eq!(peer.folded.once_yes.for_ask(&ask_new), None);
}

#[test]
fn a_replace_that_unguards_an_effect_carries_its_presets_in_the_install_act() {
    use core_checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
    use core_checkin::{Mode, Subject, Whom};

    let v1 = ledger_guarded_preset_pack(0, true);
    let effect_name = v1.0.effects[0].name.clone();
    let mut lab = Lab::bare(Rooting::Rooted, vec![v1.clone()]);
    lab.set(
        core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
        core_decls::setting::Value::Bool(true),
    );
    lab.set(
        core_decls::pack::keys::ASK_ON_EVERY_UPGRADE,
        core_decls::setting::Value::Bool(true),
    );
    for class in [REVERSIBLE_WORK, WIDEN_OTHERS_GRANT] {
        lab.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
    }

    // Install v1 (`guarded: true`) under hold_code without running its owed test run: lands as a
    // Candidate while pre-commit `tables.effects` holds v1's `guarded: true`.
    let install_frame = core_pack_api::ActInput {
        args: v1.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let install_req = lab.request(
        core_pack::verbs::INSTALL,
        install_frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &install_req));
    let (_, row) = core_pack::read_row(&lab.rows(), &LEDGER)
        .expect("read catalogue")
        .expect("ledger row");
    assert_eq!(row.state, core_pack::PackState::Candidate);
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| e.guarded),
        "pre-commit tables must hold v1's guarded effect before pack.replace"
    );
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);

    // Replace the candidate with v1.1.0 unguarding `ledger.effect` while pre-commit `tables.effects`
    // still holds v1's `guarded: true`.
    let v2 = ledger_guarded_preset_pack(1, false);
    let replace_frame = core_pack_api::ActInput {
        args: v2.0.encode(),
        ..core_pack_api::ActInput::default()
    };
    let replace_req = lab.request(
        core_pack::verbs::REPLACE,
        replace_frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &replace_req));
    assert!(
        install_act_presets_for_pin(&lab, &v2.0.pin())
            .get(&core_decls::grant::roles::MEMBER)
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "pack.replace ACT_INSTALL must carry MEMBER -> ledger.write when the replacement unguards its effect"
    );
    assert!(
        lab.gate
            .folded
            .install_presets_of(&LEDGER)
            .and_then(|m| m.get(&core_decls::grant::roles::MEMBER))
            .is_some_and(|ps| ps.contains(&LEDGER_WRITE)),
        "folded install presets must carry MEMBER -> ledger.write after unguarding replace"
    );

    // Lift the hold so v2 becomes Active, reopen with v2 compiled, and confirm preset-only Lead
    // is on its rung and its answer runs the held act.
    let lift_frame = core_pack_api::ActInput {
        args: encode(&LEDGER),
        ..core_pack_api::ActInput::default()
    };
    let lift_req = lab.request(
        core_pack::verbs::LIFT_HOLD,
        lift_frame.encode(),
        vault_place(),
    );
    done(lab.tell(OWNER, &lift_req));
    let lifted = lab.tick();
    assert!(lifted.refused.is_empty(), "{:?}", lifted.refused);
    let (_, row_after) = core_pack::read_row(&lab.rows(), &LEDGER)
        .expect("read catalogue after lift")
        .expect("ledger row after lift");
    assert_eq!(row_after.state, core_pack::PackState::Active);

    let mut lab = lab.reopen_with(vec![v2.clone()]);
    assert!(
        lab.gate
            .tables
            .effects
            .get(&effect_name)
            .is_some_and(|e| !e.guarded),
        "post-replace tables must see v2's unguarded effect"
    );

    let lead = lab.let_in_agent("Lead", &[]);
    lab.give_role(lead.holder(), core_decls::grant::roles::MEMBER);
    let builder = lab.let_in_unnamed_agent("Builder", &[]);
    lab.give_role(builder.holder(), core_decls::grant::roles::MEMBER);
    let (_, project) = lab.start_project("agents-unguard-replace", Some(lead.person));

    let held_v2 = held(lab.call_at(&builder, LEDGER_WRITE, &(), project)).0;
    let ask_v2 = core_gate::call::read_held(&lab.rows(), &held_v2)
        .expect("held v2")
        .0
        .ask;
    let (v2_ask_row, _) = read_ask(&lab.rows(), ask_v2).expect("v2 ask row");
    assert_eq!(v2_ask_row.rung, 0);
    assert_eq!(v2_ask_row.rungs[0].kind, RungKind::Lead);
    assert_eq!(v2_ask_row.rungs[0].people, vec![lead.person]);

    done(lab.answer(&lead, held_v2, Reply::ApproveOnce));
    let resumed = lab.tick();
    assert!(resumed.refused.is_empty(), "{:?}", resumed.refused);
    assert_eq!(lab.rows().scan(&LEDGER_ROW, b"").len(), 1);
    let entry = lab
        .gate
        .folded
        .once_yes
        .for_ask(&ask_v2)
        .cloned()
        .expect("lead's preset-backed once_yes counted after unguarding replace");
    assert_eq!(entry.approver, lead.person);
    assert_eq!(
        log::verdict(&lab.rows(), &core_vault::ActId(entry.act)),
        Some(Verdict::Counted)
    );

    let mut peer = lab.pair_in_full_with_packs(&[]);
    lab.sync_without_catalogues(&mut peer);
    assert_eq!(peer.folded.once_yes.for_ask(&ask_v2), Some(&entry));
}

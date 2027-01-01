//! A signed once-yes binds one held write to one approver across machines.

use crate::laboratory::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::CountedOnceYes;
use core_checkin::words::{ANSWERER_WOULD_ASK, NOT_ON_RUNG, OWN_ASK};
use core_checkin::{ACT_ONCE_YES, AskId, AskState, OnceYes, Reply, RungKind, read_ask};
use core_decls::grant::{Reach, powers, roles::MEMBER};
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd,
};
use core_gate::core_body::part_b::checkin::ANSWER;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::core_body::part_b::opening_request::OpeningOutcome;
use core_gate::open::vault_place;
use core_gate::{CallReq, Gate, HeldId};
use core_gate_read::opening::OnceTarget;
use core_gate_read::opening::OpeningChoice::{ApproveAlways, ApproveOnce, Deny};
use core_grant::words::MISSING_POWER;
use core_machine::MachineId;
use core_people::PersonId;
use core_people::words::NOT_OWNER_GRADE;
use core_replica::{Unit, encode as encode_unit};
use core_rows::scope::{Axis, Place};
use core_rows::store::{RowKey, View};
use core_scope::acts::{ACT_ROOM_LINE, line_payload};
use core_scope::room::{RoomRoster, RoomState};
use core_scope::words::NOT_A_MEMBER;
use core_scope::{Actor, ActorKind, TABLE_ROOM, VaultStanding};
use core_vault::{ActId, SignedAct, Verdict, log};

fn make_room(lab: &mut Lab, who: Option<&Device>, label: &str) -> (Id, Place) {
    let place = Place {
        relationship: Axis::One(id(label)),
        ..vault_place()
    };
    (lab.read_at(who, MAKE_ROOM, &Nothing, place), place)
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

#[track_caller]
fn both(lab: &mut Lab, peer: &mut Gate, act: SignedAct, expected: Verdict) {
    assert_eq!(lab.receive(act.clone()), expected);
    assert_eq!(receive_on(peer, act, lab.next().recording.0), expected);
}

fn member(room: Id, who: &Device) -> RoomAdd {
    RoomAdd {
        room,
        who: who.person.0,
        history: History::FromNow,
        role: None,
    }
}

fn add_line(lab: &mut Lab, agent: &Device, room: Id, who: &Device) -> Vec<u8> {
    let actor = Actor {
        who: agent.person.0,
        kind: ActorKind::Agent,
    };
    let line = roster_on(&lab.gate, room)
        .add_by(
            &actor,
            VaultStanding::Owner,
            who.person.0,
            History::FromNow,
            None,
            lab.next().authority,
        )
        .unwrap()
        .line;
    line_payload(room, &line)
}

fn assert_member(gate: &Gate, room: Id, who: &Device, expected: RoomState) {
    let stored = roster_on(gate, room);
    let folded = gate.folded.scope.rooms.get(&room).expect("folded room");
    assert_eq!(stored.state_of(&who.person.0), expected);
    assert_eq!(folded.state_of(&who.person.0), expected);
}

fn assert_marked(gate: &Gate, tag: &str, who: &Device) {
    let stored = gate
        .store
        .snapshot()
        .get(&marker(tag))
        .expect("pack marker");
    assert_eq!(stored.read(), Some(who.holder()));
}

#[track_caller]
fn assert_spent(gate: &Gate, ask: AskId, expected: Option<Id>) {
    let once = gate
        .folded
        .once_yes
        .for_ask(&ask)
        .expect("approval counted");
    assert_eq!(once.spent_by, expected);
}

#[track_caller]
fn applied(lab: &Lab, ask: AskId, receipt: &core_gate::Receipt) -> Id {
    let [act] = receipt.acts.as_slice() else {
        panic!("expected one act for {ask:?}")
    };
    assert_spent(&lab.gate, ask, Some(act.0));
    act.0
}

fn door_lab() -> Lab {
    let mut lab = Lab::with_door(Rooting::Rooted);
    lab.people_move_without_an_ask();
    lab
}

impl Lab {
    fn hold_request(
        &mut self,
        agent: &Device,
        verb: Name,
        args: &impl serde::Serialize,
        place: Place,
    ) -> (CallReq, HeldId) {
        let req = self.request_at(verb, args, place);
        let held = held(self.tell(agent, &req)).0;
        (req, held)
    }

    fn target_done(&mut self, agent: &Device, req: &CallReq, verb: Name, ask: AskId) -> Id {
        let (output, receipt) = done(self.tell(agent, req));
        let OpeningOutcome::TargetDone {
            verb: actual,
            grant,
            ..
        } = decode(&output)
        else {
            panic!("expected completed target {verb}")
        };
        assert_eq!((actual, grant), (verb, None));
        assert_eq!(receipt.actor, agent.holder());
        applied(self, ask, &receipt)
    }
}

#[test]
fn two_machine_once_yes_counts_for_pack_and_direct_core_writes_by_owner() {
    let mut lab = door_lab();
    let second = lab.second_owner("Bea");
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let [kael, milo] = ["Kael", "Milo"].map(|name| lab.let_in(name, &[powers::READ]));
    let agent = lab.let_in_agent("Eve", &[WRITE, powers::WORK, SET_NAME]);
    let (room, place) = make_room(&mut lab, Some(&hana), "team-room");
    let mut peer = lab.joined_peer();

    let add = member(room, &kael);
    let closed = lab.call(&agent, WRITE, &"pack-once");
    lab.assert_held_for_power(closed, &WRITE);
    let closed = lab.call_at(&agent, ADD_TO_ROOM, &add, place);
    lab.assert_held_for_power(closed, &ADD_TO_ROOM);
    let (pack, pack_held) = lab.asks_opening(&agent, &WRITE, Some("pack-once"));
    let (core, core_held) = lab.asks_opening_at(&agent, &ADD_TO_ROOM, &add, place);
    for who in [OWNER, Some(&second)] {
        let asks = lab.openings_asked(who);
        assert_eq!(asks.len(), 2);
        for verb in [WRITE, ADD_TO_ROOM] {
            let ask = asks.iter().find(|p| p.key == opening_of(&verb).1).unwrap();
            assert_eq!(ask.choices[0].choice, ApproveOnce);
            for choice in [ApproveOnce, ApproveAlways, Deny] {
                assert!(
                    ask.choices.iter().any(|c| c.choice == choice),
                    "{verb} missing {choice:?}"
                );
            }
        }
    }
    let write = lab.asked(&WRITE);
    let join = lab
        .openings_asked(&second)
        .into_iter()
        .find(|p| p.key == opening_of(&ADD_TO_ROOM).1)
        .unwrap();
    let grants = |lab: &Lab| lab.gate.folded.grant.standing_of(&agent.holder()).len();
    let before = grants(&lab);
    done(lab.choose(OWNER, &write, ApproveOnce));
    done(lab.choose(&second, &join, ApproveOnce));
    assert_eq!(grants(&lab), before);
    for ask in [write.ask, join.ask] {
        assert!(lab.gate.folded.once_yes.for_ask(&ask).is_some());
    }
    lab.tick_ok();
    assert_eq!(lab.marked("pack-once"), Some(agent.holder()));
    let room_act = lab.target_done(&agent, &core, ADD_TO_ROOM, join.ask);
    assert_member(&lab.gate, room, &kael, RoomState::In);
    for (ask, held) in [(write.ask, pack_held), (join.ask, core_held)] {
        assert_eq!(lab.ask_row(ask).state, AskState::Spent);
        refused(lab.resume(held));
    }

    let rename = NameArgs {
        machine: lab.machine(),
        name: "Workshop".into(),
    };
    let (req, _) = lab.asks_opening_at(&agent, &SET_NAME, &rename, vault_place());
    let ask = lab.asked(&SET_NAME);
    assert_eq!(ask.choices[0].choice, ApproveOnce);
    done(lab.choose(OWNER, &ask, ApproveOnce));
    lab.tick_ok();
    let name_act = lab.target_done(&agent, &req, SET_NAME, ask.ask);
    assert_eq!(
        lab.gate.folded.machine.display_name(&rename.machine),
        Some("Workshop")
    );
    lab.exchange(&mut peer);
    let mut lab = lab.reopen();
    for gate in [&peer, &lab.gate] {
        assert_marked(gate, "pack-once", &agent);
        assert_member(gate, room, &kael, RoomState::In);
        assert_eq!(
            gate.folded.machine.display_name(&rename.machine),
            Some("Workshop")
        );
        assert_spent(gate, join.ask, Some(room_act));
        assert_spent(gate, ask.ask, Some(name_act));
    }
    for req in [pack, core] {
        assert!(done(lab.tell(&agent, &req)).0.is_empty());
    }
    let closed = lab.call(&agent, WRITE, &"pack-once");
    lab.assert_held_for_power(closed, &WRITE);
    for who in [&kael, &milo] {
        let closed = lab.call_at(&agent, ADD_TO_ROOM, &member(room, who), place);
        lab.assert_held_for_power(closed, &ADD_TO_ROOM);
    }
    let closed = lab.call(&agent, SET_NAME, &rename);
    lab.assert_held_for_power(closed, &SET_NAME);
    lab.asks_opening(&agent, &WRITE, Some("pack-again"));
    lab.asks_opening_at(&agent, &ADD_TO_ROOM, &member(room, &milo), place);
    assert_eq!(lab.openings_asked(OWNER).len(), 2);
}

#[test]
fn two_machine_once_yes_answered_by_next_holder_up_the_grant_chain() {
    let mut lab = door_lab();
    lab.open_to_all(&WRITE, true);
    lab.open_to_all(&ADD_TO_ROOM, true);
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK, WRITE, ANSWER]);
    lab.give_role(hana.holder(), MEMBER);
    let outsider = lab.let_in("Dan", &[powers::READ, ANSWER]);
    let [kael, milo] = ["Kael", "Milo"].map(|name| lab.let_in(name, &[powers::READ]));
    let (room, place) = make_room(&mut lab, Some(&hana), "holder-room");
    let agent = lab.let_in_agent("Eve", &[]);
    lab.give_proposal(
        agent.holder(),
        &[
            WRITE,
            powers::WORK,
            opening_of(&WRITE).1,
            opening_of(&ADD_TO_ROOM).1,
        ],
    );
    let mut peer = lab.joined_peer();
    let (_, pack) = lab.hold_request(&agent, WRITE, &"chain-pack", vault_place());
    let (req, core) = lab.hold_request(&agent, ADD_TO_ROOM, &member(room, &kael), place);
    let asks = lab.asks(&hana);
    assert_eq!(asks.len(), 2);
    for ask in asks {
        let row = lab.ask_row(ask.ask);
        assert_eq!(row.rungs[ask.rung as usize].kind, RungKind::Holders);
    }
    assert!(lab.asks(&outsider).is_empty());
    assert_eq!(
        refused(lab.answer(&outsider, pack, Reply::ApproveOnce)).word,
        NOT_ON_RUNG
    );
    let deny = held(lab.call(&agent, WRITE, &"chain-deny")).0;
    done(lab.answer(&hana, deny, Reply::Deny));
    lab.tick_ok();
    assert_eq!(lab.marked("chain-deny"), None);
    let core_ask = lab.pending(core).ask;
    for held in [pack, core] {
        let ask = lab.pending(held).ask;
        done(lab.answer(&hana, held, Reply::ApproveOnce));
        let once = lab.gate.folded.once_yes.for_ask(&ask).unwrap();
        assert_eq!(once.approver, hana.person);
        assert!(!once.approver_is_owner);
    }
    lab.tick_ok();
    assert_eq!(lab.marked("chain-pack"), Some(agent.holder()));
    let (_, receipt) = done(lab.tell(&agent, &req));
    let act = applied(&lab, core_ask, &receipt);
    assert_member(&lab.gate, room, &kael, RoomState::In);
    lab.exchange(&mut peer);
    assert_marked(&peer, "chain-pack", &agent);
    assert_member(&peer, room, &kael, RoomState::In);
    assert_spent(&peer, core_ask, Some(act));

    let pack = held(lab.call(&agent, WRITE, &"chain-pack-2")).0;
    let core = held(lab.call_at(&agent, ADD_TO_ROOM, &member(room, &milo), place)).0;
    assert_eq!(lab.asks(&hana).len(), 2);
    let grants: Vec<_> = lab
        .gate
        .folded
        .grant
        .standing_of(&hana.holder())
        .into_iter()
        .map(|g| g.id)
        .collect();
    for grant in grants {
        lab.take_back(grant);
    }
    lab.give(hana.holder(), &[ANSWER]);
    for held in [pack, core] {
        assert_eq!(
            refused(lab.answer(&hana, held, Reply::ApproveOnce)).word,
            ANSWERER_WOULD_ASK
        );
    }
    let helper = lab.let_in("Nora", &[WRITE, ANSWER]);
    lab.give_role(helper.holder(), MEMBER);
    let worker = lab.let_in_agent("Scout", &[WRITE]);
    lab.give_role(worker.holder(), MEMBER);
    lab.asks_first(worker.person, true);
    let first = held(lab.call(&worker, WRITE, &"chain-always-1")).0;
    done(lab.answer(&helper, first, Reply::StopAsking));
    lab.tick_ok();
    assert_eq!(lab.marked("chain-always-1"), Some(worker.holder()));
    done(lab.call(&worker, WRITE, &"chain-always-2"));
    assert_eq!(lab.marked("chain-always-2"), Some(worker.holder()));
}

#[test]
fn signed_once_yes_rejects_unauthorized_signers_widening_reuse_and_demoted_approver_on_both_machines()
 {
    use Verdict::{Counted, CountsForNothing};
    use core_people::acts::KeyClass;
    use core_scope::roles;
    let mut lab = door_lab();
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let outsider = lab.let_in("Mallory", &[powers::READ, powers::WORK]);
    let bea = lab.second_owner("Bea");
    let [kael, milo] = ["Kael", "Milo"].map(|name| lab.let_in(name, &[powers::READ]));
    let agent = lab.let_in_agent("Eve", &[powers::WORK]);
    let (room, place) = make_room(&mut lab, Some(&hana), "sec-room");
    let mut peer = lab.joined_peer();
    let key = opening_of(&ADD_TO_ROOM).0;
    let approval = |tag: &str, requester: PersonId, member: &Device| OnceYes {
        ask: AskId(id(&format!("{tag}-ask"))),
        held_act: id(&format!("{tag}-held")),
        effect: id(&format!("{tag}-effect")),
        requester,
        verb: ADD_TO_ROOM,
        power: core_grant::judge::setting_key_power(&key).unwrap(),
        opening_key: Some(key.clone()),
        reach: Reach::At(place),
        target_digest: OnceTarget::ScopeAddToRoom {
            room,
            who: member.person.0,
            history: History::FromNow,
            role: roles::MEMBER,
        }
        .digest(),
        program: false,
    };
    for (tag, signer, requester, expected) in [
        (
            "forged",
            &outsider,
            agent.person,
            CountsForNothing(NOT_OWNER_GRADE),
        ),
        (
            "self",
            &agent,
            agent.person,
            CountsForNothing(NOT_OWNER_GRADE),
        ),
        ("bea-self", &bea, bea.person, CountsForNothing(OWN_ASK)),
        ("valid", &bea, agent.person, Counted),
    ] {
        let act = lab.sign(
            signer,
            ACT_ONCE_YES,
            encode(&approval(tag, requester, &kael)),
            None,
        );
        both(&mut lab, &mut peer, act, expected);
    }
    let actor = Actor {
        who: agent.person.0,
        kind: ActorKind::Agent,
    };
    let roster = roster_on(&lab.gate, room);
    let now = lab.next().authority;
    let add = |who: &Device, history, role| {
        roster
            .add_by(
                &actor,
                VaultStanding::Owner,
                who.person.0,
                history,
                role,
                now,
            )
            .unwrap()
            .line
    };
    let owner = VaultStanding::Owner;
    for line in [
        add(&milo, History::FromNow, None),
        add(&kael, History::FromNow, Some(roles::ADMIN)),
        add(&kael, History::Full, None),
        roster
            .set_role_by(&actor, owner, hana.person.0, roles::MEMBER, now)
            .unwrap()
            .line,
        roster
            .remove_by(&actor, owner, hana.person.0, now)
            .unwrap()
            .line,
    ] {
        let act = lab.sign(&agent, ACT_ROOM_LINE, line_payload(room, &line), None);
        both(&mut lab, &mut peer, act, CountsForNothing(NOT_A_MEMBER));
    }
    let exact = add(&kael, History::FromNow, None);
    let act = lab.sign(&agent, ACT_ROOM_LINE, line_payload(room, &exact), None);
    both(&mut lab, &mut peer, act, Counted);
    for gate in [&lab.gate, &peer] {
        assert_member(gate, room, &kael, RoomState::In);
    }
    let remove = core_gate::core_body::part_a::scope::RoomMember {
        room,
        who: kael.person.0,
    };
    done(lab.call_at(&hana, REMOVE_FROM_ROOM, &remove, place));
    lab.exchange(&mut peer);
    let replay = add_line(&mut lab, &agent, room, &kael);
    let act = lab.sign(&agent, ACT_ROOM_LINE, replay, None);
    both(&mut lab, &mut peer, act, CountsForNothing(NOT_A_MEMBER));

    let once = approval("before-demotion", agent.person, &milo);
    let act = lab.sign(&bea, ACT_ONCE_YES, encode(&once), None);
    assert_eq!(lab.receive(act), Counted);
    lab.take_back(lab.owner_grant_of(bea.holder()));
    lab.exchange(&mut peer);
    let line = add_line(&mut lab, &agent, room, &milo);
    let act = lab.sign(&agent, ACT_ROOM_LINE, line, None);
    both(&mut lab, &mut peer, act, CountsForNothing(NOT_A_MEMBER));
    for gate in [&lab.gate, &peer] {
        assert_member(gate, room, &milo, RoomState::NotIn);
    }

    let device = Device::new(agent.person);
    let proof = device.possession(&lab.gate, agent.person, KeyClass::Device);
    let enrol = core_people::keys::enrol_key(
        &lab.gate.folded.people,
        agent.person,
        device.public(),
        KeyClass::Device,
        Some(proof),
    )
    .unwrap();
    let act = lab.sign(&agent, enrol.kind, enrol.payload, None);
    assert_eq!(lab.receive(act), Counted);
    let approval = lab.owner_signs(ACT_ONCE_YES, &approval("race", agent.person, &milo));
    lab.exchange(&mut peer);
    let heads = log::heads(&lab.rows());
    let [a, b] = [&agent, &device].map(|device| {
        let line = add_line(&mut lab, &agent, room, &milo);
        lab.sign(device, ACT_ROOM_LINE, line, Some(heads.clone()))
    });
    let ids = [a.id(), b.id()];
    lab.receive(a.clone());
    lab.receive(b.clone());
    for act in [b, a] {
        receive_on(&mut peer, act, lab.next().recording.0);
    }
    let result = |gate: &Gate| ids.map(|act| log::verdict(&gate.store.snapshot(), &act).unwrap());
    let verdicts = result(&lab.gate);
    assert_eq!(verdicts, result(&peer));
    let winner = verdicts.iter().position(|v| *v == Counted).unwrap();
    assert_eq!(verdicts[1 - winner], CountsForNothing(NOT_A_MEMBER));
    for gate in [&lab.gate, &peer] {
        let once = gate.folded.once_yes.get(&approval.0).unwrap();
        assert_eq!(once.spent_by, Some(ids[winner].0));
    }
}

#[test]
fn hosted_owner_sign_in_sudo_signs_once_yes_for_direct_core_write() {
    let mut lab = Lab::hosted_with_door();
    lab.people_move_without_an_ask();
    let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let kael = lab.let_in("Kael", &[powers::READ]);
    let agent = lab.let_in_agent("Eve", &[powers::WORK]);
    let (room, place) = make_room(&mut lab, Some(&hana), "hosted-room");
    let mut peer = lab.joined_peer();
    let add = member(room, &kael);
    let (req, _) = lab.asks_opening_at(&agent, &ADD_TO_ROOM, &add, place);
    let ask = lab.asked(&ADD_TO_ROOM);
    assert_eq!(ask.choices[0].choice, ApproveOnce);
    lab.open_sudo();
    done(lab.choose(OWNER, &ask, ApproveOnce));
    assert!(lab.gate.folded.once_yes.for_ask(&ask.ask).is_some());
    lab.tick_ok();
    lab.target_done(&agent, &req, ADD_TO_ROOM, ask.ask);
    lab.exchange(&mut peer);
    assert_member(&peer, room, &kael, RoomState::In);
    let repeat = lab.call_at(&agent, ADD_TO_ROOM, &add, place);
    lab.assert_held_for_power(repeat, &ADD_TO_ROOM);
}

#[test]
fn closed_owner_open_gate_cannot_be_bypassed_by_ordinary_approve_once() {
    use core_checkin::{Mode, Subject, Whom, classes::MEMBER_ADD};
    use core_machine::DisplayName;
    use core_machine::acts::{KIND_NAME_SET, NameSet};
    let mut lab = door_lab();
    let [kael, milo] = ["Kael", "Milo"].map(|name| lab.let_in(name, &[powers::READ]));
    let hana = lab.let_in("Hana", &[powers::READ, ANSWER]);
    let agent = lab.let_in_agent("Eve", &[SET_NAME]);
    lab.give_role(agent.holder(), MEMBER);
    lab.asks_first(agent.person, true);
    lab.mode(
        Whom::Person(agent.person),
        Subject::Class(MEMBER_ADD),
        Mode::AlwaysAsk,
    );
    let (room, place) = make_room(&mut lab, OWNER, "closed-gate-room");
    let mut peer = lab.joined_peer();
    for verb in [ADD_TO_ROOM, SET_NAME] {
        lab.open_to_all(&verb, true);
    }

    let rename = NameArgs {
        machine: lab.machine(),
        name: "Hijacked".into(),
    };
    let add = |lab: &mut Lab, person| {
        held(lab.call_at(&agent, ADD_TO_ROOM, &member(room, person), place)).0
    };
    let first = add(&mut lab, &kael);
    let name = held(lab.call(&agent, SET_NAME, &rename)).0;
    lab.give(hana.holder(), &[powers::WORK]);
    lab.open_to(&hana, &ADD_TO_ROOM);
    let second = add(&mut lab, &milo);
    let asks = [first, second, name].map(|h| {
        let ask = lab.ask_of(h);
        assert!(!ask.is_power_ask());
        ask.id
    });
    for verb in [ADD_TO_ROOM, SET_NAME] {
        lab.open_to_all(&verb, false);
    }
    for (held, who) in [(first, OWNER), (second, Some(&hana)), (name, OWNER)] {
        done(lab.answer(who, held, Reply::ApproveOnce));
    }
    for (ask, owner) in asks.into_iter().zip([true, false, true]) {
        let once = lab.gate.folded.once_yes.for_ask(&ask).unwrap();
        assert_eq!(once.yes.opening_key, None);
        assert_eq!(once.approver_is_owner, owner);
        assert_eq!(once.spent_by, None);
    }
    for held in [first, second, name] {
        assert_eq!(refused(lab.resume(held)).word, MISSING_POWER);
    }
    lab.exchange(&mut peer);
    for who in [&kael, &milo] {
        let line = add_line(&mut lab, &agent, room, who);
        let act = lab.sign(&agent, ACT_ROOM_LINE, line, None);
        both(
            &mut lab,
            &mut peer,
            act,
            Verdict::CountsForNothing(NOT_A_MEMBER),
        );
        for gate in [&lab.gate, &peer] {
            assert_member(gate, room, who, RoomState::NotIn);
        }
    }
    let payload = NameSet {
        machine: lab.machine(),
        name: DisplayName::try_from(rename.name).unwrap(),
    };
    let act = lab.sign(&agent, KIND_NAME_SET, encode(&payload), None);
    both(
        &mut lab,
        &mut peer,
        act,
        Verdict::CountsForNothing(core_machine::words::NOT_AN_OWNER),
    );
    for gate in [&lab.gate, &peer] {
        assert_eq!(gate.folded.machine.display_name(&lab.machine()), None);
        for ask in asks {
            assert_spent(gate, ask, None);
        }
    }
}
#[test]
fn direct_core_writes_hold_for_power_fold_supported_and_fail_closed() {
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
        ACCEPT, ENROL_KEY, EnrolKeyArgs, INVITE, InvitationArgs, Invited, PUT_OUT, PutOutArgs,
        REMOVE_KEY, RemoveKeyArgs,
    };
    use core_gate::tables::keys::HOLD_OUTSIDE_CLAIMS;
    use core_machine::acts::AgentNamed;
    use core_machine::{AgentReach, AgentReachDefault, agent_reach};
    use core_pack::verbs::INSTALL as PACK_INSTALL;
    use core_pack_api::{BodyForm, Declaration, Version};
    use core_people::PersonKind;
    use core_people::acts::{KeyClass, PutOutHow};
    use core_setting::{SettingPlace, SlotId, SlotRead};

    let mut lab = door_lab();
    lab.set(OPENING_REASK_MS, Value::Int(0));
    let second_owner = lab.second_owner("Bea");
    let hana = lab.let_in("Hana", &[powers::READ, powers::INVITE]);
    let milo = lab.let_in("Milo", &[powers::READ]);
    let bot = lab.let_in_agent("Bot", &[powers::READ]);
    let agent = lab.let_in_agent("Eve", &[powers::READ]);
    let [pact_open, pact_closed] = [(); 2].map(|_| {
        let remote = Lab::rooted();
        let offer = terms(&lab, &remote, 1, vault_place(), &[GuestPower::Read]);
        lab.match_pact(&remote, &offer)
    });
    lab.open_to_all(&PACT_DISCONNECT, true);
    let mut peer = lab.joined_peer();
    let peer_machine = MachineId(peer.machine());

    let mut spent = Vec::new();
    let mut approve = |lab: &mut Lab, req: CallReq| {
        let ask = lab.asked_for_verb(OWNER, &req.verb);
        assert_eq!(ask.choices[0].choice, ApproveOnce);
        done(lab.choose(OWNER, &ask, ApproveOnce));
        lab.tick_ok();
        let (_, receipt) = done(lab.tell(&agent, &req));
        if req.verb == ACCEPT {
            assert_eq!(receipt.acts.len(), 1);
        }
        let act = receipt.acts.first().expect("direct act").0;
        assert_spent(&lab.gate, ask.ask, Some(act));
        spent.push((ask.ask, act));
    };
    let mut direct = |lab: &mut Lab, verb, args| {
        let (req, _) = lab.hold_direct_power_raw(&agent, verb, args, vault_place());
        approve(lab, req);
    };
    let invite = |lab: &mut Lab, label: &str| -> Invited {
        let args = invitation(label, PersonKind::Human, false, 86_400_000);
        lab.read(&hana, INVITE, &args)
    };
    let invited = invite(&mut lab, "Carol");
    let carol = invited.person;
    let accept = InvitationArgs {
        invitation: invited.invitation,
    };
    assert_eq!(
        refused(lab.call(&agent, ACCEPT, &accept)).word,
        MISSING_POWER
    );
    direct(&mut lab, ACCEPT, encode(&accept));
    assert!(lab.gate.folded.people.is_in(&carol));
    let again = InvitationArgs {
        invitation: invite(&mut lab, "Dina").invitation,
    };
    assert_eq!(
        refused(lab.call(&agent, ACCEPT, &again)).word,
        MISSING_POWER
    );

    let device = Device::new(carol);
    let key = device.public();
    let enrol = EnrolKeyArgs {
        person: carol,
        key,
        class: KeyClass::Device,
        possession: Some(device.possession(&lab.gate, carol, KeyClass::Device)),
    };
    direct(&mut lab, ENROL_KEY, encode(&enrol));
    assert_eq!(lab.gate.folded.people.person_of_key(&key), Some(carol));
    direct(
        &mut lab,
        REMOVE_KEY,
        encode(&RemoveKeyArgs { person: carol, key }),
    );
    assert_eq!(lab.gate.folded.people.person_of_key(&key), None);
    let put_out = PutOutArgs {
        person: milo.person,
        how: PutOutHow::Remove,
    };
    direct(&mut lab, PUT_OUT, encode(&put_out));
    assert!(!lab.gate.folded.people.is_in(&milo.person));

    let name = AgentNamed {
        agent: bot.person,
        machine: peer_machine,
        moved_from: None,
    };
    assert_eq!(
        refused(lab.call(&agent, NAME_AGENT, &name)).word,
        MISSING_POWER
    );
    direct(&mut lab, NAME_AGENT, encode(&name));
    let check_reach = |gate: &Gate| {
        let reach = agent_reach(
            &gate.folded.machine,
            &gate.folded.people,
            &gate.folded.rooting(),
            AgentReachDefault::NamedOnly,
            &bot.person,
            Some(peer_machine),
        );
        assert_eq!(reach, AgentReach::Acts);
    };
    check_reach(&lab.gate);
    assert_eq!(
        refused(lab.call(&agent, NAME_AGENT, &name)).word,
        MISSING_POWER
    );

    let setting = SlotValue {
        key: HOLD_OUTSIDE_CLAIMS,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    assert_eq!(
        refused(lab.call(&agent, SETTING_SET, &setting)).word,
        MISSING_POWER
    );
    direct(&mut lab, SETTING_SET, encode(&setting));
    let check_setting = |gate: &Gate| {
        let slot = SlotId {
            key: HOLD_OUTSIDE_CLAIMS,
            place: SettingPlace::Vault,
        };
        let value = gate.folded.setting.read(
            &slot,
            &gate.tables.keys,
            &SlotRead::Value(Value::Bool(false)),
        );
        assert_eq!(
            value,
            Some((SlotRead::Value(Value::Bool(true)), SlotStanding::Settled))
        );
    };
    check_setting(&lab.gate);
    assert_eq!(
        refused(lab.call(&agent, SETTING_SET, &setting)).word,
        MISSING_POWER
    );

    let mut spark = Declaration::new(Name::new("spark"), Version::new(1, 0, 0));
    spark.body = BodyForm::None;
    let pin = spark.pin();
    direct(&mut lab, PACK_INSTALL, spark.encode());
    let check_pin = |gate: &Gate| {
        assert!(
            gate.folded
                .pins
                .get(&pin.name)
                .unwrap()
                .contains(&pin.hash.0)
        )
    };
    check_pin(&lab.gate);

    let (req, _) = lab.hold_request(&agent, PACT_DISCONNECT, &pact_open, vault_place());
    approve(&mut lab, req);
    let check_pact = |gate: &Gate| {
        assert_eq!(
            gate.folded.grant.pact_view(&pact_open).unwrap().state,
            PactState::Disconnected
        )
    };
    check_pact(&lab.gate);
    let repeat = lab.call(&agent, PACT_DISCONNECT, &pact_closed);
    lab.assert_held_for_power(repeat, &PACT_DISCONNECT);
    lab.exchange(&mut peer);
    let mut lab = lab.reopen();
    for gate in [&peer, &lab.gate] {
        assert!(gate.folded.people.is_in(&carol));
        assert_eq!(gate.folded.people.person_of_key(&key), None);
        assert!(!gate.folded.people.is_in(&milo.person));
        check_reach(gate);
        check_setting(gate);
        check_pin(gate);
        check_pact(gate);
        for &(ask, act) in &spent {
            assert_spent(gate, ask, Some(act));
        }
    }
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

    for (verb, args) in negative_cases {
        lab.hold_direct_power_raw(&agent, verb.clone(), args, vault_place());
        let asked = lab.asked_for_verb(OWNER, &verb);
        let offered = |choice| asked.choices.iter().any(|c| c.choice == choice);
        assert!(!offered(ApproveOnce), "{verb} must not offer ApproveOnce");
        assert!(offered(ApproveAlways) && offered(Deny), "{verb}");
        let forged = lab.answer_to(&asked, ApproveOnce);
        let call = lab.offered(&asked, Deny, forged.proof);
        refused(lab.answer_by(OWNER, &asked, &forged, call));
        assert!(lab.gate.folded.once_yes.for_ask(&asked.ask).is_none());
        done(lab.choose(OWNER, &asked, Deny));
        lab.tick_ok();
    }
    assert!(lab.gate.folded.people.is_in(&second_owner.person));
    assert_eq!(
        lab.gate.folded.grant.pact_view(&pact_closed).unwrap().state,
        PactState::Live
    );
}

#[test]
fn ordinary_approve_once_with_quorum_two_commits_once_yes_only_on_settlement() {
    use core_checkin::{KIND_ASK, Settlement, ask_key};
    use core_rows::store::{Batch, Draft, Expected};
    let mut lab = door_lab();
    lab.open_to_all(&ADD_TO_ROOM, true);
    let [hana, nora] = ["Hana", "Nora"].map(|label| {
        let person = lab.let_in(label, &[powers::READ, powers::WORK, ANSWER]);
        lab.give_role(person.holder(), MEMBER);
        person
    });
    let kael = lab.let_in("Kael", &[powers::READ]);
    let agent = lab.let_in_agent("Eve", &[]);
    lab.give_proposal(agent.holder(), &[powers::WORK, opening_of(&ADD_TO_ROOM).1]);
    let (room, place) = make_room(&mut lab, Some(&hana), "quorum-room");
    let mut peer = lab.joined_peer();
    let (req, pending) = lab.hold_request(&agent, ADD_TO_ROOM, &member(room, &kael), place);
    let ask_id = lab.pending(pending).ask;
    let (mut ask, version) = read_ask(&lab.rows(), ask_id).unwrap();
    assert!(!ask.is_power_ask());
    for who in [&hana, &nora] {
        assert!(ask.rungs[0].people.contains(&who.person));
    }
    ask.proof.quorum = Some(2);
    let key = ask_key(ask_id);
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(version.version()))
        .put(Draft::of(key, KIND_ASK, ask.act.place, &ask));
    lab.plant(batch);
    assert_eq!(lab.ask_of(pending).proof.quorum, Some(2));

    let (out, receipt) = done(lab.answer(&hana, pending, Reply::ApproveOnce));
    assert!(decode::<Option<Settlement>>(&out).is_none());
    assert!(receipt.acts.is_empty());
    assert!(lab.gate.folded.once_yes.for_ask(&ask_id).is_none());
    lab.exchange(&mut peer);
    assert!(peer.folded.once_yes.for_ask(&ask_id).is_none());
    let line = add_line(&mut lab, &agent, room, &kael);
    let early = lab.sign(&agent, ACT_ROOM_LINE, line, None);
    both(
        &mut lab,
        &mut peer,
        early,
        Verdict::CountsForNothing(NOT_A_MEMBER),
    );
    assert_member(&lab.gate, room, &kael, RoomState::NotIn);

    let (out, receipt) = done(lab.answer(&nora, pending, Reply::ApproveOnce));
    let settled = decode::<Option<Settlement>>(&out).unwrap();
    assert_eq!(settled.reply, Reply::ApproveOnce);
    assert_eq!(settled.by.len(), 2);
    assert_eq!(receipt.acts.len(), 1);
    let once = lab.gate.folded.once_yes.for_ask(&ask_id).unwrap();
    assert_eq!(once.approver, nora.person);
    assert_eq!(once.spent_by, None);
    lab.tick_ok();
    let (_, receipt) = done(lab.tell(&agent, &req));
    let act = applied(&lab, ask_id, &receipt);
    assert_member(&lab.gate, room, &kael, RoomState::In);
    lab.exchange(&mut peer);
    assert_member(&peer, room, &kael, RoomState::In);
    assert_spent(&peer, ask_id, Some(act));
}

use Verdict::{Counted, CountsForNothing};
use core_decls::{
    pack::keys::{ASK_ON_EVERY_UPGRADE, HOLD_CODE_UNTIL_ITS_TESTS_PASS},
    setting::Value,
};
use core_gate_read::opening::{
    PACK_INSTALL_PRESETS_MAGIC, PACK_INSTALL_PRESETS_VERSION,
    encode_pack_install_payload_with_presets,
};
use core_pack::{ACT_INSTALL, verbs};
use core_pack_api::{ActInput, Pin, RolePreset, Version};
use std::collections::{BTreeMap, BTreeSet};

const LEDGER: Name = Name::new("ledger");
const LEDGER_ROW: Name = Name::new("ledger.row");
const LEDGER_WRITE: Name = Name::new("ledger.write");
const LEDGER_READ: Name = Name::new("ledger.read");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Preset {
    Absent,
    Read,
    Write,
    GuardedWrite,
}
use Preset::*;

fn ledger(minor: u32, preset: Preset) -> Pack {
    let reads: &[Name] = if preset == Read { &[LEDGER_READ] } else { &[] };
    let mut d = declared(LEDGER, reads);
    d.version = Version::new(1, minor, 0);
    d.effects[0].guarded = preset == GuardedWrite;
    d.kinds = vec![table(&LEDGER_ROW)];
    d.verbs.push(writes(&LEDGER, &LEDGER_WRITE));
    if preset != Absent {
        let power = if preset == Read {
            LEDGER_READ
        } else {
            LEDGER_WRITE
        };
        d.words.role_presets.push(RolePreset {
            role: MEMBER,
            powers: vec![power],
        });
    }
    pack_of(d, move |run| {
        if *run.verb == LEDGER_READ {
            Ok(says(&minor))
        } else {
            Ok(run.put(&LEDGER_ROW, &()))
        }
    })
}

fn member_agent(lab: &mut Lab, name: &str, powers: &[Name]) -> Device {
    let agent = lab.let_in_agent(name, powers);
    lab.give_role(agent.holder(), MEMBER);
    agent
}

fn builder(lab: &mut Lab, powers: &[Name]) -> Device {
    let agent = lab.let_in_unnamed_agent("Builder", powers);
    lab.give_role(agent.holder(), MEMBER);
    agent
}

#[track_caller]
fn verdict(gate: &Gate, act: ActId, expected: Verdict) {
    assert_eq!(
        log::verdict(&gate.store.snapshot(), &act),
        Some(expected),
        "{act:?}"
    );
}

fn counted(gate: &Gate, entry: &CountedOnceYes) {
    verdict(gate, ActId(entry.act), Counted);
    assert_eq!(gate.folded.once_yes.for_ask(&entry.yes.ask), Some(entry));
}

fn rejected(gate: &Gate, ask: AskId, act: ActId) {
    verdict(gate, act, CountsForNothing(ANSWERER_WOULD_ASK));
    assert_eq!(gate.folded.once_yes.for_ask(&ask), None);
}

fn log_only(lab: &mut Lab, peer: &mut Gate) {
    let acts = log::acts(&lab.rows())
        .into_iter()
        .map(|act| encode_unit(&Unit::Act(act)))
        .collect();
    peer.receive(lab.machine(), acts, lab.next());
    assert!(
        peer.store
            .snapshot()
            .get(&core_pack::row_key(&LEDGER))
            .is_none()
    );
}

fn packless_peer(lab: &mut Lab) -> Gate {
    let mut peer = lab.pair_in_full();
    lab.sync_without_catalogues(&mut peer);
    peer
}

fn submit(lab: &mut Lab, verb: Name, pack: &Pack) {
    let frame = ActInput {
        args: pack.0.encode(),
        ..Default::default()
    };
    let req = lab.request(verb, frame.encode(), vault_place());
    done(lab.tell(OWNER, &req));
}

fn missing_power(lab: &mut Lab, guest: &Device, place: Place) -> HeldId {
    let req = lab.request_at(LEDGER_WRITE, &(), place);
    held(lab.hold_for_power(guest, &req)).0
}

fn cannot_answer(lab: &mut Lab, person: &Device, held: HeldId) {
    let acts = log::acts(&lab.rows()).len();
    refused(lab.answer(person, held, Reply::ApproveOnce));
    assert_eq!(log::acts(&lab.rows()).len(), acts);
    assert!(
        lab.gate
            .folded
            .once_yes
            .for_ask(&lab.pending(held).ask)
            .is_none()
    );
}

fn ledger_once(lab: &Lab, held: HeldId, requester: PersonId) -> OnceYes {
    let row = lab.pending(held);
    let target = OnceTarget::Frame {
        verb: row.verb.clone(),
        place: row.place,
        frame: row.input,
    };
    OnceYes {
        ask: row.ask,
        held_act: held.0,
        effect: row.effect,
        requester,
        verb: row.verb,
        power: LEDGER_WRITE,
        opening_key: None,
        reach: core_gate_read::opening::normalize_reach(Reach::At(row.place)),
        target_digest: target.digest(),
        program: false,
    }
}

fn receive_yes(lab: &mut Lab, who: &Device, once: &OnceYes, expected: Verdict) -> ActId {
    let act = lab.sign(who, ACT_ONCE_YES, encode(once), None);
    let id = act.id();
    assert_eq!(
        lab.receive(act),
        expected,
        "approver {:?}, ask {:?}",
        who.person,
        once.ask
    );
    id
}

struct Project {
    lead: Device,
    builder: Device,
    place: Place,
}

impl Project {
    fn new(lab: &mut Lab, lead_powers: &[Name], builder_powers: &[Name]) -> Self {
        let lead = member_agent(lab, "Lead", lead_powers);
        let builder = builder(lab, builder_powers);
        let (_, place) = lab.start_project("ledger work", Some(lead.person));
        Self {
            lead,
            builder,
            place,
        }
    }

    fn request(&self, lab: &mut Lab) -> HeldId {
        held(lab.call_at(&self.builder, LEDGER_WRITE, &(), self.place)).0
    }

    fn lead_asked(&self, lab: &mut Lab) -> HeldId {
        let held = self.request(lab);
        let row = lab.ask_of(held);
        assert_eq!(row.rung, 0);
        assert_eq!(row.rungs[0].kind, RungKind::Lead);
        assert_eq!(row.rungs[0].people, [self.lead.person]);
        held
    }

    fn approve(&self, lab: &mut Lab, held: HeldId) -> CountedOnceYes {
        let ask = lab.pending(held).ask;
        done(lab.answer(&self.lead, held, Reply::ApproveOnce));
        lab.tick_ok();
        assert_eq!(lab.rows().scan(&LEDGER_ROW, b"").len(), 1);
        let entry = lab.gate.folded.once_yes.for_ask(&ask).unwrap();
        assert_eq!(entry.approver, self.lead.person);
        counted(&lab.gate, entry);
        entry.clone()
    }

    fn skipped(&self, lab: &mut Lab) -> HeldId {
        let held = self.request(lab);
        let row = lab.ask_of(held);
        assert!(row.skipped.contains(&RungKind::Lead));
        assert!(
            row.rungs
                .iter()
                .all(|r| !r.people.contains(&self.lead.person))
        );
        held
    }

    fn reject_new(&self, lab: &mut Lab) -> (AskId, ActId) {
        let held = self.skipped(lab);
        cannot_answer(lab, &self.lead, held);
        let once = ledger_once(lab, held, self.builder.person);
        let act = receive_yes(lab, &self.lead, &once, CountsForNothing(ANSWERER_WOULD_ASK));
        rejected(&lab.gate, once.ask, act);
        (once.ask, act)
    }
}

#[test]
fn a_once_yes_by_a_pack_role_preset_folds_alike_on_a_peer_without_the_pack_and_after_its_removal() {
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger(0, Write)]);
    let project = Project::new(&mut lab, &[], &[]);
    let (ask, act) = project.reject_new(&mut lab);
    let mut peer = lab.pair_in_full();
    log_only(&mut lab, &mut peer);
    rejected(&peer, ask, act);
    lab.owner(verbs::REMOVE, &LEDGER);
    lab.tick_ok();
    rejected(&lab.reopen().gate, ask, act);
}

#[test]
fn a_pack_upgrade_that_changes_role_presets_does_not_change_how_a_past_once_yes_folds() {
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger(0, Write)]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let preset = member_agent(&mut lab, "PresetLead", &[]);
    let project = Project::new(&mut lab, &[LEDGER_WRITE], &[]);
    let held = project.request(&mut lab);
    let once = ledger_once(&lab, held, project.builder.person);
    let denied = receive_yes(
        &mut lab,
        &preset,
        &once,
        CountsForNothing(ANSWERER_WOULD_ASK),
    );
    rejected(&lab.gate, once.ask, denied);
    let held = project.request(&mut lab);
    let granted = project.approve(&mut lab, held);
    for next in [ledger(1, Absent), ledger(2, Write)] {
        lab = lab.reopen_with(vec![next.clone()]);
        submit(&mut lab, verbs::ACCEPT_UPGRADE, &next);
        lab.tick_ok();
        lab = lab.reopen();
        rejected(&lab.gate, once.ask, denied);
        counted(&lab.gate, &granted);
    }
}

#[test]
fn a_lead_who_holds_the_power_by_a_grant_answers_and_the_act_runs() {
    check_lead(&[LEDGER_WRITE]);
}

#[test]
fn a_lead_by_a_preset_an_admitted_install_carries_is_on_its_rung_and_its_answer_runs_the_act() {
    check_lead(&[]);
}

fn check_lead(powers: &[Name]) {
    let pack = ledger(0, Write);
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack.clone()]);
    lab.install(&pack.0);
    let project = Project::new(&mut lab, powers, &[]);
    let held = project.lead_asked(&mut lab);
    let asks = lab.asks(&project.lead);
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].ask, lab.pending(held).ask);
    assert!(asks[0].reached);
    let owner = lab.asks(OWNER);
    assert_eq!(owner.len(), 1);
    assert!(!owner[0].reached);
    assert!(lab.rows().scan(&LEDGER_ROW, b"").is_empty());
    let entry = project.approve(&mut lab, held);
    // A preset needs the project rows to resolve role scope. A direct grant stands on the log alone.
    if !powers.is_empty() {
        let mut peer = lab.pair_in_full();
        log_only(&mut lab, &mut peer);
        counted(&peer, &entry);
    }
    counted(&packless_peer(&mut lab), &entry);
}

#[test]
fn a_lead_by_a_preset_alone_is_on_no_rung_and_the_ask_climbs_at_once() {
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger(0, Write)]);
    let lead = member_agent(&mut lab, "Lead", &[]);
    let builder = builder(&mut lab, &[]);
    let guest = lab.let_in("Guest", &[powers::READ]);
    let (_, place) = lab.start_project_with_board("agents-preset-skip", Some(lead.person), vec![]);
    done(lab.call_at(&lead, LEDGER_WRITE, &(), place));
    assert_eq!(lab.rows().scan(&LEDGER_ROW, b"").len(), 1);
    let project = Project {
        lead,
        builder,
        place,
    };
    let held = project.skipped(&mut lab);
    let ask = lab.pending(held).ask;
    let row = lab.ask_row(ask);
    assert_eq!(row.rung, 0);
    assert_eq!(row.rungs[0].kind, RungKind::Owners);
    assert_eq!(row.rungs[0].people, [lab.owner]);
    assert!(lab.asks(&project.lead).is_empty());
    let owner = lab.asks(OWNER);
    assert_eq!(owner.len(), 1);
    assert_eq!(owner[0].ask, ask);
    assert!(owner[0].reached);
    cannot_answer(&mut lab, &project.lead, held);
    done(lab.answer(OWNER, held, Reply::ApproveOnce));
    lab.tick_ok();

    let held = missing_power(&mut lab, &guest, place);
    let ask = lab.ask_of(held);
    assert!(
        ask.rungs
            .iter()
            .all(|r| !r.people.contains(&project.lead.person))
    );
    assert_eq!(ask.rungs[0].kind, RungKind::Owners);
    assert!(lab.openings_asked(&project.lead).is_empty());
    cannot_answer(&mut lab, &project.lead, held);
}

#[test]
fn nobody_is_put_on_a_rung_whose_yes_the_fold_would_refuse() {
    use core_decls::grant::roles::ADMIN;
    use core_gate::core_body::part_b::people::{BIND_COMPANION, BindCompanionArgs};
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![ledger(0, Write)]);
    let grantor = lab.let_in("PresetGrantor", &[]);
    lab.give_role(grantor.holder(), MEMBER);
    let lead = member_agent(&mut lab, "PresetLead", &[]);
    let board = lab.let_in("PresetBoard", &[]);
    lab.give_role(board.holder(), MEMBER);
    let proposal = lab.let_in_agent("ProposalHolder", &[]);
    lab.give_proposal(proposal.holder(), &[LEDGER_WRITE]);
    let grant = lab.let_in("GrantHolder", &[LEDGER_WRITE, ANSWER, powers::READ]);
    let admin = lab.let_in("RoleTableHolder", &[ANSWER, powers::READ]);
    lab.give_role(admin.holder(), ADMIN);
    lab.add_role_powers(ADMIN, &[LEDGER_WRITE]);
    let builder = builder(&mut lab, &[]);
    let guest = lab.let_in("Guest", &[powers::READ]);
    let (_, place) =
        lab.start_project_with_board("g2-guard", Some(lead.person), vec![board.person]);
    done(lab.call(
        OWNER,
        BIND_COMPANION,
        &BindCompanionArgs {
            agent: builder.person,
            behind: grantor.person,
        },
    ));

    for requester in [&builder, &guest] {
        let ordinary = requester.person == builder.person;
        let held = if ordinary {
            held(lab.call_at(requester, LEDGER_WRITE, &(), place)).0
        } else {
            missing_power(&mut lab, requester, place)
        };
        let once = ledger_once(&lab, held, requester.person);
        let row = lab.ask_row(once.ask);
        if ordinary {
            for skipped in [RungKind::Grantor, RungKind::Lead, RungKind::Board] {
                assert!(row.skipped.contains(&skipped), "{skipped:?}");
            }
            assert_eq!(row.rungs[0].kind, RungKind::Holders);
            for who in [&grant, &admin] {
                assert!(row.rungs[0].people.contains(&who.person));
            }
        }
        let on_rung: Vec<_> = row
            .rungs
            .iter()
            .filter(|r| r.kind != RungKind::Owners)
            .flat_map(|r| r.people.iter().copied())
            .collect();
        let trial = |lab: &mut Lab, who: &Device, idx: usize, expected| {
            let tag = format!("{:?}-{:?}-{idx}", requester.person, who.person);
            let probe = OnceYes {
                ask: AskId(id(&format!("ask-{tag}"))),
                held_act: id(&format!("held-{tag}")),
                ..once.clone()
            };
            receive_yes(lab, who, &probe, expected);
        };
        for who in [&grant, &admin] {
            assert!(on_rung.contains(&who.person));
        }
        for (idx, person) in on_rung.iter().enumerate() {
            let who = [&grant, &admin]
                .into_iter()
                .find(|d| d.person == *person)
                .expect("unqualified holder on a rung");
            trial(&mut lab, who, idx, Counted);
        }
        for who in [&grantor, &lead, &board, &proposal] {
            assert!(row.rungs.iter().all(|r| !r.people.contains(&who.person)));
            cannot_answer(&mut lab, who, held);
            trial(&mut lab, who, 0, CountsForNothing(ANSWERER_WOULD_ASK));
        }
    }
}

type Presets = BTreeMap<Name, BTreeSet<Name>>;

fn member_presets(power: Name) -> Presets {
    [(MEMBER, [power].into())].into()
}

#[test]
fn a_once_yes_by_a_preset_an_admitted_install_carries_is_counted_alike_on_both_machines() {
    let pack = ledger(0, Write);
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack.clone()]);
    let mut joined = lab.joined_peer();
    lab.install(&pack.0);
    lab = lab.without_routine_asks();
    let expected = member_presets(LEDGER_WRITE);
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), Some(&expected));
    let project = Project::new(&mut lab, &[], &[]);
    let held = project.request(&mut lab);
    let entry = project.approve(&mut lab, held);

    log_only(&mut lab, &mut joined);
    let joining = packless_peer(&mut lab);
    for peer in [&joined, &joining] {
        counted(peer, &entry);
        assert_eq!(peer.folded.install_presets_of(&LEDGER), Some(&expected));
    }
    lab.owner(verbs::REMOVE, &LEDGER);
    lab.tick_ok();
    counted(&lab.reopen().gate, &entry);
}

fn check_dropped(mut lab: Lab, project: &Project, past: &CountedOnceYes) {
    let (ask, act) = project.reject_new(&mut lab);
    counted(&lab.gate, past);
    let peer = packless_peer(&mut lab);
    let reopened = lab.reopen();
    for gate in [&peer, &reopened.gate] {
        counted(gate, past);
        rejected(gate, ask, act);
        assert_eq!(gate.folded.install_presets_of(&LEDGER), None);
    }
}

#[test]
fn after_an_admitted_upgrade_that_drops_a_preset_the_past_yes_counts_and_a_new_one_does_not() {
    let mut lab = Lab::open(Rooting::Rooted, vec![ledger(0, Write)]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let project = Project::new(&mut lab, &[], &[LEDGER_WRITE]);
    let held = project.request(&mut lab);
    let past = project.approve(&mut lab, held);
    let next = ledger(1, Absent);
    lab = lab.reopen_with(vec![next.clone()]);
    submit(&mut lab, verbs::ACCEPT_UPGRADE, &next);
    lab.tick_ok();
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);
    check_dropped(lab, &project, &past);
}

#[test]
fn a_batch_install_that_carries_a_wider_preset_counts_for_nothing_anywhere() {
    use core_decls::grant::roles::DELEGATE;
    use core_gate::core_body::part_a::pack::AcceptNonWideningUpgradesArgs;
    use core_gate_read::opening::PackBatchOnceWitness;
    use core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES;
    use core_pack::words::NOT_PROVED;
    let mut lab = Lab::open(Rooting::Rooted, vec![ledger(0, Read)]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let mina = lab.let_in("Mina", &[LEDGER_READ]);
    let project = Project::new(&mut lab, &[], &[LEDGER_WRITE]);
    let next = ledger(1, Read);
    let pin = next.0.pin();
    lab = lab.reopen_with(vec![next]);
    let args = AcceptNonWideningUpgradesArgs {
        upgrades: vec![pin.clone()],
    };
    held(lab.call(&mina, ACCEPT_NON_WIDENING_UPGRADES, &args));
    let ask = lab.asked_for_verb(OWNER, &ACCEPT_NON_WIDENING_UPGRADES);
    done(lab.choose(OWNER, &ask, ApproveOnce));
    lab.tick_ok();
    let once_id = lab.gate.folded.once_yes.for_ask(&ask.ask).unwrap().act;
    let witness = PackBatchOnceWitness {
        once_id,
        pins: vec![pin.clone()],
        close: true,
    };
    let install = |lab: &mut Lab, presets: &Presets, expected| {
        let payload =
            encode_pack_install_payload_with_presets(pin.clone(), Some(&witness), presets);
        let act = lab.sign(&mina, ACT_INSTALL, payload, None);
        let id = act.id();
        assert_eq!(lab.receive(act), expected);
        id
    };
    let original = member_presets(LEDGER_READ);
    let mut wider_power = original.clone();
    wider_power.get_mut(&MEMBER).unwrap().insert(LEDGER_WRITE);
    let mut wider_role = original.clone();
    wider_role.insert(DELEGATE, [LEDGER_READ].into());

    let widened = [wider_power, wider_role].map(|presets| {
        let act = install(&mut lab, &presets, CountsForNothing(NOT_PROVED));
        assert!(
            !lab.gate
                .folded
                .pins
                .get(&LEDGER)
                .is_some_and(|ps| ps.contains(&pin.hash.0))
        );
        assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), Some(&original));
        act
    });
    let held = project.request(&mut lab);
    let once = ledger_once(&lab, held, project.builder.person);
    let denied = receive_yes(
        &mut lab,
        &project.lead,
        &once,
        CountsForNothing(ANSWERER_WOULD_ASK),
    );
    rejected(&lab.gate, once.ask, denied);
    let narrowed = install(&mut lab, &Presets::new(), Counted);
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);
    let peer = packless_peer(&mut lab);
    let reopened = lab.reopen();
    for gate in [&peer, &reopened.gate] {
        for act in widened {
            verdict(gate, act, CountsForNothing(NOT_PROVED));
        }
        rejected(gate, once.ask, denied);
        verdict(gate, narrowed, Counted);
        assert_eq!(gate.folded.install_presets_of(&LEDGER), None);
    }
}

fn malformed_presets(pin: Pin, bad: &[u8]) -> Vec<u8> {
    let mut payload = encode(&core_pack::InstallAct { pin });
    payload.extend_from_slice(PACK_INSTALL_PRESETS_MAGIC);
    payload.push(PACK_INSTALL_PRESETS_VERSION);
    payload.extend_from_slice(bad);
    payload
}

#[test]
fn an_install_act_written_before_this_row_carries_no_preset_and_counts_for_nothing() {
    let pack = ledger(0, Write);
    let pin = pack.0.pin();
    let mut lab = Lab::open_legacy(Rooting::Rooted, vec![pack]);
    let install = log::acts(&lab.rows())
        .into_iter()
        .find(|a| a.body.kind == ACT_INSTALL)
        .unwrap();
    assert_eq!(
        install.body.payload,
        encode(&core_pack::InstallAct { pin: pin.clone() })
    );
    verdict(&lab.gate, install.id(), Counted);
    assert!(
        lab.gate
            .folded
            .pins
            .get(&LEDGER)
            .unwrap()
            .contains(&pin.hash.0)
    );
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);
    let project = Project::new(&mut lab, &[], &[]);
    let (ask, act) = project.reject_new(&mut lab);
    let corrupt = lab.this_machine_signs(ACT_INSTALL, malformed_presets(pin, &[0xff, 0xff, 0x05]));
    let peer = packless_peer(&mut lab);
    for gate in [&lab.gate, &peer] {
        rejected(gate, ask, act);
        verdict(gate, corrupt, Counted);
        assert_eq!(gate.folded.install_presets_of(&LEDGER), None);
    }
}

#[test]
fn a_recount_from_the_log_alone_equals_the_running_fold() {
    use core_gate_read::folded::{FoldContext, Folded};
    let mut lab = Lab::open(Rooting::Rooted, vec![ledger(0, Write)]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    let project = Project::new(&mut lab, &[], &[LEDGER_WRITE]);
    let held = project.request(&mut lab);
    let first = ledger_once(&lab, held, project.builder.person);
    let first_id = receive_yes(&mut lab, &project.lead, &first, Counted);
    let empty =
        encode_pack_install_payload_with_presets(ledger(1, Absent).0.pin(), None, &Presets::new());
    let valid = encode_pack_install_payload_with_presets(
        ledger(2, Write).0.pin(),
        None,
        &member_presets(LEDGER_WRITE),
    );
    let corrupt = malformed_presets(ledger(3, Write).0.pin(), &[0xfe, 0x01]);
    lab.this_machine_signs(ACT_INSTALL, empty);
    let held = project.request(&mut lab);
    let mut probe = ledger_once(&lab, held, project.builder.person);
    let denied = CountsForNothing(ANSWERER_WOULD_ASK);
    let mut cases = vec![(first_id, Counted)];
    for (round, payload, expected) in [
        (2, None, denied.clone()),
        (3, Some(valid), Counted),
        (4, Some(corrupt), denied),
    ] {
        if let Some(payload) = payload {
            lab.this_machine_signs(ACT_INSTALL, payload);
        }
        probe.ask = AskId(id(&format!("recount-ask-{round}")));
        probe.held_act = id(&format!("recount-held-{round}"));
        let act = receive_yes(&mut lab, &project.lead, &probe, expected.clone());
        cases.push((act, expected));
    }
    let mut peer = lab.pair_in_full();
    for (act, expected) in cases {
        verdict(&lab.gate, act, expected);
    }
    assert!(lab.gate.folded.once_yes.for_ask(&first.ask).is_some());
    let once = lab.gate.folded.once_yes.clone();
    let pins = lab.gate.folded.pins.clone();
    let presets = lab.gate.folded.install_presets().clone();
    let assert_fold = |fold: &Folded| {
        assert_eq!(fold.once_yes, once);
        assert_eq!(fold.pins, pins);
        assert_eq!(fold.install_presets(), &presets);
    };
    let rows = lab.rows();
    let acts = log::acts(&rows);
    let t = lab.next();
    let read = lab.gate.read_state(t);
    assert_fold(&Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap());
    assert_fold(&core_gate::fold::refold(&read, 0).unwrap().next);
    lab.sync_without_catalogues(&mut peer);
    let read = peer.read_state(lab.next());
    assert_fold(&Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap());
    let lab = lab.reopen();
    for gate in [&peer, &lab.gate] {
        assert_fold(&gate.folded);
        let snapshot = gate.store.snapshot();
        for act in &acts {
            assert_eq!(
                log::verdict(&snapshot, &act.id()),
                log::verdict(&rows, &act.id()),
                "{:?}",
                act.id()
            );
        }
    }
}

fn assert_install(lab: &Lab, pack: &Pack, expected: Option<&Presets>) {
    let decoded = log::acts(&lab.rows())
        .into_iter()
        .filter(|a| a.body.kind == ACT_INSTALL)
        .map(|a| {
            core_gate_read::opening::decode_pack_install_payload_full(&a.body.payload).unwrap()
        })
        .find(|d| d.act.pin == pack.0.pin())
        .expect("signed install for pin");
    match expected {
        Some(expected) => assert_eq!(&decoded.role_presets, expected),
        None => assert!(decoded.role_presets.is_empty()),
    }
}

fn verify_unguarded(mut lab: Lab, next: Pack, project: Option<Project>) {
    let expected = member_presets(LEDGER_WRITE);
    let effect = next.0.effects[0].name.clone();
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), Some(&expected));
    lab = lab.reopen_with(vec![next]);
    assert!(!lab.gate.tables.effects.get(&effect).unwrap().guarded);
    let project = project.unwrap_or_else(|| Project::new(&mut lab, &[], &[LEDGER_WRITE]));
    let held = project.lead_asked(&mut lab);
    let entry = project.approve(&mut lab, held);
    let peer = packless_peer(&mut lab);
    for gate in [&lab.gate, &peer] {
        counted(gate, &entry);
        assert_eq!(gate.folded.install_presets_of(&LEDGER), Some(&expected));
    }
}

#[test]
fn an_upgrade_that_unguards_an_effect_carries_its_presets_in_the_install_act() {
    let initial = ledger(0, GuardedWrite);
    let effect = initial.0.effects[0].name.clone();
    let mut lab = Lab::open(Rooting::Rooted, vec![initial]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    assert!(lab.gate.tables.effects.get(&effect).unwrap().guarded);
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);
    let project = Project::new(&mut lab, &[], &[LEDGER_WRITE]);
    let held = project.skipped(&mut lab);
    done(lab.answer(OWNER, held, Reply::Deny));
    lab.tick_ok();
    let staged = ledger(1, Write);
    let next = ledger(2, Write);
    for (verb, pack) in [(verbs::UPGRADE, &staged), (verbs::ACCEPT_UPGRADE, &next)] {
        assert!(lab.gate.tables.effects.get(&effect).unwrap().guarded);
        submit(&mut lab, verb, pack);
        lab.tick_ok();
        assert_install(&lab, pack, Some(&member_presets(LEDGER_WRITE)));
    }
    verify_unguarded(lab, next, Some(project));
}

#[test]
fn an_upgrade_that_guards_an_effect_drops_its_presets_from_the_install_act() {
    let initial = ledger(0, Write);
    let effect = initial.0.effects[0].name.clone();
    let mut lab = Lab::open(Rooting::Rooted, vec![initial]);
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    assert!(!lab.gate.tables.effects.get(&effect).unwrap().guarded);
    assert_eq!(
        lab.gate.folded.install_presets_of(&LEDGER),
        Some(&member_presets(LEDGER_WRITE))
    );
    let project = Project::new(&mut lab, &[], &[LEDGER_WRITE]);
    let held = project.request(&mut lab);
    let past = project.approve(&mut lab, held);
    let next = ledger(1, GuardedWrite);
    submit(&mut lab, verbs::ACCEPT_UPGRADE, &next);
    lab.tick_ok();
    assert_install(&lab, &next, None);
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);
    lab = lab.reopen_with(vec![next]);
    assert!(lab.gate.tables.effects.get(&effect).unwrap().guarded);
    check_dropped(lab, &project, &past);
}

#[test]
fn a_replace_that_unguards_an_effect_carries_its_presets_in_the_install_act() {
    use core_pack::PackState::{Active, Candidate};
    let initial = ledger(0, GuardedWrite);
    let effect = initial.0.effects[0].name.clone();
    let mut lab = Lab::bare(Rooting::Rooted, vec![initial.clone()]);
    lab.set(HOLD_CODE_UNTIL_ITS_TESTS_PASS, Value::Bool(true));
    lab.set(ASK_ON_EVERY_UPGRADE, Value::Bool(true));
    lab = lab.without_routine_asks();
    submit(&mut lab, verbs::INSTALL, &initial);
    let state = |lab: &Lab| {
        core_pack::read_row(&lab.rows(), &LEDGER)
            .unwrap()
            .unwrap()
            .1
            .state
    };
    assert_eq!(state(&lab), Candidate);
    assert!(lab.gate.tables.effects.get(&effect).unwrap().guarded);
    assert_eq!(lab.gate.folded.install_presets_of(&LEDGER), None);
    let next = ledger(1, Write);
    submit(&mut lab, verbs::REPLACE, &next);
    assert_install(&lab, &next, Some(&member_presets(LEDGER_WRITE)));
    assert_eq!(
        lab.gate.folded.install_presets_of(&LEDGER),
        Some(&member_presets(LEDGER_WRITE))
    );
    done(lab.call(OWNER, verbs::LIFT_HOLD, &LEDGER));
    lab.tick_ok();
    assert_eq!(state(&lab), Active);
    verify_unguarded(lab, next, None);
}

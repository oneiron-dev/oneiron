//! `checkin.request_opening`: a person whom a verb of the Owner's refuses asks him to open it, for one act or for good.
//! The ask waits for an Owner alone, his answer is one of the calls the ask offers, and the act then runs once, as the
//! person who asked.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::keys::OPENING_REASK_MS;
use core_checkin::words::*;
use core_checkin::{AskState, Mode, Subject, Whom, WithdrawReason};
use core_decls::grant::{Reach, powers};
use core_decls::setting::Value;
use core_gate::call::read_held;
use core_gate::call::words::OWNER_ACCESS_CHANGED;
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{ANSWER, WITHDRAW, WithdrawArgs};
use core_gate::core_body::part_b::opening_request::OpeningOutcome;
use core_gate::effect::words::ENVELOPE_CHANGED;
use core_gate::open::vault_place;
use core_gate::tick::words::ASK_DENIED;
use core_gate::words::*;
use core_gate_read::opening::OpeningChoice::{ApproveAlways, ApproveOnce, Deny};
use core_gate_read::opening::{OpeningTarget, engine_warning};
use core_pack_api::ActInput;
use core_people::words::NOT_OWNER_GRADE;
use core_rows::memory::TABLE_ENTITY;
use core_rows::store::RowKey;

#[track_caller]
fn word(answer: core_gate::CallAnswer) -> Name {
    refused(answer).word
}

/// A refused write becomes one ask that every Owner sees, and nobody else.
#[test]
fn opening_request_and_hold() {
    let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
    let outsider = lab.let_in("Dan", &[powers::READ, ANSWER]);
    let second = lab.second_owner("Bea");
    lab.assert_needs_power(&agent, WRITE, &"direct");
    assert_eq!(lab.asks(OWNER).len(), 0);

    let (request, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    for who in [OWNER, Some(&second)] {
        let [asked] = lab.openings_asked(who).try_into().unwrap();
        assert_eq!((asked.requester, asked.reach), (agent.person, Reach::Vault));
        assert_eq!(asked.requester_reason, REASON);
        assert_eq!(asked.warning, engine_warning(true));
        assert!(asked.risky);
        assert_eq!(asked.target.unwrap().verb, WRITE);
        let row = lab.ask_row(asked.ask);
        assert!(row.is_power_ask() && row.is_risky());
        assert!(!row.act.reaches.contains(&Name::new("checkin.opening")));
        for choice in [ApproveOnce, ApproveAlways, Deny] {
            let entry = asked.choices.iter().find(|c| c.choice == choice).unwrap();
            assert!(!entry.consequence.is_empty());
        }
    }
    assert!(lab.asks(&outsider).is_empty());
    assert_eq!(
        held(lab.tell(&agent, &request)).0,
        waits,
        "told again, it is the same ask"
    );
    let another = lab.opening_request(&WRITE, Some("two"), vault_place());
    assert_eq!(word(lab.tell(&agent, &another)), OPENING_REQUEST_WAITS);

    let mut for_another = lab.opening_request(&SECOND, None, vault_place());
    for_another.for_whom = Some(outsider.holder());
    refused(lab.tell(&agent, &for_another));
    let no_key = lab.opening_request(&Name::new("door.nothing"), None, vault_place());
    assert_eq!(word(lab.tell(&agent, &no_key)), OPENING_KEY_INVALID);
    let read = lab.opening_request(&COUNT, Some("x"), vault_place());
    refused(lab.tell(&agent, &read));
    let target = OpeningTarget {
        verb: WRITE,
        frame: lab.frame(&WRITE, encode(&"x"), vault_place()),
    };
    let crossed = lab.opening_request_of(&SECOND, Some(target), vault_place());
    assert_eq!(word(lab.tell(&agent, &crossed)), OPENING_INVALID_TARGET);
    // The act power alone suffices, so a requester without SECOND can still ask.
    let no_power = lab.opening_request(&SECOND, Some("x"), vault_place());
    held(lab.tell(&outsider, &no_power));
    assert_eq!(lab.openings_asked(OWNER).len(), 2);
}

#[test]
fn a_key_alone_is_opened_for_good_or_not_at_all() {
    for start in [Rooting::Rooted, Rooting::Unrooted] {
        let mut lab = Lab::with_door(start);
        let [gus, hal] = ["Gus", "Hal"].map(|name| lab.let_in(name, &[]));
        let (request, _) = lab.asks_opening(&gus, &WRITE, None);
        let asked = lab.asked(&WRITE);
        assert!(asked.target.is_none());
        assert_eq!(asked.warning, engine_warning(false));
        assert!(asked.choices.iter().all(|c| c.choice != ApproveOnce));
        let once = lab.answer_to(&asked, ApproveOnce);
        refused(lab.answer_by(OWNER, &asked, &once, asked.choices[0].call_id));

        done(lab.choose(OWNER, &asked, ApproveAlways));
        lab.tick_ok();
        let outcome: OpeningOutcome = done_as(lab.tell(&gus, &request));
        let OpeningOutcome::KeyOpened { key, reach, grant } = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!((key, reach), (opening_of(&WRITE).1, Reach::Vault));
        let given = lab.gate.folded.grant.standing_of(&gus.holder());
        assert_eq!(given.len(), 1);
        assert_eq!(given[0].id, grant);
        assert_eq!(given[0].powers, [opening_of(&WRITE).1].into());
        // The declared act power suffices for entry to WRITE without an extra ordinary Grant,
        // and grants no access to sibling verb SECOND.
        done(lab.call(&gus, WRITE, &"x"));
        lab.assert_needs_power(&gus, SECOND, &"x");

        // What is open already is not asked for: by a Grant, for the Owner himself, by a role switch.
        lab.give_role(hal.holder(), core_decls::grant::roles::MEMBER);
        lab.open_to_all(&SECOND, true);
        for (who, verb) in [(Some(&gus), WRITE), (OWNER, WRITE), (Some(&hal), SECOND)] {
            let again = lab.opening_request(&verb, None, vault_place());
            assert_eq!(word(lab.tell(who, &again)), OPENING_ALREADY_OPEN);
        }
    }
}

#[test]
fn nobody_but_an_owner_answers_and_only_as_the_ask_offers() {
    let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
    let bea = lab.second_owner("Bea");
    lab.give(agent.holder(), &[ANSWER]);
    lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    let once = lab.answer_to(&asked, ApproveOnce);
    let call = lab.offered(&asked, ApproveOnce, once.proof);
    let by = lab.answer_by(&agent, &asked, &once, call);
    assert_eq!(word(by), OWN_ASK);
    // An Owner no more, though she may answer asks still.
    let [hers] = lab.openings_asked(&bea).try_into().unwrap();
    lab.take_back(lab.owner_grant_of(bea.holder()));
    lab.give(bea.holder(), &[ANSWER]);
    let by = lab.choose(&bea, &hers, Deny);
    assert_eq!(word(by), NOT_OWNER_GRADE);
    let another = core_gate::CallId::of(&[b"another"]);
    let by = lab.answer_by(OWNER, &asked, &once, another);
    assert_eq!(word(by), OTHER_EFFECT);
    let mut other = once.clone();
    other.effect = id("another effect");
    let by = lab.answer_by(OWNER, &asked, &other, call);
    assert_eq!(word(by), OTHER_EFFECT);
    // An opening for good is an act the Owner signs: without his key here there is none.
    let always = lab.answer_to(&asked, ApproveAlways);
    let mut req = lab.request_at(ANSWER, &always, vault_place());
    req.call = lab.offered(&asked, ApproveAlways, always.proof);
    let t = lab.next();
    req.presented = lab.proof(OWNER, req.call, t);
    let key = lab.gate.signing_key.take().expect("rooted owner key");
    assert_eq!(word(lab.gate.call(req, t)), NO_KEY_HERE);
    lab.gate.signing_key = Some(key);

    let row = lab.ask_row(asked.ask);
    assert!(row.state.is_waiting() && row.settlement.is_none());
    done(lab.choose(OWNER, &asked, ApproveOnce));
}

#[test]
fn a_one_time_opening_runs_as_the_requester_and_is_spent_on_every_machine() {
    for paired in [false, true] {
        let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
        let peer = paired.then(|| lab.joined_peer());
        let (request, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
        let asked = lab.asked(&WRITE);
        assert_eq!(asked.choices[0].choice, ApproveOnce);
        for choice in [ApproveOnce, ApproveAlways, Deny] {
            assert!(asked.choices.iter().any(|c| c.choice == choice));
        }
        done(lab.choose(OWNER, &asked, ApproveOnce));
        let (output, receipt) = done(lab.resume(waits));
        let actor = agent.holder();
        assert_eq!((receipt.actor, receipt.for_whom), (actor, actor));
        let ran = OpeningOutcome::TargetDone {
            verb: WRITE,
            output_form: DOOR,
            output: encode(&"one"),
            grant: None,
        };
        assert_eq!(decode::<OpeningOutcome>(&output), ran);
        assert_eq!(lab.marked("one"), Some(actor));
        refused(lab.resume(waits));
        lab.tick();
        assert_eq!(lab.ask_row(asked.ask).state, AskState::Spent);
        assert!(!lab.keeps_the_reason());

        if let Some(mut peer) = peer {
            lab.exchange(&mut peer);
            for gate in [&lab.gate, &peer] {
                assert!(gate.folded.once_yes.for_ask(&asked.ask).is_some());
                let grants = gate.folded.grant.standing_of(&actor);
                assert_eq!(grants.len(), 1);
                assert!(!grants[0].powers.contains(&opening_of(&WRITE).1));
            }
            let row = core_rows::store::View::get(&peer.store.snapshot(), &marker("one")).unwrap();
            assert_eq!(row.read(), Some(actor));
        }

        let mut lab = lab.reopen();
        let (output, again) = done(lab.tell(&agent, &request));
        assert_eq!((output.len(), again.id), (0, receipt.id));
        lab.assert_needs_power(&agent, WRITE, &"two");
        lab.asks_opening(&agent, &WRITE, Some("two"));
    }
}

/// The Owner's yes to the opening is his yes to an ordinary wait of the same act where that wait asks him first, and
/// it is none where it asks somebody else.
#[test]
fn an_ordinary_wait_of_the_act_is_settled_only_where_it_reaches_the_owner() {
    let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
    let about = Subject::Effect(GUARDED_EFFECT);
    lab.mode(Whom::Person(agent.person), about, Mode::AlwaysAsk);
    let (_, waits) = lab.asks_opening(&agent, &GUARDED, Some("reached"));
    let asked = lab.asked(&GUARDED);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    done(lab.resume(waits));
    assert_eq!(lab.marked("reached"), Some(agent.holder()));

    let helper = lab.let_in("Helper", &[opening_of(&GUARDED).1]);
    lab.asks_first(helper.person, false);
    let (_, waits) = lab.asks_opening(&agent, &GUARDED, Some("not reached"));
    let asked = lab.asked(&GUARDED);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    assert_eq!(word(lab.resume(waits)), OTHER_ACT);
    assert!(lab.marked("not reached").is_none());
}

#[test]
fn a_yes_for_good_is_one_grant_until_it_is_taken_back() {
    let (mut lab, agent) = Lab::door_agent(&[]);
    let ordinary = lab.give(agent.holder(), &[WRITE]);
    let (request, _) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, ApproveAlways));
    lab.tick_ok();
    let (output, receipt) = done(lab.tell(&agent, &request));
    let OpeningOutcome::TargetDone { grant, .. } = decode(&output) else {
        panic!("the act ran")
    };
    let grant = grant.unwrap();
    assert!(receipt.under.contains(&grant.0));
    let (_, receipt) = done(lab.call(&agent, WRITE, &"two"));
    assert!(receipt.under.contains(&grant.0));

    // The kept answer is given again only while the act power grant stands (taking back ordinary
    // alone does not revoke `door.power.write`, which suffices on its own).
    let kept = |lab: &mut Lab| !done(lab.tell(&agent, &request)).0.is_empty();
    lab.take_back(ordinary);
    assert!(kept(&mut lab));
    lab.take_back(grant);
    assert!(!kept(&mut lab));
    lab.assert_needs_power(&agent, WRITE, &"three");
}

#[test]
fn a_no_ends_the_act_and_the_next_ask_waits_its_time() {
    const WAIT: u64 = 60_000;
    let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
    let other = lab.let_in_agent("Bo", &[WRITE]);
    lab.set(OPENING_REASK_MS, Value::Int(WAIT as i64));
    let (request, _) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, Deny));
    let denied = lab.clock;
    lab.tick_ok();
    assert!(!lab.keeps_the_reason());
    let mut lab = lab.reopen();
    assert_eq!(word(lab.tell(&agent, &request)), ASK_DENIED);

    let again = |lab: &mut Lab, who: &Device, verb: &Name, place| {
        let request = lab.opening_request(verb, None, place);
        lab.tell(who, &request)
    };
    let soon = refused(again(&mut lab, &agent, &WRITE, vault_place()));
    assert_eq!(soon.word, OPENING_ASKED_TOO_SOON);
    let from = (denied - 200..=denied).map(|ms| format!("Moment({})", ms + WAIT));
    assert!(from.clone().any(|m| soon.why.contains(&m)), "{}", soon.why);
    // The wait is of this person, this key and this place.
    held(again(&mut lab, &agent, &SECOND, vault_place()));
    held(again(&mut lab, &other, &WRITE, vault_place()));
    held(again(&mut lab, &agent, &WRITE, world("elsewhere")));
    lab.later(WAIT);
    lab.tick();
    lab.assert_needs_power(&agent, WRITE, &"two");
    assert_eq!(word(lab.tell(&agent, &request)), ASK_DENIED);
    held(again(&mut lab, &agent, &WRITE, vault_place()));
}

/// What becomes of the held act when something it stood on is gone before it runs.
#[test]
fn an_approved_act_runs_only_while_what_it_stands_on_stands() {
    let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
    lab.give(agent.holder(), &[powers::READ]);
    // The Grant of a yes for good, taken back: it does not count as a yes for once.
    let (_, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, ApproveAlways));
    let grants = lab.gate.folded.grant.standing_of(&agent.holder());
    let opening = grants
        .iter()
        .find(|g| g.powers.contains(&opening_of(&WRITE).1));
    lab.take_back(opening.unwrap().id);
    assert_eq!(word(lab.resume(waits)), OWNER_ACCESS_CHANGED);
    // A row the act was bound to, changed.
    done(lab.call(OWNER, WRITE, &"bound"));
    let input = ActInput {
        binds: vec![marker("bound")],
        ..plain_input(&"two")
    };
    let target = OpeningTarget {
        verb: WRITE,
        frame: input.encode(),
    };
    let request = lab.opening_request_of(&WRITE, Some(target), vault_place());
    let waits = held(lab.tell(&agent, &request)).0;
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    done(lab.call(OWNER, WRITE, &"bound"));
    assert_eq!(word(lab.resume(waits)), ENVELOPE_CHANGED);
    // The Owner who said yes, no Owner any more.
    let bea = lab.second_owner("Bea");
    let (_, waits) = lab.asks_opening(&agent, &SECOND, Some("three"));
    let [asked] = lab.openings_asked(&bea).try_into().unwrap();
    done(lab.choose(&bea, &asked, ApproveOnce));
    lab.take_back(lab.owner_grant_of(bea.holder()));
    assert_eq!(word(lab.resume(waits)), OWNER_ACCESS_CHANGED);

    assert_eq!(
        ["one", "two", "three"].map(|tag| lab.marked(tag)),
        [None; 3]
    );
    assert!(read_held(&lab.rows(), &waits).is_none());
}

#[test]
fn silence_opens_nothing_and_a_withdrawn_or_erased_ask_leaves_no_reason() {
    let (mut lab, agent) = Lab::door_agent(&[WRITE, SECOND, GUARDED]);
    let (_, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let ask = lab.asked(&WRITE).ask;
    lab.later(30 * 24 * 3_600_000);
    lab.tick();
    lab.tick();
    assert!(lab.ask_row(ask).state.is_waiting());
    assert!(lab.keeps_the_reason());
    let why = WithdrawReason::RunCancelled;
    lab.owner(WITHDRAW, &WithdrawArgs { ask, why });
    lab.tick();
    assert_eq!(lab.ask_row(ask).state, AskState::Withdrawn);
    assert!(read_held(&lab.rows(), &waits).is_none());
    assert!(!lab.keeps_the_reason());
    assert!(lab.marked("one").is_none());

    lab.asks_opening(&agent, &SECOND, None);
    assert!(lab.keeps_the_reason());
    lab.owner(memory::ERASE, &RowKey::by_id(TABLE_ENTITY, agent.person.0));
    assert!(!lab.keeps_the_reason());
}

/// A read of the Owner's that is closed answers the same whatever is kept there, and opens no ask by itself.
#[test]
fn a_closed_read_says_nothing_of_what_it_keeps() {
    let (mut lab, agent) = Lab::door_agent(&[COUNT]);
    let empty = done(lab.call(&agent, COUNT, &())).0;
    done(lab.call(OWNER, WRITE, &"secret"));
    assert_eq!(done(lab.call(&agent, COUNT, &())).0, empty);
    assert_eq!(lab.read::<_, Option<usize>>(OWNER, COUNT, &()), Some(1));
    assert!(lab.asks(OWNER).is_empty());
}

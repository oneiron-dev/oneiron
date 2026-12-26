//! `checkin.request_opening`: a person whom a verb of the Owner's refuses asks him to open it, for one act or for good.
//! The ask waits for an Owner alone, his answer is one of the calls the ask offers, and the act then runs once, as the
//! person who asked.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::keys::OPENING_REASK_MS;
use core_checkin::words::*;
use core_checkin::{AskState, Mode, Subject, Whom, WithdrawReason, read_ask};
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
use laboratory::*;

/// A vault and an agent who may do the door's writes but for the Owner's opening.
fn vault_and_agent(start: Rooting) -> (Lab, Device) {
    let mut lab = Lab::with_door(start);
    let agent = lab.let_in_agent("Eve", &[WRITE, SECOND, GUARDED]);
    (lab, agent)
}

#[track_caller]
fn word(answer: core_gate::CallAnswer) -> Name {
    refused(answer).word
}

/// A refused write becomes one ask that every Owner sees, and nobody else.
#[test]
fn opening_request_and_hold() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let outsider = lab.let_in("Dan", &[powers::READ, ANSWER]);
    let second = lab.second_owner("Bea");
    let direct = lab.call(&agent, WRITE, &"direct");
    lab.assert_held_for_power(direct, &WRITE);
    assert_eq!(lab.asks(OWNER).len(), 0);

    let (request, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    for who in [OWNER, Some(&second)] {
        let [asked] = lab.openings_asked(who).try_into().unwrap();
        assert_eq!((asked.requester, asked.reach), (agent.person, Reach::Vault));
        assert_eq!(asked.requester_reason, REASON);
        assert_eq!(asked.warning, engine_warning(true));
        assert!(asked.risky);
        assert_eq!(asked.target.unwrap().verb, WRITE);
        let row = read_ask(&lab.rows(), asked.ask).unwrap().0;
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

    // Not taken: for somebody else, for a key that is none, for a read, for another verb than the key's, and for an
    // act the person has no power for.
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
    // Holding `door.power.second` suffices for entry without ordinary `SECOND`, so requesting it holds.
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
        assert!(lab.tick().refused.is_empty());
        let outcome: OpeningOutcome = decode(&done(lab.tell(&gus, &request)).0);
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
        let sib = lab.call(&gus, SECOND, &"x");
        lab.assert_held_for_power(sib, &SECOND);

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
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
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
    let owns = lab.gate.folded.grant.standing_of(&bea.holder())[0].id;
    lab.take_back(owns);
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
    let key = lab.gate.signing_key.take();
    let always = lab.answer_to(&asked, ApproveAlways);
    let frame = lab.frame(&ANSWER, encode(&always), vault_place());
    let mut req = lab.request(ANSWER, frame, vault_place());
    req.call = lab.offered(&asked, ApproveAlways, always.proof);
    let t = lab.next();
    lab.gate.signing_key = key;
    req.presented = lab.proof(OWNER, req.call, t);
    lab.gate.signing_key = None;
    assert_eq!(word(lab.gate.call(req, t)), NO_KEY_HERE);
    lab.gate.signing_key = key;

    let row = read_ask(&lab.rows(), asked.ask).unwrap().0;
    assert!(row.state.is_waiting() && row.settlement.is_none());
    done(lab.choose(OWNER, &asked, ApproveOnce));
}

/// On two machines a yes for once is offered and signed into the authority log, runs the act once,
/// and leaves no standing grant on either machine.
#[test]
fn a_vault_on_two_machines_offers_once_runs_the_act_once_and_spends_it_on_both() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let mut peer = lab.pair_in_full();
    lab.exchange(&mut peer);
    let (_, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    assert_eq!(asked.choices[0].choice, ApproveOnce);
    for choice in [ApproveOnce, ApproveAlways, Deny] {
        assert!(asked.choices.iter().any(|c| c.choice == choice));
    }
    done(lab.choose(OWNER, &asked, ApproveOnce));
    done(lab.resume(waits));
    assert_eq!(lab.marked("one"), Some(agent.holder()));
    refused(lab.resume(waits));
    lab.tick();
    assert_eq!(
        read_ask(&lab.rows(), asked.ask).unwrap().0.state,
        AskState::Spent
    );

    lab.exchange(&mut peer);
    assert!(lab.gate.folded.once_yes.for_ask(&asked.ask).is_some());
    assert!(peer.folded.once_yes.for_ask(&asked.ask).is_some());
    assert_eq!(
        core_rows::store::View::get(&peer.store.snapshot(), &marker("one"))
            .and_then(|row| row.read::<core_decls::grant::Holder>()),
        Some(agent.holder())
    );
    let two = lab.call(&agent, WRITE, &"two");
    lab.assert_held_for_power(two, &WRITE);
    assert_eq!(
        peer.folded.grant.standing_of(&agent.holder()).len(),
        lab.gate.folded.grant.standing_of(&agent.holder()).len()
    );
}

#[test]
fn a_yes_for_once_runs_the_act_once_as_who_asked() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let (request, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    let (output, receipt) = done(lab.resume(waits));
    assert_eq!(
        (receipt.actor, receipt.for_whom),
        (agent.holder(), agent.holder())
    );
    let ran = OpeningOutcome::TargetDone {
        verb: WRITE,
        output_form: DOOR,
        output: encode(&"one"),
        grant: None,
    };
    assert_eq!(decode::<OpeningOutcome>(&output), ran);
    assert_eq!(lab.marked("one"), Some(agent.holder()));
    refused(lab.resume(waits));
    lab.tick();
    let spent = read_ask(&lab.rows(), asked.ask).unwrap().0;
    assert_eq!(spent.state, AskState::Spent);
    assert!(!lab.keeps_the_reason());
    // Told again after a restart it says only that it ended; the next act is closed again and may be asked for.
    let mut lab = lab.reopen();
    let (output, again) = done(lab.tell(&agent, &request));
    assert_eq!((output.len(), again.id), (0, receipt.id));
    let two = lab.call(&agent, WRITE, &"two");
    lab.assert_held_for_power(two, &WRITE);
    lab.asks_opening(&agent, &WRITE, Some("two"));
}

/// The Owner's yes to the opening is his yes to an ordinary wait of the same act where that wait asks him first, and
/// it is none where it asks somebody else.
#[test]
fn an_ordinary_wait_of_the_act_is_settled_only_where_it_reaches_the_owner() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let about = Subject::Effect(GUARDED_EFFECT);
    lab.mode(Whom::Person(agent.person), about, Mode::AlwaysAsk);
    let (_, waits) = lab.asks_opening(&agent, &GUARDED, Some("reached"));
    let asked = lab.asked(&GUARDED);
    done(lab.choose(OWNER, &asked, ApproveOnce));
    done(lab.resume(waits));
    assert!(lab.marked("reached").is_some());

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
    let mut lab = Lab::with_door(Rooting::Rooted);
    let agent = lab.let_in_agent("Eve", &[]);
    let ordinary = lab.give(agent.holder(), &[WRITE]);
    let (request, _) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, ApproveAlways));
    assert!(lab.tick().refused.is_empty());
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
    let three = lab.call(&agent, WRITE, &"three");
    lab.assert_held_for_power(three, &WRITE);
}

#[test]
fn a_no_ends_the_act_and_the_next_ask_waits_its_time() {
    const WAIT: u64 = 60_000;
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let other = lab.let_in_agent("Bo", &[WRITE]);
    lab.set(OPENING_REASK_MS, Value::Int(WAIT as i64));
    let (request, _) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let asked = lab.asked(&WRITE);
    done(lab.choose(OWNER, &asked, Deny));
    let denied = lab.clock;
    assert!(lab.tick().refused.is_empty());
    assert!(!lab.keeps_the_reason());
    let mut lab = lab.reopen();
    assert_eq!(word(lab.tell(&agent, &request)), ASK_DENIED);

    let mut again = |lab: &mut Lab, who: &Device, verb: &Name, place| {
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
    let two = lab.call(&agent, WRITE, &"two");
    lab.assert_held_for_power(two, &WRITE);
    assert_eq!(word(lab.tell(&agent, &request)), ASK_DENIED);
    held(again(&mut lab, &agent, &WRITE, vault_place()));
}

/// What becomes of the held act when something it stood on is gone before it runs.
#[test]
fn an_approved_act_runs_only_while_what_it_stands_on_stands() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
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
        args: encode(&"two"),
        binds: vec![marker("bound")],
        ..ActInput::default()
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
    let grants = lab.gate.folded.grant.standing_of(&bea.holder());
    lab.take_back(grants[0].id);
    assert_eq!(word(lab.resume(waits)), OWNER_ACCESS_CHANGED);

    assert_eq!(
        ["one", "two", "three"].map(|tag| lab.marked(tag)),
        [None; 3]
    );
    assert!(read_held(&lab.rows(), &waits).is_none());
}

#[test]
fn silence_opens_nothing_and_a_withdrawn_or_erased_ask_leaves_no_reason() {
    let (mut lab, agent) = vault_and_agent(Rooting::Rooted);
    let (_, waits) = lab.asks_opening(&agent, &WRITE, Some("one"));
    let ask = lab.asked(&WRITE).ask;
    lab.later(30 * 24 * 3_600_000);
    lab.tick();
    lab.tick();
    let state = |lab: &Lab, ask| read_ask(&lab.rows(), ask).unwrap().0.state;
    assert!(state(&lab, ask).is_waiting());
    assert!(lab.keeps_the_reason());
    let why = WithdrawReason::RunCancelled;
    lab.owner(WITHDRAW, &WithdrawArgs { ask, why });
    lab.tick();
    assert_eq!(state(&lab, ask), AskState::Withdrawn);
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
    let mut lab = Lab::with_door(Rooting::Rooted);
    let agent = lab.let_in_agent("Eve", &[COUNT]);
    let empty = done(lab.call(&agent, COUNT, &())).0;
    done(lab.call(OWNER, WRITE, &"secret"));
    assert_eq!(done(lab.call(&agent, COUNT, &())).0, empty);
    assert_eq!(lab.read::<_, Option<usize>>(OWNER, COUNT, &()), Some(1));
    assert!(lab.asks(OWNER).is_empty());
}

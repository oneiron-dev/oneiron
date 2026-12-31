//! `checkin.own_ask_state` tells the person who asked how their own ask stands: it waits, it went, or the word it ended
//! in, and when. Of anybody else's ask it says what it says of none.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::words::*;
use core_checkin::{AskId, KIND_ASK, Reply, WithdrawReason, ask_key, read_ask};
use core_decls::grant::{powers, roles};
use core_gate::HeldId;
use core_gate::call::read_held;
use core_gate::core_body::part_a::memory::{self, Redaction};
use core_gate::core_body::part_b::checkin::*;
use core_gate::open::vault_place;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{Access, Answer, InnerCall, Undo};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, RowKey};
use laboratory::*;

const DESK: Name = Name::new("desk");
const FILE: Name = Name::new("desk.file");
/// What [`FILE`] calls once it has read the note: an act of a class that always asks.
const FINISH: Name = Name::new("desk.finish");

struct Desk {
    lab: Lab,
    mina: Device,
}

impl Desk {
    fn new() -> Desk {
        let mut d = declared(DESK, &[]);
        let mut finish = writes(&DESK, &FINISH);
        finish.access = Access::Write {
            class: core_checkin::classes::ERASE,
            undo: Undo::OneWay,
        };
        d.verbs = vec![writes(&DESK, &FILE), finish];
        d.grant_asked.powers.extend([powers::READ, FINISH]);
        let pack = pack_of(d, |run| {
            if *run.verb == FINISH {
                return Ok(says(&()));
            }
            run.view.get(&run.args::<RowKey>()).unwrap();
            match run.core.call_verb(&FINISH, run.input) {
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(says(&())),
            }
        });
        let mut lab = Lab::with_packs(vec![pack]);
        let mina = lab.let_in("Mina", &[powers::READ, powers::WORK, FILE, FINISH]);
        Desk { lab, mina }
    }

    /// A note of the person's and an act on it that waits for the Owner.
    fn asks(&mut self) -> (RowKey, HeldId, AskId) {
        let (lab, mina) = (&mut self.lab, &self.mina);
        let note = lab.keep(mina, KIND_RECORD, "a note", vault_place());
        held(lab.call(mina, FILE, &note));
        let listed: Vec<OwnHeldActSeen> = lab.read(mina, OWN_HELD_ACTS, &());
        let ask = listed.iter().rfind(|act| act.verb == FINISH).unwrap().ask;
        let waits = HeldId(read_ask(&lab.rows(), ask).unwrap().0.act.held_act);
        (note, waits, ask)
    }

    fn state(&mut self, ask: AskId) -> OwnAskSeen {
        self.lab.read(&self.mina, OWN_ASK_STATE, &ask)
    }

    /// It ended in this word at the moment of the last call, and says so after the held act is gone too.
    #[track_caller]
    fn ended(&mut self, ask: AskId, word: Name) {
        let at = Moment(self.lab.clock);
        let ended = OwnAskSeen::Ended { word, at };
        assert_eq!(self.state(ask), ended);
        self.lab.tick();
        assert_eq!(self.state(ask), ended);
    }
}

#[test]
fn checkin_own_ask() {
    let mut desk = Desk::new();
    let bystander = desk.lab.let_in("Bo", &[powers::READ]);
    let (_, waits, ask) = desk.asks();
    assert_eq!(desk.state(ask), OwnAskSeen::Waits);
    done(desk.lab.answer(OWNER, waits, Reply::ApproveOnce));
    let went = OwnAskSeen::Went {
        at: Moment(desk.lab.clock),
    };
    assert_eq!(desk.state(ask), went);
    assert!(desk.lab.tick().refused.is_empty());
    assert_eq!(desk.state(ask), went, "spent, it still went when it did");

    // Another's ask, the Owner reading a member's, no ask, and an ask another machine decides: one answer for all.
    let none = refused(
        desk.lab
            .call(&desk.mina, OWN_ASK_STATE, &AskId(id("no ask"))),
    );
    assert_eq!(none.word, NO_SUCH_ASK);
    let (_, _, elsewhere) = desk.asks();
    let mut row = read_ask(&desk.lab.rows(), elsewhere).unwrap().0;
    row.decides_on = id("another machine");
    let draft = Draft::of(ask_key(elsewhere), KIND_ASK, row.act.place, &row);
    desk.lab.plant(Batch::new().put(draft));
    for (who, ask) in [
        (OWNER, ask),
        (Some(&bystander), ask),
        (Some(&desk.mina), elsewhere),
    ] {
        assert_eq!(refused(desk.lab.call(who, OWN_ASK_STATE, &ask)), none);
    }
}

#[test]
fn ended_ask_time_and_dropped_word() {
    let mut desk = Desk::new();
    let (_, waits, ask) = desk.asks();
    done(desk.lab.answer(OWNER, waits, Reply::Deny));
    desk.ended(ask, Name::new("gate.ask_denied"));

    // Withdrawn after a yes that has not run: it ended when it was withdrawn.
    let (_, waits, ask) = desk.asks();
    done(desk.lab.answer(OWNER, waits, Reply::ApproveOnce));
    let why = WithdrawReason::RunCancelled;
    done(desk.lab.call(OWNER, WITHDRAW, &WithdrawArgs { ask, why }));
    desk.ended(ask, WITHDRAWN_RUN_CANCELLED);

    // Let go at the moment its asker set for it.
    let (_, _, ask) = desk.asks();
    let mut row = read_ask(&desk.lab.rows(), ask).unwrap().0;
    row.cutoff = Some(Moment(desk.lab.clock));
    let draft = Draft::of(ask_key(ask), KIND_ASK, row.act.place, &row);
    desk.lab.plant(Batch::new().put(draft));
    done(desk.lab.call(
        OWNER,
        core_gate::core_body::part_b::checkin::LET_GO,
        &AskArgs { ask },
    ));
    desk.ended(ask, core_checkin::words::LET_GO);

    // The note the act read is redacted: the act is dropped at the next tick, and its ask with it.
    let redact = |desk: &mut Desk, key: RowKey| {
        let text = "redacted".into();
        done(
            desk.lab
                .call(OWNER, memory::REDACT, &Redaction { key, text }),
        );
    };
    let (note, waits, ask) = desk.asks();
    redact(&mut desk, note);
    desk.lab.tick();
    assert!(read_held(&desk.lab.rows(), &waits).is_none());
    desk.ended(ask, WITHDRAWN_HELD_ACT_DROPPED);
    let (note, _, ask) = desk.asks();
    desk.lab.owner(core_pack::verbs::SWITCH_OFF, &DESK);
    redact(&mut desk, note);
    desk.lab.tick();
    desk.ended(ask, WITHDRAWN_PACK_OFF);
}

/// `checkin.withdraw` is a member's, for an ask of its own: the role's power lets the asker take back what waits; a
/// member is refused on another person's ask, which waits on; the Owner withdraws anyone's.
#[test]
fn a_member_withdraws_its_own_waiting_ask_and_no_one_elses() {
    let mut desk = Desk::new();
    desk.lab.give_role(desk.mina.holder(), roles::MEMBER);
    let bo = desk.lab.let_in("Bo", &[powers::READ]);
    let why = WithdrawReason::RunCancelled;
    let (_, _, ask) = desk.asks();
    assert_eq!(desk.state(ask), OwnAskSeen::Waits);
    // With no role, nobody but an Owner holds the power.
    let by_bo = refused(desk.lab.call(&bo, WITHDRAW, &WithdrawArgs { ask, why }));
    assert_eq!(by_bo.word, core_grant::words::MISSING_POWER);
    desk.lab.give_role(bo.holder(), roles::MEMBER);
    let by_bo = refused(desk.lab.call(&bo, WITHDRAW, &WithdrawArgs { ask, why }));
    assert_eq!(by_bo.word, NO_SUCH_ASK);
    assert_eq!(
        desk.state(ask),
        OwnAskSeen::Waits,
        "another member's word leaves it waiting"
    );
    done(
        desk.lab
            .call(&desk.mina, WITHDRAW, &WithdrawArgs { ask, why }),
    );
    desk.ended(ask, WITHDRAWN_RUN_CANCELLED);
    // The Owner withdraws the member's ask.
    let (_, _, ask) = desk.asks();
    done(desk.lab.call(OWNER, WITHDRAW, &WithdrawArgs { ask, why }));
    desk.ended(ask, WITHDRAWN_RUN_CANCELLED);
}

#[test]
fn b2_checkin_settled_ask_readable_within_scope_and_hidden_outside() {
    use core_decls::grant::pack_holder;
    use core_pack_api::ActInput;

    let mut lab = Lab::with_packs(vec![probe(), script()]);
    let (_, here) = lab.start_project("Here", None);
    let (_, there) = lab.start_project("There", None);
    let mina = lab.let_in("Mina", &[RUN, powers::READ, powers::WORK]);
    let reader = lab.let_in("Rae", &[]);
    let outside = lab.let_in("Bo", &[]);
    lab.give_at(reader.holder(), &[powers::READ, RELAY], here);
    lab.give_at(pack_holder(&PROBE), &[powers::READ], here);
    lab.give_at(outside.holder(), &[powers::READ], there);

    // The caller names two drafts. Only one is visible to the reader.
    let draft = lab.keep(&mina, KIND_RECORD, "draft", here);
    let other = lab.keep(&mina, KIND_RECORD, "elsewhere", there);
    lab.asks_first(mina.person, true);
    let frame = ActInput {
        args: encode(&Vec::<(Name, Vec<u8>)>::new()),
        binds: vec![draft.clone(), other],
        ..ActInput::default()
    };
    let req = lab.request(RUN, frame.encode(), here);
    let waits = held(lab.tell(&mina, &req)).0;
    let held_act = read_held(&lab.rows(), &waits).unwrap().0;
    let ask = held_act.ask;
    let args = SettledAskArgs { ask };
    let absent = SettledAskArgs {
        ask: AskId(id("absent")),
    };
    let none = refused(lab.call_at(&outside, SETTLED_ASK, &absent, there));
    assert_eq!(none.word, NO_SUCH_ASK);
    assert_eq!(refused(lab.call_at(OWNER, SETTLED_ASK, &args, here)), none);

    done(lab.answer(OWNER, waits, Reply::ApproveOnce));
    let row = read_ask(&lab.rows(), ask).unwrap().0;
    let settlement = row.settlement.unwrap();
    assert_eq!(settlement.reply, Reply::ApproveOnce);
    let expected = SettledAskSeen {
        ask,
        state: core_checkin::AskState::Answered,
        class: core_checkin::classes::REVERSIBLE_WORK,
        asker: mina.person,
        asker_kind: core_people::PersonKind::Human,
        place: here,
        reaches: row.act.reaches.into_iter().collect(),
        opened_at: row.opened_at,
        original_effect: held_act.effect,
        settled_effect: settlement.effect,
        settlement,
        bound_to: None,
        draft_refs: vec![draft],
    };
    let direct = done(lab.call_at(&reader, SETTLED_ASK, &args, here)).0;
    assert_eq!(decode::<SettledAskSeen>(&direct), expected);
    let input = lab.frame(&SETTLED_ASK, encode(&args), here);
    let relay = (SETTLED_ASK.as_str().to_string(), input);
    let nested = done(lab.call_at(&reader, RELAY, &relay, here)).0;
    assert_eq!(decode::<Inner>(&nested), Inner::Done(direct));
    assert_eq!(
        refused(lab.call_at(&outside, SETTLED_ASK, &args, there)),
        none
    );

    // A withdrawn yes still has settlement data but is no longer a settled ask.
    let why = WithdrawReason::RunCancelled;
    done(lab.call_at(OWNER, WITHDRAW, &WithdrawArgs { ask, why }, here));
    assert_eq!(refused(lab.call_at(OWNER, SETTLED_ASK, &args, here)), none);
}

#[test]
fn b2_checkin_decide_returns_yes_no_and_unsure_from_pack_and_direct() {
    use DecideVerdict::{No, Unsure, Yes};
    use core_checkin::port::{DecisionModel, TypedAnswer, TypedQuestion, labels};
    use core_decls::grant::pack_holder;
    use std::sync::Arc;

    // The context names the model's reply independently of the offered labels.
    struct Model;
    impl DecisionModel for Model {
        fn answer(&self, question: &TypedQuestion) -> TypedAnswer {
            match question.context.first() {
                Some(label) => TypedAnswer::Label {
                    label: label.clone(),
                    chance_permille: 900,
                },
                None => TypedAnswer::Abstain,
            }
        }
    }

    let mut lab = Lab::rooted();
    let reader = lab.let_in("Rae", &[powers::READ, RELAY]);
    lab.give(pack_holder(&PROBE), &[powers::READ]);
    let check = |lab: &mut Lab, args: &DecideArgs, expected: DecideSeen| {
        let grants = lab.gate.folded.grant.clone();
        let before = lab.gate.seq();
        let (bytes, receipt) = done(lab.call(&reader, DECIDE, args));
        assert_eq!(decode::<DecideSeen>(&bytes), expected);
        assert!(receipt.changed.is_empty() && receipt.acts.is_empty());
        assert_eq!(lab.gate.seq(), before);
        assert_eq!(
            lab.through_a_pack(&reader, DECIDE, args),
            Inner::Done(bytes)
        );
        assert_eq!(lab.gate.folded.grant, grants);
    };
    let mut args = DecideArgs {
        question: TypedQuestion {
            asks: labels::ASK_UP,
            about: id("draft"),
            context: vec![labels::GO],
            labels: vec![labels::GO, labels::ASK],
        },
        sure_at_permille: None,
    };
    check(
        &mut lab,
        &args,
        DecideSeen {
            verdict: Unsure,
            answer: TypedAnswer::Abstain,
        },
    );
    let mut lab = lab.reopen_with_ports(Arc::new(|| core_gate::Ports {
        sure_model: Some(Arc::new(Model)),
        ..Default::default()
    }));
    let first = Name::new("test.first");
    let second = Name::new("test.second");
    let custom = vec![first.clone(), second.clone()];
    let standard = args.question.labels.clone();
    for (offered, reply, threshold, verdict) in [
        (&standard, Some(labels::GO), None, Yes),
        (&standard, Some(labels::ASK), Some(899), No),
        (&standard, Some(labels::GO), Some(901), Unsure),
        (&standard, Some(labels::ASK), Some(1001), Unsure),
        (&standard, None, None, Unsure),
        (&standard, Some(first.clone()), None, Unsure),
        (&custom, Some(first), None, Yes),
        (&custom, Some(second), None, No),
        (&custom, Some(labels::GO), None, Unsure),
    ] {
        args.question.labels.clone_from(offered);
        args.question.context = reply.into_iter().collect();
        args.sure_at_permille = threshold;
        let answer = Model.answer(&args.question);
        check(&mut lab, &args, DecideSeen { verdict, answer });
    }
}

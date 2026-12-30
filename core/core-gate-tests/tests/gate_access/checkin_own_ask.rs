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

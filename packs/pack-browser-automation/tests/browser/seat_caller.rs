//! A member's own seat named by ANOTHER pack: a small stand-in caller (`seat_caller`) holds the grant to
//! `browser.seat.read`; its one verb, called by a person, reads the seat it is handed by an inner call and answers
//! what it was answered. The first real caller of this kind is a pack that keeps a person's sign-in seat (it reads
//! the seat its own verb is handed); the seat stays its run's all the same.

use crate::harness::*;
use core_gate::host::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::rows::store::View;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, WorkDecl, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version};
use pack_browser_automation::forms::{OpenArgs, SeatRef, SeatSeen};
use pack_browser_automation::{verbs, words};

/// The caller whose Grant holds the core's `read`: its reader on the way sees what the person it acts for sees.
pub const PACK: Name = Name::new("seat_caller");
/// A write of the caller's: it reads the browser seat its input names, by an inner call of `browser.seat.read`.
pub const READ_SEAT: Name = Name::new("seat_caller.read_seat");
/// A write of the caller's: it presses the prepared step its input names, by an inner call of
/// `browser.press.destructive` that names in `binds` the rows its own caller named.
pub const PRESS: Name = Name::new("seat_caller.press");
/// The same caller with no `read` in its Grant (the shape of the first real caller's Grant at its line LI-RB1).
pub const BLIND: Name = Name::new("seat_caller_blind");
pub const BLIND_READ_SEAT: Name = Name::new("seat_caller_blind.read_seat");
pub const BLIND_PRESS: Name = Name::new("seat_caller_blind.press");
/// A write of the caller's that enqueues its own job; the job's entry opens a browser seat as the pack's own act.
pub const START: Name = Name::new("seat_caller.start");
pub const OPEN_JOB: Name = Name::new("seat_caller.open_job");

pub fn declaration() -> Declaration {
    caller(PACK, [READ_SEAT, PRESS], true)
}

pub fn blind_declaration() -> Declaration {
    caller(BLIND, [BLIND_READ_SEAT, BLIND_PRESS], false)
}

fn caller(pack: Name, own: [Name; 2], reads: bool) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    let word = |last: &str| Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own");
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: word("read"), guarded: false }];
    d.verbs = own.iter().map(|verb| VerbDecl::write(verb.clone(), word("ask"), word("reply"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[word("read")])).collect();
    d.words.error_words = vec![word("unreadable")];
    d.grant_asked.powers = own.iter().cloned().chain([verbs::SEAT_READ, verbs::PRESS_DESTRUCTIVE]).chain(reads.then_some(powers::READ)).collect();
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: own.to_vec() }];
    if reads {
        let job = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(OPEN_JOB, word("ask"), word("reply"), Name::new("checkin.class.standing_grant_work"), Undo::Unstated, &[word("read")]) };
        d.verbs.extend([VerbDecl::write(START, word("ask"), word("reply"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[word("read")]), job]);
        d.work = vec![WorkDecl::new(OPEN_JOB).may_be_taken_again(&[Name::new("gate.work_entry_guarded")])];
        d.grant_asked.powers.extend([OPEN_JOB, verbs::OPEN]);
        d.words.role_presets[0].powers.push(START);
    }
    d
}

pub struct SeatCaller(Declaration);

pub fn body() -> SeatCaller {
    SeatCaller(declaration())
}

pub fn blind_body() -> SeatCaller {
    SeatCaller(blind_declaration())
}

impl CompiledBody for SeatCaller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(self.0.words.error_words[0].clone(), "the input is no frame, or the inner answer is not at hand");
        if name == &START {
            return Ok(Answer::default().enqueuing(OPEN_JOB, b"one", Vec::new()));
        }
        if name == &OPEN_JOB {
            let open = ActInput { args: postcard::to_allocvec(&OpenArgs::default()).expect("plain data"), ..ActInput::default() };
            return match core.call_verb(&verbs::OPEN, &open.encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => Err(unreadable()),
                InnerCall::Refused(refusal) => Err(refusal),
            };
        }
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        let inner_verb = if name.as_str().ends_with(".press") { verbs::PRESS_DESTRUCTIVE } else { verbs::SEAT_READ };
        let inner = ActInput { args: frame.args, binds: frame.binds, ..ActInput::default() };
        match core.call_verb(&inner_verb, &inner.encode()) {
            InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Err(unreadable()),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn another_pack_reads_the_seat_of_the_member_who_opened_it_and_of_nobody_else() {
    let mut vault = Vault::installed();
    proofs_host::Vault::install(&mut vault, &declaration());
    proofs_host::Vault::install(&mut vault, &blind_declaration());
    let opener = vault.let_in("member-a", Some(home())).key;
    let other = vault.let_in("member-b", Some(home())).key;
    let seat = vault.open_seat(Some(opener)).seat;
    // The member who opened the seat, calling through another pack that holds the grant, meets the seat.
    let read = vault.call_with(Some(opener), READ_SEAT, &SeatRef { seat }, home());
    let seen: SeatSeen = decode(&done(read, &READ_SEAT).0);
    assert_eq!(seen.seat, seat);
    // A member with the same powers who is not of the run meets no seat, through the caller as at the door.
    let CallAnswer::Refused { refusal, .. } = vault.call_with(Some(other), READ_SEAT, &SeatRef { seat }, home()) else { panic!("a member not of the run meets no seat") };
    assert_eq!(refusal.word, words::NO_SUCH_SEAT);
    // THE ROOT of the first real caller's LI-RB1: the calling pack is a holder on the way, and the inner act's view is
    // narrowed to every holder's reader. A caller whose Grant holds no `read` sees no record of the run, so the seat's
    // row (read by the readers of its run's record) is not given: the opener meets no seat through it.
    let CallAnswer::Refused { refusal, .. } = vault.call_with(Some(opener), BLIND_READ_SEAT, &SeatRef { seat }, home()) else { panic!("a caller that reads nothing is given no seat") };
    assert_eq!(refusal.word, words::NO_SUCH_SEAT);
}

/// A held press through another pack's body (the first real caller's press): the ask shows the row the press names
/// in `binds`, the step's record, read through the CALLER's view (core landing 70): with the caller's `read` at the
/// version its caller was shown; through a caller that reads nothing, as a row not there for it. Never a word of it.
#[test]
fn a_press_held_through_another_pack_shows_the_owner_the_steps_record_as_the_callers_view_gives_it() {
    let mut vault = Vault::installed();
    proofs_host::Vault::install(&mut vault, &declaration());
    proofs_host::Vault::install(&mut vault, &blind_declaration());
    let member = vault.let_in("member-a", Some(home())).key;
    let seat = vault.open_seat(Some(member)).seat;
    let mut named = Vec::new();
    for verb in [PRESS, BLIND_PRESS] {
        let step = started(vault.prepare(Some(member), seat, "e6"), &verbs::PRESS_PREPARE).step;
        let held = vault.press_step(Some(member), verb.clone(), seat, step);
        assert!(matches!(held, CallAnswer::Held { .. }), "{verb}: data with no copy asks before the press: {held:?}");
        let shown: Vec<_> = vault.open_asks().into_iter().flat_map(|ask| ask.named).filter(|row| row.key == record_key(RecordId(step))).map(|row| (row.shown.is_some(), row.through)).collect();
        named.push(shown);
    }
    assert_eq!(named, vec![vec![(true, None)], vec![(false, None)]], "the step's record, through each caller's view");
    assert_eq!(vault.presses_seen(), 0, "nothing was pressed before a yes");
}


/// A pack's OWN JOB that holds the grant opens a seat (the line BOX-1 of a caller's builder: the run's record was
/// labelled observed, which only a person or an agent may write, so a job's open was refused
/// `memory.source_not_the_writers`). Every record of the pack is labelled by its proved writer: a pack's own work
/// writes a tool's output.
#[test]
fn a_packs_own_job_that_holds_the_grant_opens_a_seat() {
    let mut vault = Vault::installed();
    proofs_host::Vault::install(&mut vault, &declaration());
    // The Owner's own row lets reversible work go with no ask (the vault's start asks about a pack's own call of
    // another pack's verb, BROWSER-N3): set with the core's verb, as an Owner sets it.
    vault.never_ask_for_reversible_work();
    let member = vault.let_in("member-a", Some(home())).key;
    done(vault.call_with(Some(member), START, &(), home()), &START);
    let refused = vault.ticks_and_refusals(6);
    assert!(vault.open_asks().is_empty(), "the job's open asks nothing");
    let seats = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_browser_automation::kinds::TABLE_SEAT).count();
    assert_eq!(seats, 1, "the job opened one seat: {refused:?}");
}

//! A member's own seat named by ANOTHER pack: a small stand-in caller (`seat_caller`) holds the grant to
//! `browser.seat.read`; its one verb, called by a person, reads the seat it is handed by an inner call and answers
//! what it was answered. The first real caller of this kind is a pack that keeps a person's sign-in seat (it reads
//! the seat its own verb is handed); the seat stays its run's all the same.

use crate::harness::*;
use core_gate::host::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version};
use pack_browser_automation::forms::{SeatRef, SeatSeen};
use pack_browser_automation::{verbs, words};

/// The caller whose Grant holds the core's `read`: its reader on the way sees what the person it acts for sees.
pub const PACK: Name = Name::new("seat_caller");
/// A write of the caller's: it reads the browser seat its input names, by an inner call of `browser.seat.read`.
pub const READ_SEAT: Name = Name::new("seat_caller.read_seat");
/// The same caller with no `read` in its Grant (the shape of the first real caller's Grant at its line LI-RB1).
pub const BLIND: Name = Name::new("seat_caller_blind");
pub const BLIND_READ_SEAT: Name = Name::new("seat_caller_blind.read_seat");

pub fn declaration() -> Declaration {
    caller(PACK, READ_SEAT, true)
}

pub fn blind_declaration() -> Declaration {
    caller(BLIND, BLIND_READ_SEAT, false)
}

fn caller(pack: Name, verb: Name, reads: bool) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    let word = |last: &str| Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own");
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: word("read"), guarded: false }];
    d.verbs = vec![VerbDecl::write(verb.clone(), word("ask"), word("reply"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[word("read")])];
    d.words.error_words = vec![word("unreadable")];
    d.grant_asked.powers = [verb.clone(), verbs::SEAT_READ].into_iter().chain(reads.then_some(powers::READ)).collect();
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![verb] }];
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

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(self.0.words.error_words[0].clone(), "the input is no frame, or the inner answer is not at hand");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        let inner = ActInput { args: frame.args, ..ActInput::default() };
        match core.call_verb(&verbs::SEAT_READ, &inner.encode()) {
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

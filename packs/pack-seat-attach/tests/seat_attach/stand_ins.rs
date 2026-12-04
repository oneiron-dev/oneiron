//! The stand-in of `agent-dispatch`'s try (`agent-dispatch` has not landed): a pack that offers the port
//! `dispatch.seat` exactly as its names file writes it, and whose one verb hands a try's request to this seat and
//! reads its answer, as the dispatcher's work does (a refused `run` entry is a failed try with the refusal's word).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};
use pack_seat_attach::forms::names as form;
use pack_seat_attach::forms::{Cause, MessageClass, RunRef, SeatEnd, SeatEnded, SeatRun, WakeCarried};
use pack_seat_attach::{declaration, outside};
use proofs_host::{Build, Vault};

pub const TEST: Purpose = Purpose::new("seatattach.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

pub fn id(label: &str) -> Id {
    Id::of(TEST, &[label.as_bytes()])
}

pub const TRY: Name = Name::new("dispatch.try");

pub fn dispatch() -> Declaration {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(outside::DISPATCH_SEAT_DESCRIBE, Reach::Inside, form::SEAT_NOTHING, form::SEAT_DESCRIBED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_RUN, Reach::Inside, form::SEAT_RUN, form::SEAT_ENDED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_NOTE, Reach::Inside, form::SEAT_NOTE, form::SEAT_NOTED)),
    ];
    d.effects = vec![EffectDecl { name: Name::new("dispatch.try_handed"), guarded: false }];
    let mut try_verb = VerbDecl::write(TRY, form::SEAT_RUN, form::SEAT_ENDED, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("dispatch.try_handed")]).calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    try_verb.answer_not_kept = true;
    d.verbs = vec![try_verb];
    d.words.error_words = vec![Name::new("dispatch.unreadable")];
    d
}

pub struct Dispatch(Declaration);

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("dispatch.unreadable"), "the frame does not read"))?.args;
        let filled = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN).filled_by(pack_seat_attach::PACK);
        match core.call_port(&filled, &request, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(refusal) => {
                let failed = SeatEnded { end: SeatEnd::Failed { word: refusal.word }, undone: Vec::new(), streams: Vec::new() };
                Ok(Answer { output: postcard::to_allocvec(&failed).expect("plain data"), ..Answer::default() })
            }
            other => Ok(Answer { output: other.answered()?, ..Answer::default() }),
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with this pack and the stand-in dispatcher installed (the core's verb and one tick each), and the
/// Owner's row "reversible work never asks".
pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), pack_seat_attach::body()).with_pack(dispatch(), Dispatch(dispatch())));
    vault.install(&declaration());
    vault.install(&dispatch());
    vault.never_ask_for_reversible_work();
    vault
}

/// A wake as the dispatcher carries it: its id, a cause row, the class.
pub fn wake(label: &str, agent: Id) -> WakeCarried {
    WakeCarried { wake: id(label), cause: Cause { kind: Name::new("notes.note"), row: RowKey::by_id(Name::new("notes.note"), id(label)) }, class: MessageClass::FollowUp, caused_by: agent }
}

/// The try of run `n` of `agent` with these wakes; `landed` tries of it landed before.
pub fn the_try(agent: Id, n: u64, landed: u32, wakes: Vec<WakeCarried>) -> SeatRun {
    SeatRun { run: RunRef::OfAgent { agent, n }, id: Id::of(TEST, &[b"run", &n.to_be_bytes()]), agent, landed, wakes, line: None, recipe: None, wrap_at: None, child: None, left: (landed > 0).then(Vec::new) }
}

/// The dispatcher hands the try to this seat: the seat's answer.
pub fn hand(vault: &mut Vault, request: &SeatRun) -> SeatEnded {
    vault.owner(TRY, request, home())
}

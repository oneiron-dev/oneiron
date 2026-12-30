//! The stand-in of `agent-dispatch`'s try (`agent-dispatch` has not landed): a pack that offers the port
//! `dispatch.seat` exactly as its names file writes it, and whose one verb hands a try's request to this seat and
//! reads its answer, as the dispatcher's work does (a refused `run` entry is a failed try with the refusal's word).
//! How it reads a `Parked` from this OUTSIDE seat is an argument of each test (`OutsidePark`), named for what it is.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};
use forms_dispatch::{InboxArgs, InboxMark, InboxShown, WakeShown};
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

/// How the dispatcher reads a `Parked` from an outside seat (this seat's `describe` answers `outside: true`).
// NAMES[agent-dispatch]
#[derive(Clone, Copy, Debug)]
pub enum OutsidePark {
    /// The mend `agent-dispatch` is to land: an outside seat's park stays live under the try's lease, and the next
    /// try is handed to the seat again. Every door run so is NOT PASSED (SEAT-PARK) until that mend lands.
    StaysLiveUnderTheTryLease,
}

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

const INBOX: Name = Name::new("dispatch.inbox");

pub struct Dispatch(Declaration, std::sync::Mutex<Vec<(Id, WakeShown)>>);

impl Dispatch {
    // Like dispatch.step, publish the wake at the first park and retire it
    // when the dispatcher hears a terminal answer, not when result lands.
    fn step(&self, cx: &ActContext, request: SeatRun, answer: SeatEnded) {
        if request.child.is_none() {
            return;
        }
        let mut pending = self.1.lock().unwrap();
        let wake = &request.wakes[0];
        if matches!(answer.end, SeatEnd::Ended | SeatEnd::Failed { .. }) {
            pending.retain(|(_, w)| w.wake != wake.wake);
        } else if request.landed == 0 {
            let shown = WakeShown {
                wake: wake.wake,
                cause: wake.cause.clone(),
                class: wake.class,
                from: None,
                at: cx.at,
                place: cx.place,
                job: None,
            };
            pending.push((request.agent, shown));
        }
    }

    fn inbox(&self, args: InboxArgs) -> Answer {
        let pending = self.1.lock().unwrap();
        let mut cursor = args.cursor;
        let next = pending.iter().find(|(agent, w)| {
            *agent == args.agent && cursor.first().is_none_or(|m| w.at > m.at)
        });
        let mut wakes = Vec::new();
        if let Some((_, w)) = next {
            wakes.push(w.clone());
            cursor = vec![InboxMark {
                machine: id("machine"),
                at: w.at,
                given: vec![w.wake],
            }];
        }
        Answer {
            output: postcard::to_allocvec(&InboxShown { wakes, cursor }).unwrap(),
            ..Answer::default()
        }
    }
}

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("dispatch.unreadable"), "the frame does not read"))?.args;
        if name == &INBOX {
            return Ok(self.inbox(proofs_host::decode(&request)));
        }
        let filled = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN).filled_by(pack_seat_attach::PACK);
        match core.call_port(&filled, &request, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(refusal) => {
                let failed = SeatEnded { end: SeatEnd::Failed { word: refusal.word }, undone: Vec::new(), streams: Vec::new() };
                Ok(Answer { output: postcard::to_allocvec(&failed).expect("plain data"), ..Answer::default() })
            }
            other => {
                let output = other.answered()?;
                let answer = postcard::from_bytes::<SeatEnded>(&output).map_err(|_| {
                    Refusal::new(
                        Name::new("dispatch.unreadable"),
                        "the seat's answer does not read",
                    )
                })?;
                self.step(cx, proofs_host::decode(&request), answer);
                Ok(Answer { output, ..Answer::default() })
            }
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The stand-in dispatcher's body.
pub fn dispatcher(_: OutsidePark) -> Dispatch {
    Dispatch(dispatch(), Default::default())
}

/// A rooted vault with this pack and the stand-in dispatcher installed (the core's verb and one tick each), and the
/// Owner's row "reversible work never asks".
pub fn installed(park: OutsidePark) -> Vault {
    install(dispatcher(park))
}

/// The same port, with a one-wake page of dispatch.inbox for the child tests.
pub fn with_children(park: OutsidePark) -> Vault {
    let mut body = dispatcher(park);
    body.0.verbs.push(VerbDecl::read(
        INBOX,
        Name::new("dispatch.form.inbox"),
        Name::new("dispatch.form.inbox_shown"),
    ));
    install(body)
}

fn install(body: Dispatch) -> Vault {
    let d = body.0.clone();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), pack_seat_attach::body())
            .with_pack(d.clone(), body),
    );
    vault.install(&declaration());
    vault.install(&d);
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

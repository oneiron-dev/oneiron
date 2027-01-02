//! The dispatcher hands the try to the real seat. Its simulated inbox publishes one
//! child wake per page until the dispatcher hears the terminal answer.

use core_pack_api::base::fingerprint::{Id, Purpose};
pub use proofs_host::models::id;
use proofs_host::{decode, models::encode};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo,
    VerbDecl, Version,
};
use forms_dispatch::{
    ForkKey, ForkSpec, ForkState, ForkSummary, ForksListArgs, ForksListed, InboxArgs, InboxMark,
    InboxShown, WakeShown, this_vault,
};
use pack_seat_attach::forms::names as form;
use pack_seat_attach::forms::{Cause, MessageClass, RunRef, SeatEnd, SeatEnded, SeatRun, WakeCarried};
use pack_seat_attach::{declaration, outside};
use proofs_host::{Build, Vault};

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub const TRY: Name = Name::new("dispatch.try");

pub const INBOX: Name = Name::new("dispatch.inbox");

pub const FORKS: Name = Name::new("dispatch.forks.list");

pub fn dispatch() -> Dispatch {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(outside::DISPATCH_SEAT_DESCRIBE, Reach::Inside, form::SEAT_NOTHING, form::SEAT_DESCRIBED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_RUN, Reach::Inside, form::SEAT_RUN, form::SEAT_ENDED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_NOTE, Reach::Inside, form::SEAT_NOTE, form::SEAT_NOTED)),
    ];
    d.effects = vec![EffectDecl { name: Name::new("dispatch.try_handed"), guarded: false }];
    let mut try_verb = VerbDecl::write(
        TRY, form::SEAT_RUN, form::SEAT_ENDED, REVERSIBLE_WORK, Undo::Unstated,
        &[Name::new("dispatch.try_handed")],
    ).calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    try_verb.answer_not_kept = true;
    d.verbs.push(try_verb);
    Dispatch { declaration: d, pending: Default::default(), forks: Default::default() }
}

pub struct Dispatch {
    pub declaration: Declaration,
    pending: Inbox,
    forks: std::sync::Mutex<Vec<(Id, Id, ForkSpec)>>,
}

/// What waits in the stand-in's inbox, each wake with its agent. A test holds it to put in what no try of the
/// dispatcher brings: the wake of a job's firing.
pub type Inbox = std::sync::Arc<std::sync::Mutex<Vec<(Id, WakeShown)>>>;

/// A job fires for `agent`: its wake stands on the firing's work, as the Gate writes it, and nobody retires it.
/// Answers the work's id and the wake's.
pub fn fire(inbox: &Inbox, agent: Id, label: &str, at: core_pack_api::rows::scope::Moment) -> (Id, Id) {
    let (work, wake) = (id(&format!("work {label}")), id(&format!("firing {label}")));
    let table = Name::new("run.work");
    let cause = Cause { row: RowKey::by_id(table.clone(), work), kind: table };
    let shown = WakeShown {
        wake,
        cause,
        class: MessageClass::FollowUp,
        from: Some(RowKey::by_id(Name::new("memory.entity"), id("recipe"))),
        at,
        place: home(),
        job: None,
    };
    inbox.lock().unwrap().push((agent, shown));
    (work, wake)
}

impl Dispatch {
    pub fn inbox_kept(&self) -> Inbox {
        self.pending.clone()
    }

    pub fn installed(self) -> Vault {
        let d = self.declaration.clone();
        let build = Build::default()
            .with_pack(declaration(), pack_seat_attach::body())
            .with_pack(d.clone(), self);
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&d);
        vault.never_ask_for_reversible_work();
        vault
    }

    fn step(&self, cx: &ActContext, request: SeatRun, answer: SeatEnded) {
        if request.child.is_none() {
            return;
        }
        if let (RunRef::Child { asker, child }, Some(start)) = (&request.run, &request.child)
            && let Some(spec) = &start.fork_spec
        {
            self.forks.lock().unwrap().push((*asker, *child, spec.clone()));
        }
        let mut pending = self.pending.lock().unwrap();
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

    fn forks(&self, args: ForksListArgs) -> Answer {
        let forks = self.forks.lock().unwrap();
        let of = |(asker, child, spec): &(Id, Id, ForkSpec)| ForkSummary {
            fork: ForkKey(*child),
            lane: spec.lane(this_vault(), *asker, *child),
            child: Some(*child),
            parent: None,
            spec: spec.clone(),
            state: ForkState::Waking,
            generation: 0,
            stop_rev: 0,
            queue_rev: 0,
            native_thread_ref: None,
            takeaway: None,
            deliverable: None,
            at: core_pack_api::rows::scope::Moment(0),
        };
        let own = forks.iter().filter(|(asker, ..)| *asker == args.principal);
        let forks: Vec<_> = own.map(of).collect();
        let total = forks.len() as u32;
        Answer {
            output: encode(&ForksListed { forks, total, line: None }),
            ..Answer::default()
        }
    }

    fn inbox(&self, args: InboxArgs) -> Answer {
        let pending = self.pending.lock().unwrap();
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
            output: encode(&InboxShown { wakes, cursor }),
            ..Answer::default()
        }
    }
}

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        if name == &INBOX {
            return Ok(self.inbox(decode(&args)));
        }
        if name == &FORKS {
            return Ok(self.forks(decode(&args)));
        }
        assert_eq!(name, &TRY);
        let seat = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN)
            .filled_by(pack_seat_attach::PACK);
        let output = match core.call_port(&seat, &args, None) {
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(r) => encode(&SeatEnded {
                end: SeatEnd::Failed { word: r.word }, undone: vec![], streams: vec![],
            }),
            result => {
                let bytes = result.answered()?;
                self.step(cx, decode(&args), decode(&bytes));
                bytes
            }
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub fn wake(label: &str, agent: Id) -> WakeCarried {
    let kind = Name::new("notes.note");
    let cause = Cause { row: RowKey::by_id(kind.clone(), id(label)), kind };
    WakeCarried { wake: id(label), cause, class: MessageClass::FollowUp, caused_by: agent }
}

pub fn the_try(agent: Id, n: u64, wakes: Vec<WakeCarried>) -> SeatRun {
    SeatRun {
        run: RunRef::OfAgent { agent, n },
        id: Id::of(Purpose::new("seatattach.tests"), &[b"run", &n.to_be_bytes()]),
        agent, landed: 0, wakes, line: None, recipe: None, wrap_at: None, child: None, left: None,
    }
}

pub fn again(first: &SeatRun) -> SeatRun {
    SeatRun { landed: first.landed + 1, left: Some(vec![]), ..first.clone() }
}

pub fn hand(vault: &mut Vault, request: &SeatRun) -> SeatEnded {
    vault.owner(TRY, request, home())
}

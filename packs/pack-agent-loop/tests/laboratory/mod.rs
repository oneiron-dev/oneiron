//! A run of the loop in a rooted vault: the real packs it reads, a dispatcher that hands it its tries, and a model
//! that answers what the test says and keeps every request it was sent.

#[path = "../../../test_agent_pack.rs"]
pub mod harness;
#[path = "../../../test_memory.rs"]
pub mod memory;
mod requests;
#[path = "../../../test_model.rs"]
pub mod wire;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::host::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::{READ, WORK};
use core_pack_api::decls::grant::{Holder, Reach as GrantReach};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Indexed, KindDecl, RowKey, Shape};
use core_pack_api::{
    ActInput, Answer, BodyForm, CoreCalls, Declaration, EffectDecl, PortAnswer, PortCall, PortDecl,
    PortOperation, Reach, Undo, VerbDecl, Version,
};
use pack_agent_loop::forms::{
    Cause, MessageClass, RunRef, SeatEnd, SeatEnded, SeatRun, StepRow, WakeCarried, Window,
    WindowAsked, names as form,
};
use pack_agent_loop::{kinds, outside, verbs};
use pack_model_routing::forms::{
    CallKind, ModelAbility, PaidBy, RowsChanged, SlotAnswer, SlotRequest,
};
use pack_model_routing::verbs as routing;
pub use proofs_host::models::id;
use proofs_host::openings::overlaid;
use proofs_host::{Build, KeyHandle, LetIn, Steered, Steps, Vault, decode};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

pub fn bytes(value: &(impl Serialize + ?Sized)) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

pub type Answers = Box<dyn Fn(&SlotRequest) -> SlotAnswer + Send + Sync>;

pub fn answers(output: Vec<u8>) -> Result<Answer, Refusal> {
    Ok(Answer {
        output,
        ..Answer::default()
    })
}

fn declared(name: &str, effect: Name) -> Declaration {
    let mut d = Declaration::new(Name::parse(name).unwrap(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: effect,
        guarded: false,
    }];
    d
}

const TRY: Name = Name::new("dispatch.try");
pub const MESSAGE: Name = Name::new("dispatch.tests_message");

/// Hands a try to the filler `loop` as a try of agent-dispatch's work does; it holds, for its seat, every power of
/// the seat's onward calls.
fn dispatch() -> Declaration {
    let effect = Name::new("dispatch.try_handed");
    let mut d = declared("dispatch", effect.clone());
    let message = KindDecl::new(MESSAGE, TABLE_RECORD, Shape::Record);
    d.kinds = vec![KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        indexed: Indexed {
            words: true,
            vector: false,
            graph: false,
        },
        ..message
    }];
    let operation = |name, input, output| PortOperation::new(name, Reach::Inside, input, output);
    let (nothing, run, ended) = (form::SEAT_NOTHING, form::SEAT_RUN, form::SEAT_ENDED);
    let seat = PortDecl::new(outside::DISPATCH_SEAT, run.clone(), ended.clone());
    let seat = seat.with(operation(
        outside::DISPATCH_SEAT_DESCRIBE,
        nothing,
        form::SEAT_DESCRIBED,
    ));
    let seat = seat.with(operation(
        outside::DISPATCH_SEAT_RUN,
        run.clone(),
        ended.clone(),
    ));
    let note = operation(
        outside::DISPATCH_SEAT_NOTE,
        form::SEAT_NOTE,
        form::SEAT_NOTED,
    );
    d.ports_offered = vec![seat.with(note)];
    let hand = VerbDecl::write(TRY, run, ended, REVERSIBLE_WORK, Undo::Unstated, &[effect]);
    let mut hand = hand.calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    hand.answer_not_kept = true;
    d.verbs = vec![hand];
    let onward = [
        READ,
        // For a write of the program's own. The real dispatcher asks for no such power.
        WORK,
        verbs::MOMENT_WAKE,
        verbs::MOMENT_GENERATE,
        verbs::MOMENT_REPLY,
        verbs::MOMENT_REST,
        outside::MODEL_HEAL_REPORT,
        outside::CODEMODE_EXECUTE,
        outside::CODEMODE_RESUME,
        outside::RECALL_ASK,
        outside::AGENTDEF_GET,
        outside::AGENTDEF_SEAT_OF,
        outside::FOLD_WINDOW,
        outside::BOARD_FRAME_PEEK,
        outside::TALK_READ_ROOM,
        outside::TALK_READ_TURN,
        outside::TALK_READ_SPAN,
        outside::TALK_TURN_POST,
        outside::NOTES_BRIEF_VIEW,
        outside::NOTES_EDIT_REQUEST_ANSWER,
        outside::NOTES_SUGGEST,
        outside::NOTES_EDIT,
    ];
    d.grant_asked.powers = outside::MODEL_CALL_POWERS
        .into_iter()
        .chain(onward)
        .collect();
    d
}

fn hand_on(run: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let port = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    match core.call_port(&port.filled_by(pack_agent_loop::PACK), run, None) {
        PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
        // A refused run fails with the refusal's own word.
        PortAnswer::Refused(refusal) => answers(bytes(&SeatEnded {
            end: SeatEnd::Failed { word: refusal.word },
            undone: Vec::new(),
            streams: Vec::new(),
        })),
        other => answers(other.answered()?),
    }
}

pub fn replies(text: &str) -> SlotAnswer {
    wire::served(text, None)
}

/// A reply whose program is no step of its own: the run keeps the step and asks for the next one.
pub fn goes_on(_: &SlotRequest) -> SlotAnswer {
    replies("<exec>\n<exec>\nconsole.log(\"MUST-NOT-RUN\");\n</exec>\n</exec>")
}

/// The agent-definitions pack as this vault has it: none, or one from before the read `agentdef.resolve`, or the real
/// one, or the real one whose read answers these contexts by the child they were recorded for.
pub enum Definitions {
    Absent,
    Before,
    Landed,
    Resolving(BTreeMap<Id, Vec<u8>>),
}

impl Definitions {
    fn install(self, build: Build) -> Build {
        let mut decl = pack_agent_definitions::declaration();
        let real = pack_agent_definitions::body();
        match self {
            Self::Absent => build,
            Self::Before => {
                decl.verbs.retain(|v| v.name != outside::AGENTDEF_RESOLVE);
                let body = Steered::pinned(decl.pin(), real, Steps::default());
                build.with_pack(decl, body)
            }
            Self::Landed => build.with_pack(decl, real),
            Self::Resolving(contexts) => {
                let body = overlaid(&decl, real, move |_, name, _, _, input, _| {
                    if name != &outside::AGENTDEF_RESOLVE {
                        return None;
                    }
                    // The run query is the second variant, followed by the child's id.
                    let (case, child): (u8, Id) = decode(&decode::<ActInput>(input).args);
                    assert_eq!(case, 1);
                    let answer = match contexts.get(&child) {
                        Some(own) => [&[1], &own[..]].concat(),
                        None => vec![0],
                    };
                    Some(answers(answer))
                });
                build.with_pack(decl, body)
            }
        }
    }
}

pub struct Loop {
    pub v: Vault,
    pub steps: Steps,
    sent: Arc<Mutex<Vec<SlotRequest>>>,
    last_ended: Arc<Mutex<Option<SeatEnded>>>,
}

pub mod programs;

/// The offers of the house in its order: each by its name at the provider, and its model.
pub const HOUSE: [(&str, &str); 4] = [
    ("wire-a", "family/a"),
    ("wire-b", "family/b"),
    ("wire-b-spare", "family/b"),
    ("wire-c", "family/c"),
];

impl Loop {
    /// A vault whose model answers so; every offer costs nothing.
    pub fn open(answers: impl Fn(&SlotRequest) -> SlotAnswer + Send + Sync + 'static) -> Loop {
        Loop::of(Box::new(answers), PaidBy::Free, Definitions::Landed)
    }

    pub fn of(serve: Answers, paid: PaidBy, definitions: Definitions) -> Loop {
        Self::build(Build::default(), serve, paid, definitions)
    }

    pub fn scripted(build: Build, lines: &'static [&'static str]) -> Loop {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let at = AtomicUsize::new(0);
        let serve = move |_: &SlotRequest| replies(lines[at.fetch_add(1, Ordering::Relaxed)]);
        Self::build(build, Box::new(serve), PaidBy::Free, Definitions::Landed)
    }

    pub fn build(build: Build, serve: Answers, paid: PaidBy, definitions: Definitions) -> Loop {
        let sent = Arc::<Mutex<Vec<SlotRequest>>>::default();
        let kept = sent.clone();
        let models = HOUSE.map(|(wire_model, _)| wire_model);
        let slot = wire::slot(
            "wire",
            CallKind::Generate,
            &models,
            false,
            move |_, _, request| {
                let reply = serve(&request);
                kept.lock().unwrap().push(request);
                (reply, Default::default())
            },
        );
        let last_ended = Arc::<Mutex<Option<SeatEnded>>>::default();
        let recorded = last_ended.clone();
        let declaration = dispatch();
        let dispatch_body = harness::probe(&declaration, move |call| {
            assert_eq!(call.name, &TRY);
            let frame: ActInput = decode(call.input);
            let ans = hand_on(&frame.args, call.core)?;
            if ans.waits_on.is_none() && !ans.output.is_empty() {
                *recorded.lock().unwrap() = Some(decode(&ans.output));
            }
            Ok(ans)
        });
        let steps = Steps::default();
        let seat = Steered::new(pack_agent_loop::body(), steps.clone());
        let build = build
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(slot.declaration.clone(), slot)
            .with_pack(declaration, dispatch_body)
            .with_pack(pack_agent_loop::declaration(), seat)
            .with_pack(
                pack_recall_ranking::declaration(),
                pack_recall_ranking::body(),
            )
            .with_pack(
                pack_context_board::declaration(),
                pack_context_board::body(),
            );
        let build = definitions.install(build);
        let mut v = harness::installed(build);
        bind_the_house(&mut v, paid);
        Loop {
            v,
            steps,
            sent,
            last_ended,
        }
    }

    /// Every request the model was sent, in order.
    pub fn sent(&self) -> Vec<SlotRequest> {
        self.sent.lock().unwrap().clone()
    }

    /// A message the Owner puts at home; its id is made from `origin`.
    pub fn message(&mut self, origin: &str, words: &str) -> RowKey {
        let put = PutRecordInput {
            kind: MESSAGE,
            ..memory::record_input(origin, words)
        };
        self.v.owner_at(PUT_RECORD, &put, home())
    }

    pub fn window(&mut self, run: &SeatRun) -> Window {
        let run = run.clone();
        self.v.owner(verbs::WINDOW, &WindowAsked { run }, home())
    }

    pub fn admit_seat_agent(&mut self, label: &str) -> LetIn {
        let agent = self.v.let_in_agent(label, Some(home()));
        let powers = dispatch()
            .grant_asked
            .powers
            .into_iter()
            .filter(|v| *v != WORK)
            .chain([TRY, verbs::STEPS, verbs::WINDOW])
            .collect::<Vec<_>>();
        self.v.give(
            Holder::person(agent.person),
            None,
            &powers,
            GrantReach::At(home()),
        );
        self.v.never_ask_for_reversible_work();
        agent
    }

    fn landed(run: &mut SeatRun, ended: SeatEnded) -> SeatEnd {
        run.landed += 1;
        if let SeatEnd::Parked { left, .. } = &ended.end {
            run.left = Some(left.clone());
        }
        ended.end
    }

    pub fn try_by(&mut self, key: Option<KeyHandle>, run: &mut SeatRun) -> SeatEnd {
        let ended = self.v.done_by(key, TRY, run, home());
        Self::landed(run, ended)
    }

    pub fn try_held_as(&mut self, key: &KeyHandle, run: &SeatRun) -> CallAnswer {
        self.last_ended.lock().unwrap().take();
        self.v.call_as(key, TRY, run, home())
    }

    pub fn take_resumed(&mut self, run: &mut SeatRun) -> SeatEnd {
        let ended = self.last_ended.lock().unwrap().take().expect("resumed try");
        Self::landed(run, ended)
    }

    pub fn drive_by(&mut self, key: Option<KeyHandle>, run: &mut SeatRun) -> SeatEnd {
        for _ in 0..24 {
            let end = self.try_by(key, run);
            if !matches!(end, SeatEnd::Parked { after_ms: 0, .. }) {
                return end;
            }
        }
        panic!("the run neither ended nor waited after 24 tries")
    }

    pub fn drive(&mut self, run: &mut SeatRun) -> SeatEnd {
        self.drive_by(None, run)
    }

    pub fn step_rows(&mut self) -> Vec<StepRow> {
        let rows = self.v.rows_and_reopen().into_iter();
        let steps = rows.filter(|(key, _)| key.table == kinds::STEP);
        steps.map(|(_, row)| row.read_in_form().unwrap()).collect()
    }

    /// Direct lineage sources (`written_from`) kept beside `key` in `memory.lineage`.
    pub fn lineage_written_from(&mut self, key: &RowKey) -> BTreeSet<RowKey> {
        let lineage_key = RowKey::new(KIND_LINEAGE, bytes(key));
        let row = self
            .v
            .rows_and_reopen()
            .into_iter()
            .find_map(|(k, r)| (k == lineage_key).then_some(r))
            .expect("lineage row for key");
        postcard::take_from_bytes::<BTreeSet<RowKey>>(&row.body)
            .expect("lineage written_from prefix decodes")
            .0
    }
}

/// The agent's run that this message wakes.
pub fn woken_by(cause: &RowKey) -> SeatRun {
    let wake = WakeCarried {
        wake: id("wake"),
        cause: Cause {
            kind: MESSAGE,
            row: cause.clone(),
        },
        class: MessageClass::FollowUp,
        caused_by: id("agent"),
    };
    SeatRun {
        run: RunRef::OfAgent {
            agent: id("agent"),
            n: 1,
        },
        id: id("run"),
        agent: id("agent"),
        landed: 0,
        wakes: vec![wake],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
        facet_id: None,
        model_slot: None,
    }
}

/// The catalogue of [`HOUSE`], put through model-routing's own verbs and bound to our agents' role.
fn bind_the_house(v: &mut Vault, paid: PaidBy) {
    let provider = wire::provider("wire", Some("model.example.com"));
    wire::put(v, home(), routing::PROVIDER_PUT, &provider);
    let offers = HOUSE.map(|(wire_model, model)| {
        let mut row = wire::model(model, CallKind::Generate);
        row.descriptions[0] = model.into();
        row.abilities.push(ModelAbility::ToolCalling);
        wire::put(v, home(), routing::MODEL_PUT, &row);
        let mut offer = wire::offer(&format!("offer-{wire_model}"), "wire", &row, wire_model);
        offer.paid = paid;
        wire::put(v, home(), routing::OFFER_PUT, &offer);
        offer.name
    });
    wire::bind(v, home(), outside::MODEL_ROLE, offers.into());
    let _: RowsChanged = v.owner(routing::HERE_REPORT, &(), home());
}

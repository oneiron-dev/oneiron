//! A run of the loop in a rooted vault: the real packs it reads, a dispatcher that hands it its tries, and a model
//! that answers what the test says and keeps every request it was sent.
#![allow(dead_code)]

mod requests;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::host::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::{READ, WORK};
use core_pack_api::decls::grant::{Holder, Reach as GrantReach};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Indexed, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo,
    VerbDecl, Version,
};
use pack_agent_definitions::AgentDefinitionsBody;
use pack_agent_loop::forms::{
    Cause, MessageClass, RunRef, SeatEnd, SeatEnded, SeatRun, StepRow, WakeCarried, Window,
    WindowAsked, names as form,
};
use pack_agent_loop::{kinds, outside, verbs};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, Locality, Model, ModelHere, OfferRow, PaidBy, Part, Prices,
    Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal, names as slot,
};
use pack_model_routing::{port, verbs as routing};
use proofs_host::{Build, KeyHandle, LetIn, Steered, Steps, Vault, decode};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

pub fn id(text: &str) -> Id {
    Id::of(Purpose::new("loop.tests"), &[text.as_bytes()])
}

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

/// A pack of the tests: its declaration and what its verbs answer.
struct Stand<F>(Declaration, F);

impl<F> CompiledBody for Stand<F>
where
    F: Fn(&Name, &[u8], &dyn CoreCalls) -> Result<Answer, Refusal>,
{
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.1)(name, &decode::<ActInput>(input).args, core)
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn answers(output: Vec<u8>) -> Result<Answer, Refusal> {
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
    ];
    d.grant_asked.powers = outside::MODEL_CALL_POWERS
        .into_iter()
        .chain(onward)
        .collect();
    d
}

fn hand_on(_: &Name, run: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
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

const WIRE: Name = Name::new("wire");

/// Fills `model.slot` as an endpoint does that keeps no answer.
fn wire() -> Declaration {
    let effect = Name::new("wire.request_rows");
    let mut d = declared("wire", effect.clone());
    let (describe, serve) = (Name::new("wire.describe"), Name::new("wire.serve"));
    d.grant_asked.powers = [describe.clone(), serve.clone()].into();
    let (request, answer) = (slot::SLOT_REQUEST, slot::SLOT_ANSWER);
    let serve = VerbDecl::write(
        serve,
        request,
        answer,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    );
    let mut serve = serve.filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    let describe = VerbDecl::read(describe, slot::NOTHING, slot::SLOT_DESCRIBED);
    d.verbs = vec![describe.filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d
}

/// The model's reply, served whole.
pub fn replies(text: &str) -> SlotAnswer {
    let (text, signature) = (text.to_string(), None);
    let terminal = Terminal {
        finish: Finish::Stop,
        usage: None,
        model_answered: None,
        partial: None,
    };
    SlotAnswer::Served {
        parts: vec![Part::Text { text, signature }],
        terminal,
    }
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

struct Resolving(Declaration, AgentDefinitionsBody, BTreeMap<Id, Vec<u8>>);

impl CompiledBody for Resolving {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name != outside::AGENTDEF_RESOLVE {
            return self.1.call(name, cx, view, input, core);
        }
        // The published question of a run: the second case, with the child's id.
        let (case, child): (u8, Id) = decode(&decode::<ActInput>(input).args);
        assert_eq!(
            case, 1,
            "a run asks for its recorded context and for no other"
        );
        let none = bytes(&None::<()>);
        answers(
            self.2
                .get(&child)
                .map_or(none, |own| [&[1], &own[..]].concat()),
        )
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.1.hook(hook, cx, view, point)
    }
}

pub struct Loop {
    pub v: Vault,
    steps: Steps,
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

    pub fn build(build: Build, serve: Answers, paid: PaidBy, definitions: Definitions) -> Loop {
        let sent = Arc::<Mutex<Vec<SlotRequest>>>::default();
        let kept = sent.clone();
        let model = move |name: &Name, args: &[u8], _: &dyn CoreCalls| {
            if name.as_str() == "wire.describe" {
                let here = |offer: &(&str, &str)| ModelHere {
                    model: offer.0.into(),
                    ready: true,
                    kinds: vec![CallKind::Generate],
                };
                return answers(bytes(&SlotDescribed {
                    models: HOUSE.iter().map(here).collect(),
                    serve_keeps_no_answer: true,
                }));
            }
            let request: SlotRequest = decode(args);
            let reply = bytes(&serve(&request));
            kept.lock().unwrap().push(request);
            answers(reply)
        };
        let last_ended = Arc::<Mutex<Option<SeatEnded>>>::default();
        let recorded = last_ended.clone();
        let dispatch_body = move |name: &Name, run: &[u8], core: &dyn CoreCalls| {
            let ans = hand_on(name, run, core)?;
            if ans.waits_on.is_none() && !ans.output.is_empty() {
                *recorded.lock().unwrap() = Some(decode(&ans.output));
            }
            Ok(ans)
        };
        let steps = Steps::default();
        let seat = Steered::new(pack_agent_loop::body(), steps.clone());
        let mut build = build
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(wire(), Stand(wire(), model))
            .with_pack(dispatch(), Stand(dispatch(), dispatch_body))
            .with_pack(pack_agent_loop::declaration(), seat)
            .with_pack(
                pack_recall_ranking::declaration(),
                pack_recall_ranking::body(),
            )
            .with_pack(
                pack_context_board::declaration(),
                pack_context_board::body(),
            );
        let mut agentdef = pack_agent_definitions::declaration();
        let real = pack_agent_definitions::body();
        build = match definitions {
            Definitions::Absent => build,
            Definitions::Before => {
                let read = outside::AGENTDEF_RESOLVE;
                agentdef.verbs.retain(|verb| verb.name != read);
                let nothing = BTreeMap::new();
                build.with_pack(agentdef.clone(), Resolving(agentdef, real, nothing))
            }
            Definitions::Landed => build.with_pack(agentdef, real),
            Definitions::Resolving(contexts) => {
                build.with_pack(agentdef.clone(), Resolving(agentdef, real, contexts))
            }
        };
        let packs = build.compiled.clone();
        let mut v = Vault::open(build);
        for pack in &packs {
            v.install(pack);
        }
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
            text: words.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: origin.as_bytes().to_vec(),
            occurred: None,
        };
        self.v.owner_at(PUT_RECORD, &put, home())
    }

    pub fn window(&mut self, run: &SeatRun) -> Window {
        let run = run.clone();
        self.v.owner(verbs::WINDOW, &WindowAsked { run }, home())
    }

    pub fn try_once(&mut self, run: &mut SeatRun) -> SeatEnd {
        let ended: SeatEnded = self.v.owner(TRY, run, home());
        run.landed += 1;
        if let SeatEnd::Parked { left, .. } = &ended.end {
            run.left = Some(left.clone());
        }
        ended.end
    }

    /// Admits an agent at `home()` with the stand-in dispatcher's onward powers but `WORK`, and sets
    /// reversible work to never ask so effect-targeted Check-In rules isolate the moment verbs.
    pub fn admit_seat_agent(&mut self, label: &str) -> LetIn {
        let agent = self.v.let_in_agent(label, Some(home()));
        let powers: Vec<Name> = [
            TRY,
            READ,
            verbs::STEPS,
            verbs::WINDOW,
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
        ]
        .into_iter()
        .chain(outside::MODEL_CALL_POWERS)
        .collect();
        self.v.give(
            Holder::person(agent.person),
            None,
            &powers,
            GrantReach::At(home()),
        );
        self.v.never_ask_for_reversible_work();
        agent
    }

    pub fn try_as(&mut self, key: &KeyHandle, run: &mut SeatRun) -> SeatEnd {
        let ended: SeatEnded = self.v.done_by(Some(*key), TRY, run, home());
        run.landed += 1;
        if let SeatEnd::Parked { left, .. } = &ended.end {
            run.left = Some(left.clone());
        }
        ended.end
    }

    /// Hands one try as `key` and returns the raw Gate `CallAnswer` so tests can observe
    /// `CallAnswer::Held` while the Owner inspects and settles the resulting Check-In ask.
    pub fn try_held_as(&mut self, key: &KeyHandle, run: &mut SeatRun) -> CallAnswer {
        self.last_ended.lock().unwrap().take();
        let answer = self.v.call_as(key, TRY, run, home());
        if let CallAnswer::Done { output, .. } = &answer {
            let ended: SeatEnded = decode(output);
            run.landed += 1;
            if let SeatEnd::Parked { left, .. } = &ended.end {
                run.left = Some(left.clone());
            }
        }
        answer
    }

    pub fn drive_as(&mut self, key: &KeyHandle, run: &mut SeatRun) -> SeatEnd {
        for _ in 0..24 {
            let end = self.try_as(key, run);
            if !matches!(end, SeatEnd::Parked { after_ms: 0, .. }) {
                return end;
            }
        }
        panic!("the run neither ended nor waited after 24 tries")
    }

    /// Consumes the `SeatEnded` produced once Gate ticks have resumed a held try.
    pub fn take_resumed(&mut self, run: &mut SeatRun) -> SeatEnd {
        let ended = self
            .last_ended
            .lock()
            .unwrap()
            .take()
            .expect("resumed try produced SeatEnded");
        run.landed += 1;
        if let SeatEnd::Parked { left, .. } = &ended.end {
            run.left = Some(left.clone());
        }
        ended.end
    }

    /// The tries of a run as the dispatcher hands them, until one ends or waits; the run becomes what the next one
    /// would be handed.
    pub fn drive(&mut self, run: &mut SeatRun) -> SeatEnd {
        for _ in 0..24 {
            let end = self.try_once(run);
            if !matches!(end, SeatEnd::Parked { after_ms: 0, .. }) {
                return end;
            }
        }
        panic!("the run neither ended nor waited after 24 tries")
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
    }
}

/// The catalogue of [`HOUSE`], put through model-routing's own verbs and bound to our agents' role.
fn bind_the_house(v: &mut Vault, paid: PaidBy) {
    let mut put = |verb: Name, row: &dyn Fn() -> Vec<u8>| {
        let frame = ActInput {
            args: row(),
            ..ActInput::default()
        };
        proofs_host::done(v.owner_frame(verb.clone(), frame, home()), &verb);
    };
    let provider = Provider {
        name: "wire".into(),
        filler: WIRE,
        locality: Locality::ThirdParty,
        host: Some("model.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: [(CallKind::Generate, "openai.chat".into())].into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    put(routing::PROVIDER_PUT, &|| bytes(&provider));
    for (wire_model, model) in HOUSE {
        let kinds = vec![CallKind::Generate];
        let row = Model {
            id: model.into(),
            kinds: kinds.clone(),
            takes_images: false,
            takes_audio: false,
            context_tokens: 100_000,
            max_output_tokens: 1_000,
            prices: Prices::default(),
            descriptions: [model, "", "", ""].map(String::from),
            scores: Vec::new(),
            retires_at: None,
            abilities: vec![pack_model_routing::forms::ModelAbility::ToolCalling],
        };
        put(routing::MODEL_PUT, &|| bytes(&row));
        let offer = OfferRow {
            name: format!("offer-{wire_model}"),
            model: model.into(),
            provider: "wire".into(),
            wire_model: wire_model.into(),
            kinds,
            paid,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        put(routing::OFFER_PUT, &|| bytes(&offer));
    }
    let offers = HOUSE.map(|(wire_model, _)| format!("offer-{wire_model}"));
    let season = Season {
        name: "latest".into(),
        roles: [(outside::MODEL_ROLE.to_string(), offers.to_vec())].into(),
        replaced: None,
    };
    put(routing::SEASON_PUT, &|| bytes(&season));
    let _: RowsChanged = v.owner(routing::HERE_REPORT, &(), home());
}

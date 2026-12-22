//! The vault of these tests: the real `model-routing`, `context-board`, `recall-ranking`, `agent-definitions` and this
//! pack, and three stand-ins:
//! - [`Definitions`]: the REAL agent-definitions beside the one read it does not have yet, `agentdef.resolve`, at its
//!   published wire and under its published power. The read answers a recorded start from the exact versions it was
//!   made from, each read by the real body through the act's own view. It stands here until agent-definitions has it;
//! - `dispatch`: hands a try to the filler `loop` as a try of agent-dispatch's work does;
//! - `wire`: fills `model.slot` and keeps every request it is handed, whole: what the model was SENT.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{
    Batch, Draft, Expected, Indexed, KindDecl, Row, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo,
    VerbDecl, Version,
};
use pack_agent_definitions::forms::{Definition, DefinitionSeen, GetArgs, VersionRef};
use pack_agent_definitions::{AgentDefinitionsBody, verbs as saved};
use pack_agent_loop::body::window::LocalTool;
use pack_agent_loop::forms::names as form;
use pack_agent_loop::forms::{SeatEnd, SeatEnded, SeatRun, StepRow, ToolSpec};
use pack_agent_loop::{AgentLoop, outside};
use pack_model_routing::forms::names as slot_form;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Failure, FailureClass, Finish, Locality, Model, ModelHere, OfferRow,
    PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest,
    Terminal,
};
use pack_model_routing::port;
use proofs_host::{Build, Vault};
use published::{Edit, Entry, Patch, ResolveAsked, Resolved};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const TESTS: Purpose = Purpose::new("loop.tests");

pub fn id(text: &str) -> Id {
    Id::of(TESTS, &[text.as_bytes()])
}

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

pub fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Answer {
    Answer {
        output: bytes(value),
        batch,
        ..Answer::default()
    }
}

fn args_of<T: DeserializeOwned>(input: &[u8], word: Name) -> Result<T, Refusal> {
    let frame = postcard::from_bytes::<ActInput>(input);
    let args = frame.and_then(|frame| postcard::from_bytes(&frame.args));
    args.map_err(|_| Refusal::new(word, "the frame does not read"))
}

fn table(name: Name) -> KindDecl {
    KindDecl::new(name.clone(), name, Shape::Table)
}

fn write(name: Name, input: Name, output: Name, effect: Name) -> VerbDecl {
    let effects = [effect];
    VerbDecl::write(
        name,
        input,
        output,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &effects,
    )
}

// ---- agent-definitions and the read it does not have yet ----

/// The published wire of `agentdef.resolve`, written here from its text and never from this pack's own mirror of it;
/// the half that is landed (`Definition`, `VersionRef`) is agent-definitions' own.
pub mod published {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub enum ResolveAsked {
        Select {
            own: VersionRef,
            kind: String,
            template: Option<String>,
            one_shot: Option<Patch>,
        },
        Run {
            child: Id,
        },
        Inspect {
            version: VersionRef,
        },
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Entry {
        pub id: String,
        pub parent: Option<String>,
        pub key: String,
        pub labels: Vec<String>,
        pub text: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub enum Edit {
        Replace(String, String),
        Drop(String),
        Add(Entry),
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct Patch {
        pub base: Option<VersionRef>,
        pub pin: bool,
        pub edits: Vec<Edit>,
        pub models: Option<Vec<String>>,
        pub connectors: Option<Vec<String>>,
        pub verbs: Option<Vec<Name>>,
        pub places: Option<Vec<Place>>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Resolved {
        pub kind: String,
        pub chain: Vec<VersionRef>,
        pub fields: Definition,
        pub entries: Vec<Entry>,
        pub delta: Option<Patch>,
        pub from_child: Option<Id>,
    }
}

/// The text of a one-shot change: one block more, at the root.
pub fn added(text: &str) -> Edit {
    Edit::Add(Entry {
        id: "one-shot".into(),
        parent: None,
        key: "note".into(),
        labels: Vec::new(),
        text: Some(text.into()),
    })
}

/// Test-only: the dial, the template a NEW launch of a kind of context starts from.
const DIAL: Name = Name::new("agentdef.tests_dial");
/// Test-only: what a launch will do: choose now, by the dial and the newest version, and record the exact versions.
const START: Name = Name::new("agentdef.tests_start");
const DIALS: Name = Name::new("agentdef.tests_dials");
const STARTS: Name = Name::new("agentdef.tests_starts");

#[derive(Serialize, Deserialize)]
struct Dial {
    kind: String,
    template: Id,
}

#[derive(Serialize, Deserialize)]
struct Start {
    child: Id,
    kind: String,
    own: VersionRef,
    one_shot: Option<Patch>,
}

/// A recorded start.
#[derive(Serialize, Deserialize)]
struct Started {
    kind: String,
    chain: Vec<VersionRef>,
    delta: Option<Patch>,
}

/// Every question the read was asked, in order.
pub type Asked = Arc<Mutex<Vec<ResolveAsked>>>;

pub struct Definitions {
    declaration: Declaration,
    real: AgentDefinitionsBody,
    asked: Asked,
}

fn definitions() -> Declaration {
    let mut d = pack_agent_definitions::declaration();
    let asked = Name::new("agentdef.form.resolve_asked");
    let resolved = Name::new("agentdef.form.resolved");
    let mut resolve = VerbDecl::read(outside::AGENTDEF_RESOLVE, asked, resolved);
    resolve.power = pack_agent_definitions::powers::READ;
    let none = Name::new("agentdef.form.tests_none");
    let effect = pack_agent_definitions::EFFECT_ROWS;
    let dial = Name::new("agentdef.form.tests_dial");
    let start = Name::new("agentdef.form.tests_start");
    d.verbs.extend([
        resolve,
        write(DIAL, dial, none.clone(), effect.clone()),
        write(START, start, none, effect),
    ]);
    d.kinds.extend([table(DIALS), table(STARTS)]);
    d
}

impl Definitions {
    /// One version, by the real `agentdef.get` through this act's view; `None`: the newest.
    fn version(&self, at: &At<'_>, definition: Id, version: Option<u32>) -> Seen {
        let asked = GetArgs {
            definition,
            version,
        };
        let frame = ActInput {
            args: bytes(&asked),
            ..ActInput::default()
        };
        let seen = (self.real).call(&saved::GET, at.cx, at.view, &frame.encode(), at.core)?;
        Ok(postcard::from_bytes(&seen.output).expect("agentdef.get's own answer"))
    }

    fn resolve(&self, at: &At<'_>, child: Id) -> Result<Option<Resolved>, Refusal> {
        let Some(started) = at.view.get(&RowKey::by_id(STARTS, child)) else {
            return Ok(None);
        };
        let Started { kind, chain, delta } = started.read().expect("the stand-in's row");
        let mut fields = Definition::default();
        let (mut texts, mut entries) = (Vec::new(), Vec::new());
        for made in &chain {
            fields = (self.version(at, made.definition, Some(made.version))?).fields;
            texts.push(fields.instructions.clone());
            entries.push(Entry {
                id: "instructions".into(),
                parent: None,
                key: fields.name.clone(),
                labels: Vec::new(),
                text: Some(fields.instructions.clone()),
            });
        }
        if let Some(change) = &delta {
            texts.extend(change.edits.iter().filter_map(|edit| match edit {
                Edit::Add(entry) => entry.text.clone(),
                _ => None,
            }));
            let models = change.models.clone();
            fields.models = models.unwrap_or(fields.models);
            let connectors = change.connectors.clone();
            fields.connectors = connectors.unwrap_or(fields.connectors);
        }
        fields.instructions = texts.join("\n");
        Ok(Some(Resolved {
            kind,
            chain,
            fields,
            entries,
            delta,
            // An earlier child, as a start from one is recorded: the loop has no use of it.
            from_child: Some(id("the child it was started from")),
        }))
    }

    fn start(&self, at: &At<'_>, asked: Start) -> Result<Started, Refusal> {
        let base = asked.one_shot.as_ref().and_then(|change| change.base);
        let root = match base {
            Some(base) => base,
            None => {
                let dial = at.view.get(&RowKey::new(DIALS, asked.kind.as_bytes()));
                let template = dial.and_then(|row| row.read()).expect("a dial is set");
                self.version(at, template, None)?.made
            }
        };
        Ok(Started {
            kind: asked.kind,
            chain: vec![root, asked.own],
            delta: asked.one_shot,
        })
    }
}

type Seen = Result<DefinitionSeen, Refusal>;

struct At<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

fn put<T: Serialize>(at: &At<'_>, key: RowKey, value: &T) -> Batch {
    let before = at.view.get(&key).map(|row: Row| row.version());
    let expected = before.map_or(Expected::Absent, Expected::Version);
    let kind = key.table.clone();
    let draft = Draft::of(key.clone(), kind, at.cx.place, value);
    Batch::new().expect(key, expected).put(draft)
}

impl CompiledBody for Definitions {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let at = At { cx, view, core };
        let word = pack_agent_definitions::words::INPUT_UNREADABLE;
        if name == &outside::AGENTDEF_RESOLVE {
            let asked: ResolveAsked = args_of(input, word)?;
            self.asked.lock().expect("one thread").push(asked.clone());
            let ResolveAsked::Run { child } = asked else {
                panic!("a run asks for its recorded context and for no other: {asked:?}");
            };
            return Ok(answer(&self.resolve(&at, child)?, Batch::new()));
        }
        if name == &DIAL {
            let Dial { kind, template } = args_of(input, word)?;
            let key = RowKey::new(DIALS, kind.as_bytes());
            return Ok(answer(&(), put(&at, key, &template)));
        }
        if name == &START {
            let asked: Start = args_of(input, word)?;
            let key = RowKey::by_id(STARTS, asked.child);
            return Ok(answer(&(), put(&at, key, &self.start(&at, asked)?)));
        }
        self.real.call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.real.hook(hook, cx, view, point)
    }
}

pub fn dial(vault: &mut Vault, kind: &str, template: Id) {
    let kind = kind.to_owned();
    vault.owner::<_, ()>(DIAL, &Dial { kind, template }, home());
}

/// A launch of `child` from its anchor `own`, as the dial and the newest versions stand now.
pub fn start(vault: &mut Vault, child: Id, kind: &str, own: VersionRef, one_shot: Option<Patch>) {
    let kind = kind.to_owned();
    let asked = Start {
        child,
        kind,
        own,
        one_shot,
    };
    vault.owner::<_, ()>(START, &asked, home());
}

// ---- the dispatcher ----

const TRY: Name = Name::new("dispatch.try");
const MESSAGE: Name = Name::new("dispatch.tests_message");

fn dispatch() -> Declaration {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        indexed: Indexed {
            words: true,
            vector: false,
            graph: false,
        },
        ..KindDecl::new(MESSAGE, TABLE_RECORD, Shape::Record)
    }];
    let operation = |name, input, output| PortOperation::new(name, Reach::Inside, input, output);
    let seat = PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
        .with(operation(
            outside::DISPATCH_SEAT_DESCRIBE,
            form::SEAT_NOTHING,
            form::SEAT_DESCRIBED,
        ))
        .with(operation(
            outside::DISPATCH_SEAT_RUN,
            form::SEAT_RUN,
            form::SEAT_ENDED,
        ))
        .with(operation(
            outside::DISPATCH_SEAT_NOTE,
            form::SEAT_NOTE,
            form::SEAT_NOTED,
        ));
    d.ports_offered = vec![seat];
    let effect = Name::new("dispatch.try_handed");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let mut try_verb = write(TRY, form::SEAT_RUN, form::SEAT_ENDED, effect)
        .calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    try_verb.answer_not_kept = true;
    d.verbs = vec![try_verb];
    d.words.error_words = vec![Name::new("dispatch.unreadable")];
    // Every holder on the way narrows the seat's onward calls: agent-dispatch holds these for its seats.
    let onward = [
        READ,
        outside::MODEL_HEAL_REPORT,
        outside::RECALL_ASK,
        outside::AGENTDEF_GET,
        outside::BOARD_FRAME_PEEK,
    ];
    d.grant_asked.powers = outside::MODEL_CALL_POWERS
        .into_iter()
        .chain(onward)
        .collect();
    d
}

struct Dispatch(Declaration);

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let run: SeatRun = args_of(input, Name::new("dispatch.unreadable"))?;
        let port = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
        let filled = port.filled_by(pack_agent_loop::PACK);
        match core.call_port(&filled, &bytes(&run), None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Ok(Answer {
                output: other.answered()?,
                ..Answer::default()
            }),
        }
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

/// The tries of one run as the dispatcher hands them, until one ends or waits: its last end, and the run as its next
/// try would be handed.
pub fn drive(vault: &mut Vault, mut run: SeatRun) -> (SeatEnd, SeatRun) {
    for _ in 0..8 {
        let end = one_try(vault, &mut run);
        if !matches!(end, SeatEnd::Parked { after_ms: 0, .. }) {
            return (end, run);
        }
    }
    panic!("the run neither ended nor waited after eight tries");
}

/// One try; `run` becomes what the next one is handed.
pub fn one_try(vault: &mut Vault, run: &mut SeatRun) -> SeatEnd {
    let ended: SeatEnded = vault.owner(TRY, run, home());
    run.landed += 1;
    if let SeatEnd::Parked { left, .. } = &ended.end {
        run.left = Some(left.clone());
    }
    ended.end
}

// ---- the model ----

const WIRE: Name = Name::new("wire");
const SENT: Name = Name::new("wire.sent");
const SERVE: Name = Name::new("wire.serve");
const DESCRIBE: Name = Name::new("wire.describe");

pub type Script = fn(&SlotRequest) -> SlotAnswer;

/// A reply whose program is no step of its own: the run keeps the step and asks for the next one.
pub fn goes_on(_: &SlotRequest) -> SlotAnswer {
    replies("<exec>\n<exec>\nconsole.log(1);\n</exec>\n</exec>")
}

/// A reply with a program, which ends these runs.
pub fn ends(_: &SlotRequest) -> SlotAnswer {
    replies("const answer = 4271;")
}

fn replies(text: &str) -> SlotAnswer {
    let text = Part::Text {
        text: text.to_owned(),
        signature: None,
    };
    let terminal = Terminal {
        finish: Finish::Stop,
        usage: None,
        model_answered: None,
        partial: None,
    };
    SlotAnswer::Served {
        parts: vec![text],
        terminal,
    }
}

/// Every offer fails as a provider's outage does, and the walk hands on to the next.
pub fn all_down(_: &SlotRequest) -> SlotAnswer {
    SlotAnswer::Failed(Failure {
        class: FailureClass::ServerError,
        retry_after_secs: None,
        resets_at: Vec::new(),
        spent: None,
        detail: "stand-in".into(),
    })
}

fn wire() -> Declaration {
    let mut d = Declaration::new(WIRE, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![table(SENT)];
    let effect = Name::new("wire.request_rows");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let (asked, served) = (slot_form::SLOT_REQUEST, slot_form::SLOT_ANSWER);
    let mut serve = write(SERVE, asked, served, effect).filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    let describe = VerbDecl::read(DESCRIBE, slot_form::NOTHING, slot_form::SLOT_DESCRIBED);
    d.verbs = vec![describe.filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

struct Wire(Declaration, Script);

impl CompiledBody for Wire {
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
        if name == &DESCRIBE {
            let here = |offer: &(&str, &str)| ModelHere {
                model: offer.0.to_owned(),
                ready: true,
                kinds: vec![CallKind::Generate],
            };
            let described = SlotDescribed {
                models: HOUSE.iter().map(here).collect(),
                serve_keeps_no_answer: true,
            };
            return Ok(answer(&described, Batch::new()));
        }
        let request: SlotRequest = args_of(input, Name::new("wire.unreadable"))?;
        let count = view.scan(&SENT, &[]).len() as u64;
        let key = RowKey::new(SENT, count.to_be_bytes());
        let at = At { cx, view, core };
        Ok(answer(&(self.1)(&request), put(&at, key, &request)))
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

/// Every request the model's filler was handed, whole and in order; the vault is opened again.
pub fn sent(vault: &mut Vault) -> Vec<SlotRequest> {
    let requests = vault.rows_of(&SENT);
    vault.reopen();
    requests
}

/// The stored rows of `loop.step`; the vault is opened again.
pub fn step_rows(vault: &mut Vault) -> Vec<StepRow> {
    let rows = vault.stored_rows().into_iter();
    let steps = rows.filter(|(key, _)| key.table == pack_agent_loop::kinds::STEP);
    let steps = steps
        .map(|(_, row)| row.read_in_form().expect("a step's row"))
        .collect();
    vault.reopen();
    steps
}

// ---- the vault ----

/// The offers the role is bound to, in the HOUSE's order, each by its name at the provider and its model.
pub const HOUSE: [(&str, &str); 4] = [
    ("wire-a", "family/a"),
    ("wire-b", "family/b"),
    ("wire-b-spare", "family/b"),
    ("wire-c", "family/c"),
];

fn spec(name: &str) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: format!("what {name} does"),
        input_schema: format!("{{\"title\":\"{name}\",\"type\":\"object\"}}"),
    }
}

/// The tools a host installed on this machine: two connectors, three tools.
pub fn installed() -> Vec<LocalTool> {
    let tool = |(connector, name): (&str, &str)| LocalTool {
        connector: connector.into(),
        spec: spec(name),
    };
    let tools = [
        ("ledger", "balance"),
        ("clock", "now"),
        ("ledger", "search"),
    ];
    tools.into_iter().map(tool).collect()
}

/// A rooted vault with every pack above, this one beside the tools of [`installed`].
pub fn vault(script: Script) -> (Vault, Asked) {
    let asked = Asked::default();
    let body = Definitions {
        declaration: definitions(),
        real: pack_agent_definitions::body(),
        asked: asked.clone(),
    };
    let build = Build::default().with_pack(definitions(), body);
    let with_tools = pack_agent_loop::body().with_local_tools(|_: &Place| installed());
    (open(build, definitions(), with_tools, script), asked)
}

/// The vault as it was before agent-definitions had the new read, and before a host had tools to install.
pub fn vault_before_the_read(script: Script) -> Vault {
    let declaration = pack_agent_definitions::declaration();
    let build = Build::default().with_pack(declaration.clone(), pack_agent_definitions::body());
    open(build, declaration, pack_agent_loop::body(), script)
}

fn open(build: Build, definitions: Declaration, this: AgentLoop, script: Script) -> Vault {
    let build = build
        .with_pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
        )
        .with_pack(wire(), Wire(wire(), script))
        .with_pack(dispatch(), Dispatch(dispatch()))
        .with_pack(pack_agent_loop::declaration(), this)
        .with_pack(
            pack_recall_ranking::declaration(),
            pack_recall_ranking::body(),
        )
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        );
    let mut vault = Vault::open(build);
    for declaration in [
        pack_model_routing::declaration(),
        wire(),
        dispatch(),
        pack_agent_loop::declaration(),
        pack_recall_ranking::declaration(),
        pack_context_board::declaration(),
        definitions,
    ] {
        vault.install(&declaration);
    }
    bind_the_house(&mut vault);
    vault
}

/// Puts the catalogue of [`HOUSE`] through model-routing's own verbs.
fn bind_the_house(vault: &mut Vault) {
    let provider = Provider {
        name: "wire".into(),
        filler: WIRE,
        locality: Locality::ThirdParty,
        host: Some("model.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, home());
    for (wire_model, model) in HOUSE {
        let row = Model {
            id: model.into(),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 100_000,
            max_output_tokens: 1_000,
            prices: Prices::default(),
            descriptions: [model.into(), String::new(), String::new(), String::new()],
            scores: Vec::new(),
            retires_at: None,
            abilities: vec![pack_model_routing::forms::ModelAbility::ToolCalling],
        };
        let offer = OfferRow {
            name: format!("offer-{wire_model}"),
            model: model.into(),
            provider: "wire".into(),
            wire_model: wire_model.into(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Free,
            outside_agent: false,
        };
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &row, home());
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, home());
    }
    let offers = HOUSE.map(|(wire_model, _)| format!("offer-{wire_model}"));
    let season = Season {
        name: "latest".into(),
        roles: BTreeMap::from([(outside::MODEL_ROLE.into(), offers.to_vec())]),
        replaced: None,
    };
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::SEASON_PUT, &season, home());
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
}

/// A message the Owner puts at home: a child's explicit input, or what the vault holds beside it. Its id is made from
/// `origin`, never from its words.
pub fn message(vault: &mut Vault, origin: &str, words: &str) -> RowKey {
    let input = PutRecordInput {
        kind: MESSAGE,
        text: words.to_owned(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    let frame = ActInput {
        place: Some(home()),
        args: bytes(&input),
        ..ActInput::default()
    };
    let put = vault.owner_frame(PUT_RECORD, frame, home());
    proofs_host::decode(&proofs_host::done(put, &PUT_RECORD).0)
}

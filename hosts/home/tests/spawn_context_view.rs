//! A start may change blocks of the view its child is given, field by field, and one read says what the child was shown
//! and who said each field of it (row `spawn-with-one-context-block-changed`).
//!
//! One agent works in one Project of a real, rooted vault: the real Gate, the real packs of the home, and children that
//! the real `dispatch.spawn` opens and the real `dispatch.step` drives. Two things stand in. The filler of `model.slot`
//! keeps each request it is handed and answers a text of its own, so no model and no network is reached. And the seat
//! of a run is the loop with its order changed ([`Seat`]). By itself the loop writes a step down before it sends one,
//! and the Gate takes no row from the seat of a run that a start opened (`gate.carry_answer_not_kept`), so it asks no
//! model for such a run yet (`docs/ops/fork-templates.md`). Here a run's first try sends the window that the loop
//! builds, and no step is kept. What its program would call from then on, the test hands to the run, which calls it as
//! its agent.

mod seat_window_support;

use core_gate::core_body::part_a::setting;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Reach, pack_holder, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Slot, Value as Said};
use core_pack_api::definition::{
    Basis, BlockId, ContextPatch, Cut, Field, Layer, Origin, SaidAt, Size,
};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Location, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InnerCall, MadeOn, Pin, PowerRequirement, PowerSelect,
};
use host_node::forms::Forms;
use pack_agent_definitions::definition_forms::{ResolveAnswer, ResolveInput, SaveInput};
use pack_agent_definitions::forms::{
    AdmitArgs, Bound, Definition, DefinitionListed, ForkArgs as CopyArgs, ListArgs, MadeFromArgs,
    MadeSeen, SaveArgs, Saved, SwitchArgs, VersionRef,
};
use pack_agent_definitions::verbs as agentdef;
use pack_agent_dispatch::fork_forms::{ForkArgs, SpawnInput};
use pack_agent_dispatch::forms::{SpawnArgs, Spawned};
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_dispatch::{child_id, kinds as dispatched};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepInput, LocalStepPlan};
use pack_agent_loop::body::{body_with_local_steps, window};
use pack_agent_loop::forms::{SeatEnd, SeatEnded, SeatRun};
use pack_agent_loop::{AgentLoop, outside};
use pack_context_board::forms::{
    BlockSeen, BuildArgs, BuildCall, Derivation, Explain, FrameAnswer, FrameReadCall, FrameRef,
    LayoutCall, LayoutEdits, LayoutStaged, Part, Select, ViewAsked, ViewEdits, Window,
};
use pack_context_board::{keys, verbs as board};
use pack_model_routing::forms::Role;
use pack_model_routing::verbs as routing;
use pack_tasks::forms::{Brief, CreateArgs, Created};
use pack_tasks::verbs as tasks;
use proofs_host::{Build, Vault, decode};
use seat_window_support::{
    CapturedSlotRequest, ScriptedSlot, ScriptedSlotBody, linked, scripted_catalogue,
    scripted_slot_declaration, test_id,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const NEED: Name = Name::new("home.a_look_at_the_orchard");
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// The Gate's table of the work that is queued, or was.
const WORK: Name = Name::new("run.work");

/// The tasks of the Project beside the one that every run is asked about.
const TASKS: usize = 5;

/// What every run is asked: one row for all of them.
const SAID: &str = "Say what stands open here.";

/// The words of the block that the starts change, as the parent has them, and as two starts have them.
const OLDEST: &str = "Weigh the oldest task first.";
const NEWEST: &str = "Weigh the newest task first.";
const URGENT: &str = "Weigh the urgent task first.";

/// The copy of its own definition that the parent saves.
const COPY: &str = "newest first";

/// The kind of every start here but one.
const SOLO: &str = "solo";

// ---------------------------------------------------------------------------------------------
// The seats
// ---------------------------------------------------------------------------------------------

/// The calls a run was handed, one for each of its tries but the first.
#[derive(Clone, Default)]
struct Handed(Arc<Mutex<BTreeMap<Id, VecDeque<LocalStepPlan>>>>);

impl Handed {
    fn hand(&self, run: Id, steps: Vec<LocalStepPlan>) {
        self.0.lock().unwrap().entry(run).or_default().extend(steps);
    }

    /// How many of them `run` has not made.
    fn left(&self, run: &Id) -> usize {
        self.0.lock().unwrap().get(run).map_or(0, VecDeque::len)
    }

    /// The next call of `run`. With none left it waits: the parent for an hour, and a child of its for a day, so that
    /// what the parent does wakes no child.
    fn next(&self, run: &SeatRun) -> LocalStepPlan {
        let mut handed = self.0.lock().unwrap();
        let next = handed.get_mut(&run.id).and_then(VecDeque::pop_front);
        let start = run.child.as_ref();
        let by_a_run = start.is_some_and(|start| start.parent.is_some());
        next.unwrap_or_else(|| LocalStepPlan {
            call: None,
            narrowing_place: None,
            end: parked(if by_a_run { DAY } else { HOUR }),
        })
    }
}

fn parked(after_ms: u64) -> SeatEnd {
    let left = b"it has asked".to_vec();
    SeatEnd::Parked { after_ms, left }
}

/// The home's own loop. A run's first try sends the window that the loop builds, in the loop's own call of the model.
/// Each later one makes the next call the run was handed.
struct Seat(AgentLoop);

impl CompiledBody for Seat {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let runs = *verb == pack_agent_loop::verbs::SEAT_RUN;
        let run = runs.then(|| decode::<SeatRun>(&decode::<ActInput>(input).args));
        let Some(first) = run.filter(|run| run.left.is_none()) else {
            return self.0.call(verb, cx, view, input, core);
        };
        let built = window::build(cx, view, core, None, &first, &[], Some(cx.at));
        let built = built.map_err(|word| Refusal::new(word, "the loop builds no window"))?;
        let asked = ActInput {
            args: bytes(&built.call),
            ..ActInput::default()
        };
        match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &asked.encode()) {
            InnerCall::Done(_) => {}
            InnerCall::Refused(refusal) => return Err(refusal),
            other => panic!("the model is not asked: {other:?}"),
        }
        let ended = SeatEnded {
            end: parked(0),
            undone: Vec::new(),
            streams: Vec::new(),
        };
        Ok(Answer {
            output: bytes(&ended),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

/// What a pack was asked in which run, and what it answered.
struct Heard {
    verb: Name,
    run: Option<Id>,
    answered: Result<Vec<u8>, Refusal>,
}

type Hearing = Arc<Mutex<Vec<Heard>>>;

/// A pack of the home, heard. A call that a run makes as its agent is answered to no seat, so its answer is read here.
/// All else that the Gate asks of a body the pack answers itself, the power that an act needs too: where a body does
/// not say, the Gate asks for the act's own power, which no agent here is given.
struct Overheard<B>(B, Hearing);

impl<B: CompiledBody> CompiledBody for Overheard<B> {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let answer = self.0.call(verb, cx, view, input, core);
        let answered = answer.as_ref().map(|answer| answer.output.clone());
        self.1.lock().unwrap().push(Heard {
            verb: verb.clone(),
            run: core.agent_run().map(|run| run.id),
            answered: answered.map_err(Refusal::clone),
        });
        answer
    }

    fn select_power(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn PowerSelect,
    ) -> Result<PowerRequirement, Refusal> {
        self.0.select_power(verb, cx, view, input, pick)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.0.reads_input(verb, input)
    }

    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        self.0.made_on(verb, args)
    }

    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        self.0.words_of(view, kept)
    }
}

// ---------------------------------------------------------------------------------------------
// The orchard
// ---------------------------------------------------------------------------------------------

/// An agent at work in a Project: the run that starts the others, once its own request was sent.
struct Orchard {
    vault: Vault,
    slot: ScriptedSlot,
    handed: Handed,
    heard: Hearing,
    place: Place,
    prompt: RowKey,
    /// The definition the parent runs from, and the resident made of it.
    clerk: VersionRef,
    agent: Id,
    parent: Id,
    /// The parent's own request: what it was shown at the split.
    sent: Vec<(Role, String)>,
}

/// A run the parent started, by which call, and the one request it sent.
struct Child {
    id: Id,
    start: LocalStepPlan,
    sent: Vec<(Role, String)>,
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// A request as the model reads it: who says what, in order.
fn read(sent: &CapturedSlotRequest) -> Vec<(Role, String)> {
    let messages = sent.messages.iter();
    messages
        .map(|message| (message.role, message.text_joined()))
        .collect()
}

fn change(context: Value) -> ContextPatch {
    serde_json::from_value(context).expect("a change of a view")
}

/// The change that says these fields of one block.
fn saying(block: &str, fields: Value) -> Value {
    json!({"said": {block: fields}})
}

fn line(number: usize) -> String {
    format!("orchard-{number:02}")
}

/// The tasks of the orchard a request shows, in its order.
fn listed(sent: &[(Role, String)]) -> Vec<String> {
    let lines = sent
        .iter()
        .flat_map(|(_, text)| text.split("line=\"").skip(1));
    let named = lines.filter_map(|rest| rest.split('"').next());
    let named = named.filter(|line| line.starts_with("orchard-"));
    named.map(str::to_owned).collect()
}

/// The view the Owner gives the parent: words that stay before the talk, the words that starts change, words for a
/// first turn alone, the tasks in a room of their own, and one line that counts them.
fn view() -> Value {
    let put = |id: &str, kind: &str, after: Option<&str>, fields: Value| {
        let block = json!({"id": id, "kind": kind, "zone": "", "fields": fields});
        json!({"Put": {"after": after, "block": block}})
    };
    let manner = json!([{"Text": "Answer in one short line."}, {"Placement": "Prefix"}]);
    let in_the_first = json!({"Turn": {"from": 1, "until": 2, "part": null}});
    let first = json!([{"Text": "This is your first look."}, {"When": in_the_first}]);
    let open = json!([{"Read": "tasks.list"}, {"Size": {"Tokens": 1000}}]);
    let counted = json!([{"Read": "tasks.list"}, {"Folded": true}]);
    json!([
        put("manner", "text", None, manner),
        put("aim", "text", Some("section"), json!([{"Text": OLDEST}])),
        put("first", "text", Some("aim"), first),
        put("open", "query", Some("first"), open),
        put("counted", "query", Some("open"), counted),
    ])
}

/// A board that is kept, of the step `name` of `run`.
fn a_board(run: Id, name: &str, turn: Option<RowKey>) -> BuildArgs {
    BuildArgs {
        run,
        step: test_id(name),
        turn,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: None,
    }
}

/// The two calls that make `edits` part of the view their caller is shown: the edits, and a build of the next turn.
fn shown(edits: Value, run: Id, name: &str) -> (LayoutCall, BuildCall) {
    let view = ViewEdits {
        select: Select::Turn,
        edits: serde_json::from_value(edits).expect("edits of a view"),
    };
    let edits = LayoutCall {
        plain: LayoutEdits { edits: Vec::new() },
        view: Some(view),
    };
    (edits, a_board(run, name, None).into())
}

/// The definition the parent runs from: what a run at the model needs, and what this one calls.
fn clerk() -> Definition {
    let asks = [
        powers::READ,
        tasks::LIST,
        outside::MODEL_OFFERS,
        outside::MODEL_HEAL_REPORT,
        board::FRAME_PEEK,
        agentdef::GET,
        agentdef::SEAT_OF,
    ];
    let calls = [
        SPAWN,
        agentdef::FORK,
        agentdef::SAVE,
        board::LAYOUT_SET,
        board::FRAME_BUILD,
        board::FRAME_READ,
    ];
    let verbs = asks.into_iter().chain(outside::MODEL_CALL_POWERS);
    Definition {
        name: "clerk".into(),
        description: "weighs what stands open".into(),
        instructions: "Answer only from the tasks you are shown.".into(),
        seat: Some(pack_agent_loop::PACK),
        bound: Bound {
            verbs: verbs.chain(calls).collect(),
            ..Bound::default()
        },
        ..Definition::default()
    }
}

fn launch(kind: &str, prompt: &RowKey, key: &str, template: Option<&str>) -> ForkArgs {
    ForkArgs {
        kind: kind.into(),
        template: template.map(str::to_owned),
        one_shot: None,
        need: NEED,
        prompt: prompt.clone(),
        narrowing: None,
        id: Some(test_id(key)),
    }
}

/// The packs of the home that a run at the model needs, and the stand-in at the end of the way.
fn opened(slot: &ScriptedSlot, handed: &Handed, heard: &Hearing) -> Vault {
    let steps = handed.clone();
    let steps = body_with_local_steps(move |step: &LocalStepInput| steps.next(&step.run));
    let definitions = Overheard(pack_agent_definitions::body(), heard.clone());
    let boards = Overheard(pack_context_board::body(), heard.clone());
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
        )
        .with_pack(pack_agent_definitions::declaration(), definitions)
        .with_pack(pack_context_board::declaration(), boards)
        .with_pack(pack_agent_loop::declaration(), Seat(steps))
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(
            scripted_slot_declaration(),
            ScriptedSlotBody::new(slot.clone()),
        );
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    vault
}

impl Orchard {
    fn open() -> Orchard {
        let (slot, handed) = (ScriptedSlot::new(), Handed::default());
        let heard = Hearing::default();
        let mut vault = opened(&slot, &handed, &heard);
        // The machine reports what it serves here every 15 minutes as the pack ships it (good defaults B12); each count
        // of the work queued below holds the day it was written for.
        let daily = Trigger::Every {
            period_ms: DAY,
            first: None,
        }
        .to_value();
        vault.put_setting(pack_model_routing::keys::HERE_EVERY, daily);
        let place = vault.start_project("orchard", test_id("the orchard's world"));
        let (provider, model, offer, season) = scripted_catalogue();
        let catalogue = [
            (routing::PROVIDER_PUT, bytes(&provider)),
            (routing::MODEL_PUT, bytes(&model)),
            (routing::OFFER_PUT, bytes(&offer)),
            (routing::SEASON_PUT, bytes(&season)),
            (routing::HERE_REPORT, Vec::new()),
        ];
        for (verb, args) in catalogue {
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            let answer = vault.owner_frame(verb.clone(), frame, place);
            vault.done_or_confirmed(answer, &verb);
        }
        // The board reads for the agent, and who stands between them may read no more than the Owner lets them.
        for pack in [pack_agent_dispatch::PACK, pack_agent_loop::PACK] {
            let read = [tasks::LIST, outside::MODEL_OFFERS];
            let reach = Reach::At(Place::whole_world(place.world));
            vault.give(pack_holder(&pack), None, &read, reach);
        }
        for number in 1..=TASKS {
            let task = CreateArgs::line(&line(number));
            let _: Created = vault.owner(tasks::CREATE, &task, place);
        }
        let brief = Brief {
            objective: SAID.into(),
            ..Brief::default()
        };
        let asked = CreateArgs {
            brief,
            ..CreateArgs::line("weigh the orchard")
        };
        let asked: Created = vault.owner(tasks::CREATE, &asked, place);
        let prompt = RowKey::by_id(TABLE_ENTITY, asked.task);

        let save = SaveArgs {
            definition: None,
            after: None,
            fields: clerk(),
        };
        let saved: Saved = vault.owner(agentdef::SAVE, &save, place);
        let (definition, version) = (saved.made.definition, saved.made.version);
        let admit = AdmitArgs {
            definition,
            version,
        };
        let admitted = vault.owner_answer(agentdef::ADMIT, &admit, place);
        vault.done_or_confirmed(admitted, &agentdef::ADMIT);
        let made = MadeFromArgs { definition };
        let made: Vec<MadeSeen> = vault.owner(agentdef::MADE_FROM, &made, place);
        let [resident] = &made[..] else {
            panic!("one resident: {made:?}")
        };
        let agent = resident.made;
        vault.name_agent(PersonId(agent));

        let mut orchard = Orchard {
            vault,
            slot,
            handed,
            heard,
            place,
            prompt,
            clerk: saved.made,
            agent,
            parent: agent,
            sent: Vec::new(),
        };
        orchard.owner_is_shown(view(), "the view he gives");
        orchard.start_the_parent();
        orchard
    }

    /// The Owner starts the parent, which sends its request. From then on it makes the calls it is handed.
    fn start_the_parent(&mut self) {
        let clerk = (self.clerk.definition, Some(self.clerk.version));
        let start = SpawnInput::Fork {
            anchor: Some(clerk),
            args: launch(SOLO, &self.prompt, "the parent", None),
        };
        let started: Spawned = self.vault.owner(SPAWN, &start, self.place);
        self.parent = started.child;
        let sent = self.does(self.parent, vec![self.keeps_its_board(self.parent)]);
        self.sent = the_one(&sent, "the parent");
        self.rode(self.parent, &self.sent);
    }

    /// The Owner makes `edits` of his own view here, and is shown it.
    fn owner_is_shown(&mut self, edits: Value, name: &str) {
        let (edits, build) = shown(edits, test_id("the owner's looks"), name);
        let _: LayoutStaged = self.vault.owner(board::LAYOUT_SET, &edits, self.place);
        let _: FrameAnswer = self.vault.owner(board::FRAME_BUILD, &build, self.place);
    }

    /// The Owner's call of a Setting or a switch of this Project.
    fn sets(&mut self, verb: Name, args: &impl Serialize) {
        let answer = self.vault.owner_answer(verb.clone(), args, self.place);
        self.vault.done_or_confirmed(answer, &verb);
    }

    fn step(&self, verb: Name, args: &impl Serialize) -> LocalStepPlan {
        let call = CarriedCall {
            verb,
            args: bytes(args),
            place: None,
        };
        LocalStepPlan {
            call: Some(call),
            narrowing_place: Some(self.place),
            end: parked(0),
        }
    }

    /// `run` makes these calls, one a try, and every run it starts meanwhile makes its own; the requests they sent.
    fn does(&mut self, run: Id, steps: Vec<LocalStepPlan>) -> Vec<CapturedSlotRequest> {
        let before = self.slot.call_count();
        self.handed.hand(run, steps);
        let it_waits = if run == self.parent { HOUR } else { DAY };
        self.vault.machine.later(it_waits);
        self.vault.tick_reports(60);
        assert_eq!(self.handed.left(&run), 0, "it made every call");
        self.slot.captured().split_off(before)
    }

    /// The call by which `run` keeps the board that its request showed: of the same turn, and of the room of the same
    /// model. The loop's own look at it keeps nothing.
    fn keeps_its_board(&self, run: Id) -> LocalStepPlan {
        let (_, model, offer, _) = scripted_catalogue();
        let window = Window {
            tokens: model.context_tokens,
            offer: offer.name,
        };
        let build = BuildCall {
            plain: a_board(run, "its request", Some(self.prompt.clone())),
            view: Some(ViewAsked {
                window: Some(window),
                ..ViewAsked::default()
            }),
        };
        self.step(board::FRAME_BUILD, &build)
    }

    /// What the board answered `run` last, asked `verb`.
    fn answered(&self, run: Id, verb: Name) -> FrameAnswer {
        let heard = self.heard.lock().unwrap();
        let mut of_the_run = heard.iter().filter(|heard| heard.run == Some(run));
        let last = of_the_run.rfind(|heard| heard.verb == verb);
        let last = last.unwrap_or_else(|| panic!("{verb} is not asked"));
        let answered = last.answered.as_ref();
        decode(answered.unwrap_or_else(|refusal| panic!("{verb}: {refusal:?}")))
    }

    /// The board that `run` kept is the one its request carried, before the talk and after it.
    fn rode(&self, run: Id, sent: &[(Role, String)]) {
        let kept = self.answered(run, board::FRAME_BUILD);
        let before = kept.view.expect("asked of a view").prefix_text;
        for text in [before, kept.plain.state_text] {
            assert!(!text.is_empty() && sent.iter().any(|(_, said)| *said == text));
        }
    }

    /// The parent copies its own definition as [`COPY`] and saves `context` with the copy; the version that has it.
    fn keeps_a_copy(&mut self, context: Value) -> VersionRef {
        let copy = CopyArgs {
            from: self.clerk.definition,
            version: Some(self.clerk.version),
            name: COPY.into(),
        };
        self.does(self.parent, vec![self.step(agentdef::FORK, &copy)]);
        self.keeps(context)
    }

    /// The parent saves `context` with its copy, in place of what that kept; the version that has it.
    fn keeps(&mut self, context: Value) -> VersionRef {
        let VersionRef {
            definition,
            version,
        } = self.copy();
        let save = SaveInput::Context {
            definition,
            after: Some(version),
            context: change(context),
        };
        self.does(self.parent, vec![self.step(agentdef::SAVE, &save)]);
        let kept = self.copy();
        assert_eq!(kept.version, version + 1, "it is saved");
        kept
    }

    /// The newest version of the copy, which is on: anybody's start may pick it.
    fn copy(&mut self) -> VersionRef {
        let all = ListArgs::default();
        let listed: Vec<DefinitionListed> = self.vault.owner(agentdef::LIST, &all, self.place);
        let copy = listed.iter().find(|listed| listed.name == COPY);
        let copy = copy.unwrap_or_else(|| panic!("no copy: {listed:?}"));
        assert!(copy.on, "{copy:?}");
        copy.newest
    }

    /// The copy as it was saved, with the change of the view that it keeps.
    fn saved(&mut self, version: VersionRef) -> ResolveAnswer {
        let asked = ResolveInput::Inspect { version };
        self.vault.owner(agentdef::RESOLVE, &asked, self.place)
    }

    /// The parent starts a child under the repeat key `key`, with the definition called `template` and with `context`
    /// in the call, where they are given. The child keeps the board its request shows.
    fn starts(&mut self, key: &str, template: Option<&str>, context: Option<Value>) -> Child {
        let child = child_id(&self.agent, &test_id(key));
        self.handed.hand(child, vec![self.keeps_its_board(child)]);
        let child = self.starts_a(SOLO, key, template, context);
        self.rode(child.id, &child.sent);
        child
    }

    /// The parent starts a child of the kind `kind` so, which keeps nothing.
    fn starts_a(
        &mut self,
        kind: &str,
        key: &str,
        template: Option<&str>,
        context: Option<Value>,
    ) -> Child {
        let args = launch(kind, &self.prompt, key, template);
        let start = match context {
            None => SpawnInput::Fork { anchor: None, args },
            Some(context) => SpawnInput::InContext {
                anchor: None,
                args,
                context: Box::new(change(context)),
            },
        };
        let start = self.step(SPAWN, &start);
        let sent = self.does(self.parent, vec![start.clone()]);
        Child {
            id: child_id(&self.agent, &test_id(key)),
            start,
            sent: the_one(&sent, key),
        }
    }

    /// Why the board that `run` was shown is as it is, by the board's one read of a frame. The loop's own look at that
    /// board, from which the request was made, was answered the same.
    fn why(&mut self, run: Id) -> Derivation {
        let kept = self.answered(run, board::FRAME_BUILD).plain.frame;
        let frame = kept.expect("a frame that is kept has an id");
        let read = FrameReadCall {
            plain: FrameRef { run, frame },
            explain: Some(Explain::Frame),
        };
        self.does(run, vec![self.step(board::FRAME_READ, &read)]);
        let [read, looked] = [board::FRAME_READ, board::FRAME_PEEK].map(|verb| {
            let more = self.answered(run, verb).view;
            let why = more.and_then(|more| more.derivation);
            why.expect("why it is as it is")
        });
        assert_eq!((read.run, read.reader), (run, self.agent));
        assert_eq!(beside("", &read), beside("", &looked));
        read
    }

    /// Every row whose key names the run `child`, and how many children there are and how much work was ever queued; the
    /// vault is opened again.
    fn recorded(&mut self, child: Id) -> (Vec<(RowKey, Row)>, usize, usize) {
        let mut rows = self.vault.rows_and_reopen();
        let count = |table: Name| rows.iter().filter(|(key, _)| key.table == table).count();
        let (children, work) = (count(dispatched::CHILD), count(WORK));
        assert!(work >= children, "a child is a piece of work");
        let named = child.to_stored();
        rows.retain(|(key, _)| key.key.windows(named.len()).any(|part| part == named));
        (rows, children, work)
    }

    /// How each start by an agent ended.
    fn starts_ended(&mut self) -> Vec<ReceiptEnd> {
        let rows = self.vault.rows_and_reopen().into_iter();
        let receipts = rows.filter(|(key, _)| key.table == TABLE_RECEIPT);
        let receipts = receipts.filter_map(|(_, row)| row.read_in_form::<Receipt>().ok());
        let starts = receipts.filter(|receipt| receipt.verb == SPAWN);
        let by_the_agent = starts.filter(|start| start.actor.id == self.agent);
        by_the_agent.map(|start| start.end).collect()
    }
}

/// The one request of these, which `who` sent.
fn the_one(sent: &[CapturedSlotRequest], who: &str) -> Vec<(Role, String)> {
    let [sent] = sent else {
        panic!("{who} sends one request: {}", sent.len())
    };
    read(sent)
}

fn block<'a>(why: &'a Derivation, id: &str) -> &'a BlockSeen {
    let mut blocks = why.blocks.iter();
    let here = blocks.find(|block| block.planned.path == [BlockId::from(id)]);
    here.unwrap_or_else(|| panic!("no block {id}: {why:?}"))
}

/// Who said `field` of the block, and where; `None`: nobody did.
fn said(block: &BlockSeen, field: Field) -> Option<&SaidAt> {
    match &block.planned.reasons.get(&field)?.from {
        Origin::Said(said) => Some(said),
        _ => None,
    }
}

fn layer(block: &BlockSeen, field: Field) -> Option<Layer> {
    said(block, field).map(|said| said.layer)
}

/// All a record says of a view but of the block `id`: each other block with its source, its amounts, its rows and who
/// said what of it, the typed values, and the room.
fn beside<'a>(id: &str, why: &'a Derivation) -> (Vec<&'a BlockSeen>, String) {
    let blocks = why.blocks.iter();
    let others = blocks.filter(|block| block.planned.path != [BlockId::from(id)]);
    (others.collect(), format!("{:?} {:?}", why.values, why.room))
}

/// A parent saves a copy of its definition that changes one block of the view, and starts a child with it: the whole
/// request the child sends is the parent's own at the split, but for that block. So is that of a child whose change
/// stands in the call. Neither the saved copy nor the child that was started with it has any of that, and a function,
/// which is given no view, has none of either.
#[test]
fn a_child_is_sent_its_parents_request_but_for_the_block_its_start_changed() {
    let mut orchard = Orchard::open();
    let parent = orchard.sent.clone();
    let text: String = parent.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text.matches(OLDEST).count(), 1, "{text}");
    let (manner, first) = ("Answer in one short line.", "This is your first look.");
    let at = |words: &str| parent.iter().position(|(_, text)| text.contains(words));
    let (manner, asked, first) = (at(manner), at(SAID), at(first));
    assert!(manner < asked && asked < first, "before and after: {text}");
    assert!(manner.is_some() && first == at(OLDEST), "{text}");
    assert_eq!(listed(&parent).len(), TASKS, "{text}");
    let changed = |words: &str| -> Vec<(Role, String)> {
        let said = parent.iter();
        said.map(|(role, text)| (*role, text.replace(OLDEST, words)))
            .collect()
    };
    let split = orchard.why(orchard.parent);
    assert_eq!(layer(block(&split, "aim"), Field::Text), Some(Layer::Agent));

    let kept = orchard.keeps_a_copy(saying("aim", json!([{"Text": NEWEST}])));
    let saved = orchard.saved(kept);
    let ResolveAnswer::InContext(says) = &saved else {
        panic!("the copy keeps a change: {saved:?}")
    };
    assert_eq!(says.context.kept.len(), 1, "{says:?}");
    let by_the_copy = orchard.starts("by the copy", Some(COPY), None);
    assert_eq!(by_the_copy.sent, changed(NEWEST));
    let why = orchard.why(by_the_copy.id);
    assert_eq!(
        layer(block(&why, "aim"), Field::Text),
        Some(Layer::Template)
    );
    assert_eq!(beside("aim", &why), beside("aim", &split));

    let context = saying("aim", json!([{"Text": URGENT}]));
    let by_the_call = orchard.starts("by the call", None, Some(context));
    assert_eq!(by_the_call.sent, changed(URGENT));
    let of_the_call = orchard.why(by_the_call.id);
    let aim = block(&of_the_call, "aim");
    assert_eq!(layer(aim, Field::Text), Some(Layer::Call));
    assert_eq!(beside("aim", &of_the_call), beside("aim", &split));

    assert_eq!(orchard.saved(kept), saved);
    assert_eq!(orchard.why(by_the_copy.id), why);
    let sibling = orchard.starts("by the copy again", Some(COPY), None);
    assert_eq!(sibling.sent, by_the_copy.sent);

    // A function is given what it is asked and no view, so there is nothing its start could change of one.
    let context = saying("aim", json!([{"Text": URGENT}]));
    let function = orchard.starts_a("function", "a function", None, Some(context));
    let text: String = function
        .sent
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert!(text.contains(SAID), "{text}");
    assert!(!text.contains("Weigh the"), "{text}");
    assert_eq!(listed(&function.sent), Vec::<String>::new());
}

/// Of one block the view the parent was given says the read and the room, the saved copy the order, the call the rows
/// and the preset where it stands; the Project's ceiling cuts the room. One read names them all, with what was asked,
/// what was left and who set the ceiling, and it still does after the Owner's view, the parent's own, the copy and the
/// ceiling have moved on. A start made then is given the copy and the ceiling as they are now, and of the view what its
/// parent was given. The first start again, on a vault that was opened again and with the copy off, is the same child:
/// nothing is chosen for it, nothing is queued and nothing is sent.
#[test]
fn one_read_says_who_said_each_field_and_what_the_ceiling_left_whatever_moved_since() {
    let mut orchard = Orchard::open();
    let Axis::One(project) = orchard.place.project else {
        unreachable!("the agent works in a Project")
    };
    let at = SettingPlace::Project(project);
    let ceiling = setting::SlotValue {
        key: keys::CONTEXT_CEILING,
        place: at,
        value: Said::Int(300),
    };
    orchard.sets(setting::SET, &ceiling);
    let by_line = json!({"Sort": [{"cell": "line", "descending": false}]});
    let kept = orchard.keeps_a_copy(saying("open", json!([by_line])));
    let three = saying("open", json!([{"Rows": 3}]));
    let child = orchard.starts("mixed", Some(COPY), Some(three));
    let shown_tasks = listed(&child.sent);
    let first: Vec<String> = (1..=3).map(line).collect();
    assert!(!shown_tasks.is_empty(), "{:?}", child.sent);
    assert!(first.starts_with(&shown_tasks), "{shown_tasks:?}");

    let why = orchard.why(child.id);
    let open = block(&why, "open");
    let fields = [
        Field::Read,
        Field::Size,
        Field::Sort,
        Field::Rows,
        Field::Placement,
    ];
    let layers = [
        Layer::Agent,
        Layer::Agent,
        Layer::Template,
        Layer::Call,
        Layer::Preset,
    ];
    assert_eq!(
        fields.map(|field| layer(open, field)),
        layers.map(Some),
        "{open:?}"
    );
    let ResolveAnswer::InContext(says) = orchard.saved(kept) else {
        panic!("the copy keeps a change")
    };
    let copy = &says.context.kept[0].at;
    let by_the_copy = said(open, Field::Sort).and_then(|said| said.cut.clone());
    let Cut { line, at: version } = by_the_copy.expect("a version that is kept");
    assert_eq!(
        (line, Basis::Pinned(version)),
        (copy.line, copy.basis.clone())
    );
    let size = open.planned.size;
    assert_eq!(
        (size.asked, size.tokens),
        (Some(Size::Tokens(1000)), Some(300))
    );
    let bound = open.planned.reasons[&Field::Size].bound.as_ref();
    let bound = bound.expect("the ceiling cut it");
    assert_eq!(
        (&bound.key, bound.before, bound.after),
        (&keys::CONTEXT_CEILING, Some(1000), 300)
    );
    assert_eq!(bound.place, Location::At(orchard.place));
    let held = why.room.ceiling.as_ref().expect("the ceiling of the whole");
    let by: Vec<_> = held.by.iter().map(|by| (by.place, by.acts.len())).collect();
    assert_eq!((held.after, by), (300, vec![(at, 1)]));

    // Whoever said any of it says something else.
    let one = json!([{"Set": {"block": "open", "value": {"Rows": 1}}}]);
    orchard.owner_is_shown(one, "the view he gives next");
    let own = json!([{"Set": {"block": "aim", "value": {"Text": URGENT}}}]);
    let (edits, build) = shown(own, orchard.parent, "the parent's own view");
    orchard.does(
        orchard.parent,
        vec![
            orchard.step(board::LAYOUT_SET, &edits),
            orchard.step(board::FRAME_BUILD, &build),
        ],
    );
    orchard.keeps(saying("open", json!([by_line, {"Rows": 2}])));
    let slot = Slot {
        key: keys::CONTEXT_CEILING,
        place: at,
    };
    orchard.sets(setting::CLEAR, &slot);
    let later = orchard.starts("later", Some(COPY), None);
    let text: String = later.sent.iter().map(|(_, text)| text.as_str()).collect();
    assert!(text.contains(OLDEST), "as its parent was given it");
    assert_eq!(listed(&later.sent), first[..2], "the copy as it is now");
    let now = orchard.why(later.id);
    assert_eq!(block(&now, "open").planned.size.tokens, Some(1000));
    assert_eq!(orchard.why(child.id), why);

    let copy = SwitchArgs {
        definition: kept.definition,
    };
    orchard.sets(agentdef::SET_OFF, &copy);
    let mut ended = orchard.starts_ended();
    let chosen = |orchard: &Orchard| {
        let heard = orchard.heard.lock().unwrap();
        let asked = heard.iter().filter(|heard| heard.verb == agentdef::RESOLVE);
        asked.count()
    };
    let (before, chosen_before) = (orchard.recorded(child.id), chosen(&orchard));
    let sent = orchard.does(orchard.parent, vec![child.start.clone()]);
    assert_eq!((sent.len(), chosen(&orchard)), (0, chosen_before));
    assert_eq!(orchard.recorded(child.id), before);
    ended.push(ReceiptEnd::Applied);
    assert_eq!(orchard.starts_ended(), ended);
    assert_eq!(orchard.why(child.id), why);
}

/// The declarations of the saved definitions and of the starts are sound, each form they name is walked, a change of
/// the view is one more field of a start and a save of its own, and what a caller said before is the same bytes.
#[test]
fn the_declared_forms_are_walked_and_an_old_call_keeps_its_bytes() {
    let linked = linked::linked();
    let packs = [pack_agent_definitions::PACK, pack_agent_dispatch::PACK];
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let forms = Forms::of(&core, &linked.compiled, &linked.forms);
    let declared = linked.compiled.iter();
    let mine: Vec<&Declaration> = declared.filter(|pack| packs.contains(&pack.name)).collect();
    assert_eq!(mine.len(), 2);
    for pack in mine {
        assert_eq!(core_pack::validate(pack), Ok(()));
        for verb in &pack.verbs {
            for form in [&verb.input, &verb.output] {
                assert!(forms.schema(form).is_some(), "{form} of {}", verb.name);
            }
        }
    }
    let at_the_door = |verb: &Name, args: &Value| {
        let read = forms.args(verb, &args.to_string(), None);
        let read = read.expect("the door reads it");
        read.unwrap_or_else(|why| panic!("{verb}: {why}"))
    };

    let prompt = RowKey::by_id(TABLE_ENTITY, test_id("the prompt"));
    let (definition, none) = (test_id("a definition"), None::<()>);
    let start = json!({"kind": "solo", "need": NEED, "prompt": prompt});
    let fields = bytes(&("solo", none, none, NEED, &prompt, none, none));
    assert_eq!(at_the_door(&SPAWN, &start), [&[2], &fields[..]].concat());
    let mut named = start.clone();
    named["definition"] = json!(definition);
    let anchor = bytes(&(definition, None::<u32>));
    let anchored = [&[3], &anchor[..], &fields].concat();
    assert_eq!(at_the_door(&SPAWN, &named), anchored);
    let old = SpawnArgs {
        definition,
        version: None,
        need: NEED,
        prompt: prompt.clone(),
        narrowing: None,
        id: None,
    };
    assert_eq!(at_the_door(&SPAWN, &json!(old)), bytes(&old));

    let context = saying("aim", json!([{"Text": NEWEST}]));
    let laid = bytes(&change(context.clone()));
    let mut changed = start;
    changed["context"] = context.clone();
    let unnamed = [&[4], &fields[..], &laid].concat();
    assert_eq!(at_the_door(&SPAWN, &changed), unnamed);
    named["context"] = context.clone();
    let anchored = [&[5], &anchor[..], &fields, &laid].concat();
    assert_eq!(at_the_door(&SPAWN, &named), anchored);

    let save = json!({"definition": definition, "after": 1, "context": context});
    let saved = [&[6], &bytes(&(definition, Some(1_u32)))[..], &laid].concat();
    assert_eq!(at_the_door(&agentdef::SAVE, &save), saved);
    let version = VersionRef {
        definition,
        version: 1,
    };
    let asked = ResolveInput::Inspect { version };
    let read = at_the_door(&agentdef::RESOLVE, &json!(asked));
    assert_eq!(read, bytes(&(2_u8, definition, 1_u32)));
}

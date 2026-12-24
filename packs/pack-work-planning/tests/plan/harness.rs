//! The vault the tests share: rooted, opened through the base host, with the REAL tasks pack, the REAL
//! agent-definitions pack, the fixture of `dispatch.spawn` and this pack, each installed by the core's verb and one tick. Every row is written through a
//! verb and nothing is lifted by hand. [`Company`] is such a vault with real children: the REAL dispatch pack, our own
//! loop, and models of the stand-in server.

use super::dispatch_fixture;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, InnerCall};
use core_secret::KeyHandle;
use pack_agent_definitions::forms::{
    AdmitArgs, Bound, Definition, MadeFromArgs, MadeSeen, SaveArgs, Saved, VersionRef,
};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepInput, LocalStepPlan};
use pack_agent_loop::body::{body_with_local_steps, window};
use pack_agent_loop::forms::{CallAnswered, Part, SeatEnd, SeatEnded, SeatRun};
use pack_agent_loop::outside;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, Model, Offer, PaidBy, Prices, Provider, RowsChanged, Season,
};
use pack_work_planning::forms::{Applied, Choices, Cut, CutArgs, PlanRef, PlanSeen, TaskSpec};
use pack_work_planning::{body, declaration, verbs};
use proofs_host::models::text_server::{self, TextServer};
use proofs_host::openings::{overlaid, plain};
use proofs_host::{Build, Vault, decode, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// The project the plans of a test live in.
pub fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("plan.tests"), &[b"project"]))
}

/// The need the tests' plans freeze for their children.
pub fn need() -> Name {
    Name::new("dispatch.need.work")
}

/// A made-up agent definition's id.
pub fn definition(label: &str) -> Id {
    Id::of(Purpose::new("plan.tests"), &[b"definition", label.as_bytes()])
}

pub struct Plans {
    pub vault: Vault,
}

/// The unit of the line a child's paid call is quoted on.
pub fn unit() -> proofs_host::Unit {
    proofs_host::Unit::new(proofs_host::UnitClass::Cash, Name::new("line.unit_of_payer"))
}

/// A member let in: their id as the pack's rows name them, and the key that proves their calls.
#[derive(Clone, Copy)]
pub struct Member {
    pub id: Id,
    pub key: KeyHandle,
}

impl Plans {
    /// Installed and ready with no step by hand: open, install, one tick each.
    pub fn open() -> Plans {
        let build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_agent_definitions::declaration(), pack_agent_definitions::body())
            .with_pack(dispatch_fixture::declaration(), dispatch_fixture::body())
            .with_pack(declaration(), body());
        let mut vault = Vault::open(build);
        vault.install(&pack_tasks::declaration());
        vault.install(&pack_agent_definitions::declaration());
        vault.install(&dispatch_fixture::declaration());
        vault.install(&declaration());
        Plans { vault }
    }

    pub fn member(&mut self, label: &str, at: Option<Place>) -> Member {
        let let_in = self.vault.let_in(label, at);
        Member { id: let_in.person.into(), key: let_in.key }
    }

    /// A member of the project whose Grant of the Owner's also names these powers, at the project (the core's own verb).
    pub fn member_with(&mut self, label: &str, powers: &[Name]) -> Member {
        let member = self.member(label, None);
        self.vault.give(Holder::person(member.id), Some(core_pack_api::decls::grant::roles::MEMBER), powers, Reach::At(project()));
        member
    }

    /// The project's lead: a member the Owner gives the lead's powers (the cut, the launch, the team). No role of
    /// the core's names a project's lead, so no preset of the pack gives them (the notes name the need).
    pub fn lead(&mut self, label: &str) -> Member {
        self.member_with(label, verbs::WRITES)
    }

    /// A member of a team: a member of the project the Owner lets vote and hand in a result.
    pub fn team_member(&mut self, label: &str) -> Member {
        self.member_with(label, &[verbs::TEAM_VOTE, verbs::TEAM_SUBMIT])
    }

    /// A call at the project that must be done: by the Owner (`None`) or a member.
    pub fn done<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> O {
        let answer = self.answer(who, verb.clone(), args, project());
        proofs_host::decode(&proofs_host::done(answer, &verb).0)
    }

    /// One call. No frame of the pack's carries money: a launch names no quote and no payer.
    pub fn answer<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T, place: Place) -> CallAnswer {
        let frame = core_pack_api::ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..Default::default() };
        self.vault.call(who.map(|member| member.key), verb, frame, place)
    }

    /// Every hold that stands in the vault, on any line: its amount and its stage.
    pub fn holds(&mut self) -> Vec<(u64, core_line::HoldStage)> {
        self.stored().into_iter().filter_map(|(_, row)| core_line::hold_row_of(&row)).map(|hold| (hold.amount, hold.stage)).collect()
    }

    /// What a line's count says was charged.
    pub fn spent(&mut self, line: Id) -> u64 {
        self.stored().into_iter().filter(|(key, _)| key.table == core_line::TABLE_COUNT).filter_map(|(_, row)| row.read::<core_line::CountRow>()).filter(|count| count.line.0 == line).map(|count| count.spent).sum()
    }

    /// A call at the project that must be refused: its refusal.
    pub fn refused<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> Refusal {
        refused(self.answer(who, verb, args, project()))
    }

    /// An agent definition saved through the real agent-definitions pack, at the project: its id.
    pub fn saved_definition(&mut self, name: &str) -> Id {
        self.saved_definition_at(name, project())
    }

    pub fn saved_definition_at(&mut self, name: &str, place: Place) -> Id {
        use pack_agent_definitions::forms::{Bound, Definition, SaveArgs, Saved};
        let fields = Definition { name: name.into(), description: "a made-up definition of the tests".into(), instructions: "Do the step.".into(), skills: Vec::new(), connectors: Vec::new(), models: Vec::new(), voice: None, persona_hole: None, seat: None, bound: Bound::default(), dials: Vec::new() };
        self.vault.owner::<_, Saved>(pack_agent_definitions::verbs::SAVE, &SaveArgs { definition: None, after: None, fields }, place).made.definition
    }

    /// The Owner assigns a task to himself (`None`) or a member, who accepts it and holds its try: the real tasks
    /// pack's own moves.
    pub fn held_by(&mut self, task: Id, who: Option<&Member>) {
        use pack_tasks::forms::{AssignArgs, Moved, TaskRef};
        let to = who.map_or_else(|| self.vault.owner_person().into(), |member| member.id);
        let _: Moved = self.done(None, pack_tasks::verbs::ASSIGN, &AssignArgs { task, to });
        let _: Moved = self.done(who, pack_tasks::verbs::ACCEPT, &TaskRef { task });
    }

    /// The Owner holds a task and finishes it with a result.
    pub fn finish(&mut self, task: Id) {
        use pack_tasks::forms::{FinishArgs, Moved};
        self.held_by(task, None);
        let _: Moved = self.done(None, pack_tasks::verbs::FINISH, &FinishArgs { task, attempt: None, result: "done as asked".into(), behind: None, judged: None });
    }

    /// A task made through the real tasks pack.
    pub fn task(&mut self, who: Option<&Member>, line: &str, role: pack_tasks::forms::Role) -> Id {
        let args = pack_tasks::forms::CreateArgs { role, ..pack_tasks::forms::CreateArgs::line(line) };
        self.done::<_, pack_tasks::forms::Created>(who, pack_tasks::verbs::CREATE, &args).task
    }

    pub fn task_seen(&mut self, task: Id) -> pack_tasks::forms::TaskSeen {
        self.done(None, pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task })
    }

    pub fn cut(&mut self, who: Option<&Member>, args: &CutArgs) -> Id {
        self.done::<_, Cut>(who, verbs::CUT, args).plan
    }

    pub fn apply(&mut self, who: Option<&Member>, plan: Id) -> Applied {
        self.done(who, verbs::APPLY, &PlanRef { plan })
    }

    pub fn plan(&mut self, who: Option<&Member>, plan: Id) -> PlanSeen {
        self.done(who, verbs::GET, &PlanRef { plan })
    }

    /// Every row as it is stored (read after a close), with the vault open again after.
    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows
    }

    /// The tables whose stored rows hold these bytes in a key or a body; the vault is open again after.
    pub fn holding(&mut self, value: &[u8]) -> Vec<String> {
        let tables = self.vault.tables_holding(value);
        self.vault.reopen();
        tables
    }

    /// How many stored rows of these tables there are (by the table's name, or the row's kind for Memory's tables).
    pub fn rows_of(&mut self, what: &str) -> usize {
        self.stored().into_iter().filter(|(key, row)| key.table.as_str() == what || row.kind.as_str() == what).count()
    }
}

/// One task of a cut: its key, its line and the keys it waits on.
pub fn spec(key: &str, line: &str, waits_on: &[&str]) -> TaskSpec {
    TaskSpec { key: key.into(), line: line.into(), objective: format!("reach: {line}"), done_means: vec![format!("{key} is checked")], read_first: Vec::new(), waits_on: waits_on.iter().map(|k| (*k).to_owned()).collect(), type_ref: None, assignee: None, definition: None }
}

/// A cut of these tasks under a title, with the solo shape.
pub fn cut_of(title: &str, goal: Option<Id>, specs: Vec<TaskSpec>) -> CutArgs {
    CutArgs { title: title.into(), goal, role: if goal.is_some() { pack_work_planning::forms::tasks::Role::Milestone } else { pack_work_planning::forms::tasks::Role::Task }, specs, choices: Choices { shape: "solo".into(), models: Vec::new(), width: 1 }, budget_ask: None, written_from: Vec::new(), need: Some(need()) }
}

/// The key of a task's entity row, as the core's erase takes it.
pub fn task_row(task: Id) -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task)
}

// ---------------------------------------------------------------------------------------------
// Real children
// ---------------------------------------------------------------------------------------------

/// The models of a [`Company`], by their ids: an offer of each costs nothing, and the house asks them in this order.
pub const ALPHA: &str = "house/alpha";
pub const BETA: &str = "house/beta";

/// How long a run of a [`Company`] waits once it has nothing to do.
const HOUR: u64 = 3_600_000;

/// A vault whose launches start real children: the REAL dispatch pack in the fixture's place (the fixture reads a plain
/// start alone), our own loop as their seat, and models that are one server inside the program: no model, no network.
pub struct Company {
    pub plans: Plans,
    desk: Desk,
}

/// An agent of a [`Company`]: its person, and the version of a definition it was admitted from.
#[derive(Clone, Copy)]
pub struct Agent {
    pub id: Id,
    pub made: VersionRef,
}

/// What a run of a [`Company`] asked on its first try.
#[derive(Clone)]
pub struct Asked {
    /// The run, as its seat was handed it.
    pub run: SeatRun,
    /// The model that the request which reached the server names, and the words it holds.
    pub model: String,
    pub told: String,
    /// The answer: words that no other run is given.
    pub answer: String,
}

/// What the runs of a [`Company`] do. Our loop asks no model yet for a run that a start opened
/// (`docs/ops/fork-templates.md`), so here a run's first try asks one, with the window the loop builds for the run and
/// by the verb the loop calls. Each later try makes the next call that a test handed the run, as its agent's own.
#[derive(Clone, Default)]
struct Desk {
    models: TextServer,
    kept: Arc<Mutex<Kept>>,
}

#[derive(Default)]
struct Kept {
    asked: BTreeMap<Id, Asked>,
    calls: BTreeMap<Id, VecDeque<CarriedCall>>,
}

/// The end of a try whose run goes on.
fn goes_on_after(after_ms: u64) -> SeatEnd {
    SeatEnd::Parked {
        after_ms,
        left: b"it asked its model".to_vec(),
    }
}

/// The words of these parts of a request or an answer.
fn words_of<'p>(parts: impl IntoIterator<Item = &'p Part>) -> String {
    let words = parts.into_iter().filter_map(|part| match part {
        Part::Text { text, .. } => Some(text.as_str()),
        _ => None,
    });
    words.collect::<Vec<_>>().join("\n")
}

impl Desk {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().expect("no try panicked")
    }

    /// The loop's own body, whose runs do as this desk says.
    fn seat(self) -> impl CompiledBody + Send + Sync {
        let later = self.clone();
        let steps = body_with_local_steps(move |step: &LocalStepInput| later.goes_on(step));
        let seat = pack_agent_loop::declaration();
        overlaid(&seat, steps, move |_, verb, cx, view, input, core| {
            if *verb != pack_agent_loop::verbs::SEAT_RUN {
                return None;
            }
            let run: SeatRun = decode(&decode::<ActInput>(input).args);
            let first = run.left.is_none();
            first.then(|| self.asks(run, cx, view, core))
        })
    }

    fn asks(
        &self,
        run: SeatRun,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let window = window::build(cx, view, core, None, &run, &[], Some(cx.at))
            .map_err(|word| Refusal::new(word, "the loop builds no window for the run"))?;
        let frame = plain(&window.call).encode();
        let answer = format!("the answer to the run {}", run.id.to_hex());
        self.models.says(&answer);
        let answered = match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &frame) {
            InnerCall::Done(answered) => decode::<CallAnswered>(&answered),
            InnerCall::Refused(refusal) => return Err(refusal),
            other => panic!("the call of a model is done or refused: {other:?}"),
        };
        let request = self.models.heard().expect("the server was asked");
        let asked = Asked {
            model: request.model,
            told: words_of(request.messages.iter().flat_map(|message| &message.parts)),
            answer: words_of(&answered.parts),
            run,
        };
        self.kept().asked.insert(asked.run.id, asked);
        let ended = SeatEnded {
            end: goes_on_after(0),
            undone: Vec::new(),
            streams: Vec::new(),
        };
        Ok(Answer {
            output: plain(&ended).args,
            ..Answer::default()
        })
    }

    fn goes_on(&self, step: &LocalStepInput) -> LocalStepPlan {
        let mut kept = self.kept();
        let calls = kept.calls.get_mut(&step.run.id);
        let call = calls.and_then(VecDeque::pop_front);
        LocalStepPlan {
            end: goes_on_after(if call.is_some() { 0 } else { HOUR }),
            narrowing_place: Some(step.place),
            call,
        }
    }
}

/// A definition on these models, for our own loop, whose agent may use these verbs beside what every child needs: to be
/// shown its task and its definition, and to ask a model.
pub fn definition_on(name: &str, models: &[&str], verbs: &[Name]) -> Definition {
    let every = [READ, pack_agent_definitions::verbs::GET];
    let every = every.into_iter().chain(outside::MODEL_CALL_POWERS);
    Definition {
        name: name.into(),
        description: "a made-up definition of the tests".into(),
        instructions: format!("You are {name}."),
        models: models.iter().map(ToString::to_string).collect(),
        seat: Some(pack_agent_loop::PACK),
        bound: Bound {
            verbs: every.chain(verbs.iter().cloned()).collect(),
            ..Bound::default()
        },
        ..Definition::default()
    }
}

impl Company {
    pub fn open() -> Company {
        let desk = Desk::default();
        let build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(text_server::declaration(), desk.models.clone())
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(pack_agent_loop::declaration(), desk.clone().seat())
            .with_pack(declaration(), body());
        let packs = build.compiled.clone();
        let mut vault = Vault::open(build);
        for pack in &packs {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let mut plans = Plans { vault };
        plans.offers(&[ALPHA, BETA]);
        Company { plans, desk }
    }

    /// Saves these fields as a new definition's first version, or as the next one of `after`'s, and admits an agent.
    pub fn admitted(&mut self, after: Option<Agent>, fields: Definition) -> Agent {
        use pack_agent_definitions::verbs::{ADMIT, MADE_FROM, SAVE};
        let args = SaveArgs {
            definition: after.map(|agent| agent.made.definition),
            after: after.map(|agent| agent.made.version),
            fields,
        };
        let made = self.plans.done::<_, Saved>(None, SAVE, &args).made;
        let VersionRef {
            definition,
            version,
        } = made;
        let args = AdmitArgs {
            definition,
            version,
        };
        let answer = self.plans.answer(None, ADMIT, &args, project());
        self.plans.vault.done_or_confirmed(answer, &ADMIT);
        let args = MadeFromArgs { definition };
        let agents: Vec<MadeSeen> = self.plans.done(None, MADE_FROM, &args);
        let agent = agents.into_iter().find(|agent| agent.from == made);
        let id = agent.expect("the version's agent").made;
        self.plans.vault.name_agent(PersonId(id));
        Agent { id, made }
    }

    /// An agent of a definition of its own, as [`definition_on`] writes it.
    pub fn agent(&mut self, name: &str, models: &[&str], verbs: &[Name]) -> Agent {
        self.admitted(None, definition_on(name, models, verbs))
    }

    /// The next call of a run, which its agent makes when the run goes on.
    pub fn hand<T: Serialize>(&self, run: Id, verb: Name, args: &T) {
        let args = plain(args).args;
        let call = CarriedCall {
            verb,
            args,
            place: None,
        };
        let mut kept = self.desk.kept();
        kept.calls.entry(run).or_default().push_back(call);
    }

    /// An hour goes by: every run goes on until it has nothing left to do.
    pub fn goes_on(&mut self) {
        self.plans.vault.machine.later(HOUR);
        self.plans.vault.tick_reports(60);
    }

    pub fn asked(&self, run: Id) -> Asked {
        let kept = self.desk.kept();
        kept.asked.get(&run).cloned().expect("it asked its model")
    }

    /// How each call of a verb by this agent ended, with the word of its receipt.
    pub fn ends(&mut self, agent: Agent, verb: &Name) -> Vec<(ReceiptEnd, Option<Name>)> {
        let rows = self.plans.stored().into_iter();
        let receipts = rows.filter(|(key, _)| key.table == TABLE_RECEIPT);
        let receipts = receipts.filter_map(|(_, row)| row.read_in_form::<Receipt>().ok());
        receipts
            .filter(|end| end.verb == *verb && end.actor == Holder::person(agent.id))
            .map(|end| (end.end, end.word))
            .collect()
    }
}

impl Plans {
    /// An offer of each of these models at the stand-in server, for the role our own agents ask by.
    fn offers(&mut self, models: &[&str]) {
        use pack_model_routing::verbs::*;
        let kinds = vec![CallKind::Generate];
        let provider = Provider {
            name: "house".into(),
            filler: text_server::PACK,
            locality: Locality::ThirdParty,
            host: Some("models.invalid".into()),
            base_path: "/v1".into(),
            login: None,
            codecs: [(CallKind::Generate, "openai.chat".into())].into(),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let _: RowsChanged = self.done(None, PROVIDER_PUT, &provider);
        for &id in models {
            let model = Model {
                id: id.into(),
                kinds: kinds.clone(),
                takes_images: false,
                takes_audio: false,
                context_tokens: 100_000,
                max_output_tokens: 1_000,
                prices: Prices::default(),
                descriptions: [id, "", "", ""].map(String::from),
                scores: Vec::new(),
                retires_at: None,
                abilities: Vec::new(),
            };
            let _: RowsChanged = self.done(None, MODEL_PUT, &model);
            let offer = Offer {
                name: id.into(),
                model: id.into(),
                provider: provider.name.clone(),
                wire_model: id.into(),
                kinds: kinds.clone(),
                paid: PaidBy::Free,
            };
            let _: RowsChanged = self.done(None, OFFER_PUT, &offer);
        }
        let offers = models.iter().map(ToString::to_string).collect();
        let season = Season {
            name: "latest".into(),
            roles: [(outside::MODEL_ROLE.into(), offers)].into(),
            replaced: None,
        };
        let _: RowsChanged = self.done(None, SEASON_PUT, &season);
        let _: RowsChanged = self.done(None, HERE_REPORT, &());
    }
}

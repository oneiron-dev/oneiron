//! The body: the verbs and the filler's entry. It writes no row: a write starts work through another pack's verb
//! (a task, a change, a proposal), as a nested call under the caller's audience; the read and the entry judge.

use crate::declaration::declaration;
use crate::direction;
use crate::forms::*;
use crate::{keys, leaned, sentence, tokens, verbs, verdict, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

// NAMES[merge-queue]: no published read verb gives a tree's contract output (the statement list) or a run's verdict
// file; `queue.status` answers verdict rows without their outputs. This is the read this pack needs, under a name
// of this pack's reading (one line `READ-VERB` for the lead). It is in no Grant: until `merge-queue` declares it, the
// nested call is refused, and the list and the entry say so.
pub const QUEUE_CONTRACT_OUTPUT: Name = Name::new("queue.contract.output");

/// The input of [`QUEUE_CONTRACT_OUTPUT`], this pack's reading: the named contract output of one tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ContractOutputArgs {
    pub repository: Id,
    pub tree: Id,
    pub name: String,
}

/// The contract output's name when the queue's item names none (`verification`, not `verification:<name>`).
pub const DEFAULT_LIST_OUTPUT: &str = "statements";

pub struct VerificationBody {
    pin: Pin,
}

impl VerificationBody {
    pub fn new() -> VerificationBody {
        VerificationBody { pin: declaration().pin() }
    }
}

impl Default for VerificationBody {
    fn default() -> Self {
        Self::new()
    }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read as its form"))
}

/// The verb's own declaration (every entry the body runs is declared).
fn decl_of(name: &Name) -> Option<core_pack_api::VerbDecl> {
    declaration().verbs.into_iter().find(|v| &v.name == name)
}

fn args_of<T: DeserializeOwned>(name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
    let verb = decl_of(name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("no entry {name}")))?;
    let frame = read_input(&verb, &cx.place, input)?;
    postcard::from_bytes(&frame.args).map_err(|_| unreadable("the arguments"))
}

/// How a nested call ended, for a body that needs its answer.
enum Nested<T> {
    Done(T),
    Held(HeldAct),
}

/// A nested call at the act's own place (the verbs it calls read their place from the call or the input).
fn nested<A: Serialize, T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, place: Option<core_pack_api::rows::scope::Place>, args: &A) -> Result<Nested<T>, Refusal> {
    let frame = ActInput { place, args: encode(args), ..ActInput::default() };
    match core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map(Nested::Done).map_err(|_| unreadable(&format!("the answer of {verb}"))),
        InnerCall::Held(held) => Ok(Nested::Held(held)),
        InnerCall::DoneNotAtHand(why) => Err(Refusal::new(words::NOT_AT_HAND, format!("{verb} is done and its answer is not at hand ({why:?})"))),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

fn text_list(cx: &ActContext, key: &Name, default: &[&str]) -> Vec<String> {
    match cx.settings.get(key) {
        Some(Value::List(items)) => items.iter().filter_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).collect(),
        _ => default.iter().map(|t| (*t).to_owned()).collect(),
    }
}

fn setting_word(cx: &ActContext, key: &Name) -> String {
    match cx.settings.get(key) {
        Some(Value::Name(n)) => n.as_str().to_owned(),
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Text(t)) => t.clone(),
        _ => "the tool's own".to_owned(),
    }
}

/// The skill of the step from `from` one rung up.
fn skill_of(to: Rung) -> &'static str {
    match to {
        Rung::Property => "skills/write-a-property/SKILL.md",
        Rung::Specification => "skills/state-a-specification/SKILL.md",
        Rung::Proof | Rung::Test => "skills/write-a-proof/SKILL.md",
    }
}

fn task(line: String, objective: String, limits: Vec<String>, read_first: Vec<String>, done_means: Vec<String>) -> TaskCreateArgs {
    TaskCreateArgs {
        line,
        role: TaskRole::Task,
        brief: TaskBrief { objective, intent: String::new(), limits, read_first, done_means, ask_when: Vec::new() },
        parent: None,
        waits_on: Vec::new(),
        due: None,
        type_ref: None,
        assignee: None,
        open_to_take: None,
        watch: false,
        origin: None,
    }
}

fn hex(id: &Id) -> String {
    id.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

/// A statement no adapter of this build reads is refused before any task starts.
fn adapter_reads(s: &StatementRef) -> Result<(), Refusal> {
    if crate::adapters::reads(&s.file) {
        Ok(())
    } else {
        Err(Refusal::new(words::NO_ADAPTER, format!("no adapter of this build reads {}", s.file)))
    }
}

/// Starts one task through `tasks.create` and answers its id with the receipt word.
fn start_task(core: &dyn CoreCalls, args: &TaskCreateArgs, word: Name) -> Result<Answer, Refusal> {
    match nested::<_, TaskCreated>(core, &leaned::TASKS_CREATE, None, args)? {
        Nested::Held(held) => Ok(Answer::waiting_on(held)),
        Nested::Done(created) => Ok(Answer { output: encode(&Started { task: created.task }), ..Answer::default() }.ending_in(word)),
    }
}

impl VerificationBody {
    fn raise(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: RaiseArgs = args_of(&verbs::RAISE, cx, input)?;
        adapter_reads(&a.statement)?;
        let to = a.from.up().ok_or_else(|| Refusal::new(words::NOT_ONE_RUNG_UP, "a proof is the top rung: nothing to raise it to"))?;
        let s = &a.statement;
        let limits = vec![format!("cap: {}", a.cap), format!("a solver's limit is counted in: {}", setting_word(cx, &keys::SOLVER_LIMIT_IN))];
        let done = vec![
            format!("the pinned checker gives `holds` at rung {} ({}) on the queue's run", to.number(), to.word()),
            "the result enters as a proposal through queue.enter; if it fails, no file changes and the result says what blocked it".to_owned(),
        ];
        let t = task(format!("raise {} in {} to a {}", s.symbol, s.file, to.word()), format!("one statement one rung up, {} to {}", a.from.word(), to.word()), limits, vec![skill_of(to).to_owned(), s.file.clone()], done);
        start_task(core, &t, words::RAISED)
    }

    fn try_faults(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: FaultArgs = args_of(&verbs::TRY_FAULTS, cx, input)?;
        adapter_reads(&a.statement)?;
        let s = &a.statement;
        let one_down = setting_word(cx, &keys::BITES_PROOF_RUNG) == "one_rung_down";
        let rung = if a.rung == Rung::Proof && one_down { Rung::Specification } else { a.rung };
        let mut limits = vec![format!("seeded faults: {}", setting_word(cx, &keys::BITES_SEEDED_FAULTS)), format!("tried at rung {} ({})", rung.number(), rung.word())];
        limits.extend(a.fixing_commits.iter().map(|c| format!("the parent of the fixing commit {} is always tried", hex(c))));
        let done = vec!["the run's verdict file, kept as a buildcache.result, carries bites (k of n caught)".to_owned()];
        let t = task(format!("try {} in {} against faults", s.symbol, s.file), "count the seeded faults the statement catches".to_owned(), limits, vec!["skills/try-a-statement-against-faults/SKILL.md".to_owned(), s.file.clone()], done);
        start_task(core, &t, words::FAULTS_TRIED)
    }

    fn campaign(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CampaignArgs = args_of(&verbs::CAMPAIGN, cx, input)?;
        adapter_reads(&a.statement)?;
        let s = &a.statement;
        let done = vec![
            "every counterexample comes back replayed as a plain test".to_owned(),
            "the grown corpus is a new blob whose digest enters .oneiron/checks.json as a change".to_owned(),
        ];
        let t = task(format!("fuzz {} in {} with fresh seeds", s.symbol, s.file), "a campaign off the merge path".to_owned(), vec![format!("budget: {}", a.budget)], vec![s.file.clone()], done);
        start_task(core, &t, words::CAMPAIGN_STARTED)
    }

    fn keep_counterexample(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: KeepArgs = args_of(&verbs::KEEP_COUNTEREXAMPLE, cx, input)?;
        let place = Some(cx.place);
        let open = ChangeOpenArgs { repository: a.repository, intent: format!("keep the counterexample {} as a plain test", a.counterexample.test_path), paths: vec![a.counterexample.test_path.clone()] };
        let opened: ChangeOpened = match nested(core, &leaned::CODE_CHANGE_OPEN, place, &open)? {
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::Done(o) => o,
        };
        let enter = QueueEnterArgs { repository: a.repository, change: opened.change, base: opened.base, files: Vec::new(), symbols: Vec::new(), made_by_try: None };
        match nested::<_, QueueMoved>(core, &leaned::QUEUE_ENTER, place, &enter)? {
            Nested::Held(held) => Ok(Answer::waiting_on(held)),
            Nested::Done(moved) => {
                Ok(Answer { output: encode(&Kept { change: opened.change, proposal: moved.proposal }), ..Answer::default() }.ending_in(words::COUNTEREXAMPLE_KEPT))
            }
        }
    }

    /// Reads a tree's statement list through `merge-queue`'s read verb, nested, under the caller's audience.
    fn read_list_of(core: &dyn CoreCalls, place: Option<core_pack_api::rows::scope::Place>, repository: Id, tree: Id, name: &str) -> ListRead {
        let args = ContractOutputArgs { repository, tree, name: name.to_owned() };
        let output: Option<NamedOutput> = match nested(core, &QUEUE_CONTRACT_OUTPUT, place, &args) {
            Ok(Nested::Done(o)) => o,
            Ok(Nested::Held(_)) => return ListRead::Waits("the read of the statement list waits".to_owned()),
            Err(r) => return ListRead::Unreadable(format!("the statement list of the tree could not be read: {}", r.word)),
        };
        let Some(output) = output else { return ListRead::Unreadable(format!("the tree has no contract output named {name}")) };
        match direction::read_list(&output.bytes) {
            Ok(list) => ListRead::Read(list),
            Err(why) => ListRead::Unreadable(format!("the statement list does not read: {why:?}")),
        }
    }

    fn list(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: ListArgs = args_of(&verbs::LIST, cx, input)?;
        let place = Some(cx.place);
        // The tree green names when the caller names none: through `queue.status` (published), as the caller reads it.
        let tree = match a.tree {
            Some(t) => t,
            None => match nested::<_, QueueStatusHead>(core, &leaned::QUEUE_STATUS, place, &a.repository) {
                Ok(Nested::Done(s)) => s.green.ok_or_else(|| Refusal::new(words::NOT_CHECKED_HERE, "green names no tree"))?,
                Ok(Nested::Held(held)) => return Ok(Answer::waiting_on(held)),
                Err(r) => return Err(Refusal::new(words::NOT_CHECKED_HERE, format!("the queue's status could not be read: {}", r.word))),
            },
        };
        let list = match Self::read_list_of(core, place, a.repository, tree, DEFAULT_LIST_OUTPUT) {
            ListRead::Read(list) => list,
            ListRead::Waits(why) | ListRead::Unreadable(why) => return Err(Refusal::new(words::NOT_CHECKED_HERE, why)),
        };
        // NAMES[merge-queue]: the last verdict file of the tree is read the same way when a read verb gives it; until
        // then every statement reads "not checked on this tree".
        let statements = listing(&list, &VerdictFile::default(), cx.settings.get(&keys::OFFER_AUTOHARNESS) != Some(&Value::Bool(false)));
        Ok(Answer { output: encode(&Listing { repository: a.repository, tree: Some(tree), statements }), ..Answer::default() })
    }

    fn statement_list(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // The filler's entry is handed the queue's request as the `args` of the frame the Gate made (merge-queue's
        // names, section 1); the place is the queue's act's, judged before this ran.
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable("the frame"))?.args;
        let request: CheckRequest = postcard::from_bytes(&args).map_err(|_| unreadable("the check request"))?;
        let person_sees = text_list(cx, &keys::PERSON_SEES, &tokens::WEAKENING);
        let answer = judge_request(&request, person_sees, |tree, name| Self::read_list_of(core, Some(cx.place), request.repository, tree, name));
        Ok(Answer { output: encode(&answer), ..Answer::default() })
    }
}

/// `queue.status`'s answer, read as far as `green` (its first two fields; the rest is left unread).
#[derive(serde::Deserialize)]
struct QueueStatusHead {
    #[allow(dead_code)]
    head: Option<Id>,
    green: Option<Id>,
}

/// The listing of a statement list with the verdict file of the same tree (pure).
pub fn listing(list: &StatementList, file: &VerdictFile, autoharness: bool) -> Vec<ListedStatement> {
    let rows: std::collections::BTreeMap<(&str, &str), &VerdictRow> = file.rows.iter().map(|r| ((r.statement.file.as_str(), r.statement.symbol.as_str()), r)).collect();
    list.entries
        .iter()
        .map(|e| {
            let row = rows.get(&(e.statement.file.as_str(), e.statement.symbol.as_str())).map(|r| verdict::judged(r));
            let rust = e.statement.file.ends_with(".rs");
            match row {
                Some(r) => ListedStatement {
                    statement: e.statement.clone(),
                    rung: e.rung,
                    bound: e.bound,
                    assumptions: e.assumptions.clone(),
                    verdict: Some(r.verdict),
                    sentence: sentence::sentence(&r),
                    not_said: sentence::not_said(&r),
                    bites: r.bites,
                    next: verdict::next(&r, rust, autoharness),
                },
                None => ListedStatement {
                    statement: e.statement.clone(),
                    rung: e.rung,
                    bound: e.bound,
                    assumptions: e.assumptions.clone(),
                    verdict: None,
                    sentence: sentence::NOT_CHECKED.to_owned(),
                    not_said: Vec::new(),
                    bites: None,
                    next: Next::RunTheCheck,
                },
            }
        })
        .collect()
}

/// How the read of one tree's statement list ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRead {
    Read(StatementList),
    /// The read waits (it was held): the queue asks again with the same request.
    Waits(String),
    /// No list, or one that does not read: the configuration failed.
    Unreadable(String),
}

/// The filler's judgement of one request (pure but for `read`, which reads one tree's list). The same request gives
/// the same answer, and the entry starts no work, so a request asked again starts nothing a second time.
/// - a read that waits: `NoVerdict` (the queue asks again at its next step);
/// - a list that cannot be read: `CouldNotRun` (never a pass, never a red; it waits for `queue.recheck`);
/// - green names no tree: every statement is new, `Pass`;
/// - else `Pass`, with `person_sees` naming each weakening difference the Setting lists. A weakening is held for a
///   person, never a red.
pub fn judge_request(request: &CheckRequest, person_sees: Vec<String>, read: impl Fn(Id, &str) -> ListRead) -> CheckAnswer {
    let name = if request.check.is_empty() { DEFAULT_LIST_OUTPUT } else { request.check.as_str() };
    let answer = |outcome, log: String, person_sees| CheckAnswer {
        tree: request.tree,
        inputs: request.inputs,
        outcome,
        machine: None,
        fence: Fence::default(),
        log: log.into_bytes(),
        outputs: Vec::new(),
        person_sees,
        accepts: 0,
        votes: 0,
    };
    let read_or_end = |tree| match read(tree, name) {
        ListRead::Read(list) => Ok(list),
        ListRead::Waits(why) => Err(answer(CheckOutcome::NoVerdict, why, Vec::new())),
        ListRead::Unreadable(why) => Err(answer(CheckOutcome::CouldNotRun, why, Vec::new())),
    };
    let candidate = match read_or_end(request.tree) {
        Ok(list) => list,
        Err(ended) => return ended,
    };
    let green = match request.green.map(read_or_end) {
        None => StatementList::default(),
        Some(Ok(list)) => list,
        Some(Err(ended)) => return ended,
    };
    let found = direction::differences(&green, &candidate);
    let held = direction::held_for_person(&found, &person_sees);
    let log = found.iter().map(|f| format!("{} {}: {:?}", f.file, f.symbol, f.difference)).collect::<Vec<_>>().join("\n");
    answer(CheckOutcome::Pass, log, held)
}

impl CompiledBody for VerificationBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::LIST {
            self.list(cx, input, core)
        } else if name == &verbs::RAISE {
            self.raise(cx, input, core)
        } else if name == &verbs::TRY_FAULTS {
            self.try_faults(cx, input, core)
        } else if name == &verbs::CAMPAIGN {
            self.campaign(cx, input, core)
        } else if name == &verbs::KEEP_COUNTEREXAMPLE {
            self.keep_counterexample(cx, input, core)
        } else if name == &verbs::STATEMENT_LIST {
            self.statement_list(cx, input, core)
        } else {
            Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no entry {name}")))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no hook {hook}")))
    }
}

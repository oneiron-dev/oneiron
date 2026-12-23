//! The body: the verbs and the filler's entry. It writes no row: a write starts work through another pack's verb
//! (a task, a change, a proposal), as a nested call under the caller's audience; the read and the entry judge.

use crate::declaration::declaration;
use crate::direction;
use crate::forms::*;
use crate::{keys, leaned, sentence, tokens, verbs, verdict, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

// `merge-queue`'s read verb for a tree's named contract output (its published names, section 0, point 1): called at
// the repository's project, in no preset, so this pack's own Grant asks its power. It answers the output the last
// check of that tree left under the name; `None` when the queue holds none.

/// The input of [`QUEUE_CONTRACT_OUTPUT`] as published (`queue.form.contract_output_args`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ContractOutputArgs {
    pub repository: Id,
    pub tree: Id,
    pub name: String,
}

/// The contract output's name when the queue's item names none (`verification`, not `verification:<name>`): the
/// one steady name the filler answers the candidate's list under at every check, so that it is green's list later.
pub const DEFAULT_LIST_OUTPUT: &str = "statements";

pub struct VerificationBody {
    pin: Pin,
    /// The verbs' own declarations, kept beside the pin: every entry the body runs is declared.
    verbs: Vec<core_pack_api::VerbDecl>,
}

impl VerificationBody {
    pub fn new() -> VerificationBody {
        let d = declaration();
        VerificationBody { pin: d.pin(), verbs: d.verbs }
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

impl VerificationBody {
    /// The arguments of one of the pack's verbs, read through the verb's own declaration (kept beside the pin).
    fn args_of<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("no entry {name}")))?;
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| unreadable("the arguments"))
    }
}

/// How a nested call ended, for a body that needs its answer.
enum Nested<T> {
    Done(T),
    Held(HeldAct),
    /// The act ran again and found this inner act applied before, its answer not at hand. It is DONE, once (the
    /// guide, part 4): never a refusal, which would have the caller start the same work a second time.
    DoneBefore,
}

/// A nested call (the verbs it calls read their place from the call or from the input's frame).
fn nested<A: Serialize, T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, place: Option<Place>, args: &A) -> Result<Nested<T>, Refusal> {
    let frame = ActInput { place, args: encode(args), ..ActInput::default() };
    match core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map(Nested::Done).map_err(|_| unreadable(&format!("the answer of {verb}"))),
        InnerCall::Held(held) => Ok(Nested::Held(held)),
        InnerCall::DoneNotAtHand(_) => Ok(Nested::DoneBefore),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// `verification.person_sees` as it holds: a list of the seven tokens. A value that does not read so (an item
/// that is no text, or a word that is none of the seven) reads as the default, all seven: the strictest end
/// (the pack's own rule for the key), never the loosest.
pub fn person_sees(value: Option<&Value>) -> Vec<String> {
    let token = |v: &Value| match v {
        Value::Text(t) if tokens::WEAKENING.contains(&t.as_str()) => Some(t.clone()),
        _ => None,
    };
    match value {
        Some(Value::List(items)) => items.iter().map(token).collect::<Option<Vec<_>>>(),
        _ => None,
    }
    .unwrap_or_else(|| tokens::WEAKENING.iter().map(|t| (*t).to_owned()).collect())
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

/// The skill of the step one rung up to `to`.
fn skill_of(to: Rung) -> &'static str {
    match to {
        Rung::Property => "skills/write-a-property/SKILL.md",
        Rung::Specification => "skills/state-a-specification/SKILL.md",
        Rung::Proof | Rung::Test => "skills/write-a-proof/SKILL.md",
    }
}

fn not_checked(why: String) -> Refusal {
    Refusal::new(words::NOT_CHECKED_HERE, why)
}

/// Where a statement stands, as ROWS say it (never the caller's word): green's tree of the repository, and the
/// statement's entry in that tree's list.
struct Standing {
    tree: Id,
    /// The entry's place in that list.
    index: usize,
    entry: ListedEntry,
}

/// A read that may wait.
enum Read<T> {
    Got(T),
    Waits(HeldAct),
}

/// The tree green names, through `queue.status` (published), read as the caller reads it, at the act's place.
fn green_of(core: &dyn CoreCalls, place: Place, repository: Id) -> Result<Read<Id>, Refusal> {
    match nested::<_, QueueStatusHead>(core, &leaned::QUEUE_STATUS, Some(place), &repository) {
        Ok(Nested::Done(s)) => s.green.map(Read::Got).ok_or_else(|| not_checked("green names no tree".to_owned())),
        Ok(Nested::Held(held)) => Ok(Read::Waits(held)),
        Ok(Nested::DoneBefore) => Err(not_checked("the queue's status was read before and is not at hand: ask again".to_owned())),
        Err(r) => Err(not_checked(format!("the queue's status could not be read: {}", refused_read(&r)))),
    }
}

/// The statement's entry in the list of green's tree. The act stays where it was judged: the repository's rows are
/// read at the act's own place, and a repository that is not this place's answers no list.
fn standing(core: &dyn CoreCalls, cx: &ActContext, repository: Id, statement: &StatementRef) -> Result<Read<Standing>, Refusal> {
    let tree = match green_of(core, cx.place, repository)? {
        Read::Got(tree) => tree,
        Read::Waits(held) => return Ok(Read::Waits(held)),
    };
    let list = match read_list_or_wait(core, Some(cx.place), repository, tree, DEFAULT_LIST_OUTPUT) {
        Err(held) => return Ok(Read::Waits(held)),
        Ok(ListRead::Read(list)) => list,
        Ok(ListRead::Absent) => return Err(not_checked("green's tree has no statement list".to_owned())),
        Ok(ListRead::Waits(why) | ListRead::Unreadable(why)) => return Err(not_checked(why)),
    };
    let entry = list.entries.into_iter().enumerate().find(|(_, e)| e.statement.file == statement.file && e.statement.symbol == statement.symbol);
    let (index, entry) = entry.ok_or_else(|| not_checked(format!("the list of green's tree holds no statement {} in {}", statement.symbol, statement.file)))?;
    if entry.statement.text_digest != statement.text_digest {
        return Err(not_checked(format!("the text of {} in {} is not the one green's list holds", statement.symbol, statement.file)));
    }
    Ok(Read::Got(Standing { tree, index, entry }))
}

/// The one fixed sentence a task says of where its statement is read.
pub const READ_THE_STATEMENT: &str = "read the statement through verification.list at the repository and tree the limits name, under your own sight";

/// The caller's key of the task of one finding (`tasks.create`, `caller_key`): made from what names the finding, the
/// task's fixed line (the verb and its step), the repository, the statement's file, symbol and text digest, and the
/// rung it is worked at. A second run of the same finding names the same key and makes no second task.
fn finding_key(line: &str, repository: Id, statement: &StatementRef, rung: Rung) -> Vec<u8> {
    let parts: [&[u8]; 6] = [line.as_bytes(), &repository.to_stored(), statement.file.as_bytes(), statement.symbol.as_bytes(), &statement.text_digest, &[rung.number()]];
    Id::of(core_pack_api::base::fingerprint::Purpose::new("verification.finding"), &parts).to_stored().to_vec()
}

/// A task of one statement. It holds no word of the repository (no path, no statement's name), so a repository's
/// erase leaves none in a task: it names the list's row by its key (the repository, the tree, the list's name) and
/// the entry by its place and text digest, and says in one fixed sentence what to do. It is written FROM the
/// repository's row (an erase of the repository takes it) under the caller's key of its finding.
#[allow(clippy::too_many_arguments)]
fn task(line: String, objective: String, repository: Id, at: &Standing, rung: Rung, mut limits: Vec<String>, mut read_first: Vec<String>, done_means: Vec<String>) -> TaskCreateArgs {
    let digest: String = at.entry.statement.text_digest.iter().map(|b| format!("{b:02x}")).collect();
    limits.push(format!("entry {} (text digest {digest}) of the list {DEFAULT_LIST_OUTPUT} of repository {} at the tree {} (green when this was asked)", at.index, repository.to_hex(), at.tree.to_hex()));
    read_first.push(READ_THE_STATEMENT.to_owned());
    TaskCreateArgs {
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
        written_from: vec![RowKey::by_id(TABLE_ENTITY, repository)],
        caller_key: Some(finding_key(&line, repository, &at.entry.statement, rung)),
        line,
    }
}

/// A path a tree can hold, of a file an adapter of this build reads: relative, with no `..` step, no backslash, no
/// empty step.
fn test_path_named(path: &str) -> Result<(), Refusal> {
    let steps_hold = !path.is_empty() && !path.starts_with('/') && !path.contains('\\') && path.split('/').all(|s| !s.is_empty() && s != ".." && s != ".");
    if steps_hold && crate::adapters::reads(path) && path.len() <= direction::TEXT_BYTES_AT_MOST {
        Ok(())
    } else {
        Err(Refusal::new(words::TEST_PATH_NOT_IN_TREE, format!("the test path {path:?} names no file a tree can hold")))
    }
}

/// A statement no adapter of this build reads is refused before any task starts.
fn adapter_reads(s: &StatementRef) -> Result<(), Refusal> {
    if crate::adapters::reads(&s.file) {
        Ok(())
    } else {
        Err(Refusal::new(words::NO_ADAPTER, format!("no adapter of this build reads {}", s.file)))
    }
}

/// How many times a finding whose task ended is taken again: once (the brief's section 6, sentence 6).
const TAKEN_AGAIN_AT_MOST: u8 = 1;

/// The caller's key of a finding's attempt: the first attempt's is the finding's key, a later one's is made from it
/// and the attempt's number.
fn attempt_key(first: &[u8], attempt: u8) -> Vec<u8> {
    if attempt == 0 {
        return first.to_vec();
    }
    Id::of(core_pack_api::base::fingerprint::Purpose::new("verification.finding_attempt"), &[first, &[attempt]]).to_stored().to_vec()
}

/// Starts one task through `tasks.create` (at the act's place) and answers its id with the receipt word. A task
/// started before whose answer is not at hand is done, once: the same receipt word and no id. `tasks.create` answers
/// a task that ALREADY STANDS under the finding's key with its state: one that has not ended is answered with
/// `verification.finding_already_worked` and nothing starts; one that ended is followed by the next attempt's key,
/// taken again once; a finding whose attempts all ended is refused (`verification.taken_again_once`).
fn start_task(core: &dyn CoreCalls, args: &TaskCreateArgs, word: Name) -> Result<Answer, Refusal> {
    let first = args.caller_key.clone().unwrap_or_default();
    let mut args = args.clone();
    for attempt in 0..=TAKEN_AGAIN_AT_MOST {
        args.caller_key = Some(attempt_key(&first, attempt));
        let (task, stood, ends_in) = match nested::<_, TaskCreated>(core, &leaned::TASKS_CREATE, None, &args)? {
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => (None, None, word),
            Nested::Done(created) if !created.already_stood => (Some(created.task), None, word),
            Nested::Done(created) if !created.state.is_end() => (Some(created.task), Some(created.state), words::FINDING_ALREADY_WORKED),
            Nested::Done(_) => continue,
        };
        return Ok(Answer { output: encode(&Started { task, stood }), ..Answer::default() }.ending_in(ends_in));
    }
    Err(Refusal::new(words::TAKEN_AGAIN_ONCE, "the finding's task ended, was taken again once, and ended again: a changed statement or another rung is another finding"))
}

/// Why a read of the queue was refused, in words: `queue.no_such_row` is a repository that is not this place's
/// (never "no earlier list", which is an answer of `None`).
fn refused_read(r: &Refusal) -> String {
    if r.word == leaned::QUEUE_NO_SUCH_ROW { format!("the repository is not this place's ({})", r.word) } else { r.word.to_string() }
}

/// Reads a tree's statement list through `merge-queue`'s read verb, nested, under the caller's audience. `Err`: the
/// read is held; a verb waits on it (an act that ends refused would end the held read: nobody would be asked for
/// an act nobody waits for).
fn read_list_or_wait(core: &dyn CoreCalls, place: Option<Place>, repository: Id, tree: Id, name: &str) -> Result<ListRead, HeldAct> {
    let args = ContractOutputArgs { repository, tree, name: name.to_owned() };
    let output: Option<NamedOutput> = match nested(core, &leaned::QUEUE_CONTRACT_OUTPUT, place, &args) {
        Ok(Nested::Done(o)) => o,
        Ok(Nested::Held(held)) => return Err(held),
        Ok(Nested::DoneBefore) => return Ok(ListRead::Waits("the statement list was read before and is not at hand".to_owned())),
        Err(r) => return Ok(ListRead::Unreadable(format!("the statement list of the tree could not be read: {}", refused_read(&r)))),
    };
    Ok(list_of_output(output, name))
}

/// The list a returned output carries. It counts only when its command ended with status 0 and it bears the name
/// asked for, both read before its bytes: a nonzero status with bytes that would read, or another output's name,
/// is a run that could not run (`Unreadable`, so `CouldNotRun`), never a list and never a pass.
pub fn list_of_output(output: Option<NamedOutput>, name: &str) -> ListRead {
    let Some(output) = output else { return ListRead::Absent };
    if output.name != name {
        return ListRead::Unreadable(format!("the queue answered the output {:?}, not {name:?}", output.name));
    }
    if output.status != 0 {
        return ListRead::Unreadable(format!("the command that made {name} ended with status {}", output.status));
    }
    match direction::read_list(&output.bytes) {
        Ok(list) => ListRead::Read(list),
        Err(why) => ListRead::Unreadable(format!("the statement list does not read: {why:?}")),
    }
}

/// The same read for the filler's entry, which cannot wait: a held read is `Waits`, the entry answers `NoVerdict`
/// (done, so the held read stands) and the queue asks again.
fn read_list_of(core: &dyn CoreCalls, place: Option<Place>, repository: Id, tree: Id, name: &str) -> ListRead {
    read_list_or_wait(core, place, repository, tree, name).unwrap_or_else(|_| ListRead::Waits("the read of the statement list waits".to_owned()))
}

impl VerificationBody {
    /// One statement one rung up. The rung it stands at is the list's of green's tree; the caller's `from` only
    /// names the step asked for, and a `from` the list does not bear out is refused.
    fn raise(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: RaiseArgs = self.args_of(&verbs::RAISE, cx, input)?;
        adapter_reads(&a.statement)?;
        let at = match standing(core, cx, a.repository, &a.statement)? {
            Read::Got(at) => at,
            Read::Waits(held) => return Ok(Answer::waiting_on(held)),
        };
        let from = at.entry.rung;
        if a.from != from {
            return Err(Refusal::new(words::NOT_ONE_RUNG_UP, format!("the list of green's tree holds the statement at rung {} ({}), not at rung {}", from.number(), from.word(), a.from.number())));
        }
        let to = from.up().ok_or_else(|| Refusal::new(words::NOT_ONE_RUNG_UP, "a proof is the top rung: nothing to raise it to"))?;
        let limits = vec![format!("cap: {}", a.cap), format!("a solver's limit is counted in: {}", setting_word(cx, &keys::SOLVER_LIMIT_IN))];
        let done = vec![
            format!("the pinned checker gives `holds` at rung {} ({}) on the queue's run", to.number(), to.word()),
            "the result enters as a proposal through queue.enter; if it fails, no file changes and the result says what blocked it".to_owned(),
        ];
        let t = task(format!("raise one statement to a {}", to.word()), format!("one statement one rung up, {} to {}", from.word(), to.word()), a.repository, &at, to, limits, vec![skill_of(to).to_owned()], done);
        start_task(core, &t, words::RAISED)
    }

    /// A fault trial of a statement green's list holds, at the rung the list says (the caller's `rung` is not read).
    fn try_faults(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: FaultArgs = self.args_of(&verbs::TRY_FAULTS, cx, input)?;
        adapter_reads(&a.statement)?;
        let at = match standing(core, cx, a.repository, &a.statement)? {
            Read::Got(at) => at,
            Read::Waits(held) => return Ok(Answer::waiting_on(held)),
        };
        let one_down = setting_word(cx, &keys::BITES_PROOF_RUNG) == "one_rung_down";
        let rung = if at.entry.rung == Rung::Proof && one_down { Rung::Specification } else { at.entry.rung };
        let mut limits = vec![format!("seeded faults: {}", setting_word(cx, &keys::BITES_SEEDED_FAULTS)), format!("tried at rung {} ({})", rung.number(), rung.word())];
        limits.extend(a.fixing_commits.iter().map(|c| format!("the parent of the fixing commit {} is always tried", c.to_hex())));
        let done = vec!["the run's verdict file, kept as a buildcache.result, carries bites (k of n caught)".to_owned()];
        let t = task("try one statement against faults".to_owned(), "count the seeded faults the statement catches".to_owned(), a.repository, &at, rung, limits, vec!["skills/try-a-statement-against-faults/SKILL.md".to_owned()], done);
        start_task(core, &t, words::FAULT_TRIAL_STARTED)
    }

    fn campaign(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CampaignArgs = self.args_of(&verbs::CAMPAIGN, cx, input)?;
        adapter_reads(&a.statement)?;
        let at = match standing(core, cx, a.repository, &a.statement)? {
            Read::Got(at) => at,
            Read::Waits(held) => return Ok(Answer::waiting_on(held)),
        };
        let done = vec![
            "every counterexample comes back replayed as a plain test".to_owned(),
            "the grown corpus is a new blob whose digest enters .oneiron/checks.json as a change".to_owned(),
        ];
        let t = task("fuzz one statement with fresh seeds".to_owned(), "a campaign off the merge path".to_owned(), a.repository, &at, at.entry.rung, vec![format!("budget: {}", a.budget)], Vec::new(), done);
        start_task(core, &t, words::CAMPAIGN_STARTED)
    }

    /// The plain test `replay` wrote, opened as a change and entered. A kept counterexample counts only when it
    /// fails on the tree where its input was found: the change carries that tree (`found_on`) and the input's
    /// digest as FIELDS (`ChangeOpenArgs::counterexample`), and the queue's check of that change (the adapter's
    /// `run` over the pinned tree) is what checks it. A `test_path` that names no file a tree can hold is refused
    /// before anything starts; whether it names a file of `found_on` is read where the tree's files can be read
    /// (`code-history`, not landed: owed). A step done before whose answer is not at hand is done, once: the answer
    /// then names no id of it.
    fn keep_counterexample(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: KeepArgs = self.args_of(&verbs::KEEP_COUNTEREXAMPLE, cx, input)?;
        test_path_named(&a.counterexample.test_path)?;
        let place = Some(cx.place);
        let kept = |change, proposal| Ok(Answer { output: encode(&Kept { change, proposal }), ..Answer::default() }.ending_in(words::COUNTEREXAMPLE_KEPT));
        let intent = format!("keep the counterexample {} as a plain test; it counts only when it fails on the tree where its input was found", a.counterexample.test_path);
        let origin = CounterexampleOrigin { found_on: a.found_on, input_digest: a.counterexample.input_digest };
        let open = ChangeOpenArgs { repository: a.repository, intent, paths: vec![a.counterexample.test_path.clone()], counterexample: Some(origin) };
        let opened: ChangeOpened = match nested(core, &leaned::CODE_CHANGE_OPEN, place, &open)? {
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::Done(o) => o,
            // The change was opened by this act before; its id is not at hand, so this run cannot name it to the
            // queue. It is `code-history`'s row: whoever holds it enters it with `queue.enter`.
            Nested::DoneBefore => return Ok(Answer { output: encode(&Kept { change: None, proposal: None }), ..Answer::default() }.ending_in(words::CHANGE_OPENED_NOT_ENTERED)),
        };
        let enter = QueueEnterArgs { repository: a.repository, change: opened.change, base: opened.base, files: Vec::new(), symbols: Vec::new(), made_by_try: None, made_by_task: None };
        match nested::<_, QueueMoved>(core, &leaned::QUEUE_ENTER, place, &enter)? {
            Nested::Held(held) => Ok(Answer::waiting_on(held)),
            Nested::Done(moved) => kept(Some(opened.change), Some(moved.proposal)),
            Nested::DoneBefore => kept(Some(opened.change), None),
        }
    }

    fn list(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: ListArgs = self.args_of(&verbs::LIST, cx, input)?;
        // The tree green names when the caller names none.
        let tree = match a.tree {
            Some(t) => t,
            None => match green_of(core, cx.place, a.repository)? {
                Read::Got(tree) => tree,
                Read::Waits(held) => return Ok(Answer::waiting_on(held)),
            },
        };
        let list = match read_list_or_wait(core, Some(cx.place), a.repository, tree, DEFAULT_LIST_OUTPUT) {
            Err(held) => return Ok(Answer::waiting_on(held)),
            Ok(ListRead::Read(list)) => list,
            Ok(ListRead::Absent) => return Err(not_checked(format!("the tree has no contract output named {DEFAULT_LIST_OUTPUT}"))),
            Ok(ListRead::Waits(why) | ListRead::Unreadable(why)) => return Err(not_checked(why)),
        };
        // NAMES[merge-queue]: the last verdict file of the tree is read the same way once a check leaves it as a
        // contract output; until then every statement reads "not checked on this tree".
        let statements = listing(&list, &VerdictFile::default(), cx.settings.get(&keys::OFFER_AUTOHARNESS) != Some(&Value::Bool(false)));
        Ok(Answer { output: encode(&Listing { repository: a.repository, tree: Some(tree), statements }), ..Answer::default() })
    }

    fn statement_list(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // The filler's entry is handed the queue's request as the `args` of the frame the Gate made (merge-queue's
        // names, section 1); the place is the queue's act's, judged before this ran.
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable("the frame"))?.args;
        let request: CheckRequest = postcard::from_bytes(&args).map_err(|_| unreadable("the check request"))?;
        let person_sees = person_sees(cx.settings.get(&keys::PERSON_SEES));
        let answer = judge_request(&request, person_sees, |tree, name| read_list_of(core, Some(cx.place), request.repository, tree, name));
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
    // A row joins a statement only when its file, symbol, text digest and rung are the statement's, and no second
    // row bears the same four: a stale row (the text or the rung changed since), or one of two, reads "not checked".
    fn identity(s: &StatementRef, rung: Rung) -> (&str, &str, &[u8; 32], Rung) {
        (s.file.as_str(), s.symbol.as_str(), &s.text_digest, rung)
    }
    let mut rows: std::collections::BTreeMap<_, Vec<&VerdictRow>> = std::collections::BTreeMap::new();
    file.rows.iter().for_each(|r| rows.entry(identity(&r.statement, r.rung)).or_default().push(r));
    list.entries
        .iter()
        .map(|e| {
            let row = rows.get(&identity(&e.statement, e.rung)).and_then(|same| if let [r] = same.as_slice() { Some(verdict::judged(r)) } else { None });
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
    /// The queue holds no list of that tree: no check left one there.
    Absent,
    /// The read waits (it was held): the queue asks again with the same request.
    Waits(String),
    /// The read was refused, or the list does not read: a run that could not run.
    Unreadable(String),
}

/// What the log says when green names no tree: the first list of a repository is its baseline.
pub const ADOPTED_HERE: &str = "adopted here: green names no tree, so the candidate's list is the baseline and nothing is held against an absent list";

/// What the log says when green's tree exists and holds no list under the check's name.
pub const GREEN_HAS_NO_LIST: &str = "green's tree holds no statement list under this check's name (a check renamed, or a check that kept no output): a person is asked";

/// The filler's judgement of one request (pure but for `read`, which reads one tree's list). The same request gives
/// the same answer, and the entry starts no work, so a request asked again starts nothing a second time.
/// - a read that waits: `NoVerdict` (the queue asks again at its next step);
/// - a read that was refused, a list that does not read, and a candidate's tree with no list (the adapter's `list`
///   did not run on it): `CouldNotRun` (never a pass, never a red; it waits for `queue.recheck`). A FIRST check with
///   no list kept yet answers the same, never an adoption: the producer of a candidate's first list is the queue's
///   (the adapter's `list` run as a command of the repository's plan, which needs the pack `sandbox-runner`, G23);
///   this filler judges lists and makes none;
/// - green names no tree (`request.green` is `None`: the repository adopts the check with this candidate): the
///   candidate's list is the baseline, `Pass`, nothing held (but a file it could not read), and the log says
///   "adopted here". That is the ONLY adoption with nothing held;
/// - green's tree exists and has NO list under the name (a renamed check, a green whose check kept no output):
///   `Pass` with `tokens::GREEN_HAS_NO_LIST` last in `person_sees`: a person is asked;
/// - else `Pass`, with `person_sees` naming each weakening difference the Setting lists. A weakening is held for a
///   person, never a red.
/// Every `Pass` answers the candidate's list in `outputs` under the same name, so that the queue keeps it for this
/// tree: it is green's list when this tree is green.
pub fn judge_request(request: &CheckRequest, person_sees: Vec<String>, read: impl Fn(Id, &str) -> ListRead) -> CheckAnswer {
    let name = if request.check.is_empty() { DEFAULT_LIST_OUTPUT } else { request.check.as_str() };
    let answer = |outcome, log: String, person_sees, outputs| CheckAnswer {
        tree: request.tree,
        inputs: request.inputs,
        outcome,
        machine: None,
        fence: Fence::default(),
        log: log.into_bytes(),
        outputs,
        person_sees,
        accepts: 0,
        votes: 0,
    };
    let ended = |outcome, why: String| answer(outcome, why, Vec::new(), Vec::new());
    let candidate = match read(request.tree, name) {
        ListRead::Read(list) => list,
        ListRead::Absent => return ended(CheckOutcome::CouldNotRun, format!("the candidate's tree has no contract output named {name}: no list of its statements was made")),
        ListRead::Waits(why) => return ended(CheckOutcome::NoVerdict, why),
        ListRead::Unreadable(why) => return ended(CheckOutcome::CouldNotRun, why),
    };
    let kept = vec![NamedOutput { name: name.to_owned(), status: 0, bytes: encode(&candidate) }];
    // Against no list, the candidate's own Cargo files are the baseline: an adoption holds nothing for them.
    let none = StatementList { cargo_files: candidate.cargo_files.clone(), ..StatementList::default() };
    let against_none = || direction::held_for_person(&direction::differences(&none, &candidate), &person_sees);
    let green = match request.green.map(|tree| read(tree, name)) {
        None => return answer(CheckOutcome::Pass, ADOPTED_HERE.to_owned(), against_none(), kept),
        Some(ListRead::Absent) => {
            let held = against_none().into_iter().chain([tokens::GREEN_HAS_NO_LIST.to_owned()]).collect();
            return answer(CheckOutcome::Pass, GREEN_HAS_NO_LIST.to_owned(), held, kept);
        }
        Some(ListRead::Read(list)) => list,
        Some(ListRead::Waits(why)) => return ended(CheckOutcome::NoVerdict, why),
        Some(ListRead::Unreadable(why)) => return ended(CheckOutcome::CouldNotRun, why),
    };
    let found = direction::differences(&green, &candidate);
    let held = direction::held_for_person(&found, &person_sees);
    let log = found.iter().map(|f| format!("{} {}: {:?}", f.file, f.symbol, f.difference)).collect::<Vec<_>>().join("\n");
    answer(CheckOutcome::Pass, log, held, kept)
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

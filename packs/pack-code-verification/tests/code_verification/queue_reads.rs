//! The REAL queue (`pack-merge-queue`, landed) in a rooted vault through the base host, with this pack installed as
//! a filler of its port `queue.check`. Two test packs stand where packs that are not built would stand:
//! - `code`: the queue's own stand-in of `code-history` (its file `tests/queue/code_stand_in.rs`, read in place, not
//!   copied): a repository's row (`code.repository`, an Entity of Memory's), its pointers and its commits;
//! - `lister`: IN THE PLACE OF the producer of a tree's statement list (the adapter's `list` run as a command of the
//!   repository's plan behind `sandbox-runner`, G23): it fills `queue.check` and answers `Pass` with the list a test
//!   handed it for the tree, as the contract output `statements`. It judges nothing; this pack's entry judges.
//! The queue keeps the lister's output for the tree after its answer; green's list is the one it kept for the tree
//! green names. Nothing is given by hand: every pack is installed with the core's verb, every step is a tick.

use super::code_stand_in::{self, CodeStandIn, POINTER_ADVANCE, PointerAdvanceArgs, PointerAdvanced, REGISTER, RegisterArgs, commit_id};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_code_verification::forms::{StatementList, encode};
use pack_merge_queue::forms::{CheckAnswer, CheckOutcome, CheckRequest, EnterArgs, Fence, Moved, NamedOutput, Status, StatusArgs};
use pack_merge_queue::{keys, port};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("pack_code_verification.real_queue");

pub fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The repository's project.
pub fn home() -> Place {
    Place::whole_world(id("the repository's project"))
}

/// The commit both pointers name before the first change.
pub fn base() -> Id {
    id("the base commit")
}

pub const LISTER: Name = Name::new("lister");
const LISTER_CHECK: Name = Name::new("lister.list");
/// The one name both the producer and this pack's entry give a tree's statement list.
pub const STATEMENTS: &str = "statements";

fn lister_declaration() -> Declaration {
    let mut d = Declaration::new(LISTER, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(LISTER_CHECK, port::FORM_REQUEST, port::FORM_ANSWER).filling(port::CHECK, port::RUN)];
    d.ports_filled = vec![port::CHECK];
    d.grant_asked.powers = [LISTER_CHECK].into_iter().collect();
    d
}

/// The lists the producer answers, by tree.
pub type Lists = Arc<Mutex<Vec<(Id, Vec<u8>)>>>;

struct Lister {
    pin: Pin,
    lists: Lists,
}

impl CompiledBody for Lister {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request: CheckRequest = decode(&decode::<ActInput>(input).args);
        let list = self.lists.lock().expect("one test at a time").iter().find(|(tree, _)| *tree == request.tree).map(|(_, bytes)| bytes.clone());
        let (outcome, outputs) = match list {
            Some(bytes) => (CheckOutcome::Pass, vec![NamedOutput { name: STATEMENTS.into(), status: 0, bytes }]),
            None => (CheckOutcome::CouldNotRun, Vec::new()),
        };
        let answer = CheckAnswer { tree: request.tree, inputs: request.inputs, outcome, machine: None, fence: Fence { name: String::new(), proved: false }, log: Vec::new(), outputs, person_sees: Vec::new(), accepts: 0, votes: 0 };
        Ok(Answer { output: encode(&answer), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The queue's stand-in of `code-history` with ONE verb more, `code.change.open` (this pack's reading of the brief's
/// line, `forms::ChangeOpenArgs`; NAMES[code-history]): it opens a change on green's tree under one id made from
/// its arguments and answers it with that base. The other verbs are the stand-in's own.
fn code_declaration() -> Declaration {
    let mut d = code_stand_in::declaration();
    let form = |last: &str| Name::parse(&format!("code.form.{last}")).expect("a name");
    let open = VerbDecl::write(pack_code_verification::leaned::CODE_CHANGE_OPEN, form("args"), form("answer"), core_pack_api::decls::checkin::classes::REVERSIBLE_WORK, core_pack_api::Undo::Unstated, &[Name::new("code.rows")]);
    d.verbs.push(VerbDecl { place: core_pack_api::PlaceFrom::Input, ..open });
    d
}

struct Code {
    pin: Pin,
    stand_in: CodeStandIn,
    green: Arc<Mutex<Id>>,
}

impl CompiledBody for Code {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &pack_code_verification::leaned::CODE_CHANGE_OPEN {
            return self.stand_in.call(name, cx, view, input, core);
        }
        let open: mine::ChangeOpenArgs = decode(&decode::<ActInput>(input).args);
        let change = Id::of(TEST, &[b"an opened change", &encode(&open)]);
        Ok(Answer { output: encode(&mine::ChangeOpened { change, base: *self.green.lock().expect("one test at a time") }), ..Answer::default() })
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.stand_in.hook(hook, cx, view, point)
    }
}

/// A vault with the real queue, a repository at [`home`] and green naming a tree whose list the queue keeps.
pub struct RealQueue {
    pub vault: Vault,
    pub repository: Id,
    pub green: Id,
    pub lists: Lists,
    /// The tree the stand-in's `code.change.open` opens a change on.
    pub opens_on: Arc<Mutex<Id>>,
}

/// The frame of a call of a verb that reads its place from the input.
pub fn frame<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: encode(args), ..ActInput::default() }
}

/// The Owner's call at the repository's project, done.
pub fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), frame(args, home()), home()), &verb).0)
}

/// The queue's two lists of checks, at the vault.
pub fn set_checks(vault: &mut Vault, fast: &[&str]) {
    let texts = Value::List(fast.iter().map(|item| Value::Text((*item).to_owned())).collect());
    done(vault.set(None, keys::CHECKS_FAST, texts), &keys::CHECKS_FAST);
}

/// Ticks a second and a half apart: the queue takes a repository's next step after `queue.drive.every`.
pub fn run(vault: &mut Vault, ticks: usize) {
    for _ in 0..ticks {
        vault.tick_after(1_500);
    }
}

pub fn status(vault: &mut Vault, repository: Id) -> Status {
    owner(vault, pack_merge_queue::verbs::STATUS, &StatusArgs { repository })
}

impl RealQueue {
    /// The change `name` made on `parent`, its tree's list handed to the producer, entered through `queue.enter`
    /// and run through the queue's own steps. Answers the tree.
    pub fn land(&mut self, name: &str, parent: Id, list: &StatementList) -> Id {
        let tree = commit_id(self.repository, parent, &[id(name)]);
        self.lists.lock().expect("one test at a time").push((tree, encode(list)));
        let enter = EnterArgs { repository: self.repository, change: id(name), base: parent, files: vec![id(&format!("the file of {name}"))], symbols: Vec::new(), made_by_try: None, made_by_task: None };
        let _: Moved = owner(&mut self.vault, pack_merge_queue::verbs::ENTER, &enter);
        run(&mut self.vault, 10);
        tree
    }
}

/// Installs the code stand-in, `tasks`, the real queue, the producer and this pack (the core's verb, one each), and
/// lands one change with only the producer in the fast list: green then names its tree, and the queue keeps `list`
/// for it under `statements`.
pub fn with_green(list: &StatementList) -> RealQueue {
    let lists = Lists::default();
    let opens_on = Arc::new(Mutex::new(base()));
    let build = Build::default()
        .with_pack(code_declaration(), Code { pin: code_declaration().pin(), stand_in: CodeStandIn::new(), green: Arc::clone(&opens_on) })
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_merge_queue::declaration(), pack_merge_queue::body())
        .with_pack(lister_declaration(), Lister { pin: lister_declaration().pin(), lists: Arc::clone(&lists) })
        .with_pack(pack_code_verification::declaration(), pack_code_verification::body());
    let mut vault = Vault::open(build);
    for pack in [code_declaration(), pack_tasks::declaration(), pack_merge_queue::declaration(), lister_declaration(), pack_code_verification::declaration()] {
        vault.install(&pack);
    }
    vault.never_ask_for_reversible_work();
    set_checks(&mut vault, &["lister"]);
    let repository: Id = owner(&mut vault, REGISTER, &RegisterArgs { name: "a repository".into() });
    for pointer in ["head", "green"] {
        let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: pointer.into(), expected: None, to: base() });
    }
    let mut queue = RealQueue { vault, repository, green: base(), lists, opens_on };
    queue.green = queue.land("the first change", base(), list);
    *queue.opens_on.lock().expect("one test at a time") = queue.green;
    assert_eq!(status(&mut queue.vault, repository).green, Some(queue.green), "green names the first change's tree");
    queue
}

// THE FILLER AGAINST THE REAL QUEUE.

use pack_code_verification::forms as mine;
use pack_merge_queue::forms::{CheckPhase, ContractOutputArgs, ProposalState};

fn plus_one(list: &StatementList) -> StatementList {
    let file = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn merge_rows_commute() {\n        assert_eq!(merge(1, 2), merge(2, 1));\n    }\n    #[test]\n    fn merge_is_total() {\n        merge(0, 0);\n    }\n}\n";
    let grown = pack_code_verification::adapters::list(&[("src/merge.rs".to_owned(), file.to_owned())], &pack_code_verification::adapters::ToolPins::default());
    assert!(grown.entries.len() == list.entries.len() + 1, "one statement added");
    grown
}

fn green_list() -> StatementList {
    let file = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn merge_rows_commute() {\n        assert_eq!(merge(1, 2), merge(2, 1));\n    }\n}\n";
    pack_code_verification::adapters::list(&[("src/merge.rs".to_owned(), file.to_owned())], &pack_code_verification::adapters::ToolPins::default())
}

/// The verdict of this pack's item on `tree`, as the queue keeps it, and the proposal of the change `name`.
fn verdict_and_proposal(q: &mut RealQueue, tree: Id, name: &str) -> (Option<(CheckOutcome, Fence, Vec<String>)>, (ProposalState, Vec<String>)) {
    let seen = status(&mut q.vault, q.repository);
    let verdict = seen.verdicts.iter().find(|row| row.tree == tree && row.item == "verification").map(|row| (row.outcome, row.fence.clone(), row.person_sees.clone()));
    let proposal = seen.proposals.iter().find(|row| row.change == id(name)).map(|row| (row.state, row.held_for.clone())).expect("the change was entered");
    (verdict, proposal)
}

/// One request and one answer of the port, and the queue's verbs this pack calls, spelled in `src/forms.rs`, are
/// the landed queue's own, byte for byte: `CheckRequest` and `CheckAnswer`, `ContractOutputArgs` and its answer
/// `Option<NamedOutput>`, `EnterArgs` (with `made_by_task` at its end) and `Moved`.
#[test]
fn the_ports_request_and_answer_and_the_queues_verbs_forms_are_the_queues_byte_for_byte() {
    let (tree, base, inputs) = (id("a tree"), id("a base"), id("the inputs"));
    let theirs = CheckRequest { repository: id("r"), tree, base, green: Some(base), inputs, phase: CheckPhase::Slow, check: "statements".into(), fast: vec!["lister".into()], slow: vec!["verification".into()], network: Name::new("none"), critics: 2, votes: 64 };
    let ours = mine::CheckRequest { repository: id("r"), tree, base, green: Some(base), inputs, phase: mine::CheckPhase::Slow, check: "statements".into(), fast: vec!["lister".into()], slow: vec!["verification".into()], network: Name::new("none"), critics: 2, votes: 64 };
    assert_eq!(encode(&ours), encode(&theirs), "the request");
    let output = NamedOutput { name: STATEMENTS.into(), status: 3, bytes: b"a list".to_vec() };
    let theirs = CheckAnswer { tree, inputs, outcome: CheckOutcome::NoVerdict, machine: Some(base), fence: Fence { name: "a fence".into(), proved: false }, log: b"log".to_vec(), outputs: vec![output.clone()], person_sees: vec!["statement_removed".into()], accepts: 1, votes: 2 };
    let our_output = mine::NamedOutput { name: STATEMENTS.into(), status: 3, bytes: b"a list".to_vec() };
    let ours = mine::CheckAnswer { tree, inputs, outcome: mine::CheckOutcome::NoVerdict, machine: Some(base), fence: mine::Fence { name: "a fence".into(), proved: false }, log: b"log".to_vec(), outputs: vec![our_output.clone()], person_sees: vec!["statement_removed".into()], accepts: 1, votes: 2 };
    assert_eq!(encode(&ours), encode(&theirs), "the answer");
    assert_eq!(encode(&pack_code_verification::ContractOutputArgs { repository: id("r"), tree, name: STATEMENTS.into() }), encode(&ContractOutputArgs { repository: id("r"), tree, name: STATEMENTS.into() }));
    assert_eq!(encode(&Some(our_output)), encode(&Some(output)));
    assert_eq!(encode(&None::<mine::NamedOutput>), [0], "no list yet: the byte 0");
    let enter = EnterArgs { repository: id("r"), change: id("c"), base, files: vec![tree], symbols: vec![inputs], made_by_try: None, made_by_task: None };
    let ours = mine::QueueEnterArgs { repository: id("r"), change: id("c"), base, files: vec![tree], symbols: vec![inputs], made_by_try: None, made_by_task: None };
    assert_eq!(encode(&ours), encode(&enter), "queue.enter's request");
    for (state, theirs) in [(mine::ProposalState::Queued, ProposalState::Queued), (mine::ProposalState::HeldForPerson, ProposalState::HeldForPerson), (mine::ProposalState::Withdrawn, ProposalState::Withdrawn)] {
        assert_eq!(encode(&mine::QueueMoved { proposal: tree, state }), encode(&Moved { proposal: tree, state: theirs }));
    }
}

/// THE FILLER IN THE REAL QUEUE'S OWN STEP, with no Grant given by hand: this pack installed as a filler of
/// `queue.check` and named in the queue's fast list, a change entered through `queue.enter`; the queue's step asks
/// the entry, whose nested `queue.contract.output` reads of the candidate's list and of green's are DONE under the
/// queue's own Grant and the filler's (which names the read and the core's read power; without the read power both
/// reads are refused `queue.no_such_row` and the check could not run). A candidate that only adds a statement
/// passes with nothing held and lands; the verdict's fence is not proved (a filler's never is).
#[test]
fn the_real_queue_asks_the_filler_named_in_its_fast_list_and_a_change_that_adds_a_statement_lands() {
    let mut q = with_green(&green_list());
    set_checks(&mut q.vault, &["lister", "verification"]);
    let grown = plus_one(&green_list());
    let tree = q.land("a change that adds a statement", q.green, &grown);
    let (verdict, proposal) = verdict_and_proposal(&mut q, tree, "a change that adds a statement");
    assert_eq!(verdict, Some((CheckOutcome::Pass, Fence { name: String::new(), proved: false }, Vec::new())), "the entry read both lists through the queue");
    assert_eq!(proposal, (ProposalState::Green, Vec::new()));
}

/// Each weakening is held for a person, through the real queue: a candidate whose list removes green's statement
/// passes with `statement_removed` in `person_sees`, and the queue holds the change for a person with that token;
/// with `verification.person_sees` narrowed to `rung_lowered`, the same removal is not held and lands.
#[test]
fn a_weakening_is_held_for_a_person_by_the_real_queue_and_the_setting_narrows_what_is_held() {
    let mut q = with_green(&green_list());
    set_checks(&mut q.vault, &["lister", "verification"]);
    let tree = q.land("a change that removes the statement", q.green, &StatementList::default());
    let (verdict, proposal) = verdict_and_proposal(&mut q, tree, "a change that removes the statement");
    assert_eq!(verdict.map(|v| (v.0, v.2)), Some((CheckOutcome::Pass, vec!["statement_removed".to_owned()])));
    assert_eq!(proposal.0, ProposalState::HeldForPerson, "{proposal:?}");
    assert!(proposal.1.iter().any(|token| token == "statement_removed"), "the queue names the weakening: {proposal:?}");

    let mut q = with_green(&green_list());
    set_checks(&mut q.vault, &["lister", "verification"]);
    let narrowed = Value::List(vec![Value::Text("rung_lowered".into())]);
    done(q.vault.set_signed(None, pack_code_verification::keys::PERSON_SEES, narrowed), &Name::new("setting.set"));
    let tree = q.land("a change that removes the statement", q.green, &StatementList::default());
    let (verdict, proposal) = verdict_and_proposal(&mut q, tree, "a change that removes the statement");
    assert_eq!(verdict.map(|v| (v.0, v.2)), Some((CheckOutcome::Pass, Vec::new())), "the Setting is read");
    assert_eq!(proposal, (ProposalState::Green, Vec::new()));
}

/// One task per finding: the three task verbs call `tasks.create` with a caller's key made from what names the
/// finding (the verb, the repository, the statement's file, symbol and text digest, and the rung), so a second run
/// of the same raise makes NO second task: the tasks pack answers the standing task (`Created.already_stood`), and
/// one task holds the cap. A raise of another finding (a fault trial of the same statement) is another task.
#[test]
fn a_second_run_of_the_same_raise_makes_no_second_task() {
    use pack_code_verification::forms::{FaultArgs, RaiseArgs, Rung, Started};
    let mut q = with_green(&green_list());
    let statement = green_list().entries.remove(0).statement;
    let raise = RaiseArgs { repository: q.repository, statement: statement.clone(), from: Rung::Test, cap: "stand-in cap of one hour".into() };
    let first: Started = owner(&mut q.vault, pack_code_verification::verbs::RAISE, &raise);
    let second: Started = owner(&mut q.vault, pack_code_verification::verbs::RAISE, &raise);
    assert!(first.task.is_some());
    assert_eq!(second.task, first.task, "the standing task");
    let tasks = q.vault.tables_holding(b"raise one statement to a property");
    q.vault.reopen();
    assert_eq!(tasks.len(), 1, "one task's rows: {tasks:?}");
    let fault = FaultArgs { repository: q.repository, statement, rung: Rung::Test, fixing_commits: Vec::new() };
    let trial: Started = owner(&mut q.vault, pack_code_verification::verbs::TRY_FAULTS, &fault);
    assert_ne!(trial.task, first.task, "another finding, another task");
}

/// A finding whose task ENDED is raised again as a new attempt (the brief's section 6, sentence 6: "taken again
/// once"), and a finding whose task stands ends the act in a word of its own, answering the standing task: raise,
/// the task ends failed, raise again (a new task), raise a third time while the second is open (the standing one,
/// said so).
#[test]
fn a_raise_whose_task_failed_starts_a_new_task_and_one_whose_task_stands_says_so() {
    use pack_code_verification::forms::{RaiseArgs, Rung, Started};
    let mut q = with_green(&green_list());
    let statement = green_list().entries.remove(0).statement;
    let raise = RaiseArgs { repository: q.repository, statement, from: Rung::Test, cap: "stand-in cap of one hour".into() };
    let verb = pack_code_verification::verbs::RAISE;
    let raise_once = |vault: &mut Vault| {
        let (output, receipt) = done(vault.owner_frame(verb.clone(), frame(&raise, home()), home()), &verb);
        (decode::<Started>(&output).task, receipt.word.map(|w| w.to_string()))
    };
    let (first, word) = raise_once(&mut q.vault);
    assert_eq!(word.as_deref(), Some("verification.raised"));
    let first = first.expect("the first task");
    let fail = pack_tasks::forms::NoteArgs { task: first, text: "stand-in: the checker did not hold".into(), attempt: None };
    done(q.vault.owner_frame(pack_tasks::verbs::FAIL, ActInput { args: encode(&fail), ..ActInput::default() }, home()), &pack_tasks::verbs::FAIL);
    let (second, word) = raise_once(&mut q.vault);
    let second = second.expect("the second task");
    assert_ne!(second, first, "a failed task is not answered as raised: a new task starts");
    assert_eq!(word.as_deref(), Some("verification.raised"), "a new attempt is a raise");
    let (third, word) = raise_once(&mut q.vault);
    assert_eq!(third, Some(second), "the standing task");
    assert_eq!(word.as_deref(), Some("verification.finding_already_worked"), "said so");
}

/// A kept counterexample is ENTERED in the real queue: `verification.keep_counterexample` opens the change (the
/// stand-in of `code-history`) and enters it through the real `queue.enter`; the proposal it answers is the one the
/// queue's status shows, at the change it opened, on green's tree.
#[test]
fn a_kept_counterexample_is_entered_as_a_proposal_of_the_real_queue() {
    let mut q = with_green(&green_list());
    let keep = mine::KeepArgs { repository: q.repository, found_on: q.green, counterexample: mine::Counterexample { input_digest: [7; 32], test_path: "tests/kept_merge_case.rs".into() } };
    let kept: mine::Kept = owner(&mut q.vault, pack_code_verification::verbs::KEEP_COUNTEREXAMPLE, &keep);
    let (change, proposal) = (kept.change.expect("the change opened"), kept.proposal.expect("the proposal entered"));
    let seen = status(&mut q.vault, q.repository);
    let row = seen.proposals.iter().find(|row| row.proposal == proposal).expect("the queue holds the proposal");
    assert_eq!((row.change, row.base), (change, q.green));
}

/// An erase of the repository takes what the queue keeps of this pack's checks with it: the verdict of the
/// `verification` item and the statement list kept as its named output are written from the repository's row. The
/// queue keeps the list as LARGE BYTES of its row: the list's own bytes are found there before the erase, and after
/// the Owner's erase no stored large bytes and no stored row hold them, and no row of the queue's is left.
#[test]
fn an_erase_of_the_repository_takes_the_verdicts_and_the_large_bytes_of_its_lists() {
    let mut q = with_green(&green_list());
    set_checks(&mut q.vault, &["lister", "verification"]);
    let grown = plus_one(&green_list());
    let tree = q.land("a change that adds a statement", q.green, &grown);
    assert!(verdict_and_proposal(&mut q, tree, "a change that adds a statement").0.is_some(), "the verdict stands before the erase");
    // The added statement's name is in the candidate's list alone: the queue keeps the list as large bytes of its
    // `queue.contract` row (pack-merge-queue's verdicts.rs, use_blob); the scan of the large bytes comes first.
    let in_large_bytes = |vault: &mut Vault| {
        let files = vault.large_bytes_holding(b"merge_is_total");
        vault.reopen();
        files
    };
    let in_rows = |vault: &mut Vault| {
        let tables = vault.tables_holding(b"merge_is_total");
        vault.reopen();
        tables
    };
    let before = in_large_bytes(&mut q.vault);
    assert!(before.iter().any(|file| file.contains("queue.")), "the list's own bytes sit in the large bytes of the queue's row: {before:?}");
    q.vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, q.repository), home());
    assert_eq!(in_large_bytes(&mut q.vault), Vec::<String>::new(), "no stored large bytes hold the list after the erase");
    assert_eq!(in_rows(&mut q.vault), Vec::<String>::new(), "no row holds a word of the list after the erase");
    let queue_rows = q.vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("queue.")).map(|(key, _)| key.table.to_string()).collect::<Vec<_>>();
    q.vault.reopen();
    assert_eq!(queue_rows, Vec::<String>::new(), "no row of the queue's outlives the repository");
}

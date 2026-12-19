use core_gate::{
    core_body::{
        part_a::{memory, pack, setting},
        part_b::{grant, machine},
    },
    effect::{LookUp, OutsidePort, SendOutcome, WireRequest},
    types::{CallAnswer, HeldId, LocalRunner, Receipt, ReceiptEnd},
};
use core_pack_api::{
    ActInput, FarAnswer,
    base::{
        fingerprint::{Id, Purpose},
        register::{Name, Refusal},
    },
    decls::{
        grant::{Holder, Reach, powers},
        setting::Value,
    },
    rows::scope::{Moment, Place},
    runner::{IMPORT_NOT_NAMED, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep},
};
use host_native_tools::{Assignment, CallerPort, NativeToolRunner, ToolAction};
use host_node::{forms::Forms, program::fenced_runner_with_forms};
use pack_code_mode::{
    forms::{self, CodeSource, Execute, RunAnswer, RunNamed, RunState, RunStatus},
    typed_prepare::ProgramLanguage,
    verbs as code,
};
use pack_notes::{
    forms as notes,
    note_kinds::{Extraction, Level, Retention},
    verbs as note,
};
use pack_program::{
    forms::{LandState, LandingSeen, ProcessRequest, RunArgs, RunSeen, State},
    verbs as program,
};
use pack_tasks::{
    forms::{AssignArgs, CreateArgs, Created, Moved, TaskRef, TaskSeen, TaskState},
    verbs as tasks,
};
use proofs_host::{Build, LetIn, Machine, Vault, done};
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

// The JS host and sandbox supervisor start children. Avoid overlapping those
// with another test's vault close/reopen (inherited keystore file locks).
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .env_clear()
        .current_dir(dir)
        .args([
            "-c",
            "user.name=B",
            "-c",
            "user.email=b@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

// Neither the command nor any pair of a builder's run may name a socket or a key.
const NEVER_CARRIED: [&str; 14] = [
    ".sock",
    "/.ssh",
    "oneiron_keys",
    "oneiron_door",
    "oneiron_as",
    "oneiron_session",
    "ssh_auth_sock",
    "/keys/",
    "oneiron_key",
    "private_key",
    "key_path",
    "sockets:",
    "id_rsa",
    "id_ed25519",
];

fn carries_no_secret(asked: &ProcessRequest) {
    let pairs = asked.env.iter().flat_map(|(k, v)| [k, v]);
    for text in std::iter::once(&asked.command).chain(pairs) {
        let lower = text.to_lowercase();
        assert!(!NEVER_CARRIED.iter().any(|s| lower.contains(s)), "{text}");
    }
    for (key, _) in &asked.env {
        assert!(
            !key.ends_with("KEY_DIR") && !key.contains("SOCKET"),
            "{key}"
        );
    }
}

// program.process for this rooted machine: take the tree snapshot before running,
// hand the pack's exact request to the host sandbox, and return its actual output.
struct LocalProcess;
impl OutsidePort for LocalProcess {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        assert_eq!(wire.act, act);
        assert_eq!(wire.destination, pack_program::HOST);
        let asked: ProcessRequest = serde_json::from_slice(&wire.payload).unwrap();
        assert!(asked.tree && asked.fenced && !asked.owners && asked.admit.is_empty());
        carries_no_secret(&asked);
        let repo = Path::new(&asked.worktree);
        let head = git(repo, &["rev-parse", "HEAD"]);
        let dirty = !git(repo, &["status", "--porcelain"]).is_empty();
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let now = Instant::now();
        let mut child = Command::new(env!("CARGO_BIN_EXE_native-tools-sandbox"))
            .arg(scratch.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&wire.payload)
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "sandbox: {:?}", out.status);
        let mut receipt: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(receipt["fence"], "host.fence.linux_landlock_run");
        assert_eq!(receipt["admitted"], "");
        let common = git(
            repo,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        );
        assert_eq!(
            receipt["carried"],
            format!("git:{common} tmp:{}", scratch.path().display())
        );
        receipt["millis"] = json!(now.elapsed().as_millis());
        receipt["tree"] = json!({"commit":head, "changed":dirty});
        if receipt["exit"] != 0 {
            eprintln!("sandbox receipt: {receipt}");
        }
        let answer = FarAnswer {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&receipt).unwrap(),
        };
        SendOutcome::Sent {
            answer: answer.encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

// memory.erase requires a frame with an explicit place. The builder never supplies
// a frame. Exercise the same guarded effect on a probe row at the call's place.
mod probe {
    use super::{Name, Refusal};
    use core_pack_api::{
        ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version,
        decls::checkin::{classes, effects},
        rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View},
    };
    pub const READ: Name = Name::new("probe.read");
    pub const REMOVE: Name = Name::new("probe.remove");
    pub const PUT: Name = Name::new("probe.put");
    const ROW: Name = Name::new("probe.row");
    const WRITE: Name = Name::new("probe.write");
    const UNIT: Name = Name::new("probe.unit");
    pub fn key() -> RowKey {
        RowKey::new(ROW, b"example".to_vec())
    }

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds.push(KindDecl::new(ROW, ROW, Shape::Table));
        d.effects.push(EffectDecl {
            name: WRITE,
            guarded: false,
        });
        d.verbs.push(VerbDecl::read(READ, UNIT, UNIT));
        d.verbs.push(VerbDecl::write(
            PUT,
            UNIT,
            UNIT,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[WRITE],
        ));
        d.verbs.push(VerbDecl {
            place: PlaceFrom::Call,
            ..VerbDecl::write(
                REMOVE,
                UNIT,
                UNIT,
                classes::ERASE,
                Undo::OneWay,
                &[effects::ERASE],
            )
        });
        d
    }

    pub struct Probe;
    impl CompiledBody for Probe {
        fn pin(&self) -> Pin {
            declaration().pin()
        }
        fn call(
            &self,
            verb: &Name,
            cx: &ActContext,
            view: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let batch = if verb == &PUT {
                Batch::new().put(Draft::of(key(), ROW, cx.place, &cx.act))
            } else if verb == &REMOVE {
                assert!(
                    view.get(&key()).is_some(),
                    "the remove applies exactly once"
                );
                Batch::new().delete(key())
            } else {
                assert_eq!(verb, &READ);
                Batch::new()
            };
            Ok(Answer {
                batch,
                ..Default::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            // The declaration names no hook, so there is never an outcome to give.
            Ok(Vec::new())
        }
    }
}

// A guest can run without making any imports. Count starts at the real runner boundary.
struct CountStarts {
    runner: Box<dyn LocalRunner>,
    starts: Arc<AtomicUsize>,
}

impl LocalRunner for CountStarts {
    fn start(
        &mut self,
        act: [u8; 32],
        instance: RunnerInstance,
        start: &RunnerStart,
        code: &[u8],
    ) -> RunnerStep {
        self.starts.fetch_add(1, Ordering::Relaxed);
        self.runner.start(act, instance, start, code)
    }

    fn resume(&mut self, act: [u8; 32], resume: &RunnerResume) -> RunnerStep {
        self.runner.resume(act, resume)
    }

    fn drop_guest(&mut self, act: [u8; 32], drop: &RunnerDrop) {
        self.runner.drop_guest(act, drop);
    }
}

fn rooted(starts: Arc<AtomicUsize>, process: Arc<dyn OutsidePort + Send + Sync>) -> Vault {
    let build = Build::default()
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_program::declaration(), pack_program::body())
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(probe::declaration(), probe::Probe);
    // Build alone has no slot for a process port. Open the test machine with
    // both ports before installing anything or enrolling the builder.
    let machine = Machine::new();
    let mut opening = machine.opening();
    opening.compiled = build.compiled.clone();
    opening.bodies = build.bodies.clone();
    opening.forms = vec![
        pack_code_mode::forms,
        pack_tasks::forms,
        pack_program::forms,
        pack_notes::forms,
    ];
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &opening.compiled,
        &opening.forms,
    );
    opening.ports.runner = Some(Box::new(CountStarts {
        runner: fenced_runner_with_forms(Arc::new(forms)).unwrap(),
        starts,
    }));
    opening.ports.outside.insert(pack_program::PORT, process);
    let mut v = Vault::open(build.clone());
    *v.host() = proofs_host::open(opening);
    v.machine = machine;
    for declaration in &build.compiled {
        v.install(declaration);
    }
    v.never_ask_for_reversible_work();
    v
}

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("native_tools.test"), &[label]))
}

fn enroll(v: &mut Vault, table: Place, work: Place) -> LetIn {
    let b = v.let_in_agent("B", None);
    let named = (b.person, v.this_machine().id, None::<Id>);
    let answer = v.owner_answer(machine::NAME_AGENT, &named, core_vault::log::log_place());
    v.done_or_confirmed(answer, &machine::NAME_AGENT);
    // The minimal grants: at the table, the claim, the runs and the hand-in; at the work
    // place, notes alone (given apart, so that power alone can be taken back).
    let who = Holder::person(b.person);
    v.give(
        who,
        None,
        &[
            powers::READ,
            code::EXECUTE,
            tasks::TAKE,
            tasks::GET,
            program::RUN,
            program::READ,
            program::HAND_IN,
            program::LANDING,
        ],
        Reach::At(table),
    );
    v.give(who, None, &[powers::READ, code::EXECUTE], Reach::At(work));
    v.give(who, None, &[note::CREATE], Reach::At(work));
    for kind in ["plan", "result"] {
        let args = notes::KindArgs {
            kind: kind.into(),
            name: kind.into(),
            extraction: Extraction::Disabled,
            level: Level::Relationship,
            retention: Retention::Durable,
            archive_after_days: None,
        };
        let _: notes::KindNamed = v.owner(note::KIND_REGISTER, &args, work);
    }
    b
}

// Every import an Execute may name: the steps' own and the supplied guard scripts'.
const IMPORTS: [Name; 9] = [
    probe::READ,
    probe::REMOVE,
    tasks::TAKE,
    tasks::GET,
    note::CREATE,
    program::RUN,
    program::READ,
    program::HAND_IN,
    program::LANDING,
];

fn collect_strings(value: &serde_json::Value, into: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => into.push(s.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| collect_strings(v, into)),
        serde_json::Value::Object(fields) => fields.values().for_each(|v| collect_strings(v, into)),
        _ => {}
    }
}

struct Builder {
    v: Vault,
    b: LetIn,
    a: Assignment,
    runs: Vec<RunAnswer>,
    starts: Arc<AtomicUsize>,
    // Each Execute's one import and its program, in order, and every JSON string it handed in.
    inner: Vec<Name>,
    codes: Vec<String>,
    strings: Vec<String>,
}

impl CallerPort for Builder {
    fn now(&self) -> Moment {
        Moment(self.v.now())
    }

    fn call_verb(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        assert_eq!(verb, code::EXECUTE);
        let call: Execute = forms::read(&args).unwrap();
        assert_eq!(call.language, ProgramLanguage::TypeScript);
        assert!(matches!(call.source, CodeSource::Outside { .. }));
        assert!(call.framed.is_empty());
        let [import] = call.imports.as_slice() else {
            panic!("one import per Execute: {:?}", call.imports)
        };
        assert!(IMPORTS.contains(import), "{import}");
        let at = if *import == note::CREATE {
            self.a.work_place
        } else {
            self.a.table_place
        };
        assert_eq!(place, at, "{import}");
        let input: serde_json::Value = serde_json::from_slice(&call.input).unwrap();
        collect_strings(&input, &mut self.strings);
        if *import == program::RUN {
            // Runs must never overwrite the host's base PATH, HOME, or TMPDIR.
            let asked: RunArgs = serde_json::from_value(input.clone()).unwrap();
            let keys: Vec<_> = asked.env.iter().map(|(k, _)| k.as_str()).collect();
            assert!(
                !["PATH", "HOME", "TMPDIR"]
                    .iter()
                    .any(|forbidden| keys.contains(forbidden)),
                "RunArgs.env must not set PATH, HOME, or TMPDIR: {keys:?}"
            );
        }
        self.inner.push(import.clone());
        self.codes.push(call.code.clone());
        let frame = ActInput {
            args,
            ..Default::default()
        };
        let answer = self.v.call(Some(self.b.key), verb, frame, place);
        match answer {
            CallAnswer::Done { output, receipt } => {
                assert_eq!(receipt.actor, Holder::person(self.b.person));
                let run: RunAnswer = forms::read(&output).unwrap();
                self.runs.push(run);
                if *import == program::READ {
                    self.v.ticks(3);
                }
                Ok(output)
            }
            CallAnswer::Refused { refusal, .. } => Err(refusal),
            _ => panic!(
                "unexpected outer hold for {:?}: {:?}",
                call.imports,
                self.v.open_asks()
            ),
        }
    }
}

const FILE: &str = "src/answer.txt";
const BEFORE: &str = "change me";
const PLAN: &str = "Replace 'change me' with `literal` $(echo x) 語";
const RESULT: &str = "Checked the edit; ready for review.";
const GREEN: &str = "grep -q '^answer: ' src/answer.txt && echo green";

impl Builder {
    fn new(command: &str) -> Self {
        Self::with_process(command, Arc::new(LocalProcess))
    }

    fn with_process(command: &str, process: Arc<dyn OutsidePort + Send + Sync>) -> Self {
        let starts = Arc::new(AtomicUsize::new(0));
        let mut v = rooted(starts.clone(), process);
        let table_place = place(b"table");
        let work_place = place(b"work");
        let b = enroll(&mut v, table_place, work_place);
        let mut args = CreateArgs::line("Change the answer");
        args.assignee = Some(b.person.into());
        args.brief.done_means = vec![command.into(), "green".into()];
        let Created { task, .. } = v.owner(tasks::CREATE, &args, table_place);
        let main = v.machine.folder().join("main");
        let repo_dir = v.machine.folder().join("repo");
        fs::create_dir_all(main.join("src")).unwrap();
        fs::write(main.join(FILE), format!("answer: {BEFORE}\n")).unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        git(&main, &["add", FILE]);
        git(&main, &["commit", "-q", "-m", "base"]);
        let base_commit = git(&main, &["rev-parse", "HEAD"]);
        git(
            &main,
            &["worktree", "add", "-qb", "row", repo_dir.to_str().unwrap()],
        );
        let a = Assignment {
            task,
            table_place,
            work_place,
            repo_dir,
            base_commit,
            branch: "row".into(),
            writable_file: FILE.into(),
            done_command: command.into(),
            done_expect: "green".into(),
            work_key: task.to_hex(),
            route: "builder".into(),
            deadline_ms: 60_000,
        };
        Self {
            v,
            b,
            a,
            runs: vec![],
            starts,
            inner: vec![],
            codes: vec![],
            strings: vec![],
        }
    }

    fn allow_outside(&mut self) {
        let off = self.v.set(
            None,
            pack_code_mode::keys::OUTSIDE_CODE_REVIEW,
            Value::Bool(false),
        );
        done(off, &setting::SET);
    }

    fn claimed(&mut self) -> NativeToolRunner {
        self.allow_outside();
        let mut runner = NativeToolRunner::new(self.a.clone()).unwrap();
        let claimed = runner.run_json(self, r#"{"op":"claim"}"#).unwrap();
        assert!(claimed.ok);
        assert_eq!(claimed.op, "claim");
        runner
    }

    fn notes(&mut self) -> Vec<notes::NoteSeen> {
        let args = notes::ListArgs {
            kind: None,
            tag: None,
            about: Some(self.a.task),
            count: None,
            order: None,
            since: None,
        };
        self.v.owner(note::LIST, &args, self.a.work_place)
    }

    fn receipts(&mut self) -> Vec<Receipt> {
        self.v
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| k.table == core_gate::kinds::TABLE_RECEIPT)
            .map(|(_, r)| r.read_in_form().unwrap())
            .collect()
    }

    fn runs_seen(&mut self) -> Vec<RunSeen> {
        self.v
            .owner(program::RECEIPTS, &self.a.work_key, self.a.table_place)
    }
}

fn edit(after: &str) -> ToolAction {
    ToolAction::Edit {
        before: BEFORE.into(),
        after: after.into(),
    }
}
fn plan() -> ToolAction {
    ToolAction::Plan { text: PLAN.into() }
}
fn hand_in() -> ToolAction {
    ToolAction::HandIn {
        text: RESULT.into(),
    }
}

fn verify_receipts(b: &mut Builder) {
    let actor = Holder::person(b.b.person);
    let rows = b.receipts();
    let outer: Vec<_> = rows
        .iter()
        .filter(|r| r.verb == code::EXECUTE && r.actor == actor)
        .collect();
    assert_eq!(outer.len(), b.runs.len());
    // Nothing the happy path asks is refused, at the Gate or by a pack.
    assert!(
        !rows
            .iter()
            .any(|r| r.actor == actor && r.end == ReceiptEnd::Refused)
    );
    for verb in [
        tasks::TAKE,
        tasks::GET,
        note::CREATE,
        program::RUN,
        program::READ,
        program::HAND_IN,
        program::LANDING,
    ] {
        let end = if verb == program::RUN {
            ReceiptEnd::IntentWritten
        } else {
            ReceiptEnd::Applied
        };
        assert!(
            rows.iter().any(|r| r.verb == verb
                && r.actor == actor
                && r.end == end
                && outer.iter().any(|o| Some(o.call) == r.outer)),
            "missing {end:?} nested receipt for {verb}: {:?}",
            rows.iter()
                .filter(|r| r.verb == verb)
                .map(|r| (r.end, r.outer))
                .collect::<Vec<_>>()
        );
    }
    assert!(
        !rows
            .iter()
            .any(|r| [tasks::FINISH, program::LAND].contains(&r.verb))
    );
}

fn verify_readback(b: &mut Builder, head: &str, after: &str) {
    let actor: Id = b.b.person.into();
    let a = b.a.clone();
    assert_eq!(
        fs::read_to_string(a.repo_dir.join(FILE)).unwrap(),
        format!("answer: {after}\n")
    );
    assert_eq!(git(&a.repo_dir, &["status", "--porcelain"]), "");
    assert_eq!(git(&a.repo_dir, &["rev-parse", "HEAD^"]), a.base_commit);
    let task: TaskSeen =
        b.v.owner(tasks::GET, &TaskRef { task: a.task }, a.table_place);
    assert_eq!(task.state, TaskState::Taken);
    assert_eq!(task.holder, Some(actor));
    let row: LandingSeen = b.v.owner(program::LANDING, &a.work_key, a.table_place);
    assert_eq!(row.state, LandState::HandedIn);
    assert_eq!(row.head, head);
    assert_eq!(row.attempt.unwrap(), task.attempt.unwrap());
    assert_eq!(row.handed_in_by, actor);
    let notes = b.notes();
    assert_eq!(notes.len(), 2);
    for (kind, text) in [("plan", PLAN), ("result", RESULT)] {
        let n = notes.iter().find(|n| n.kind == kind).unwrap();
        assert_eq!(n.about, [a.task]);
        assert_eq!(n.writer, actor);
        let body: Option<String> = b.v.owner(memory::READ_DOCUMENT, &n.note, a.work_place);
        assert_eq!(body.as_deref(), Some(text));
    }
    let runs = b.runs_seen();
    assert_eq!(runs.len(), 2);
    assert!(
        runs.iter()
            .all(|r| r.who == actor && r.state == State::Ended && r.passed && !r.changed)
    );
    assert_eq!(runs[1].command, a.done_command);
    assert_eq!(runs[1].commit.as_deref(), Some(head));
}

// One full sequence: how often each inner verb ran, the hand-in's order, every model
// text handed in as a JSON string of its own, and no model text in any program.
fn verify_sequence(b: &Builder, after: &str) {
    let count = |verb: &Name| b.inner.iter().filter(|v| *v == verb).count();
    for (verb, times) in [
        (tasks::TAKE, 1),
        (note::CREATE, 2),
        (program::RUN, 2),
        (program::HAND_IN, 1),
        (program::LANDING, 1),
    ] {
        assert_eq!(count(&verb), times, "{verb}");
    }
    assert!(count(&program::READ) >= 2);
    let last = |verb: &Name| b.inner.iter().rposition(|v| v == verb).unwrap();
    assert!(last(&program::HAND_IN) < last(&program::LANDING));
    assert!(last(&program::LANDING) < last(&note::CREATE));
    let runs: Vec<_> = (b.inner.iter().zip(&b.codes))
        .filter(|(verb, _)| **verb == program::RUN)
        .map(|(_, code)| code)
        .collect();
    assert!(
        runs.iter().all(|code| *code == runs[0]),
        "one fixed run program"
    );
    for text in [PLAN, RESULT, BEFORE, after] {
        assert!(b.strings.iter().any(|s| s == text), "{text}");
        assert!(!b.codes.iter().any(|code| code.contains(text)), "{text}");
    }
}

#[test]
fn happy_path_plan_edit_check_hand_in() {
    let _one = one_at_a_time();
    let mut heads = vec![];
    for after in ["one ' \" $(touch stray) `pwd` Ω", "two\n別の答え"] {
        let mut b = Builder::new(GREEN);
        let mut runner = b.claimed();
        assert_eq!(runner.step(&mut b, plan()).unwrap().op, "plan");
        let edited = runner.step(&mut b, edit(after)).unwrap();
        assert_eq!(edited.op, "edit");
        let head = edited.commit.unwrap();
        let result = runner.run_json(&mut b, r#"{"op":"check"}"#).unwrap();
        assert_eq!(result.op, "check");
        assert_eq!(result.check_passed, Some(true));
        assert_eq!(result.check_last_line.as_deref(), Some("green"));
        let sent = runner.step(&mut b, hand_in()).unwrap();
        assert_eq!(sent.op, "hand_in");
        assert_eq!(sent.commit.as_ref(), Some(&head));
        assert_eq!(sent.hand_in_attempt, Some(1));
        verify_readback(&mut b, &head, after);
        verify_receipts(&mut b);
        verify_sequence(&b, after);
        heads.push(head);
    }
    assert_ne!(heads[0], heads[1]);
}

fn seed_base_pass(b: &mut Builder) {
    let a = &b.a;
    let args = RunArgs {
        work: a.work_key.clone(),
        worktree: a.repo_dir.to_str().unwrap().into(),
        command: a.done_command.clone(),
        expect: a.done_expect.clone(),
        env: vec![],
    };
    done(
        b.v.call_as(&b.b.key, program::RUN, &args, a.table_place),
        &program::RUN,
    );
    b.v.ticks(3);
    let seen = b.runs_seen().pop().unwrap();
    assert!(seen.passed && seen.printed);
    assert_eq!(seen.commit.as_ref(), Some(&b.a.base_commit));
}

// Refused before any program.hand_in call.
fn no_hand_in(b: &mut Builder) {
    assert!(!b.inner.contains(&program::HAND_IN));
    assert!(!b.receipts().iter().any(|r| r.verb == program::HAND_IN));
}

#[test]
fn rejects_bad_check_stale_receipt_and_unknown_fields() {
    let _one = one_at_a_time();
    let mut b = Builder::new("echo green; grep -q 'change me' src/answer.txt || echo trailing");
    let mut runner = b.claimed();
    assert!(runner.step(&mut b, ToolAction::Check).is_err());
    seed_base_pass(&mut b);
    runner.step(&mut b, edit("new answer")).unwrap();
    assert!(runner.step(&mut b, hand_in()).is_err());
    let check = runner.step(&mut b, ToolAction::Check).unwrap();
    assert!(!check.ok);
    assert_eq!(check.check_last_line.as_deref(), Some("trailing"));
    assert_eq!(check.check_passed, Some(false));
    assert_eq!(b.runs_seen().last().unwrap().exit, Some(0));
    assert!(runner.step(&mut b, hand_in()).is_err());
    no_hand_in(&mut b);

    let mut b = Builder::new(GREEN);
    let mut runner = b.claimed();
    runner.step(&mut b, edit("valid")).unwrap();
    assert_eq!(
        runner.step(&mut b, ToolAction::Check).unwrap().check_passed,
        Some(true)
    );
    let count = b.runs.len();
    for raw in [
        r#"{"op":"hand_in","text":"ok","worktree":"elsewhere"}"#,
        r#"{"op":"claim","code":"other"}"#,
        r#"{"op":"check","framed":[]}"#,
        r#"{"op":"plan","text":"a","text":"b"}"#,
        r#"{"op":"check","op":"check"}"#,
        r#"{"op":"edit","before":"a","after":"b","env":[]}"#,
        r#"{"op":"land"}"#,
        r#"["hand_in","ok"]"#,
        "{",
    ] {
        let refused = runner.run_json(&mut b, raw).unwrap_err();
        assert_eq!(
            refused.word.as_str(),
            "native_tools.invalid_action",
            "{raw}"
        );
    }
    assert_eq!(b.runs.len(), count);
    fs::write(b.a.repo_dir.join(FILE), "unverified").unwrap();
    assert!(runner.step(&mut b, hand_in()).is_err());
    git(&b.a.repo_dir, &["update-index", "--assume-unchanged", FILE]);
    assert_eq!(git(&b.a.repo_dir, &["status", "--porcelain"]), "");
    assert!(runner.step(&mut b, hand_in()).is_err());
    git(
        &b.a.repo_dir,
        &["update-index", "--no-assume-unchanged", FILE],
    );
    git(&b.a.repo_dir, &["commit", "-qam", "another head"]);
    assert!(runner.step(&mut b, hand_in()).is_err());

    // Restore the passing commit but give B a new attempt. Its predecessor's
    // receipt must not be enough even though the work key and head match.
    git(&b.a.repo_dir, &["reset", "--hard", "HEAD^"]);
    let again = AssignArgs {
        task: b.a.task,
        to: b.b.person.into(),
    };
    let _: Moved = b.v.owner(tasks::REASSIGN, &again, b.a.table_place);
    assert!(runner.step(&mut b, ToolAction::Claim).unwrap().ok);
    assert!(runner.step(&mut b, hand_in()).is_err());
    no_hand_in(&mut b);
}

#[test]
fn requires_an_exact_last_nonempty_stdout_line_even_when_the_pack_passes() {
    let _one = one_at_a_time();
    let mut b = Builder::new(r"printf 'green\n  \n\n'");
    let mut runner = b.claimed();
    runner.step(&mut b, edit("valid")).unwrap();
    let check = runner.step(&mut b, ToolAction::Check).unwrap();
    assert!(b.runs_seen().last().unwrap().passed);
    assert_eq!(check.check_last_line.as_deref(), Some("  "));
    assert_eq!(check.check_passed, Some(false));
    assert!(runner.step(&mut b, hand_in()).is_err());
    no_hand_in(&mut b);
}

fn revoke_note(b: &mut Builder) {
    let place = core_vault::log::log_place();
    let list: Vec<pack::VerbListed> = b.v.done_by(
        Some(b.b.key),
        pack::LIST_VERBS,
        &pack::Nothing,
        b.a.work_place,
    );
    assert!(
        list.iter()
            .any(|v| v.name == note::CREATE && v.granted && v.not_here.is_none())
    );
    let shown: grant::Shown = b.v.owner(grant::SHOW, &(), place);
    let (write, _) = shown
        .grants
        .iter()
        .find(|(g, _)| g.holder == Holder::person(b.b.person) && g.powers.contains(&note::CREATE))
        .unwrap();
    let answer = b.v.owner_answer(grant::TAKE_BACK, &write.id, place);
    b.v.done_or_confirmed(answer, &grant::TAKE_BACK);
}

// Each supplied script is one Execute naming its one import, and its answer comes back as is.
fn guard(b: &mut Builder, runner: &NativeToolRunner, script: &str, import: Name) -> RunAnswer {
    let executes = b.runs.len();
    let place = b.a.table_place;
    let answer = runner
        .run_scripted_guard_check(b, place, script, import)
        .unwrap();
    assert_eq!(b.runs.len(), executes + 1);
    assert_eq!(b.runs.last(), Some(&answer));
    answer
}

fn guarded_remove(b: &mut Builder, runner: &NativeToolRunner) {
    let place = b.a.table_place;
    let _: () = b.v.owner(probe::PUT, &(), place);
    b.v.give(
        Holder::person(b.b.person),
        None,
        &[probe::REMOVE],
        Reach::At(place),
    );
    let before = b.starts.load(Ordering::Relaxed);
    // A call the script's one import does not name ends the guest on the Gate's word,
    // never handed to the caller: only the approved remove below applies, once.
    let unnamed = "await globalThis.__callVerb('probe.remove', null); finish('not reached');";
    let answer = guard(b, runner, unnamed, probe::READ);
    assert_eq!(
        answer.state,
        RunState::Failed {
            word: IMPORT_NOT_NAMED
        }
    );
    assert_eq!(answer.calls, 0);
    assert!(answer.output.is_empty());
    let script = "await probe.remove(null); finish('not reached');";
    let answer = guard(b, runner, script, probe::REMOVE);
    assert_eq!(answer.state, RunState::EndedOnHeld { held: None });
    assert_eq!(answer.calls, 1);
    assert!(answer.output.is_empty());
    let named = RunNamed { run: answer.run };
    let status: RunStatus = b.v.owner(code::STATUS, &named, place);
    let RunState::EndedOnHeld { held: Some(id) } = status.state else {
        panic!("{status:?}")
    };
    b.v.answer_the_ask_of(HeldId(id));
    b.v.ticks(8);
    let after: RunStatus = b.v.owner(code::STATUS, &named, place);
    assert_eq!(after, status);
    assert_eq!(b.starts.load(Ordering::Relaxed), before + 2);
    // Reading the stored rows closes the vault: only after its last call.
    assert!(!b.v.stored_rows().iter().any(|(k, _)| *k == probe::key()));
    let rows = b.receipts();
    let applied = rows
        .iter()
        .filter(|r| r.verb == probe::REMOVE && r.end == ReceiptEnd::Applied);
    assert_eq!(applied.count(), 1);
    assert_eq!(
        rows.iter().filter(|r| r.verb == code::EXECUTE).count(),
        b.runs.len()
    );
}

#[test]
fn preserves_review_revoked_power_and_held_guard() {
    let _one = one_at_a_time();
    let mut b = Builder::new(GREEN);
    let mut runner = NativeToolRunner::new(b.a.clone()).unwrap();
    assert!(runner.step(&mut b, plan()).is_err());
    let review = runner.step(&mut b, ToolAction::Claim).unwrap_err();
    assert_eq!(review.word, pack_code_mode::words::REVIEW_NEEDED);
    assert_eq!(b.runs.len(), 1);
    assert_eq!(b.runs[0].state, RunState::AwaitingReview);
    assert_eq!(b.runs[0].calls, 0);
    assert_eq!(b.starts.load(Ordering::Relaxed), 0);
    let task: TaskSeen =
        b.v.owner(tasks::GET, &TaskRef { task: b.a.task }, b.a.table_place);
    assert!(task.attempt.is_none());
    b.allow_outside();
    runner.step(&mut b, ToolAction::Claim).unwrap();
    runner.step(&mut b, plan()).unwrap();
    revoke_note(&mut b);
    let refused = runner.step(&mut b, plan()).unwrap_err();
    assert_eq!(refused.word.as_str(), "grant.missing_power");
    assert_eq!(b.notes().len(), 1);
    guarded_remove(&mut b, &runner);
}

#[test]
fn reassignment_closes_the_bound_try_and_preserves_take_denial() {
    let _one = one_at_a_time();
    let mut b = Builder::new(GREEN);
    let mut runner = b.claimed();
    runner.step(&mut b, edit("other")).unwrap();
    let checked = runner.step(&mut b, ToolAction::Check).unwrap();
    assert_eq!(checked.check_passed, Some(true));
    let reassign = AssignArgs {
        task: b.a.task,
        to: b.v.owner_person().into(),
    };
    let _: Moved = b.v.owner(tasks::REASSIGN, &reassign, b.a.table_place);
    let runs = b.runs_seen().len();
    // The claim is read again before a note or a run; the hand-in's own claim read
    // refuses it, and that refusal comes back as program.hand_in gave it.
    for action in [plan(), edit("again"), ToolAction::Check, hand_in()] {
        let refused = runner.step(&mut b, action).unwrap_err();
        assert_eq!(refused.word, pack_program::words::NOT_THE_HOLDER);
    }
    assert_eq!(
        b.inner.iter().filter(|v| **v == program::HAND_IN).count(),
        1
    );
    let denied = runner.step(&mut b, ToolAction::Claim).unwrap_err();
    assert_eq!(denied.word, pack_tasks::words::NOT_ASSIGNEE);
    assert!(b.notes().is_empty());
    assert_eq!(b.runs_seen().len(), runs);
    let rows = b.receipts();
    assert!(
        !rows
            .iter()
            .any(|r| r.verb == program::HAND_IN && r.end == ReceiptEnd::Applied)
    );
}

#[test]
fn refuses_non_unique_edits_and_invalid_bases() {
    let _one = one_at_a_time();
    let mut b = Builder::new(GREEN);
    let mut runner = b.claimed();
    for before in ["absent", "e"] {
        let action = ToolAction::Edit {
            before: before.into(),
            after: "other".into(),
        };
        assert!(runner.step(&mut b, action).is_err());
    }
    // An environment value cannot carry a NUL byte: refused before any run.
    assert!(runner.step(&mut b, edit("a\0b")).is_err());
    assert_eq!(git(&b.a.repo_dir, &["status", "--porcelain"]), "");
    assert_eq!(git(&b.a.repo_dir, &["rev-parse", "HEAD"]), b.a.base_commit);
    let path = b.a.repo_dir.join(FILE);
    fs::remove_file(&path).unwrap();
    let target = b.v.machine.folder().join("main").join(FILE);
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(runner.step(&mut b, edit("other")).is_err());
    assert_eq!(fs::read_to_string(target).unwrap(), "answer: change me\n");
    fs::remove_file(&path).unwrap();
    fs::write(path, "dirty: change me").unwrap();
    assert!(runner.step(&mut b, edit("other")).is_err());
    git(&b.a.repo_dir, &["commit", "-qam", "moved base"]);
    assert!(runner.step(&mut b, edit("other")).is_err());
    assert_eq!(
        b.runs_seen().len(),
        2,
        "only the literal-match failures reached the sandbox"
    );
}

struct SandboxScratchCheck {
    done_command: String,
    verified: Arc<AtomicUsize>,
}

impl OutsidePort for SandboxScratchCheck {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        assert_eq!(wire.act, act);
        assert_eq!(wire.destination, pack_program::HOST);
        let asked: ProcessRequest = serde_json::from_slice(&wire.payload).unwrap();
        assert!(asked.tree && asked.fenced && !asked.owners && asked.admit.is_empty());
        carries_no_secret(&asked);
        let repo = Path::new(&asked.worktree);
        let head = git(repo, &["rev-parse", "HEAD"]);
        let dirty = !git(repo, &["status", "--porcelain"]).is_empty();
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let now = Instant::now();
        let mut child = Command::new(env!("CARGO_BIN_EXE_native-tools-sandbox"))
            .arg(scratch.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&wire.payload)
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "sandbox: {:?}", out.status);
        let mut receipt: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(receipt["fence"], "host.fence.linux_landlock_run");
        assert_eq!(receipt["admitted"], "");
        let common = git(
            repo,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        );
        let scratch_text = scratch.path().display().to_string();
        assert_eq!(
            receipt["carried"],
            format!("git:{common} tmp:{scratch_text}")
        );
        if asked.command == self.done_command {
            assert_eq!(receipt["exit"], 0, "sandbox receipt: {receipt}");
            assert_ne!(scratch.path(), Path::new("/tmp"));
            assert_eq!(
                fs::symlink_metadata(scratch.path())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::read_to_string(scratch.path().join("from-tmp.txt")).unwrap(),
                "tmp-write\n"
            );
            assert_eq!(
                fs::read_to_string(scratch.path().join("from-home.txt")).unwrap(),
                "home-write\n"
            );
            let lines: Vec<&str> = receipt["out"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect();
            let expected_home = format!("HOME={scratch_text}");
            let expected_tmpdir = format!("TMPDIR={scratch_text}");
            assert!(lines.contains(&expected_home.as_str()), "{lines:?}");
            assert!(lines.contains(&expected_tmpdir.as_str()), "{lines:?}");
            self.verified.fetch_add(1, Ordering::Relaxed);
        }
        receipt["millis"] = json!(now.elapsed().as_millis());
        receipt["tree"] = json!({"commit": head, "changed": dirty});
        let answer = FarAnswer {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&receipt).unwrap(),
        };
        SendOutcome::Sent {
            answer: answer.encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

struct CustomPathProcess {
    tool_dir: std::path::PathBuf,
    verified: Arc<AtomicUsize>,
}

impl OutsidePort for CustomPathProcess {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        assert_eq!(wire.act, act);
        assert_eq!(wire.destination, pack_program::HOST);
        let asked: ProcessRequest = serde_json::from_slice(&wire.payload).unwrap();
        assert!(asked.tree && asked.fenced && !asked.owners && asked.admit.is_empty());
        carries_no_secret(&asked);
        assert!(
            !asked
                .env
                .iter()
                .any(|(k, _)| matches!(k.as_str(), "PATH" | "HOME" | "TMPDIR")),
            "ProcessRequest.env must not overwrite host base env: {:?}",
            asked.env
        );
        let repo = Path::new(&asked.worktree);
        let head = git(repo, &["rev-parse", "HEAD"]);
        let dirty = !git(repo, &["status", "--porcelain"]).is_empty();
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let path = format!("{}:/usr/local/bin:/usr/bin:/bin", self.tool_dir.display());
        let now = Instant::now();
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c")
            .arg(&asked.command)
            .current_dir(repo)
            .env_clear()
            .env("PATH", &path)
            .env("HOME", scratch.path())
            .env("TMPDIR", scratch.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LC_ALL", "C");
        for (key, value) in &asked.env {
            cmd.env(key, value);
        }
        let out = cmd.output().unwrap();
        let keep = asked.keep as usize;
        let kept = |bytes: &[u8]| -> Vec<String> {
            let lines: Vec<String> = String::from_utf8_lossy(bytes)
                .lines()
                .map(str::to_owned)
                .collect();
            lines[lines.len().saturating_sub(keep)..].to_vec()
        };
        let receipt = json!({
            "exit": out.status.code(),
            "millis": now.elapsed().as_millis(),
            "out": kept(&out.stdout),
            "err": kept(&out.stderr),
            "tree": {"commit": head, "changed": dirty},
            "fence": "host.fence.test_custom_path",
            "admitted": "",
        });
        self.verified.fetch_add(1, Ordering::Relaxed);
        let answer = FarAnswer {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&receipt).unwrap(),
        };
        SendOutcome::Sent {
            answer: answer.encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

#[test]
fn run_preserves_private_scratch_and_host_path() {
    let _one = one_at_a_time();

    let scratch_command = concat!(
        "set -eu\n",
        "test -n \"$HOME\"\n",
        "test \"$HOME\" = \"$TMPDIR\"\n",
        "test \"$HOME\" != \"/tmp\"\n",
        "printf 'tmp-write\\n' > \"$TMPDIR/from-tmp.txt\"\n",
        "printf 'home-write\\n' > \"$HOME/from-home.txt\"\n",
        "grep -Fxq tmp-write \"$HOME/from-tmp.txt\"\n",
        "grep -Fxq home-write \"$TMPDIR/from-home.txt\"\n",
        "printf 'HOME=%s\\nTMPDIR=%s\\n' \"$HOME\" \"$TMPDIR\"\n",
        "echo green",
    );
    let sandbox_verified = Arc::new(AtomicUsize::new(0));
    let mut b = Builder::with_process(
        scratch_command,
        Arc::new(SandboxScratchCheck {
            done_command: scratch_command.into(),
            verified: sandbox_verified.clone(),
        }),
    );
    let mut runner = b.claimed();
    runner.step(&mut b, plan()).unwrap();
    runner.step(&mut b, edit("sandbox scratch ok")).unwrap();
    let checked = runner.step(&mut b, ToolAction::Check).unwrap();
    assert!(checked.ok);
    assert_eq!(checked.check_passed, Some(true));
    assert_eq!(checked.check_last_line.as_deref(), Some("green"));
    assert_eq!(sandbox_verified.load(Ordering::Relaxed), 1);

    let tool_dir = tempfile::tempdir().unwrap();
    assert!(
        !["/usr/local/bin", "/usr/bin", "/bin"]
            .iter()
            .any(|std_dir| tool_dir.path() == Path::new(std_dir))
    );
    let helper = tool_dir.path().join("custom-probe-helper");
    fs::write(&helper, "#!/bin/sh\necho custom-tool-ok\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();

    let custom_command = concat!(
        "set -eu\n",
        "test \"$(custom-probe-helper)\" = \"custom-tool-ok\"\n",
        "test \"$HOME\" = \"$TMPDIR\"\n",
        "test \"$HOME\" != \"/tmp\"\n",
        "printf 'custom-ok\\n' > \"$TMPDIR/custom.txt\"\n",
        "grep -Fxq custom-ok \"$HOME/custom.txt\"\n",
        "echo green",
    );
    let custom_verified = Arc::new(AtomicUsize::new(0));
    let mut b = Builder::with_process(
        custom_command,
        Arc::new(CustomPathProcess {
            tool_dir: tool_dir.path().to_path_buf(),
            verified: custom_verified.clone(),
        }),
    );
    let mut runner = b.claimed();
    runner.step(&mut b, plan()).unwrap();
    runner.step(&mut b, edit("custom path ok")).unwrap();
    let checked = runner.step(&mut b, ToolAction::Check).unwrap();
    assert!(checked.ok);
    assert_eq!(checked.check_passed, Some(true));
    assert_eq!(checked.check_last_line.as_deref(), Some("green"));
    assert_eq!(custom_verified.load(Ordering::Relaxed), 2);
}

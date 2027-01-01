//! A native builder's steps (`claim`, `plan`, `edit`, `check`, `hand_in`) through the caller's own code mode, in a real
//! vault with a real git worktree and the real sandbox: what a whole row of work leaves, and what each step refuses.

use core_gate::core_body::{part_a::memory, part_a::setting, part_b::machine};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, FarAnswer};
use host_native_tools::{
    Assignment, CallerPort, FileChange, NativeToolRunner, ToolAction, ToolOutcome,
};
use host_node::{forms::Forms, program::fenced_runner_with_forms};
use pack_code_mode::forms::{self, Execute};
use pack_code_mode::verbs as code;
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{forms as notes, verbs as note};
use pack_program::forms::{LandState, LandingSeen, ProcessRequest, RunArgs, RunSeen};
use pack_program::verbs as program;
use pack_tasks::forms::{AssignArgs, CreateArgs, Created, Moved, TaskRef, TaskSeen};
use pack_tasks::verbs as tasks;
use proofs_host::program::{fed, said};
use proofs_host::{Build, LetIn, Machine, Vault, done};
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

fn git(dir: &Path, args: &[&str]) -> String {
    let own = [
        "-c",
        "user.name=B",
        "-c",
        "user.email=b@example.invalid",
        "-c",
        "commit.gpgsign=false",
    ];
    said(
        Command::new("git")
            .env_clear()
            .current_dir(dir)
            .args(own)
            .args(args)
            .output()
            .unwrap(),
    )
    .trim_end()
    .to_owned()
}

/// What names a socket, a key or the vault's own seat, wherever it stands in a text.
const NEVER_CARRIED: [&str; 16] = [
    ".sock",
    "/.ssh",
    ".ssh",
    "oneiron_keys",
    "oneiron_door",
    "oneiron_as",
    "oneiron_session",
    "oneiron_",
    "ssh_auth_sock",
    "/keys/",
    "oneiron_key",
    "private_key",
    "key_path",
    "sockets:",
    "id_rsa",
    "id_ed25519",
];

/// Neither the command nor any pair of a builder's run names a socket or a key, and no pair sets what is the host's.
fn carries_no_secret(asked: &ProcessRequest) {
    let clean = |text: &str| !NEVER_CARRIED.iter().any(|word| text.contains(word));
    assert!(clean(&asked.command.to_lowercase()), "{}", asked.command);
    for (name, value) in &asked.env {
        let pair = format!("{name}={value}").to_lowercase();
        let starts = ["path=", "home=", "tmpdir=", "key"];
        assert!(
            clean(&pair) && !starts.iter().any(|start| pair.starts_with(start)),
            "{pair}"
        );
        assert!(
            !name.ends_with("KEY_DIR") && !name.contains("SOCKET"),
            "{name}"
        );
    }
}

/// The host's process port: the pack's exact request in the sandbox, with the state of the tree before it.
struct LocalProcess;

impl OutsidePort for LocalProcess {
    fn send(&self, _: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        let asked: ProcessRequest = serde_json::from_slice(&wire.payload).unwrap();
        assert!(asked.tree && asked.fenced && !asked.owners && asked.admit.is_empty());
        carries_no_secret(&asked);
        let repo = Path::new(&asked.worktree);
        let tree = json!({"commit": git(repo, &["rev-parse", "HEAD"]), "changed": !git(repo, &["status", "--porcelain"]).is_empty()});
        let scratch = tempfile::tempdir().unwrap();
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let out = said(fed(
            Command::new(env!("CARGO_BIN_EXE_native-tools-sandbox")).arg(scratch.path()),
            &wire.payload,
        ));
        let mut receipt: serde_json::Value = serde_json::from_str(&out).unwrap();
        let expected = if cfg!(target_os = "macos") {
            "host.fence.macos_seatbelt_run"
        } else {
            "host.fence.linux_landlock_run"
        };
        assert_eq!(receipt["fence"], expected);
        (receipt["millis"], receipt["tree"]) = (json!(1), tree);
        SendOutcome::Sent {
            answer: FarAnswer {
                status: 200,
                headers: vec![],
                body: receipt.to_string().into_bytes(),
            }
            .encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

/// A vault with the packs a builder works by, whose code mode runs and whose programs start.
fn vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_program::declaration(), pack_program::body())
        .with_pack(pack_notes::declaration(), pack_notes::body());
    let machine = Machine::new();
    let mut opening = machine.opening();
    (opening.compiled, opening.bodies) = (build.compiled.clone(), build.bodies.clone());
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
    opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
    opening
        .ports
        .outside
        .insert(pack_program::PORT, Arc::new(LocalProcess));
    let mut vault = Vault::open(Build::default());
    *vault.host() = proofs_host::open(opening);
    vault.machine = machine;
    for declaration in &build.compiled {
        vault.install(declaration);
    }
    vault.never_ask_for_reversible_work();
    vault
}

const FILE: &str = "src/answer.txt";
const PLAN: &str = "Replace 'change me' with `literal` $(echo x) 語";
/// Passes after an edit, and only in a home of the run's own.
const GREEN: &str = "test \"$HOME\" = \"$TMPDIR\" && test \"$HOME\" != /tmp && touch \"$HOME/own\" && grep -q '^answer: ' src/answer.txt && echo green";

struct Builder {
    v: Vault,
    b: LetIn,
    a: Assignment,
    /// The verb of each step's one import, and the programs that called them.
    called: Vec<Name>,
    codes: String,
    /// The bytes each run was asked in: all that a journal which makes no step twice knows a run by.
    runs_asked: Vec<Vec<u8>>,
}

impl CallerPort for Builder {
    fn now(&self) -> Moment {
        Moment(self.v.now())
    }

    fn call_verb(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        assert_eq!(verb, code::EXECUTE);
        let call: Execute = forms::read(&args).unwrap();
        let [import] = call.imports.as_slice() else {
            panic!("one import a step: {:?}", call.imports)
        };
        assert_eq!(
            place,
            if *import == note::CREATE {
                self.a.work_place
            } else {
                self.a.table_place
            }
        );
        self.called.push(import.clone());
        self.codes += &call.code;
        if *import == program::RUN {
            self.runs_asked.push(args.clone());
        }
        let reads = *import == program::READ;
        match self.v.call(
            Some(self.b.key),
            verb,
            ActInput {
                args,
                ..Default::default()
            },
            place,
        ) {
            CallAnswer::Done { output, .. } => {
                if reads {
                    self.v.ticks(3);
                }
                Ok(output)
            }
            CallAnswer::Refused { refusal, .. } => Err(refusal),
            held => panic!("{held:?}"),
        }
    }
}

impl Builder {
    /// A builder with the grants it needs and no more, given a task whose check is `command`.
    fn new(command: &str) -> Builder {
        let mut v = vault();
        let place =
            |label: &[u8]| Place::whole_world(Id::of(Purpose::new("native_tools.test"), &[label]));
        let (table_place, work_place) = (place(b"table"), place(b"work"));
        let b = v.let_in_agent("B", None);
        let this = v.this_machine().id;
        let named = v.owner_answer(
            machine::NAME_AGENT,
            &(b.person, this, None::<Id>),
            core_vault::log::log_place(),
        );
        v.done_or_confirmed(named, &machine::NAME_AGENT);
        let who = Holder::person(b.person);
        let at_table = [
            powers::READ,
            code::EXECUTE,
            tasks::TAKE,
            tasks::GET,
            program::RUN,
            program::READ,
            program::HAND_IN,
            program::LANDING,
        ];
        v.give(who, None, &at_table, Reach::At(table_place));
        v.give(
            who,
            None,
            &[powers::READ, code::EXECUTE, note::CREATE],
            Reach::At(work_place),
        );
        for kind in ["plan", "result"] {
            let args = notes::KindArgs {
                kind: kind.into(),
                name: kind.into(),
                extraction: Extraction::Disabled,
                level: Level::Relationship,
                retention: Retention::Durable,
                archive_after_days: None,
            };
            let _: notes::KindNamed = v.owner(note::KIND_REGISTER, &args, work_place);
        }
        let mut args = CreateArgs::line("Change the answer");
        args.assignee = Some(b.person.into());
        args.brief.done_means = vec![command.into(), "green".into()];
        let Created { task, .. } = v.owner(tasks::CREATE, &args, table_place);
        let (main, repo_dir) = (
            v.machine.folder().join("main"),
            v.machine.folder().join("repo"),
        );
        fs::create_dir_all(main.join("src")).unwrap();
        fs::write(main.join(FILE), "answer: change me\n").unwrap();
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
            writable_files: Vec::new(),
            allow_new_files: false,
            allow_delete_files: false,
            done_command: command.into(),
            done_expect: "green".into(),
            work_key: task.to_hex(),
            route: "builder".into(),
            deadline_ms: 60_000,
        };
        Builder {
            v,
            b,
            a,
            called: vec![],
            codes: String::new(),
            runs_asked: vec![],
        }
    }

    /// The Owner lets code from outside run without his review, and the builder claims its task.
    fn claimed(command: &str) -> (Builder, NativeToolRunner) {
        Self::new(command).claim()
    }

    fn claim(mut self) -> (Builder, NativeToolRunner) {
        self.review(false);
        let mut runner = NativeToolRunner::new(self.a.clone()).unwrap();
        assert!(runner.run_json(&mut self, r#"{"op":"claim"}"#).unwrap().ok);
        (self, runner)
    }

    fn review(&mut self, on: bool) {
        done(
            self.v.set(
                None,
                pack_code_mode::keys::OUTSIDE_CODE_REVIEW,
                Value::Bool(on),
            ),
            &setting::SET,
        );
    }

    fn notes(&mut self) -> Vec<notes::NoteSeen> {
        let args = notes::ListArgs {
            about: Some(self.a.task),
            ..Default::default()
        };
        self.v.owner(note::LIST, &args, self.a.work_place)
    }

    fn runs(&mut self) -> Vec<RunSeen> {
        self.v
            .owner(program::RECEIPTS, &self.a.work_key, self.a.table_place)
    }

    fn reassign(&mut self, to: Id) {
        let _: Moved = self.v.owner(
            tasks::REASSIGN,
            &AssignArgs {
                task: self.a.task,
                to,
            },
            self.a.table_place,
        );
    }

    fn times(&self, verb: Name) -> usize {
        self.called.iter().filter(|called| **called == verb).count()
    }
}

fn edit(before: &str, after: &str) -> ToolAction {
    ToolAction::Edit {
        path: None,
        before: before.into(),
        after: after.into(),
    }
}

fn hand_in() -> ToolAction {
    ToolAction::HandIn {
        text: "Checked; ready for review.".into(),
    }
}

/// A whole row of work: a plan, one commit with the edit as it was written, a check at that commit, and the hand-in.
/// No text of the model's stands in a program.
#[test]
fn happy_path_plan_edit_check_hand_in() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    let after = "one ' \" $(touch stray) `pwd` Ω\n別の答え";
    runner
        .step(&mut b, ToolAction::Plan { text: PLAN.into() })
        .unwrap();
    let head = runner
        .step(&mut b, edit("change me", after))
        .unwrap()
        .commit
        .unwrap();
    let checked = runner.run_json(&mut b, r#"{"op":"check"}"#).unwrap();
    assert_eq!(
        (checked.check_passed, checked.check_last_line.as_deref()),
        (Some(true), Some("green"))
    );
    let ToolOutcome {
        commit,
        hand_in_attempt,
        ..
    } = runner.step(&mut b, hand_in()).unwrap();
    assert_eq!((commit.as_ref(), hand_in_attempt), (Some(&head), Some(1)));

    let (a, builder) = (b.a.clone(), Id::from(b.b.person));
    assert_eq!(
        fs::read_to_string(a.repo_dir.join(FILE)).unwrap(),
        format!("answer: {after}\n")
    );
    assert_eq!(
        (
            git(&a.repo_dir, &["status", "--porcelain"]),
            git(&a.repo_dir, &["rev-parse", "HEAD^"])
        ),
        (String::new(), a.base_commit)
    );
    let task: TaskSeen =
        b.v.owner(tasks::GET, &TaskRef { task: a.task }, a.table_place);
    let row: LandingSeen = b.v.owner(program::LANDING, &a.work_key, a.table_place);
    assert_eq!(
        (row.state, &row.head, row.attempt, row.handed_in_by),
        (LandState::HandedIn, &head, task.attempt, builder)
    );
    let notes = b.notes();
    assert_eq!(notes.len(), 2);
    let plan = notes
        .iter()
        .find(|n| n.kind == "plan" && n.writer == builder)
        .unwrap();
    let text: Option<String> = b.v.owner(memory::READ_DOCUMENT, &plan.note, a.work_place);
    assert_eq!(text.as_deref(), Some(PLAN));
    let runs = b.runs();
    assert!(
        runs.len() == 2
            && runs
                .iter()
                .all(|run| run.who == builder && run.passed && !run.changed)
    );
    assert_eq!(runs[1].commit.as_ref(), Some(&head));
    assert!(
        [PLAN, "change me", after]
            .iter()
            .all(|text| !b.codes.contains(text))
    );
}

#[test]
fn native_multifile_c6_edits_three_files_and_creates_one_new_file_in_one_commit_and_hands_in() {
    let mut b = Builder::new(
        "grep -qx a src/a.txt && grep -qx b src/b.txt && grep -qx c src/c.txt && test -f src/new/added.txt && echo green",
    );
    let repo = b.a.repo_dir.clone();
    for path in ["src/a.txt", "src/b.txt", "src/c.txt"] {
        fs::write(repo.join(path), "old\n").unwrap();
    }
    git(&repo, &["add", "src"]);
    git(&repo, &["commit", "-qm", "three"]);
    b.a.base_commit = git(&repo, &["rev-parse", "HEAD"]);
    b.a.writable_file = "src/a.txt".into();
    b.a.writable_files = vec!["src/b.txt".into(), "src/c.txt".into(), "src/new/".into()];
    b.a.allow_new_files = true;
    let (mut b, mut runner) = b.claim();
    for action in [
        r#"{"op":"plan","text":"Change a, b, c and add a file"}"#,
        r#"{"op":"edit","before":"old","after":"a"}"#,
        r#"{"op":"edit","path":"src/b.txt","before":"old","after":"b"}"#,
        r#"{"op":"edit","path":"src/c.txt","before":"old","after":"c"}"#,
    ] {
        assert!(runner.run_json(&mut b, action).unwrap().ok);
    }
    let content = "verbatim: $(echo text) 語\nsecond line\0no final newline";
    let new = json!({"op":"create_file", "path":"src/new/added.txt", "content":content});
    let head = runner
        .run_json(&mut b, &new.to_string())
        .unwrap()
        .commit
        .unwrap();
    let checked = runner.step(&mut b, ToolAction::Check).unwrap();
    assert_eq!(checked.check_passed, Some(true));
    assert_eq!(checked.commit.as_ref(), Some(&head));
    let late = ToolAction::CreateFile {
        path: "src/new/late.txt".into(),
        content: "late".into(),
    };
    assert!(runner.step(&mut b, late).is_err());
    let handed = runner.step(&mut b, hand_in()).unwrap();
    assert!(handed.ok);
    assert_eq!(handed.commit.as_ref(), Some(&head));
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        git(&repo, &["show", "-s", "--format=%P", "HEAD"]),
        b.a.base_commit
    );
    assert_eq!(
        git(&repo, &["diff", "--name-only", "HEAD^", "HEAD"]),
        "src/a.txt\nsrc/b.txt\nsrc/c.txt\nsrc/new/added.txt"
    );
    assert_eq!(
        fs::read_to_string(repo.join("src/new/added.txt")).unwrap(),
        content
    );
    assert!(git(&repo, &["status", "--porcelain"]).is_empty());
}

#[test]
fn native_multifile_c6_rejects_traversal_symlink_unauthorized_and_overwrite_on_create() {
    let mut b = Builder::new(GREEN);
    let repo = b.a.repo_dir.clone();
    fs::create_dir(repo.join("src/new")).unwrap();
    std::os::unix::fs::symlink("../answer.txt", repo.join("src/new/link")).unwrap();
    std::os::unix::fs::symlink("..", repo.join("src/new/dir")).unwrap();
    fs::write(repo.join("src/other.txt"), "change me").unwrap();
    fs::write(repo.join("src/new/original"), "change me").unwrap();
    fs::hard_link(repo.join("src/new/original"), repo.join("src/new/hard")).unwrap();
    git(&repo, &["add", "src"]);
    git(&repo, &["commit", "-qm", "links"]);
    b.a.base_commit = git(&repo, &["rev-parse", "HEAD"]);
    b.a.writable_files = vec!["src/new/".into()];
    let create = |path: &str| ToolAction::CreateFile {
        path: path.into(),
        content: "replacement".into(),
    };
    let (mut b, mut runner) = b.claim();
    assert!(runner.step(&mut b, create("src/new/added.txt")).is_err());

    b.reassign(b.b.person.into());
    b.a.allow_new_files = true;
    let (mut b, mut runner) = b.claim();
    for path in [
        "../escape.txt",
        ".git/config",
        "src/forbidden.txt",
        "src/newer/added.txt",
        "src/new/../escape.txt",
        "src/new/./escape.txt",
        "src/new//escape.txt",
        "src/new/bad\\path",
        "src/new/bad\0path",
        "src/new/.git/config",
        "src/new/dir/escape.txt",
        "src/new/link",
        FILE,
    ] {
        assert!(runner.step(&mut b, create(path)).is_err(), "{path}");
    }
    for path in ["src/other.txt", "src/new/link", "src/new/hard"] {
        let change = ToolAction::Edit {
            path: Some(path.into()),
            before: "change me".into(),
            after: "changed".into(),
        };
        assert!(runner.step(&mut b, change).is_err(), "{path}");
    }
    assert_eq!(b.times(program::RUN), 0);
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), b.a.base_commit);
    assert!(git(&repo, &["status", "--porcelain"]).is_empty());
    assert_eq!(
        fs::read_to_string(repo.join(FILE)).unwrap(),
        "answer: change me\n"
    );
}

#[test]
fn delete_file_requires_a_grant_and_a_private_tracked_target() {
    let mut b = Builder::new(GREEN);
    let repo = b.a.repo_dir.clone();
    fs::write(repo.join("outside"), "not assigned").unwrap();
    fs::write(repo.join("src/linked"), "keep").unwrap();
    fs::hard_link(repo.join("src/linked"), repo.join("src/hard")).unwrap();
    std::os::unix::fs::symlink("answer.txt", repo.join("src/link")).unwrap();
    fs::write(repo.join("src/bad\nname"), "keep").unwrap();
    fs::write(repo.join(".gitignore"), "untracked\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "targets"]);
    fs::write(repo.join("src/untracked"), "keep").unwrap();
    b.a.base_commit = git(&repo, &["rev-parse", "HEAD"]);
    b.a.writable_files = vec!["src/".into(), "src".into()];
    let mut legacy = json!(b.a);
    legacy.as_object_mut().unwrap().remove("allow_delete_files");
    b.a = serde_json::from_value(legacy).unwrap();
    let delete = |path: &str| ToolAction::DeleteFile { path: path.into() };
    let (mut b, mut runner) = b.claim();
    assert!(runner.step(&mut b, delete(FILE)).is_err());
    b.reassign(b.b.person.into());
    b.a.allow_delete_files = true;
    let (mut b, mut runner) = b.claim();
    for path in [
        "outside",
        "src/../outside",
        "src/untracked",
        "src/link",
        "src/hard",
        "src/bad\nname",
        "src",
    ] {
        assert!(runner.step(&mut b, delete(path)).is_err(), "{path}");
    }
    assert_eq!(b.times(program::RUN), 0);
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), b.a.base_commit);
    assert_eq!(fs::read(repo.join("src/untracked")).unwrap(), b"keep");
    let deleted = runner
        .run_json(&mut b, r#"{"op":"delete_file","path":"src/answer.txt"}"#)
        .unwrap();
    assert_eq!(deleted.commit.unwrap(), git(&repo, &["rev-parse", "HEAD"]));
    assert_eq!(git(&repo, &["rev-parse", "HEAD^"]), b.a.base_commit);
    assert!(!repo.join(FILE).exists());
    assert!(git(&repo, &["status", "--porcelain", "--untracked-files=all"]).is_empty());
}

#[test]
fn delete_and_create_file_directory_swap_over_two_steps_succeeds_and_hands_in() {
    for (old, new) in [("src/a", "src/a/b"), ("src/x/y", "src/x")] {
        let mut b = Builder::new(&format!("grep -qx new {new} && echo green"));
        let repo = b.a.repo_dir.clone();
        let file = repo.join(old);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "old\n").unwrap();
        git(&repo, &["add", old]);
        git(&repo, &["commit", "-qm", "before swap"]);
        b.a.base_commit = git(&repo, &["rev-parse", "HEAD"]);
        b.a.writable_files = vec!["src/".into()];
        b.a.allow_new_files = true;
        b.a.allow_delete_files = true;
        let (mut b, mut runner) = b.claim();

        let delete = json!({"op":"delete_file", "path":old});
        let create = json!({"op":"create_file", "path":new, "content":"new\n"});
        let batch = json!({"op":"edit_batch", "changes":[delete, create]});
        assert!(runner.run_json(&mut b, &batch.to_string()).is_err());
        assert_eq!(b.times(program::RUN), 0);
        assert_eq!(git(&repo, &["rev-parse", "HEAD"]), b.a.base_commit);

        for action in [delete, create] {
            let edit = runner.run_json(&mut b, &action.to_string()).unwrap();
            assert_eq!(edit.commit.unwrap(), git(&repo, &["rev-parse", "HEAD"]));
        }
        let head = git(&repo, &["rev-parse", "HEAD"]);
        assert_eq!(
            git(&repo, &["show", "-s", "--format=%P", "HEAD"]),
            b.a.base_commit
        );
        let checked = runner.step(&mut b, ToolAction::Check).unwrap();
        assert_eq!(checked.check_passed, Some(true));
        assert_eq!(checked.commit.as_ref(), Some(&head));
        assert_eq!(runner.step(&mut b, hand_in()).unwrap().commit, Some(head));
    }
}

#[test]
fn edit_batch_checks_and_hands_in_one_commit_for_all_four_files() {
    let mut b = Builder::new(
        "grep -qx 'answer: done' src/answer.txt && grep -qx updated src/second && \
         grep -qx added src/new/third && test ! -e src/obsolete && echo green",
    );
    let repo = b.a.repo_dir.clone();
    fs::write(repo.join("src/second"), "old\n").unwrap();
    fs::write(repo.join("src/obsolete"), "unused\n").unwrap();
    git(&repo, &["add", "src"]);
    git(&repo, &["commit", "-qm", "more files"]);
    b.a.base_commit = git(&repo, &["rev-parse", "HEAD"]);
    b.a.writable_files = vec!["src/".into()];
    b.a.allow_new_files = true;
    b.a.allow_delete_files = true;
    let (mut b, mut runner) = b.claim();
    let batch = r#"{"op":"edit_batch","changes":[
        {"op":"create_file","path":"src/new/third","content":"added\n"},
        {"op":"edit","before":"change me","after":"done"},
        {"op":"delete_file","path":"src/obsolete"},
        {"op":"edit","path":"src/second","before":"old","after":"updated"}
    ]}"#;
    let head = runner.run_json(&mut b, batch).unwrap().commit.unwrap();
    assert_eq!(b.times(program::RUN), 1);
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&repo, &["rev-parse", "HEAD^"]), b.a.base_commit);
    assert!(git(&repo, &["status", "--porcelain", "--untracked-files=all"]).is_empty());
    let check = runner.step(&mut b, ToolAction::Check).unwrap();
    assert_eq!(check.check_passed, Some(true));
    assert_eq!(check.commit.as_ref(), Some(&head));
    assert_eq!(runner.step(&mut b, hand_in()).unwrap().commit, Some(head));
}

#[test]
fn edit_batch_leaves_no_changes_on_a_bad_match_or_a_failed_git_add() {
    let mut b = Builder::new(GREEN);
    let repo = b.a.repo_dir.clone();
    fs::write(repo.join(".gitignore"), "ignored\n").unwrap();
    fs::write(repo.join("src/old"), "old\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "ignore one path"]);
    b.a.base_commit = git(&repo, &["rev-parse", "HEAD"]);
    b.a.writable_files = vec!["src/".into()];
    b.a.allow_new_files = true;
    b.a.allow_delete_files = true;
    let (mut b, mut runner) = b.claim();
    for batch in [
        r#"{"op":"edit_batch","changes":[
            {"op":"delete_file","path":"src/old"},
            {"op":"create_file","path":"src/old","content":"replacement"}
        ]}"#,
        r#"{"op":"edit_batch","changes":[
            {"op":"edit","before":"change me","after":"changed"},
            {"op":"delete_file","path":".gitignore"}
        ]}"#,
        r#"{"op":"edit_batch","changes":[
            {"op":"create_file","path":"src/new/file","content":"new"},
            {"op":"edit","before":"absent","after":"changed"}
        ]}"#,
        r#"{"op":"edit_batch","changes":[
            {"op":"edit","before":"change me","after":"changed"},
            {"op":"delete_file","path":"src/old"},
            {"op":"create_file","path":"src/new/ignored","content":"ignored"}
        ]}"#,
    ] {
        assert!(runner.run_json(&mut b, batch).is_err());
        assert_eq!(git(&repo, &["rev-parse", "HEAD"]), b.a.base_commit);
        assert!(git(&repo, &["status", "--porcelain", "--untracked-files=all"]).is_empty());
        assert!(!repo.join("src/new").exists());
        assert_eq!(fs::read(repo.join(FILE)).unwrap(), b"answer: change me\n");
        assert_eq!(fs::read(repo.join("src/old")).unwrap(), b"old\n");
    }
    assert_eq!(b.times(program::RUN), 2);
}

#[test]
fn edit_batch_enforces_bounds_and_grants_before_running_sequential_edits() {
    let mut b = Builder::new(GREEN);
    b.a.writable_files = vec!["src/".into()];
    let (mut b, mut runner) = b.claim();
    let mut edits = vec![FileChange::Edit {
        path: None,
        before: "change me".into(),
        after: "1".into(),
    }];
    edits.extend((1..33).map(|i| FileChange::Edit {
        path: Some(FILE.into()),
        before: i.to_string(),
        after: (i + 1).to_string(),
    }));
    for changes in [
        vec![],
        edits.clone(),
        vec![
            edits[0].clone(),
            FileChange::DeleteFile { path: FILE.into() },
        ],
        vec![
            edits[0].clone(),
            FileChange::CreateFile {
                path: "src/new".into(),
                content: "new".into(),
            },
        ],
    ] {
        assert!(
            runner
                .step(&mut b, ToolAction::EditBatch { changes })
                .is_err()
        );
    }
    assert_eq!(b.times(program::RUN), 0);
    edits.pop();
    runner
        .step(&mut b, ToolAction::EditBatch { changes: edits })
        .unwrap();
    assert_eq!(fs::read(b.a.repo_dir.join(FILE)).unwrap(), b"answer: 32\n");
}

/// The hand-in takes a passed check of this very commit in this very try, and nothing else.
#[test]
fn rejects_bad_check_stale_receipt_and_unknown_fields() {
    let (mut b, mut runner) =
        Builder::claimed("echo green; grep -q 'change me' src/answer.txt || echo trailing");
    // The command passes at the base; that receipt is of no use after the edit.
    let args = RunArgs {
        work: b.a.work_key.clone(),
        worktree: b.a.repo_dir.to_str().unwrap().into(),
        command: b.a.done_command.clone(),
        expect: "green".into(),
        env: vec![],
    };
    done(
        b.v.call_as(&b.b.key, program::RUN, &args, b.a.table_place),
        &program::RUN,
    );
    b.v.ticks(3);
    assert!(b.runs()[0].passed);
    runner.step(&mut b, edit("change me", "new")).unwrap();
    assert!(runner.step(&mut b, hand_in()).is_err());
    let checked = runner.step(&mut b, ToolAction::Check).unwrap();
    assert_eq!(
        (checked.ok, checked.check_last_line.as_deref()),
        (false, Some("trailing"))
    );
    assert!(runner.step(&mut b, hand_in()).is_err());
    assert_eq!(b.times(program::HAND_IN), 0);

    let (mut b, mut runner) = Builder::claimed(GREEN);
    runner.step(&mut b, edit("change me", "valid")).unwrap();
    assert!(runner.step(&mut b, ToolAction::Check).unwrap().ok);
    let calls = b.called.len();
    for raw in [
        r#"{"op":"hand_in","text":"ok","worktree":"elsewhere"}"#,
        r#"{"op":"claim","code":"other"}"#,
        r#"{"op":"plan","text":"a","text":"b"}"#,
        r#"{"op":"land"}"#,
        r#"["hand_in","ok"]"#,
        "{",
    ] {
        assert_eq!(
            runner.run_json(&mut b, raw).unwrap_err().word.as_str(),
            "native_tools.invalid_action",
            "{raw}"
        );
    }
    assert_eq!(b.called.len(), calls);
    let repo = b.a.repo_dir.clone();
    fs::write(repo.join(FILE), "not checked").unwrap();
    assert!(runner.step(&mut b, hand_in()).is_err());
    git(&repo, &["update-index", "--assume-unchanged", FILE]);
    assert!(
        runner.step(&mut b, hand_in()).is_err(),
        "a change hidden from git's status"
    );
    git(&repo, &["update-index", "--no-assume-unchanged", FILE]);
    git(&repo, &["commit", "-qam", "another head"]);
    assert!(runner.step(&mut b, hand_in()).is_err());
    git(&repo, &["reset", "-q", "--hard", "HEAD^"]);
    b.reassign(b.b.person.into());
    assert!(runner.step(&mut b, ToolAction::Claim).unwrap().ok);
    assert!(
        runner.step(&mut b, hand_in()).is_err(),
        "the check was the try before's"
    );
    assert_eq!(b.times(program::HAND_IN), 0);
}

/// An edit whose check failed is mended in the same one commit, and its next check is another run. The same check told
/// again is the same run, and an edit that passed is not changed any more.
#[test]
fn a_failed_check_is_mended_in_the_one_commit() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    let repo = b.a.repo_dir.clone();
    let stands = || {
        (
            git(&repo, &["rev-parse", "HEAD"]),
            git(&repo, &["status", "--porcelain"]),
        )
    };
    runner
        .step(&mut b, edit("answer: change me", "no answer"))
        .unwrap();
    assert!(!runner.step(&mut b, ToolAction::Check).unwrap().ok);
    let failed = stands();
    let back = edit("no answer", "answer: change me");
    assert!(runner.step(&mut b, back).is_err(), "it leaves no commit");
    assert_eq!(stands(), failed);
    let mended = runner
        .step(&mut b, edit("no answer", "answer: mended"))
        .unwrap()
        .commit
        .unwrap();
    for _ in 0..2 {
        assert!(runner.step(&mut b, ToolAction::Check).unwrap().ok);
    }
    assert!(runner.step(&mut b, edit("mended", "again")).is_err());
    assert_eq!(stands(), (mended, String::new()));
    assert_eq!(git(&repo, &["rev-parse", "HEAD^"]), b.a.base_commit);
    let [_, failed, _, _, passed, again] = &b.runs_asked[..] else {
        panic!("three edits and three checks: {}", b.runs_asked.len())
    };
    assert!(failed != passed && passed == again);
}

/// Code waits for the Owner's review until he lets it run, and a refusal of the Gate's comes back as it is.
#[test]
fn preserves_review_and_a_missing_power() {
    let mut b = Builder::new(GREEN);
    b.review(true);
    // The table: the builder holds no power to write notes there.
    b.a.work_place = b.a.table_place;
    let mut runner = NativeToolRunner::new(b.a.clone()).unwrap();
    assert!(
        runner
            .step(&mut b, ToolAction::Plan { text: PLAN.into() })
            .is_err(),
        "no claim yet"
    );
    assert_eq!(
        runner.step(&mut b, ToolAction::Claim).unwrap_err().word,
        pack_code_mode::words::REVIEW_NEEDED
    );
    let task: TaskSeen =
        b.v.owner(tasks::GET, &TaskRef { task: b.a.task }, b.a.table_place);
    assert!(task.attempt.is_none());
    b.review(false);
    runner.step(&mut b, ToolAction::Claim).unwrap();
    let refused = runner
        .step(&mut b, ToolAction::Plan { text: PLAN.into() })
        .unwrap_err();
    assert_eq!(refused.word.as_str(), "grant.missing_power");
}

/// A task given to somebody else ends the builder's try: no step writes or runs any more.
#[test]
fn reassignment_closes_the_bound_try_and_preserves_take_denial() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    runner.step(&mut b, edit("change me", "other")).unwrap();
    assert!(runner.step(&mut b, ToolAction::Check).unwrap().ok);
    let owner = b.v.owner_person();
    b.reassign(owner.into());
    let runs = b.runs().len();
    for action in [
        ToolAction::Plan { text: PLAN.into() },
        edit("other", "again"),
        ToolAction::Check,
        hand_in(),
    ] {
        assert_eq!(
            runner.step(&mut b, action).unwrap_err().word,
            pack_program::words::NOT_THE_HOLDER
        );
    }
    assert_eq!(
        runner.step(&mut b, ToolAction::Claim).unwrap_err().word,
        pack_tasks::words::NOT_ASSIGNEE
    );
    assert_eq!((b.notes().len(), b.runs().len()), (0, runs));
}

/// An edit replaces one text that stands once, in the clean file at the base, through no link.
#[test]
fn refuses_non_unique_edits_and_invalid_bases() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    let mut refused = |b: &mut Builder, action| assert!(runner.step(b, action).is_err());
    for action in [
        edit("absent", "other"),
        edit("e", "other"),
        edit("change me", "a\0b"),
    ] {
        refused(&mut b, action);
    }
    let repo = b.a.repo_dir.clone();
    assert_eq!(
        (
            git(&repo, &["status", "--porcelain"]),
            git(&repo, &["rev-parse", "HEAD"])
        ),
        (String::new(), b.a.base_commit.clone())
    );
    let (path, target) = (
        repo.join(FILE),
        b.v.machine.folder().join("main").join(FILE),
    );
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    refused(&mut b, edit("change me", "other"));
    assert_eq!(fs::read_to_string(target).unwrap(), "answer: change me\n");
    fs::remove_file(&path).unwrap();
    fs::write(path, "dirty: change me").unwrap();
    refused(&mut b, edit("change me", "other"));
    git(&repo, &["commit", "-qam", "moved base"]);
    refused(&mut b, edit("change me", "other"));
}

/// The process port takes no run that names a socket or a key, be it in the env or in the command.
#[test]
fn leak_guard_rejects_sockets_keys_and_command_leaks() {
    let taken = |command: &str, name: &str, value: &str| {
        let asked = ProcessRequest {
            worktree: "/repo".into(),
            command: command.into(),
            env: vec![(name.into(), value.into())],
            keep: 1,
            tree: true,
            owners: false,
            fenced: true,
            admit: String::new(),
            actor: String::new(),
        };
        std::panic::catch_unwind(|| carries_no_secret(&asked)).is_ok()
    };
    assert!(taken(GREEN, "FILE", FILE));
    for (name, value) in [
        ("SSH_AUTH_SOCK", "/run/agent.sock"),
        ("AGENT", "/run/agent.sock"),
        ("PRIVATE_KEY", "secret"),
        ("IDENTITY", "/somewhere/.ssh/id_ed25519"),
        ("FOO_KEY_DIR", "/tmp/k"),
        ("MY_SOCKET", "/tmp/s"),
        ("KEY", "secret"),
        ("HOME", "/root"),
    ] {
        assert!(!taken(GREEN, name, value), "{name}={value}");
    }
    assert!(!taken("cat /somewhere/.ssh/id_ed25519", "FILE", FILE));
}

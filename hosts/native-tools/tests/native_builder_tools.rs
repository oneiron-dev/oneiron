//! A native builder's steps (`claim`, `plan`, `edit`, `check`, `hand_in`) through the caller's own code mode, in a real
//! vault with a real git worktree and the real sandbox: what a whole row of work leaves, and what each step refuses.

#[path = "native_builder_tools/acts.rs"]
mod acts;

use core_gate::core_body::{part_a::memory, part_a::setting, part_b::machine};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, FarAnswer};
use host_native_tools::{Assignment, CallerPort, NativeToolRunner, ToolAction};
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
use proofs_host::{Build, LetIn, Vault, done};
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

fn git(dir: &Path, args: &[&str]) -> String {
    let mut git = Command::new("git");
    git.env_clear().current_dir(dir);
    for setting in [
        "user.name=B",
        "user.email=b@example.invalid",
        "commit.gpgsign=false",
    ] {
        git.args(["-c", setting]);
    }
    said(git.args(args).output().unwrap()).trim_end().to_owned()
}

fn carries_no_secret(asked: &ProcessRequest) {
    let private = [
        ".sock",
        ".ssh",
        "oneiron_",
        "ssh_auth_sock",
        "/keys/",
        "private_key",
        "key_path",
        "sockets:",
        "id_rsa",
        "id_ed25519",
    ];
    let clean = |text: &str| !private.iter().any(|word| text.contains(word));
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

fn sandbox(payload: &[u8]) -> Vec<u8> {
    let asked: ProcessRequest = serde_json::from_slice(payload).unwrap();
    assert!(asked.tree && asked.fenced && !asked.owners && asked.admit.is_empty());
    carries_no_secret(&asked);
    let repo = Path::new(&asked.worktree);
    let tree = json!({
        "commit": git(repo, &["rev-parse", "HEAD"]),
        "changed": !git(repo, &["status", "--porcelain"]).is_empty()
    });
    let scratch = tempfile::tempdir().unwrap();
    fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let out = said(fed(
        Command::new(env!("CARGO_BIN_EXE_native-tools-sandbox")).arg(scratch.path()),
        payload,
    ));
    let mut receipt: serde_json::Value = serde_json::from_str(&out).unwrap();
    let expected = if cfg!(target_os = "macos") {
        "host.fence.macos_seatbelt_run"
    } else {
        "host.fence.linux_landlock_run"
    };
    assert_eq!(receipt["fence"], expected);
    (receipt["millis"], receipt["tree"]) = (json!(1), tree);

    receipt.to_string().into_bytes()
}

/// The host's process port: the pack's exact request in the sandbox, with the state of the tree before it.
struct LocalProcess;

impl OutsidePort for LocalProcess {
    fn send(&self, _: Id, request: &[u8]) -> SendOutcome {
        let wire = WireRequest::read(request).unwrap();
        SendOutcome::Sent {
            answer: FarAnswer {
                status: 200,
                headers: vec![],
                body: sandbox(&wire.payload),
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
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_outside(pack_program::PORT, Arc::new(LocalProcess))
        .opening_with(|opening| {
            opening.forms = vec![
                pack_code_mode::forms,
                pack_tasks::forms,
                pack_program::forms,
                pack_notes::forms,
            ];
            let core = core_gate::tables::core_decl().unwrap();
            let forms = Forms::of(&core, &opening.compiled, &opening.forms);
            opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
        });
    let mut vault = Vault::open(build.clone());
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
    vault: Vault,
    actor: LetIn,
    assignment: Assignment,
    /// The verb of each step's one import, and the programs that called them.
    called: Vec<Name>,
    codes: String,
    /// The bytes each run was asked in: all that a journal which makes no step twice knows a run by.
    runs_asked: Vec<Vec<u8>>,
}

impl CallerPort for Builder {
    fn now(&self) -> Moment {
        Moment(self.vault.now())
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
                self.assignment.work_place
            } else {
                self.assignment.table_place
            }
        );
        self.called.push(import.clone());
        self.codes += &call.code;
        if *import == program::RUN {
            self.runs_asked.push(args.clone());
        }
        let result = self.gate(verb, place, args);
        if *import == program::READ && result.is_ok() {
            self.vault.ticks(3);
        }
        result
    }
}

impl Builder {
    fn gate(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        let input = ActInput {
            args,
            ..Default::default()
        };
        match self.vault.call(Some(self.actor.key), verb, input, place) {
            CallAnswer::Done { output, .. } => Ok(output),
            CallAnswer::Refused { refusal, .. } => Err(refusal),
            held => panic!("{held:?}"),
        }
    }

    /// A builder with the grants it needs and no more, given a task whose check is `command`.
    fn new(command: &str) -> Self {
        let mut vault = vault();
        let place =
            |label: &[u8]| Place::whole_world(Id::of(Purpose::new("native_tools.test"), &[label]));
        let (table_place, work_place) = (place(b"table"), place(b"work"));
        let actor = vault.let_in_agent("B", None);
        let this = vault.this_machine().id;
        let named = vault.owner_answer(
            machine::NAME_AGENT,
            &(actor.person, this, None::<Id>),
            core_vault::log::log_place(),
        );
        vault.done_or_confirmed(named, &machine::NAME_AGENT);
        let who = Holder::person(actor.person);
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
        vault.give(who, None, &at_table, Reach::At(table_place));
        vault.give(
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
            let _: notes::KindNamed = vault.owner(note::KIND_REGISTER, &args, work_place);
        }
        let mut args = CreateArgs::line("Change the answer");
        args.assignee = Some(actor.person.into());
        args.brief.done_means = vec![command.into(), "green".into()];
        let Created { task, .. } = vault.owner(tasks::CREATE, &args, table_place);
        let (main, repo_dir) = (
            vault.machine.folder().join("main"),
            vault.machine.folder().join("repo"),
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
        let assignment = Assignment {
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
        Self {
            vault,
            actor,
            assignment,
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
        let mut runner = NativeToolRunner::new(self.assignment.clone()).unwrap();
        assert!(runner.run_json(&mut self, r#"{"op":"claim"}"#).unwrap().ok);
        (self, runner)
    }

    fn review(&mut self, on: bool) {
        done(
            self.vault.set(
                None,
                pack_code_mode::keys::OUTSIDE_CODE_REVIEW,
                Value::Bool(on),
            ),
            &setting::SET,
        );
    }

    fn notes(&mut self) -> Vec<notes::NoteSeen> {
        let args = notes::ListArgs {
            about: Some(self.assignment.task),
            ..Default::default()
        };
        self.vault
            .owner(note::LIST, &args, self.assignment.work_place)
    }

    fn runs(&mut self) -> Vec<RunSeen> {
        self.vault.owner(
            program::RECEIPTS,
            &self.assignment.work_key,
            self.assignment.table_place,
        )
    }

    fn reassign(&mut self, to: Id) {
        let _: Moved = self.vault.owner(
            tasks::REASSIGN,
            &AssignArgs {
                task: self.assignment.task,
                to,
            },
            self.assignment.table_place,
        );
    }

    fn commit_base(&mut self) {
        let repo = &self.assignment.repo_dir;
        git(repo, &["add", "."]);
        git(repo, &["commit", "-qm", "fixture"]);
        self.assignment.base_commit = git(repo, &["rev-parse", "HEAD"]);
    }

    fn allow_file_changes(&mut self) {
        self.assignment.writable_files = vec!["src/".into()];
        self.assignment.allow_new_files = true;
        self.assignment.allow_delete_files = true;
    }

    fn assert_clean(&self, head: &str) {
        let repo = &self.assignment.repo_dir;
        assert_eq!(git(repo, &["rev-parse", "HEAD"]), head);
        assert!(git(repo, &["status", "--porcelain", "--untracked-files=all"]).is_empty());
        if head != self.assignment.base_commit {
            assert_eq!(
                git(repo, &["show", "-s", "--format=%P", "HEAD"]),
                self.assignment.base_commit
            );
        }
    }

    fn finish(&mut self, runner: &mut NativeToolRunner, head: &str) {
        self.assert_clean(head);
        let checked = runner.run_json(self, r#"{"op":"check"}"#).unwrap();
        assert_eq!(checked.check_passed, Some(true));
        assert_eq!(checked.check_last_line.as_deref(), Some("green"));
        assert_eq!(checked.commit.as_deref(), Some(head));
        let handed = runner.step(self, hand_in()).unwrap();
        assert!(handed.ok);
        assert_eq!(handed.commit.as_deref(), Some(head));
        assert_eq!(handed.hand_in_attempt, Some(1));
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
    b.finish(&mut runner, &head);
    let (a, builder) = (b.assignment.clone(), Id::from(b.actor.person));
    assert_eq!(
        fs::read_to_string(a.repo_dir.join(FILE)).unwrap(),
        format!("answer: {after}\n")
    );
    let task: TaskSeen = b
        .vault
        .owner(tasks::GET, &TaskRef { task: a.task }, a.table_place);
    let row: LandingSeen = b.vault.owner(program::LANDING, &a.work_key, a.table_place);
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
    let text: Option<String> = b
        .vault
        .owner(memory::READ_DOCUMENT, &plan.note, a.work_place);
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
    let repo = b.assignment.repo_dir.clone();
    for path in ["src/a.txt", "src/b.txt", "src/c.txt"] {
        fs::write(repo.join(path), "old\n").unwrap();
    }
    b.commit_base();
    b.assignment.writable_file = "src/a.txt".into();
    b.assignment.writable_files = vec!["src/b.txt".into(), "src/c.txt".into(), "src/new/".into()];
    b.assignment.allow_new_files = true;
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
    b.assert_clean(&head);
    assert_eq!(
        git(&repo, &["diff", "--name-only", "HEAD^", "HEAD"]),
        "src/a.txt\nsrc/b.txt\nsrc/c.txt\nsrc/new/added.txt"
    );
    assert_eq!(
        fs::read_to_string(repo.join("src/new/added.txt")).unwrap(),
        content
    );
}

#[test]
fn file_operations_require_a_grant_and_a_private_target_inside_its_scope() {
    let mut b = Builder::new(GREEN);
    let repo = b.assignment.repo_dir.clone();
    fs::create_dir(repo.join("src/new")).unwrap();
    for (path, body) in [
        ("outside", "not assigned"),
        ("src/other.txt", "change me"),
        ("src/new/original", "change me"),
        ("src/bad\nname", "keep"),
        (".gitignore", "untracked\n"),
    ] {
        fs::write(repo.join(path), body).unwrap();
    }
    std::os::unix::fs::symlink("../answer.txt", repo.join("src/new/link")).unwrap();
    std::os::unix::fs::symlink("..", repo.join("src/new/dir")).unwrap();
    fs::hard_link(repo.join("src/new/original"), repo.join("src/new/hard")).unwrap();
    b.commit_base();
    fs::write(repo.join("src/untracked"), "keep").unwrap();
    b.assignment.writable_files = vec!["src/new/".into()];

    // An older assignment has no deletion grant.
    let mut legacy = json!(b.assignment);
    legacy.as_object_mut().unwrap().remove("allow_delete_files");
    b.assignment = serde_json::from_value(legacy).unwrap();
    let create = |path: &str| ToolAction::CreateFile {
        path: path.into(),
        content: "replacement".into(),
    };
    let delete = |path: &str| ToolAction::DeleteFile { path: path.into() };
    let (mut b, mut runner) = b.claim();
    for action in [create("src/new/added.txt"), delete(FILE)] {
        assert!(runner.step(&mut b, action).is_err());
    }

    b.reassign(b.actor.person.into());
    b.assignment.allow_new_files = true;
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
        let action = ToolAction::Edit {
            path: Some(path.into()),
            before: "change me".into(),
            after: "changed".into(),
        };
        assert!(runner.step(&mut b, action).is_err(), "{path}");
    }
    b.assert_clean(&b.assignment.base_commit);
    assert_eq!(fs::read(repo.join(FILE)).unwrap(), b"answer: change me\n");

    b.reassign(b.actor.person.into());
    b.assignment.allow_delete_files = true;
    b.assignment.allow_new_files = false;
    b.assignment.writable_files = vec!["src/".into(), "src".into()];
    let (mut b, mut runner) = b.claim();
    for path in [
        "outside",
        "src/../outside",
        "src/untracked",
        "src/new/link",
        "src/new/hard",
        "src/bad\nname",
        "src",
    ] {
        assert!(runner.step(&mut b, delete(path)).is_err(), "{path}");
    }
    assert_eq!(b.times(program::RUN), 0);
    b.assert_clean(&b.assignment.base_commit);
    assert_eq!(fs::read(repo.join("src/untracked")).unwrap(), b"keep");
    let deleted = runner
        .run_json(&mut b, r#"{"op":"delete_file","path":"src/answer.txt"}"#)
        .unwrap();
    b.assert_clean(&deleted.commit.unwrap());
    assert!(!repo.join(FILE).exists());
}

#[test]
fn delete_and_create_file_directory_swap_over_two_steps_succeeds_and_hands_in() {
    for (old, new) in [
        ("src/a", "src/a/b"),
        ("src/a/b", "src/a"),
        ("src/a", "src/a/b/c"),
        ("src/a/b/c", "src/a"),
        ("src/x/y", "src/x"),
    ] {
        let mut b = Builder::new(&format!("grep -qx new {new} && echo green"));
        let repo = b.assignment.repo_dir.clone();
        let file = repo.join(old);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "old\n").unwrap();
        b.commit_base();
        b.allow_file_changes();
        let (mut b, mut runner) = b.claim();

        let delete = json!({"op":"delete_file", "path":old});
        let create = json!({"op":"create_file", "path":new, "content":"new\n"});
        let batch = json!({"op":"edit_batch", "changes":[delete, create]});
        assert!(runner.run_json(&mut b, &batch.to_string()).is_err());
        assert_eq!(b.times(program::RUN), 0);
        b.assert_clean(&b.assignment.base_commit);

        for action in [delete, create] {
            let edit = runner.run_json(&mut b, &action.to_string()).unwrap();
            assert_eq!(edit.commit.unwrap(), git(&repo, &["rev-parse", "HEAD"]));
        }
        let head = git(&repo, &["rev-parse", "HEAD"]);
        b.finish(&mut runner, &head);
    }
}

#[test]
fn edit_batch_checks_and_hands_in_one_commit_for_all_four_files() {
    let mut b = Builder::new(
        "grep -qx 'answer: done' src/answer.txt && grep -qx updated src/second && \
         grep -qx added src/new/third && test ! -e src/obsolete && echo green",
    );
    let repo = b.assignment.repo_dir.clone();
    fs::write(repo.join("src/second"), "old\n").unwrap();
    fs::write(repo.join("src/obsolete"), "unused\n").unwrap();
    b.commit_base();
    b.allow_file_changes();
    let (mut b, mut runner) = b.claim();
    let batch = r#"{"op":"edit_batch","changes":[
        {"op":"create_file","path":"src/new/third","content":"added\n"},
        {"op":"edit","before":"change me","after":"done"},
        {"op":"delete_file","path":"src/obsolete"},
        {"op":"edit","path":"src/second","before":"old","after":"updated"}
    ]}"#;
    let head = runner.run_json(&mut b, batch).unwrap().commit.unwrap();
    assert_eq!(b.times(program::RUN), 1);
    b.finish(&mut runner, &head);
}

#[test]
fn edit_batch_leaves_no_changes_on_a_bad_match_or_a_failed_git_add() {
    let mut b = Builder::new(GREEN);
    let repo = b.assignment.repo_dir.clone();
    fs::write(repo.join(".gitignore"), "ignored\n").unwrap();
    fs::write(repo.join("src/old"), "old\n").unwrap();
    b.commit_base();
    b.allow_file_changes();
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
        b.assert_clean(&b.assignment.base_commit);
        assert!(!repo.join("src/new").exists());
        assert_eq!(fs::read(repo.join(FILE)).unwrap(), b"answer: change me\n");
        assert_eq!(fs::read(repo.join("src/old")).unwrap(), b"old\n");
    }
    assert_eq!(b.times(program::RUN), 2);
}

#[test]
fn edit_batch_enforces_bounds_and_grants_before_running_sequential_edits() {
    let mut b = Builder::new(GREEN);
    b.assignment.writable_files = vec!["src/".into()];
    let (mut b, mut runner) = b.claim();
    let mut edits = vec![json!({"op":"edit","before":"change me","after":"1"})];
    edits.extend((1..33).map(|i| {
        json!({"op":"edit","path":FILE,
            "before":i.to_string(),"after":(i+1).to_string()
        })
    }));
    let mut batch = |changes: &[serde_json::Value]| {
        let request = json!({"op":"edit_batch","changes":changes});
        runner.run_json(&mut b, &request.to_string())
    };
    assert!(batch(&[]).is_err());
    assert!(batch(&edits).is_err());
    for denied in [
        json!({"op":"delete_file","path":FILE}),
        json!({"op":"create_file","path":"src/new","content":"new"}),
    ] {
        assert!(batch(&[edits[0].clone(), denied]).is_err());
    }
    assert_eq!(b.times(program::RUN), 0);
    let request = json!({"op":"edit_batch","changes":&edits[..32]});
    runner.run_json(&mut b, &request.to_string()).unwrap();
    assert_eq!(
        fs::read(b.assignment.repo_dir.join(FILE)).unwrap(),
        b"answer: 32\n"
    );
}

#[test]
fn rejects_bad_check_stale_receipt_and_unknown_fields() {
    let (mut b, mut runner) =
        Builder::claimed("echo green; grep -q 'change me' src/answer.txt || echo trailing");
    // The command passes at the base; that receipt is of no use after the edit.
    let args = RunArgs {
        work: b.assignment.work_key.clone(),
        worktree: b.assignment.repo_dir.to_str().unwrap().into(),
        command: b.assignment.done_command.clone(),
        expect: "green".into(),
        env: vec![],
    };
    done(
        b.vault
            .call_as(&b.actor.key, program::RUN, &args, b.assignment.table_place),
        &program::RUN,
    );
    b.vault.ticks(3);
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
    let mut invalid = |raw: &str| {
        let refusal = runner.run_json(&mut b, raw).unwrap_err();
        assert_eq!(
            refusal.word.as_str(),
            "native_tools.invalid_action",
            "{raw}"
        );
    };
    for raw in [
        r#"{"op":"hand_in","text":"ok","worktree":"elsewhere"}"#,
        r#"{"op":"claim","code":"other"}"#,
        r#"{"op":"plan","text":"a","text":"b"}"#,
        r#"{"op":"land"}"#,
        r#"["hand_in","ok"]"#,
        "{",
    ] {
        invalid(raw);
    }
    for (field, value) in [
        ("SSH_AUTH_SOCK", "/run/agent.sock"),
        ("AGENT", "/run/agent.sock"),
        ("PRIVATE_KEY", "secret"),
        ("IDENTITY", "/somewhere/.ssh/id_ed25519"),
        ("FOO_KEY_DIR", "/tmp/k"),
        ("MY_SOCKET", "/tmp/s"),
        ("KEY", "secret"),
        ("HOME", "/root"),
        ("command", "cat /somewhere/.ssh/id_ed25519"),
    ] {
        invalid(&json!({"op":"check",(field):value}).to_string());
    }
    assert_eq!(b.called.len(), calls);
    let repo = b.assignment.repo_dir.clone();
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
    b.reassign(b.actor.person.into());
    assert!(runner.step(&mut b, ToolAction::Claim).unwrap().ok);
    assert!(
        runner.step(&mut b, hand_in()).is_err(),
        "the check was the try before's"
    );
    assert_eq!(b.times(program::HAND_IN), 0);
}

#[test]
fn a_failed_check_is_mended_in_the_one_commit() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    let failed = runner
        .step(&mut b, edit("answer: change me", "no answer"))
        .unwrap()
        .commit
        .unwrap();
    assert!(!runner.step(&mut b, ToolAction::Check).unwrap().ok);
    b.assert_clean(&failed);
    let back = edit("no answer", "answer: change me");
    assert!(runner.step(&mut b, back).is_err(), "it leaves no commit");
    b.assert_clean(&failed);
    let mended = runner
        .step(&mut b, edit("no answer", "answer: mended"))
        .unwrap()
        .commit
        .unwrap();
    for _ in 0..2 {
        assert!(runner.step(&mut b, ToolAction::Check).unwrap().ok);
    }
    assert!(runner.step(&mut b, edit("mended", "again")).is_err());
    b.assert_clean(&mended);
    let [_, failed, _, _, passed, again] = &b.runs_asked[..] else {
        panic!("three edits and three checks: {}", b.runs_asked.len())
    };
    assert!(failed != passed && passed == again);
}

#[test]
fn preserves_review_and_a_missing_power() {
    let mut b = Builder::new(GREEN);
    b.review(true);
    // The table: the builder holds no power to write notes there.
    b.assignment.work_place = b.assignment.table_place;
    let mut runner = NativeToolRunner::new(b.assignment.clone()).unwrap();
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
    let task: TaskSeen = b.vault.owner(
        tasks::GET,
        &TaskRef {
            task: b.assignment.task,
        },
        b.assignment.table_place,
    );
    assert!(task.attempt.is_none());
    b.review(false);
    runner.step(&mut b, ToolAction::Claim).unwrap();
    let refused = runner
        .step(&mut b, ToolAction::Plan { text: PLAN.into() })
        .unwrap_err();
    assert_eq!(refused.word.as_str(), "grant.missing_power");
}

#[test]
fn reassignment_closes_the_bound_try_and_preserves_take_denial() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    runner.step(&mut b, edit("change me", "other")).unwrap();
    assert!(runner.step(&mut b, ToolAction::Check).unwrap().ok);
    let owner = b.vault.owner_person();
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

#[test]
fn refuses_non_unique_edits_and_invalid_bases() {
    let (mut b, mut runner) = Builder::claimed(GREEN);
    for action in [
        edit("absent", "other"),
        edit("e", "other"),
        edit("change me", "a\0b"),
    ] {
        assert!(runner.step(&mut b, action).is_err());
    }
    let repo = b.assignment.repo_dir.clone();
    b.assert_clean(&b.assignment.base_commit);
    let (path, target) = (
        repo.join(FILE),
        b.vault.machine.folder().join("main").join(FILE),
    );
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(runner.step(&mut b, edit("change me", "other")).is_err());
    assert_eq!(fs::read_to_string(target).unwrap(), "answer: change me\n");
    fs::remove_file(&path).unwrap();
    fs::write(path, "dirty: change me").unwrap();
    assert!(runner.step(&mut b, edit("change me", "other")).is_err());
    git(&repo, &["commit", "-qam", "moved base"]);
    assert!(runner.step(&mut b, edit("change me", "other")).is_err());
}

#[test]
fn a_similar_prefix_cannot_explain_an_ignored_path_left_after_deletion() {
    for old in ["src/a", "src/a/b"] {
        let mut b = Builder::new(GREEN);
        let repo = b.assignment.repo_dir.clone();
        let file = repo.join(old);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "old").unwrap();
        git(&repo, &["add", old]);
        fs::write(repo.join(".gitignore"), "/src/a\n").unwrap();
        b.commit_base();
        b.allow_file_changes();
        let (mut b, mut runner) = b.claim();
        for action in [
            ToolAction::DeleteFile { path: old.into() },
            ToolAction::CreateFile {
                path: "src/ab/new".into(),
                content: "new".into(),
            },
        ] {
            runner.step(&mut b, action).unwrap();
        }
        let path = repo.join("src/a");
        let absent = "Expected the deleted file to be absent";
        let mut check = |why: &str| {
            assert!(git(&repo, &["status", "--porcelain"]).is_empty());
            let refused = runner.step(&mut b, ToolAction::Check).unwrap_err();
            assert_eq!(refused.why, why);
        };
        if old == "src/a" {
            fs::create_dir(&path).unwrap();
            check(absent);
            fs::remove_dir(&path).unwrap();
        }
        std::os::unix::fs::symlink("missing", &path).unwrap();
        check("Symlink in assigned file path");
        fs::remove_file(&path).unwrap();
        fs::write(&path, "still here").unwrap();
        check(absent);
        assert_eq!(b.times(program::RUN), 2);
    }
}

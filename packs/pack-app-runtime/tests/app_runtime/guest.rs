//! The sentences that need a guest, through the base host's in-program runner (J1): `app.handle` stages the handler
//! its artifact's pinned tree names and calls the core's runner port with no filler named; each import comes back
//! to the act. HONEST MEASURE: the interpreter is this test's own [`Script`], not a real app's runtime (that is the
//! pack `sandbox-runner`'s; a native fence is J5): each row these tests pass reads "PASSED WITH THE TEST'S
//! IN-PROGRAM INTERPRETER".

use super::*;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use pack_app_runtime::forms::{self, AppResponse, GuestRequest, StateKeyed, StateSwap, StateWrite, StateWritten};
use pack_app_runtime::{imports, words};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The test's interpreter, handed to the host under the contract's in-program fence. A guest runs the handler's
/// code it was loaded with: commands split by `;` (`read K`, `write K V`, `swap K EXPECTED V`, `ask IMPORT`), each
/// one import; any other word is no command. `{path}` in the code stands for the request's path without its first
/// `/` (a key named by the request). It then answers the target it was handed, what each import answered
/// and the names of the headers it was handed, with a `set-cookie` of its own.
#[derive(Default)]
pub struct Script {
    pub loaded: AtomicUsize,
    pub alive: Arc<AtomicUsize>,
}

struct ScriptGuest {
    commands: VecDeque<String>,
    request: GuestRequest,
    asked: Option<String>,
    seen: Vec<String>,
    alive: Arc<AtomicUsize>,
}

impl Drop for ScriptGuest {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl InProgramFence for Script {
    fn load(&self, code: &[u8], input: &[u8], _fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        let request = forms::read::<GuestRequest>(input).ok_or(Name::new("test.not_a_request"))?;
        let code = String::from_utf8(code.to_vec()).map_err(|_| Name::new("test.not_text"))?;
        let path = request.target.split('?').next().unwrap_or_default().trim_start_matches('/').to_owned();
        let code = code.replace("{path}", &path);
        self.loaded.fetch_add(1, Ordering::SeqCst);
        self.alive.fetch_add(1, Ordering::SeqCst);
        let commands = code.split(';').map(|command| command.trim().to_owned()).filter(|command| !command.is_empty()).collect();
        Ok(Box::new(ScriptGuest { commands, request, asked: None, seen: Vec::new(), alive: self.alive.clone() }))
    }
}

impl InProgramGuest for ScriptGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
        if let (Some(command), Some(answer)) = (self.asked.take(), answer) {
            self.seen.push(seen(&command, answer));
        }
        while let Some(command) = self.commands.pop_front() {
            let parts: Vec<&str> = command.split_whitespace().collect();
            let (import, args) = match parts.as_slice() {
                ["read", key] => (imports::STATE_READ, forms::encode(&StateKeyed { key: key.to_string() })),
                ["write", key, value] => (imports::STATE_WRITE, forms::encode(&StateWrite { key: key.to_string(), value: value.as_bytes().to_vec() })),
                ["swap", key, expected, value] => {
                    let swap = StateSwap { key: key.to_string(), expected: expected.parse().expect("a revision"), value: value.as_bytes().to_vec() };
                    (imports::STATE_COMPARE_AND_SET, forms::encode(&swap))
                }
                ["ask", import] => (Name::parse(import).expect("an import's name"), Vec::new()),
                _ => continue,
            };
            self.asked = Some(parts[0].to_owned());
            return GuestStep::Import { import, args };
        }
        let headers: Vec<&str> = self.request.headers.iter().map(|header| header.name.as_str()).collect();
        let body = format!("{} | {} | headers {}", self.request.target, self.seen.join(" / "), headers.join(","));
        let set_cookie = vec![Header { name: "Set-Cookie".into(), value: b"guest=stand-in-cookie-0002".to_vec() }];
        GuestStep::Done { output: forms::encode(&AppResponse { status: 200, headers: set_cookie, body: body.into_bytes() }) }
    }
}

/// What one import answered, as the guest writes it into its response.
fn seen(command: &str, answer: ImportAnswer) -> String {
    match answer {
        ImportAnswer::Answered { output } if command == "read" => match forms::read::<Option<pack_app_runtime::forms::StateSeen>>(&output) {
            Some(Some(row)) => format!("{}={}@{}", row.key, String::from_utf8_lossy(&row.value), row.revision),
            Some(None) => "absent".into(),
            None => "unreadable".into(),
        },
        ImportAnswer::Answered { output } => forms::read::<StateWritten>(&output).map_or_else(|| "answered".into(), |written| format!("rev {}", written.revision)),
        ImportAnswer::Refused { word } => format!("refused {word}"),
        ImportAnswer::DoneNotAtHand { word } => format!("not at hand {word}"),
    }
}

/// A rooted vault whose host hands it the base host's in-program runner with `script` behind the contract's fence.
pub fn vault_running(script: &Arc<Script>) -> Vault {
    vault_running_build(build(), script)
}

/// A rooted vault of `build`, its host handing it the in-program runner with `script` behind the contract's fence.
pub fn vault_running_build(build: Build, script: &Arc<Script>) -> Vault {
    vault_of(build.with_in_program_runner(runner::FENCE_IN_PROGRAM, script.clone()))
}

fn body_of(response: AppResponse) -> String {
    String::from_utf8(response.body).expect("the guest's text")
}

/// A tree of the Owner's, published privately, with its server side on.
pub fn artifact_with(vault: &mut Vault, code: &str) -> RowKey {
    let artifact = artifact(vault, code);
    enable(vault, &artifact);
    artifact
}

/// Sentence 3 (PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER): two writers compare-and-set one key from the same
/// revision through a guest's import: the first lands, the second is answered `app.state_changed`; after a close,
/// a reopen and a tick the state and the `app.backend` row stand as written, no guest outlives the reopen, and the
/// next request reaches a guest of the new runner.
#[test]
fn sentence_3_two_writers_compare_and_set_one_lands_and_after_a_reopen_the_state_and_backend_stand_and_no_guest_outlives_it() {
    let script = Arc::new(Script::default());
    let mut vault = vault_running(&script);
    let artifact = artifact(&mut vault, "swap count 0 first; read count");
    enable(&mut vault, &artifact);
    let first = body_of(vault.owner(verbs::HANDLE, &request(&artifact), home()));
    assert!(first.contains("| rev 1 / count=first@1 |"), "the first writer landed: {first}");
    let second = body_of(vault.owner(verbs::HANDLE, &request(&artifact), home()));
    assert!(second.contains(&format!("| refused {} / count=first@1 |", words::STATE_CHANGED)), "the second lost: {second}");

    vault.close();
    vault.reopen();
    vault.ticks(1);
    assert_eq!(script.alive.load(Ordering::SeqCst), 0, "no guest outlives the reopen");
    assert_eq!(stored_backend(&mut vault, &artifact).map(|row| (row.on, row.version)), Some((true, 1)), "the backend is still on");
    let seen = state(&mut vault, &artifact);
    assert_eq!(seen.iter().map(|s| (s.key.as_str(), s.revision, s.value.as_slice())).collect::<Vec<_>>(), [("count", 1, b"first".as_slice())]);
    let third = body_of(vault.owner(verbs::HANDLE, &request(&artifact), home()));
    assert!(third.contains(&format!("| refused {} / count=first@1 |", words::STATE_CHANGED)), "{third}");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 3);
}

/// Who may run a handler is the artifact's admission (`artifacts.admits` of its published pointer): a member it
/// admits (the place's members' tier) runs it; a member it does not admit (a named tier that does not name them), a
/// member of another place who is not shown the artifact, and a member at a private app (the old door: a member who
/// is not the owner cannot run a private app's handler) all get the one word of a caller not shown the artifact,
/// and no guest is started for any of them.
#[test]
fn who_may_run_a_handler_is_the_artifacts_admission_and_a_caller_it_does_not_admit_is_answered_as_one_not_shown_it() {
    let script = Arc::new(Script::default());
    let mut vault = vault_running(&script);
    let (member, named_member, unnamed_member, member_elsewhere) = (vault.let_in("a member", Some(home())), vault.let_in("the member a named tier names", Some(home())), vault.let_in("a member no tier names", Some(home())), vault.let_in("a member elsewhere", Some(elsewhere())));
    let members = published(&mut vault, "write by member", Tier::PlaceMembers, Vec::new());
    let named = published(&mut vault, "write by named", Tier::Named, vec![Audience::Person(named_member.person.0)]);
    let private = artifact(&mut vault, "write by owner");
    for artifact in [&members, &named, &private] {
        enable(&mut vault, artifact);
    }

    let by_member: AppResponse = done_as(&mut vault, &member, &members);
    assert_eq!(by_member.status, 200, "a member the artifact admits runs its handler");
    let by_named_member: AppResponse = done_as(&mut vault, &named_member, &named);
    assert_eq!(by_named_member.status, 200, "the person a named tier names runs its handler");
    let started = script.loaded.load(Ordering::SeqCst);

    let not_shown = word(vault.call_as(&member_elsewhere.key, verbs::HANDLE, &request(&members), elsewhere()));
    assert_eq!(not_shown, words::NO_SUCH_ARTIFACT, "a member of another place is not shown the artifact");
    assert_eq!(word(vault.call_as(&unnamed_member.key, verbs::HANDLE, &request(&named), home())), not_shown, "a member the artifact does not admit");
    assert_eq!(word(vault.call_as(&member.key, verbs::HANDLE, &request(&private), home())), not_shown, "a member at a private app");
    assert_eq!(script.loaded.load(Ordering::SeqCst), started, "no guest was started for a caller not admitted");
    let owners: AppResponse = vault.owner(verbs::HANDLE, &request(&private), home());
    assert_eq!(owners.status, 200, "the owner runs the private app's handler");
}

fn done_as(vault: &mut Vault, who: &proofs_host::LetIn, artifact: &RowKey) -> AppResponse {
    let (output, _) = done(vault.call_as(&who.key, verbs::HANDLE, &request(artifact), home()), &verbs::HANDLE);
    forms::read(&output).expect("the app's response")
}

/// HIGH 4 of the reading, the guide's part 3 over the brief's line: `app.handle` declares NO undo. Request 1 writes
/// one key, request 2 another; the undo request 2 declares (if it declares one, called as declared) leaves request
/// 1's key standing: a request's undo that takes the state other requests wrote is no undo.
#[test]
fn the_undo_a_request_declares_never_takes_the_state_another_request_wrote() {
    let script = Arc::new(Script::default());
    let mut vault = vault_running(&script);
    let artifact = artifact_with(&mut vault, "write {path} written");
    for path in ["/first", "/second"] {
        let _: AppResponse = vault.owner(verbs::HANDLE, &AppRequest { path: path.into(), ..request(&artifact) }, home());
    }
    let handle = pack_app_runtime::declaration().verbs.into_iter().find(|verb| verb.name == verbs::HANDLE).expect("app.handle is declared");
    let core_pack_api::Access::Write { undo, .. } = handle.access else { panic!("app.handle writes") };
    if let core_pack_api::Undo::ByVerb { verb } = &undo {
        let undone = vault.owner_answer(verb.clone(), &AppNamed { artifact: artifact.clone() }, home());
        vault.done_or_confirmed(undone, verb);
    }
    let keys: Vec<String> = state(&mut vault, &artifact).into_iter().map(|seen| seen.key).collect();
    assert!(keys.contains(&"first".to_owned()), "request 1's key stands after request 2's declared undo: {keys:?}");
    assert_eq!(undo, core_pack_api::Undo::Unstated, "app.handle declares no undo");
}

// Loss guarded: a repointed published tree runs with no enable-holder's pin.
#[test]
fn a_request_after_a_repoint_runs_no_handler_until_enabled_again() {
    use pack_artifacts::forms::Repoint;
    let script = Arc::new(Script::default());
    let mut vault = vault_running(&script);
    let artifact = artifact(&mut vault, &format!("write ran one{}write ran two", super::trees::THEN));
    let preview = Publish { artifact: artifact.clone(), version: 1, pointer: Pointer::Preview, tier: Some(Tier::Private) };
    let binds = vec![artifact.clone(), pack_artifacts::pointer_key(&artifact, Pointer::Preview)];
    let previewed = vault.owner_frame(pack_artifacts::verbs::PUBLISH, ActInput { binds, args: postcard::to_allocvec(&preview).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(previewed, &pack_artifacts::verbs::PUBLISH);
    assert_eq!(enable(&mut vault, &artifact).version, 1);
    let repoint = Repoint { artifact: artifact.clone(), pointer: Pointer::Published, expected: 1, version: 2 };
    let binds = vec![artifact.clone(), pack_artifacts::pointer_key(&artifact, Pointer::Published)];
    let moved = vault.owner_frame(pack_artifacts::verbs::REPOINT, ActInput { binds, args: postcard::to_allocvec(&repoint).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(moved, &pack_artifacts::verbs::REPOINT);
    let rows = rows_of_the_app(&mut vault);
    let moved = vault.owner_answer(verbs::HANDLE, &request(&artifact), home());
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started: not version 1's through the preview pointer, not version 2's");
    assert_eq!(word(moved), words::PIN_NOT_PUBLISHED, "the published tree is not the pinned one");
    assert_eq!(rows_of_the_app(&mut vault), rows, "the refused request wrote nothing");
    let _: BackendState = vault.owner(verbs::DISABLE, &AppNamed { artifact: artifact.clone() }, home());
    assert_eq!(enable(&mut vault, &artifact).version, 2, "an enable pins the version the pointer pins now");
    let _: AppResponse = vault.owner(verbs::HANDLE, &request(&artifact), home());
    let seen = state(&mut vault, &artifact);
    assert_eq!(seen.iter().map(|s| (s.key.as_str(), s.value.as_slice())).collect::<Vec<_>>(), [("ran", b"two".as_slice())], "version 2's handler ran");
}

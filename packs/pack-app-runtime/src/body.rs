//! The compiled body of the app pack. A body does not write: every entry answers a batch the Gate applies. Every
//! row of an app is written FROM the artifact's row, so it is shown to the artifact's readers and goes with its
//! erase; every read is cut to the call's place.

use crate::exchange::{self, AppState, Next};
use crate::forms::artifacts::{self, Pointer, TreeAt};
use crate::forms::{self, AppNamed, AppRequest, BackendRow, BackendState, Enable, Manifest, StateCleared, StateRow, StateSeen};
use crate::{MANIFEST_PATH, PACK, declaration, imports, kinds, request, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::declaration::ContentHash;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::runner::{self, RunnerDrop, RunnerStart, RunnerStep};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, read_input};
use std::collections::BTreeMap;

/// The prefix of every row of one app: the artifact's row key, encoded (self-delimiting: no app's prefix starts
/// another's).
pub fn app_prefix(artifact: &RowKey) -> Vec<u8> {
    forms::encode(artifact)
}

fn backend_key(artifact: &RowKey) -> RowKey {
    RowKey::new(kinds::BACKEND, [app_prefix(artifact), b"/backend".to_vec()].concat())
}

fn state_prefix(artifact: &RowKey) -> Vec<u8> {
    [app_prefix(artifact), b"/s/".to_vec()].concat()
}

fn state_key(artifact: &RowKey, key: &str) -> RowKey {
    RowKey::new(kinds::STATE, [state_prefix(artifact), key.as_bytes().to_vec()].concat())
}

pub struct AppBody {
    declaration: Declaration,
    pin: Pin,
}

impl AppBody {
    pub fn new() -> AppBody {
        let declaration = declaration();
        AppBody { pin: declaration.pin(), declaration }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("the pack declares its two kinds")
    }

    /// A row of the app, written from the artifact's row.
    fn put(&self, view: &dyn View, core: &dyn CoreCalls, cx: &ActContext, kind: &Name, draft: Draft, artifact: &RowKey) -> Result<Batch, Refusal> {
        core.memory().put_table_row(view, self.kind(kind), &write_context(cx, core), draft, std::slice::from_ref(artifact))
    }

    /// Pins the tree the artifact's published pointer pins now (its version, the hash of its manifest and of the
    /// handler that manifest names, which must stand in that tree); stores no handler of its own. Over an off row or
    /// a row of the landed form it writes this version's form afresh. Refused `app.backend_on` while it is on.
    fn enable(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: Enable) -> Result<Answer, Refusal> {
        let artifact_row = shown(cx, view, &args.artifact)?;
        if backend(cx, view, &args.artifact).on().is_some() {
            return Err(Refusal::new(words::BACKEND_ON, "the server side is on: app.disable it first"));
        }
        // CHOICE[APP-PIN]: a request runs the tree this enable pinned, and only while the published pointer pins it.
        let published = published_handler(core, &args.artifact)?;
        let row = BackendRow { on: true, version: published.version, manifest: published.manifest, handler: published.handler };
        let draft = Draft::in_form(backend_key(&args.artifact), kinds::BACKEND, artifact_row.place, &row).map_err(unwritable)?;
        let batch = self.put(view, core, cx, &kinds::BACKEND, draft, &args.artifact)?;
        let state = BackendState { artifact: args.artifact, on: true, version: row.version, changed: true };
        Ok(Answer { output: forms::encode(&state), batch, ..Answer::default() })
    }

    /// Turns the server side off, its pin kept. One that is off already (or a row of the landed form, which reads as
    /// off) is answered `changed: false` and nothing is written; none at all is `app.no_backend`.
    fn disable(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AppNamed) -> Result<Answer, Refusal> {
        let artifact_row = shown(cx, view, &args.artifact)?;
        let row = match backend(cx, view, &args.artifact) {
            BackendRead::Absent => return Err(no_backend()),
            BackendRead::OtherForm => None,
            BackendRead::Read(row) => Some(row),
        };
        let Some(on) = row.clone().filter(|row| row.on) else {
            let state = BackendState { artifact: args.artifact, on: false, version: row.map_or(0, |row| row.version), changed: false };
            return Ok(Answer { output: forms::encode(&state), ..Answer::default() });
        };
        let off = BackendRow { on: false, ..on };
        let draft = Draft::in_form(backend_key(&args.artifact), kinds::BACKEND, artifact_row.place, &off).map_err(unwritable)?;
        let batch = self.put(view, core, cx, &kinds::BACKEND, draft, &args.artifact)?;
        let state = BackendState { artifact: args.artifact, on: false, version: off.version, changed: true };
        Ok(Answer { output: forms::encode(&state), batch, ..Answer::default() })
    }

    /// One request: the caller admitted by the artifact's published pointer (`artifacts.admits`), the handler's bytes
    /// read at the PUBLISHED pointer only and run only while its tree is the one the enable pinned (version, manifest
    /// hash and handler hash; else `app.pin_not_published`), staged in this act, started through
    /// the runner port with the request the guest may see, each import answered here (a key of the state read when
    /// the guest names it), the state it wrote put in this act's batch, every key it read or wrote guarded by the
    /// version it was read at.
    fn handle(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AppRequest) -> Result<Answer, Refusal> {
        let artifact_row = shown(cx, view, &args.artifact)?;
        admitted(core, &args.artifact)?;
        let pin = backend(cx, view, &args.artifact).on().ok_or_else(no_backend)?;
        let guest_request = request::guest_request(&args)
            .ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "the request's path is not app-relative, or a header does not read as one"))?;
        let published = published_handler(core, &args.artifact)?;
        if (published.version, &published.manifest, &published.handler) != (pin.version, &pin.manifest, &pin.handler) {
            return Err(Refusal::new(words::PIN_NOT_PUBLISHED, "the published tree is not the one the enable pinned: app.disable and app.enable again"));
        }
        let guest = ContentHash(core.stage_blob(&published.bytes)?.0);
        // The call names no filler and no place (J1): the runner is the host's, behind the contract's fence.
        let start = RunnerStart::new(guest, forms::encode(&guest_request), runner::FENCE_IN_PROGRAM, imports::ALL.to_vec());
        // A runner's entry that is held is no refusal: the act waits on it, and its re-run replays the guest.
        let call = |operation: Name, bytes: Vec<u8>| -> Result<Result<Vec<u8>, HeldAct>, Refusal> {
            match core.call_port(&PortCall::new(runner::PORT, operation), &bytes, None) {
                PortAnswer::Held(held) => Ok(Err(held)),
                other => other.answered().map(Ok),
            }
        };
        let mut state = AppState::default();
        // Each key the guest names: read once, cut to the call's place, its version kept for the commit's guard.
        let mut versions: BTreeMap<String, Expected> = BTreeMap::new();
        let mut load = |name: &str| -> Option<StateRow> {
            let row = view.get(&state_key(&args.artifact, name)).filter(|row| row.kind == kinds::STATE && row.place.is_inside(&cx.place));
            versions.insert(name.to_owned(), row.as_ref().map_or(Expected::Absent, |row| Expected::Version(row.version())));
            row.and_then(|row| row.read_in_form::<StateRow>().ok())
        };
        let mut step = match call(runner::START, start.encode())? {
            Ok(bytes) => read_step(&bytes)?,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let response = loop {
            match exchange::next(step, &start.imports, &mut state, &mut load) {
                Next::Resume(resume) => {
                    let instance = resume.instance;
                    let answered = match call(runner::RESUME, resume.encode()) {
                        Ok(Err(held)) => return Ok(Answer::waiting_on(held)),
                        Ok(Ok(bytes)) => read_step(&bytes),
                        Err(refusal) => Err(refusal),
                    };
                    step = match answered {
                        Ok(step) => step,
                        Err(refusal) => {
                            // The guest is freed; the act ends refused whatever the drop answers.
                            let _ = call(runner::DROP, RunnerDrop { instance }.encode());
                            return Err(refusal);
                        }
                    };
                }
                Next::Answer(response) => break response,
                Next::Failed(detail) => return Err(Refusal::new(words::HANDLER_FAILED, detail)),
                // A re-run's guest asked otherwise than the first run's: the act ends with the core's word (J1).
                Next::Diverged => return Err(Refusal::new(runner::REPLAY_DIVERGED, "the guest's replay diverged from its first run")),
            }
        };
        // The commit guard of the guest's state: every key it read or wrote expects the version it was read at.
        let mut batch = Batch::new();
        for (key, row) in state.written() {
            let draft = Draft::in_form(state_key(&args.artifact, key), kinds::STATE, artifact_row.place, row).map_err(unwritable)?;
            batch = batch.and(self.put(view, core, cx, &kinds::STATE, draft, &args.artifact)?);
        }
        for key in state.looked() {
            let expected = versions.get(key).cloned().unwrap_or(Expected::Absent);
            batch = batch.expect(state_key(&args.artifact, key), expected);
        }
        Ok(Answer { output: forms::encode(&response), batch, ..Answer::default() })
    }

    fn state_read(&self, cx: &ActContext, view: &dyn View, args: AppNamed) -> Result<Answer, Refusal> {
        shown(cx, view, &args.artifact)?;
        Ok(Answer { output: forms::encode(&state_rows(cx, view, &args.artifact)), ..Answer::default() })
    }

    fn state_clear(&self, cx: &ActContext, view: &dyn View, args: AppNamed) -> Result<Answer, Refusal> {
        shown(cx, view, &args.artifact)?;
        let mut batch = Batch::new();
        let mut keys = 0u64;
        for (key, row) in view.scan(&kinds::STATE, &state_prefix(&args.artifact)) {
            if row.kind == kinds::STATE && row.place.is_inside(&cx.place) {
                batch = batch.delete(RowKey::new(kinds::STATE, key));
                keys += 1;
            }
        }
        Ok(Answer { output: forms::encode(&StateCleared { keys }), batch, ..Answer::default() })
    }

    fn args_of<T: serde::de::DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        forms::read(&frame.args).ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

/// The artifact's row, when the act is shown it inside the call's place; else `app.no_such_artifact`.
fn shown(cx: &ActContext, view: &dyn View, artifact: &RowKey) -> Result<Row, Refusal> {
    view.get(artifact).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(not_shown)
}

fn not_shown() -> Refusal {
    Refusal::new(words::NO_SUCH_ARTIFACT, "no artifact by that key is shown here")
}

/// The caller is one the artifact admits: `artifacts.admits` of its published pointer, asked inside this act, whose
/// proved actor is the caller. Anyone else gets what a caller gets who is not shown the artifact, before any row of
/// the app is read: no word tells the caller an app is there (old: 404). A link's holder and a visitor are no caller here
/// (G16, G8): `artifacts` stores no such tier.
fn admitted(core: &dyn CoreCalls, artifact: &RowKey) -> Result<(), Refusal> {
    let named = artifacts::PointerNamed { artifact: artifact.clone(), pointer: Pointer::Published };
    match ask::<artifacts::Admission>(core, &artifacts::ADMITS, &named) {
        Ok(artifacts::Admission { admitted: true }) => Ok(()),
        _ => Err(not_shown()),
    }
}

/// The handler of the tree the artifact's PUBLISHED pointer pins, both entries read at that pointer (never at a
/// version, which another pointer could serve): the tree's version, the content hash of its manifest
/// ([`MANIFEST_PATH`]), and the hash and bytes of the entry at the path the manifest names. Read through
/// `artifacts.tree.read` under the pointer's tier for the proved caller: its refusals are the caller's answer as they
/// stand. A manifest that does not read or names no handler is `app.manifest_unreadable`; two reads that meet two
/// versions are `app.pin_not_published`.
fn published_handler(core: &dyn CoreCalls, artifact: &RowKey) -> Result<PublishedHandler, Refusal> {
    let entry = |path: String| artifacts::TreeReadAsked { artifact: artifact.clone(), at: TreeAt::Pointer(Pointer::Published), path, from: 0, len: None };
    let manifest: artifacts::EntryRead = ask(core, &artifacts::TREE_READ, &entry(MANIFEST_PATH.to_owned()))?;
    let named = serde_json::from_slice::<Manifest>(&manifest.bytes)
        .ok()
        .filter(|named| !named.handler.is_empty())
        .ok_or_else(|| Refusal::new(words::MANIFEST_UNREADABLE, format!("{MANIFEST_PATH} does not read as a manifest that names a handler")))?;
    let handler: artifacts::EntryRead = ask(core, &artifacts::TREE_READ, &entry(named.handler))?;
    if handler.version != manifest.version {
        return Err(Refusal::new(words::PIN_NOT_PUBLISHED, "the published pointer moved between the manifest and the handler"));
    }
    Ok(PublishedHandler { version: manifest.version, manifest: manifest.hash, handler: handler.hash, bytes: handler.bytes })
}

/// What [`published_handler`] read: the pin's three parts and the handler's bytes.
struct PublishedHandler {
    version: u64,
    manifest: BlobHash,
    handler: BlobHash,
    bytes: Vec<u8>,
}

/// One read verb of `artifacts`, called inside this act (its proved actor is this act's caller); its answer read in
/// its form. A read is never held: an inner act that waits or whose answer is not at hand ends this act refused.
fn ask<T: serde::de::DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, args: &impl serde::Serialize) -> Result<T, Refusal> {
    let input = ActInput { args: forms::encode(args), ..ActInput::default() };
    match core.call_verb(verb, &input.encode()) {
        InnerCall::Done(output) => forms::read(&output).ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, format!("the answer of {verb} does not read as its form"))),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => Err(Refusal::new(words::NO_BACKEND, format!("{verb} gave no answer in this act"))),
    }
}

/// An app's `app.backend` row as it reads in the call's place.
enum BackendRead {
    /// No row here: no server side.
    Absent,
    /// A row that does not read in this version's form: the landed 0.1.0 form (it held a handler of the caller's)
    /// is the only other form ever written. It reads as OFF: it never runs and is not migrated; an `app.enable`
    /// writes this version's form from the tree's manifest (NOTES.md, "A backend row of the landed form").
    OtherForm,
    Read(BackendRow),
}

impl BackendRead {
    /// The row, when it reads in this version's form and is on.
    fn on(self) -> Option<BackendRow> {
        match self {
            BackendRead::Read(row) if row.on => Some(row),
            _ => None,
        }
    }
}

fn backend(cx: &ActContext, view: &dyn View, artifact: &RowKey) -> BackendRead {
    match view.get(&backend_key(artifact)).filter(|row| row.kind == kinds::BACKEND && row.place.is_inside(&cx.place)) {
        None => BackendRead::Absent,
        Some(row) => row.read_in_form::<BackendRow>().map_or(BackendRead::OtherForm, BackendRead::Read),
    }
}

/// Every key of the app's state shown here (`app.state.read`): each row of the kind, in the call's place, as the
/// clear checks it; in the order of their keys.
fn state_rows(cx: &ActContext, view: &dyn View, artifact: &RowKey) -> Vec<StateSeen> {
    let prefix = state_prefix(artifact);
    view.scan(&kinds::STATE, &prefix)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::STATE && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            let name = String::from_utf8(key.strip_prefix(prefix.as_slice())?.to_vec()).ok()?;
            let state = row.read_in_form::<StateRow>().ok()?;
            Some(StateSeen { key: name, revision: state.revision, value: state.value })
        })
        .collect()
}

fn read_step(bytes: &[u8]) -> Result<RunnerStep, Refusal> {
    RunnerStep::read(bytes).ok_or_else(|| Refusal::new(words::HANDLER_FAILED, "the runner's answer does not read as a step"))
}

fn no_backend() -> Refusal {
    Refusal::new(words::NO_BACKEND, "this artifact has no server side, or it is off")
}

fn unwritable(error: impl std::fmt::Debug) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("a row of the app does not read or write in its form: {error:?}"))
}

/// The writer is the Gate's, from the proved caller (a body hands in none of its own choosing); outside the vault's
/// people only where the Memory was made for no act.
fn write_context(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no verb, job or hook {name}"))
}

impl Default for AppBody {
    fn default() -> AppBody {
        AppBody::new()
    }
}

impl CompiledBody for AppBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::ENABLE {
            self.enable(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::DISABLE {
            self.disable(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::HANDLE {
            self.handle(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::STATE_READ {
            self.state_read(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::STATE_CLEAR {
            self.state_clear(cx, view, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The pack declares no hook.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

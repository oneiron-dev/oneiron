//! The compiled body of the app pack. A body does not write: every entry answers a batch the Gate applies. Every
//! row of an app is written FROM the artifact's row, so it is shown to the artifact's readers and goes with its
//! erase; every read is cut to the call's place.

use crate::exchange::{self, AppState, Next};
use crate::forms::{self, AppNamed, AppRequest, BackendRow, BackendState, Enable, StateCleared, StateRow, StateSeen};
use crate::{PACK, declaration, imports, kinds, request, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::declaration::ContentHash;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, ByteRange, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::runner::{self, RunnerDrop, RunnerStart, RunnerStep};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, read_input};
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

    /// Refused `app.backend_on` while the server side is on, with a handler or without: so its undo `app.disable`
    /// turns off only what this enable turned on, and no handler is lost by a replace.
    fn enable(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: Enable) -> Result<Answer, Refusal> {
        let artifact_row = shown(cx, view, &args.artifact)?;
        if backend(cx, view, &args.artifact).is_ok_and(|(_, row)| row.on) {
            return Err(Refusal::new(words::BACKEND_ON, "the server side is on: app.disable it first"));
        }
        let key = backend_key(&args.artifact);
        let (row, mut batch) = match args.handler {
            Some(handler) => {
                if handler.path.is_empty() || handler.code.is_empty() {
                    return Err(Refusal::new(words::INPUT_UNREADABLE, "a handler names a path in the pinned tree and has code"));
                }
                let code = core.stage_blob(&handler.code)?;
                let row = BackendRow { on: true, path: handler.path, code, bytes: handler.code.len() as u64 };
                (row, Batch::new().use_blob(key.clone(), code))
            }
            None => (BackendRow { on: true, ..backend(cx, view, &args.artifact)?.1 }, Batch::new()),
        };
        let draft = Draft::in_form(key, kinds::BACKEND, artifact_row.place, &row).map_err(unwritable)?;
        batch = self.put(view, core, cx, &kinds::BACKEND, draft, &args.artifact)?.and(batch);
        let state = BackendState { artifact: args.artifact, on: true, code: row.code };
        Ok(Answer { output: forms::encode(&state), batch, ..Answer::default() })
    }

    fn disable(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AppNamed) -> Result<Answer, Refusal> {
        let artifact_row = shown(cx, view, &args.artifact)?;
        let (_, row) = backend(cx, view, &args.artifact)?;
        let row = BackendRow { on: false, ..row };
        let draft = Draft::in_form(backend_key(&args.artifact), kinds::BACKEND, artifact_row.place, &row).map_err(unwritable)?;
        let batch = self.put(view, core, cx, &kinds::BACKEND, draft, &args.artifact)?;
        let state = BackendState { artifact: args.artifact, on: false, code: row.code };
        Ok(Answer { output: forms::encode(&state), batch, ..Answer::default() })
    }

    /// One request: the caller admitted as the pointer's tier lets, the handler's code staged in this act, started
    /// through the runner port with the request the guest may see, each import answered here (a key of the state
    /// read when the guest names it), the state it wrote put in this act's batch, every key it read or wrote guarded
    /// by the version it was read at.
    fn handle(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AppRequest) -> Result<Answer, Refusal> {
        let artifact_row = shown(cx, view, &args.artifact)?;
        admitted(cx, &artifact_row)?;
        let (key, backend) = backend(cx, view, &args.artifact)?;
        if !backend.on {
            return Err(no_backend());
        }
        let code = core.read_blob(view, &key, &backend.code, ByteRange { from: 0, len: backend.bytes })?;
        let guest = ContentHash(core.stage_blob(&code)?.0);
        // NEED[G23-JOIN]: the runner port takes a fence from its caller; the contract names the in-program one only
        // in its example, and which runner and fence serve the port is the core's and the host's.
        let fence = Name::new("sandbox.fence.in_program");
        let start = RunnerStart::new(guest, forms::encode(&request::guest_request(&args)), fence, imports::ALL.to_vec());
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
            let row = view.get(&state_key(&args.artifact, name)).filter(|row| row.place.is_inside(&cx.place));
            versions.insert(name.to_owned(), row.as_ref().map_or(Expected::Absent, |row| Expected::Version(row.version())));
            row.and_then(|row| row.read_in_form::<StateRow>().ok())
        };
        // G23-JOIN: until the Gate's join of the runner port lands, this call is refused and the act ends here.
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
            }
        };
        // J1: the commit guard of the guest's state, run for real once the Gate's join of the runner port lands.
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
        let seen: Vec<StateSeen> =
            state_rows(view, &args.artifact).into_iter().map(|(key, row)| StateSeen { key, revision: row.revision, value: row.value }).collect();
        Ok(Answer { output: forms::encode(&seen), ..Answer::default() })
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
    view.get(artifact)
        .filter(|row| row.place.is_inside(&cx.place))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ARTIFACT, "no artifact by that key is shown here"))
}

/// The caller is one the app answers. The rule is the pointer's tier of `artifacts`; while `artifacts` decides no tier
/// (G16, G8) every app is PRIVATE and answers its artifact's writer alone (the proved person whose act wrote the
/// artifact's row), as the old route answered only a reader authorized for the artifact. Anyone else gets
/// `app.no_backend`, the same word as for an artifact with no server side: no word tells a stranger a private app
/// is there (old: 404).
fn admitted(cx: &ActContext, artifact_row: &Row) -> Result<(), Refusal> {
    if cx.actor.id == artifact_row.stamp.who { Ok(()) } else { Err(no_backend()) }
}

/// The app's backend row; `app.no_backend` when there is none here.
fn backend(cx: &ActContext, view: &dyn View, artifact: &RowKey) -> Result<(RowKey, BackendRow), Refusal> {
    let key = backend_key(artifact);
    let row = view.get(&key).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(no_backend)?;
    Ok((key, row.read_in_form::<BackendRow>().map_err(unwritable)?))
}

/// Every key of the app's state shown here (`app.state.read`).
fn state_rows(view: &dyn View, artifact: &RowKey) -> BTreeMap<String, StateRow> {
    let prefix = state_prefix(artifact);
    let mut rows = BTreeMap::new();
    for (key, row) in view.scan(&kinds::STATE, &prefix) {
        let (Some(name), Ok(state)) = (key.strip_prefix(prefix.as_slice()).and_then(|k| String::from_utf8(k.to_vec()).ok()), row.read_in_form::<StateRow>()) else {
            continue;
        };
        rows.insert(name, state);
    }
    rows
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

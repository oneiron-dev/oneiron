//! A sandbox is a pack body, not a caller program. Only the Gate drives the
//! runner. A guest can return bytes or ask for an ordinary nested act.
//! Sandboxed hooks execute with zero imports (`imports: Vec::new()`): they
//! never call verbs, files, network, models, or secrets.

use super::GateCalls;
use super::runner::{PURPOSE_RUNNER_ACT, PURPOSE_RUNNER_INSTANCE, PURPOSE_RUNNER_SEED};
use crate::Gate;
use crate::types::ReadState;
use crate::verbs::PinnedSource;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack::HookEntry;
use core_pack_api::runner::{
    self, GuestOrigin, ImportAnswer, OwnedFenceLoadContext, RunValues, RunnerDrop, RunnerInstance,
    RunnerResume, RunnerStart, RunnerStep,
};
use core_pack_api::{
    ActContext, ActInput, Answer, ContentHash, CoreCalls, HeardChanges, HeardHow, HookOutcome,
    HookPoint, Phase, PortCall, VerbDecl,
};
use core_rows::scope::{Axis, Place};
use core_rows::store::View;

// A pack start must be distinguishable from every Code Mode text input, including
// JSON that looks like a call. The tag cannot start UTF-8. It conveys no authority.
const PACK_INPUT: u8 = 0xff;
// A hook start tag: also invalid as a UTF-8 lead byte, distinct from PACK_INPUT.
const HOOK_INPUT: u8 = 0xfe;

/// Read the Gate's verb and arguments at the host's pack fences. Ordinary snippets use text.
pub fn sandboxed_input(input: &[u8]) -> Option<(Name, &[u8])> {
    postcard::from_bytes(input.strip_prefix(&[PACK_INPUT])?).ok()
}

/// Read the Gate's hook name and JSON event payload at the host's JS fence.
pub fn sandboxed_hook_input(input: &[u8]) -> Option<(Name, &[u8])> {
    postcard::from_bytes(input.strip_prefix(&[HOOK_INPUT])?).ok()
}

impl GateCalls<'_> {
    pub(crate) fn run_sandboxed(
        &self,
        read: &ReadState,
        verb: &VerbDecl,
        code: ContentHash,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        // Only bytes held by a row at this act's snapshot, never an unbound staged part.
        let source = PinnedSource::load(code, |hash| {
            self.gate.borrow().store.blob_at(&read.snapshot, hash)
        })?;
        let imports = read.verbs.sandbox_imports(&self.pack, code, verb)?;
        self.run_guest(
            read,
            verb,
            input,
            source,
            runner::FENCE_JS_IN_PROGRAM,
            imports,
        )
    }

    pub(crate) fn run_wasm(
        &self,
        read: &ReadState,
        verb: &VerbDecl,
        module: ContentHash,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        let source = PinnedSource::load(module, |hash| {
            self.gate.borrow().store.blob_at(&read.snapshot, hash)
        })?;
        let imports = read.verbs.wasm_imports(&self.pack, module, verb)?;
        self.run_guest(
            read,
            verb,
            input,
            source,
            runner::FENCE_WASM_IN_PROGRAM,
            imports,
        )
    }

    fn run_guest(
        &self,
        read: &ReadState,
        verb: &VerbDecl,
        input: &[u8],
        source: PinnedSource,
        fence: Name,
        imports: Vec<Name>,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| {
            Refusal::new(
                core_pack::words::INPUT_FRAME,
                "a sandboxed verb needs the act's input frame",
            )
        })?;
        let is_hearing = read
            .tables
            .jobs
            .iter()
            .any(|j| j.owner == self.pack && j.what.hears() && j.what.name == verb.name);
        let guest_args = if is_hearing {
            let heard: HeardChanges = postcard::from_bytes(&frame.args).map_err(|_| {
                Refusal::new(
                    crate::words::INPUT_UNREADABLE,
                    "unreadable heard changes for sandboxed hearing verb",
                )
            })?;
            encode_heard_changes_json(&heard).into_bytes()
        } else {
            frame.args
        };
        let data = postcard::to_allocvec(&(PACK_INPUT, &verb.name, guest_args.as_slice()))
            .expect("a tag, name and bytes encode");
        let start = RunnerStart::new(source.stage(self)?, data, fence, imports);
        let (mut step, mut trap) = self.sandbox_step(runner::START, &start.encode())?;
        loop {
            match step {
                RunnerStep::Done { output } => {
                    return Ok(Answer {
                        output,
                        ..Answer::default()
                    });
                }
                RunnerStep::Trapped { word } => {
                    let mut why = format!("the sandboxed body of {} stopped", verb.name);
                    if let Some(detail) = trap.map(runner::TrapText::into_bytes)
                        && !detail.is_empty()
                    {
                        why.push_str(": ");
                        why.push_str(&String::from_utf8_lossy(&detail));
                    }
                    return Err(Refusal::new(word, why));
                }
                RunnerStep::OutOfBudget { setting } => {
                    return Err(Refusal::new(
                        setting,
                        format!("the sandboxed body of {} ran out of budget", verb.name),
                    ));
                }
                RunnerStep::Import {
                    instance,
                    step: number,
                    import,
                    args,
                } => {
                    // The port checks membership and replay. Frame only arguments: the
                    // guest cannot supply an actor, grant, check-in or different place.
                    let place = read
                        .tables
                        .verbs
                        .get(&import)
                        .filter(|v| v.decl.place == core_pack_api::PlaceFrom::Input)
                        .map(|_| self.place);
                    let frame = ActInput {
                        place,
                        args,
                        ..ActInput::default()
                    };
                    let inner = self.call_verb(&import, &frame.encode());
                    let import_answer = match ImportAnswer::from_inner_call(inner) {
                        Ok(answer) => answer,
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    };
                    let resume = RunnerResume {
                        instance,
                        step: number,
                        import_answer,
                    };
                    (step, trap) = self.sandbox_step(runner::RESUME, &resume.encode())?;
                }
            }
        }
    }

    fn sandbox_step(
        &self,
        operation: Name,
        request: &[u8],
    ) -> Result<(RunnerStep, Option<runner::TrapText>), Refusal> {
        let call = PortCall::new(runner::PORT, operation);
        let (answer, trap) = runner::with_trap_text(|| self.call_port(&call, request, None));
        let step = RunnerStep::read(&answer.answered()?).ok_or_else(|| {
            Refusal::new(
                crate::words::INPUT_UNREADABLE,
                "unreadable sandbox runner step",
            )
        })?;
        Ok((step, trap))
    }
}

/// Runs a sandboxed TypeScript hook directly through `gate.ports.runner` with
/// zero imports (ARCH-0080 section 6). Always drops the guest immediately after
/// `start` returns, and validates every decoded outcome against `hook.decl`.
pub(crate) fn run_sandboxed_hook(
    gate: &mut Gate,
    read: &ReadState,
    hook: &HookEntry,
    code: ContentHash,
    context: &ActContext,
    point: &HookPoint,
) -> Result<Vec<HookOutcome>, Refusal> {
    // Load pinned source bytes ONLY from the act's snapshot, never unpinned bytes.
    let source = PinnedSource::load(code, |hash| gate.store.blob_at(&read.snapshot, hash))?;
    let event_json = encode_hook_event_json(hook, context, point);
    let data = postcard::to_allocvec(&(HOOK_INPUT, &hook.decl.name, event_json.as_bytes()))
        .expect("a tag, hook name and bytes encode");
    // SECURITY INVARIANT (ARCH-0080 §6): a hook NEVER holds any imports.
    let start = RunnerStart::new(code, data, runner::FENCE_JS_IN_PROGRAM, Vec::new());
    let mut load_ctx = build_hook_fence_load_context(gate, &read.snapshot, context.place, &start);
    let phase_tag = match point.phase {
        Phase::Before => b"before".as_slice(),
        Phase::After => b"after".as_slice(),
    };
    let act = *Id::of(
        PURPOSE_RUNNER_ACT,
        &[
            &context.act.to_stored(),
            hook.owner.as_str().as_bytes(),
            hook.decl.name.as_str().as_bytes(),
            phase_tag,
        ],
    )
    .as_bytes();
    let instance = RunnerInstance::new(
        *Id::of(PURPOSE_RUNNER_INSTANCE, &[&act, gate.boot.as_bytes()]).as_bytes(),
    );
    let values = RunValues {
        unix_ms: context.at.0,
        seed: *Id::of(
            PURPOSE_RUNNER_SEED,
            &[&context.act.to_stored(), hook.decl.name.as_str().as_bytes()],
        )
        .as_bytes(),
    };
    let Some(mut local) = gate.ports.runner.take() else {
        return Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            "this host runs no guest: it handed the vault no runner",
        ));
    };
    local.read_bounds(&|key| gate.machine_setting_in_force(key));
    local.observe_steps(gate.steps_now.as_ref().map(|(_, steps)| steps.clone()));
    if let Some(proved) = local.host_in_program_proved() {
        load_ctx.in_program_proved = proved;
    }
    gate.ports.runner = Some(local);

    let local = gate.ports.runner.as_deref_mut().expect("restored above");
    let (step, trap) = runner::with_trap_text(|| {
        runner::with_fence_load_context(load_ctx, || {
            runner::with_run_values(values, || {
                local.start(act, instance, &start, source.bytes())
            })
        })
    });
    // ALWAYS drop the guest immediately after start returns (Done, Import, Trapped, OutOfBudget).
    local.drop_guest(act, &RunnerDrop { instance });
    local.observe_steps(None);

    match step {
        RunnerStep::Done { output } => {
            let outcomes = decode_hook_outcomes(hook, point, &output)?;
            core_pack_api::check_outcomes(&hook.decl, &outcomes)?;
            Ok(outcomes)
        }
        RunnerStep::Import { .. } => Err(Refusal::new(
            runner::IMPORT_NOT_NAMED,
            format!(
                "the sandboxed hook {} tried to call an import; hooks hold no imports",
                hook.decl.name
            ),
        )),
        RunnerStep::Trapped { word } => {
            let mut why = format!("the sandboxed hook {} stopped", hook.decl.name);
            if let Some(detail) = trap.map(runner::TrapText::into_bytes)
                && !detail.is_empty()
            {
                why.push_str(": ");
                why.push_str(&String::from_utf8_lossy(&detail));
            }
            Err(Refusal::new(word, why))
        }
        RunnerStep::OutOfBudget { setting } => Err(Refusal::new(
            setting,
            format!("the sandboxed hook {} ran out of budget", hook.decl.name),
        )),
    }
}

fn build_hook_fence_load_context(
    gate: &Gate,
    now: &dyn View,
    place: Place,
    start: &RunnerStart,
) -> OwnedFenceLoadContext {
    let mut ctx = OwnedFenceLoadContext {
        origin: runner::guest_origin().unwrap_or(GuestOrigin::Foreign),
        start: start.clone(),
        foreign_fence: None,
        unproven_fence: None,
        unproven_fence_payment_keys: None,
        network: None,
        in_program_proved: runner::in_program_proved(),
    };
    let Some((_, policy)) = gate.tables.fence_policy.as_ref() else {
        return ctx;
    };
    let chain = match place.project {
        Axis::One(project) => {
            let Ok(chain) = core_project::parent_chain(now, core_project::ProjectId(project))
            else {
                return ctx;
            };
            chain
        }
        Axis::Whole => core_scope::ParentChain::alone(place),
    };
    let at = core_setting::ReadAt {
        chain,
        machine: Some(gate.machine),
        ..core_setting::ReadAt::vault()
    };
    let read_key = |key: &Name| {
        gate.tables.keys.get(key)?;
        core_setting::value_in_force(now, &gate.tables.keys, key, &at)
            .ok()
            .map(|in_force| in_force.value)
    };
    ctx.foreign_fence = read_key(&policy.foreign_fence);
    ctx.unproven_fence = read_key(&policy.unproven_fence);
    ctx.unproven_fence_payment_keys = read_key(&policy.unproven_fence_payment_keys);
    ctx.network = read_key(&policy.network);
    ctx
}

fn encode_heard_changes_json(heard: &HeardChanges) -> String {
    let mut out = String::from("{\"changes\":[");
    for (i, change) in heard.changes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"key\":{\"table\":");
        write_json_str(change.key.table.as_str(), &mut out);
        out.push_str(",\"key_hex\":");
        write_json_str(&core_base::hex::encode(&change.key.key), &mut out);
        out.push_str(",\"key_b64\":");
        write_json_str(&base64_encode(&change.key.key), &mut out);
        out.push_str("},\"kind\":");
        write_json_str(change.kind.as_str(), &mut out);
        out.push_str(",\"how\":");
        let how = match change.how {
            HeardHow::Written => "written",
            HeardHow::Changed => "changed",
            HeardHow::Archived => "archived",
            HeardHow::Erased => "erased",
        };
        write_json_str(how, &mut out);
        out.push('}');
    }
    out.push_str("],\"more\":");
    out.push_str(if heard.more { "true" } else { "false" });
    out.push('}');
    out
}

fn encode_hook_event_json(hook: &HookEntry, context: &ActContext, point: &HookPoint) -> String {
    use core_pack_api::{HookAt, HostMoment, body::BudgetHit};
    use std::fmt::Write;

    let mut out = String::with_capacity(256);
    out.push_str("{\"hook\":");
    write_json_str(hook.decl.name.as_str(), &mut out);
    out.push_str(",\"verb\":");
    write_json_str(point.verb.as_str(), &mut out);
    out.push_str(",\"phase\":");
    write_json_str(
        match point.phase {
            Phase::Before => "before",
            Phase::After => "after",
        },
        &mut out,
    );
    out.push_str(",\"actor\":");
    write_json_str(&context.actor.id.to_hex(), &mut out);
    out.push_str(",\"for_whom\":");
    write_json_str(&context.for_whom.id.to_hex(), &mut out);
    out.push_str(",\"place\":");
    write_place_json(context.place, &mut out);
    out.push_str(",\"at\":");
    out.push_str(&context.at.0.to_string());
    // Both representations expose the verb's arguments, never its authority frame.
    let verb_args = match hook.decl.at {
        HookAt::Before(_) | HookAt::After(_) => postcard::from_bytes::<ActInput>(&point.args)
            .ok()
            .map(|frame| frame.args),
        HookAt::Host { .. } => None,
    };
    let args = verb_args.as_deref().unwrap_or(&point.args);
    out.push_str(",\"args\":");
    if matches!(
        hook.decl.at,
        HookAt::Host {
            moment: HostMoment::BudgetHit,
            ..
        }
    ) && let Ok(hit) = postcard::from_bytes::<BudgetHit>(&point.args)
    {
        write!(
            out,
            r#"{{"line":"{}","period":{},"held":{},"spent":{},"cap":{}}}"#,
            core_base::hex::encode(&hit.line),
            hit.period,
            hit.held,
            hit.spent,
            hit.cap,
        )
        .expect("writing to a string");
    } else {
        parse_json(args).unwrap_or(Json::Null).write_json(&mut out);
    }
    out.push_str(",\"args_b64\":");
    write_json_str(&base64_encode(args), &mut out);
    out.push_str(",\"result\":");
    match &point.result {
        Some(bytes) => match parse_json(bytes) {
            Ok(value) => value.write_json(&mut out),
            Err(()) => out.push_str("null"),
        },
        None => out.push_str("null"),
    }
    out.push_str(",\"result_b64\":");
    match &point.result {
        Some(bytes) => write_json_str(&base64_encode(bytes), &mut out),
        None => out.push_str("null"),
    }
    out.push('}');
    out
}

fn write_place_json(place: Place, out: &mut String) {
    out.push_str("{\"world\":");
    write_json_str(&place.world.to_hex(), out);
    out.push_str(",\"facet\":");
    write_axis_json(place.facet, out);
    out.push_str(",\"relationship\":");
    write_axis_json(place.relationship, out);
    out.push_str(",\"project\":");
    write_axis_json(place.project, out);
    out.push('}');
}

fn write_axis_json(axis: Axis, out: &mut String) {
    match axis {
        Axis::Whole => out.push_str("\"Whole\""),
        Axis::One(id) => {
            out.push_str("{\"One\":");
            write_json_str(&id.to_hex(), out);
            out.push('}');
        }
    }
}

fn decode_hook_outcomes(
    hook: &HookEntry,
    point: &HookPoint,
    bytes: &[u8],
) -> Result<Vec<HookOutcome>, Refusal> {
    let bad = |why: &str| Refusal::new(crate::words::INPUT_UNREADABLE, why.to_owned());
    let root = parse_json(bytes).map_err(|()| bad("sandboxed hook output is not valid JSON"))?;
    match root {
        Json::Obj(entries) => Ok(vec![decode_one_outcome(hook, point, &entries)?]),
        Json::Arr(items) => {
            let mut outcomes = Vec::with_capacity(items.len());
            for item in items {
                let Json::Obj(entries) = item else {
                    return Err(bad("each sandboxed hook outcome must be a JSON object"));
                };
                outcomes.push(decode_one_outcome(hook, point, &entries)?);
            }
            Ok(outcomes)
        }
        _ => Err(bad(
            "sandboxed hook output must be a JSON outcome object or array",
        )),
    }
}

fn decode_one_outcome(
    hook: &HookEntry,
    point: &HookPoint,
    entries: &[(String, Json)],
) -> Result<HookOutcome, Refusal> {
    let bad = |why: &str| Refusal::new(crate::words::INPUT_UNREADABLE, why.to_owned());
    let get = |key: &str| entries.iter().rfind(|(k, _)| k == key).map(|(_, v)| v);
    let get_str = |key: &str| -> Result<String, Refusal> {
        match get(key) {
            Some(Json::Str(s)) => Ok(s.clone()),
            _ => Err(bad(&format!(
                "sandboxed hook outcome field `{key}` must be a string"
            ))),
        }
    };
    let kind = get_str("kind")?;
    match kind.as_str() {
        "continue" => Ok(HookOutcome::Continue),
        "skip" => Ok(HookOutcome::Skip {
            reason: get_str("reason")?,
        }),
        "ask" => Ok(HookOutcome::Ask {
            question: get_str("question")?,
        }),
        "add_note" => Ok(HookOutcome::AddNote(get_str("text")?)),
        "annotate" => Ok(HookOutcome::Annotate(get_str("text")?)),
        "redact" => {
            let Some(Json::Arr(items)) = get("fields") else {
                return Err(bad(
                    "sandboxed hook redact outcome needs string array `fields`",
                ));
            };
            let mut fields = Vec::with_capacity(items.len());
            for item in items {
                let Json::Str(field) = item else {
                    return Err(bad(
                        "sandboxed hook redact `fields` entries must be strings",
                    ));
                };
                fields.push(field.clone());
            }
            Ok(HookOutcome::Redact { fields })
        }
        "rewrite" => {
            let bytes = match (get("args"), get("args_b64")) {
                (Some(val), None) => val.to_json_string().into_bytes(),
                (None, Some(Json::Str(b64))) => base64_decode(b64)
                    .map_err(|()| bad("sandboxed hook rewrite `args_b64` is not valid base64"))?,
                _ => {
                    return Err(bad(
                        "sandboxed hook rewrite outcome needs either `args` or `args_b64`",
                    ));
                }
            };
            if matches!(hook.decl.at, core_pack_api::HookAt::Before(_)) {
                // Only the args belong to the hook. Retain the caller's place, binds and other fields.
                let mut frame: ActInput = postcard::from_bytes(&point.args).map_err(|_| {
                    Refusal::new(
                        core_pack::words::INPUT_FRAME,
                        "a sandboxed verb rewrite needs the act's input frame",
                    )
                })?;
                frame.args = bytes;
                Ok(HookOutcome::Rewrite(frame.encode()))
            } else {
                Ok(HookOutcome::Rewrite(bytes))
            }
        }
        "enqueue" => {
            let verb_str = get_str("verb")?;
            let verb = Name::parse(&verb_str).map_err(|_| {
                bad(&format!(
                    "sandboxed hook enqueue outcome has invalid verb name `{verb_str}`"
                ))
            })?;
            let input = match (get("input"), get("input_b64")) {
                (Some(val), None) => val.to_json_string().into_bytes(),
                (None, Some(Json::Str(b64))) => base64_decode(b64)
                    .map_err(|()| bad("sandboxed hook enqueue `input_b64` is not valid base64"))?,
                _ => {
                    return Err(bad(
                        "sandboxed hook enqueue outcome needs either `input` or `input_b64`",
                    ));
                }
            };
            Ok(HookOutcome::Enqueue { verb, input })
        }
        other => Err(bad(&format!(
            "unsupported sandboxed hook outcome kind `{other}`"
        ))),
    }
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode(s: &str) -> Result<Vec<u8>, ()> {
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(());
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let chunks = bytes.chunks_exact(4);
    let last_idx = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.enumerate() {
        let c0 = b64_val(chunk[0]).ok_or(())?;
        let c1 = b64_val(chunk[1]).ok_or(())?;
        if chunk[2] == b'=' {
            if chunk[3] != b'=' || idx != last_idx || (c1 & 0x0f) != 0 {
                return Err(());
            }
            out.push((c0 << 2) | (c1 >> 4));
        } else if chunk[3] == b'=' {
            let c2 = b64_val(chunk[2]).ok_or(())?;
            if idx != last_idx || (c2 & 0x03) != 0 {
                return Err(());
            }
            out.push((c0 << 2) | (c1 >> 4));
            out.push((c1 << 4) | (c2 >> 2));
        } else {
            let c2 = b64_val(chunk[2]).ok_or(())?;
            let c3 = b64_val(chunk[3]).ok_or(())?;
            out.push((c0 << 2) | (c1 >> 4));
            out.push((c1 << 4) | (c2 >> 2));
            out.push((c2 << 6) | c3);
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    fn write_json(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Num(n) => out.push_str(n),
            Json::Str(s) => write_json_str(s, out),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Json::Obj(entries) => {
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_str(k, out);
                    out.push(':');
                    v.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_json_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let b = c as u8;
                out.push_str(&format!("\\u00{b:02x}"));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

const MAX_JSON_DEPTH: usize = 64;

fn parse_json(bytes: &[u8]) -> Result<Json, ()> {
    if bytes.is_empty() {
        return Err(());
    }
    let mut parser = JsonParser { bytes, pos: 0 };
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != bytes.len() {
        return Err(());
    }
    Ok(val)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl JsonParser<'_> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<Json, ()> {
        if depth > MAX_JSON_DEPTH {
            return Err(());
        }
        self.skip_ws();
        match self.peek().ok_or(())? {
            b'n' => self.eat_lit(b"null").map(|()| Json::Null),
            b't' => self.eat_lit(b"true").map(|()| Json::Bool(true)),
            b'f' => self.eat_lit(b"false").map(|()| Json::Bool(false)),
            b'"' => self.parse_string().map(Json::Str),
            b'[' => self.parse_array(depth + 1),
            b'{' => self.parse_object(depth + 1),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(()),
        }
    }

    fn eat_lit(&mut self, lit: &[u8]) -> Result<(), ()> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_number(&mut self) -> Result<Json, ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(()),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        Ok(Json::Num(s.to_owned()))
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        if self.peek() != Some(b'"') {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(());
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or(())?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u1 = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u1) {
                            self.eat_lit(b"\\u")?;
                            let u2 = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&u2) {
                                return Err(());
                            }
                            let cp =
                                0x10000 + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                            out.push(char::from_u32(cp).ok_or(())?);
                        } else {
                            out.push(char::from_u32(u1 as u32).ok_or(())?);
                        }
                    }
                    _ => return Err(()),
                }
                continue;
            }
            let rest = std::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| ())?;
            let ch = rest.chars().next().ok_or(())?;
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err(())
    }

    fn parse_hex4(&mut self) -> Result<u16, ()> {
        let slice = self.bytes.get(self.pos..self.pos + 4).ok_or(())?;
        let mut val = 0u16;
        for &b in slice {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(()),
            };
            val = (val << 4) | d;
        }
        self.pos += 4;
        Ok(val)
    }

    fn parse_array(&mut self, depth: usize) -> Result<Json, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Json, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(());
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(entries));
                }
                _ => return Err(()),
            }
        }
    }
}

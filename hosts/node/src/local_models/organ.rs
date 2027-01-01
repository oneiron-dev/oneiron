//! Unified host `model.slot` runtime and `pack-local-inference` Gate/organ host entry.
//!
//! Both `model.slot.continue` (via `LocalPort`) and `local.slot.serve` / `local.slot.describe`
//! (via `CompiledBody`) execute on the exact same [`LocalModelRuntime`] and [`LocalModelPool`].

mod weights_cache;

use super::device::{DeviceHandle, LoadHandles};
use super::pool::{
    GenerateError, LocalModelPool, PoolSettings, PoolStats, WorkerKey, WorkerLauncher,
};
use super::release::{
    LocalModelCatalog, LocalModelEntry, ModelLookupError, VerifiedRuntime,
    read_and_verify_model_file,
};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::host::LocalPort;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, ContentHash, CoreCalls, Declaration, FarAnswer, HookOutcome,
    HookPoint, Pin, PortAnswer, PortCall, RequestFrame, read_input,
};
use pack_local_inference::declaration::WEIGHTS_SOURCE_HOST;
use pack_local_inference::device_talk::{DeviceCall, Ended, InputEncoding};
use pack_local_inference::forms::slot::{
    CallKind, Failure, FailureClass, Finish, SlotAnswer, SlotDescribed, SlotRequest,
};
use pack_local_inference::forms::{WantAsked, WeightsNamed, WeightsRow, WeightsState};
use pack_local_inference::organ_entry::{
    CardFetched, FetchStep, TextFinish, TextGenerateAsk, TextGenerateOutcome, WantOutcome,
    drop_row, fetch_next, fetch_starts, hash_mismatch_answer, missing_model_answer,
    not_ready_answer, pin_stored_bytes, serve_admits, slot_request_to_text_generate, status,
    text_generate_to_slot_answer, want,
};
use pack_local_inference::served_at_home::served;
use pack_local_inference::settings_read::{idle_unload_timeout, machine_settings};
use pack_local_inference::slot_failure::{Unserved, unserved_answer};
use pack_local_inference::this_machine::{OrganProcess, described, model_here};
use pack_local_inference::vault_bytes::{
    self, Branch, BranchFinish, ContinuationReply, Refusal as VaultRefusal,
};
use pack_local_inference::weights_pin::{PinRefusal, card_path, check_pin};
use pack_local_inference::weights_state::{file_held, next_file};
use pack_local_inference::{declaration, jobs, kinds, ports, verbs, words};
use ring::digest::{SHA256, digest};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const DETAIL_MAX_BYTES: usize = 200;

/// Errors returned when serving a named local model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServeError {
    MissingModel,
    HashMismatch,
    NotReady(String),
    InvalidRequest(String),
    Revoked(Refusal),
}

/// Shared host runtime behind `model.slot` (`continue`, `serve`, and `describe`).
pub struct LocalModelRuntime {
    pool: LocalModelPool,
    catalog: LocalModelCatalog,
    handles: Vec<DeviceHandle>,
    configured_idle_timeout: Option<Duration>,
}

impl LocalModelRuntime {
    /// Builds a runtime backed by [`crate::child::native::NativeSupervisor`] for a verified build.
    pub fn native(
        release: VerifiedRuntime,
        models: Vec<LocalModelEntry>,
        settings: PoolSettings,
    ) -> Self {
        let configured_idle_timeout = settings.idle_unload_timeout;
        Self {
            pool: LocalModelPool::native(release, settings),
            catalog: LocalModelCatalog::new(models),
            handles: Vec::new(),
            configured_idle_timeout,
        }
    }

    /// Builds a runtime backed by a custom portable [`WorkerLauncher`].
    pub fn with_launcher(
        launcher: Arc<dyn WorkerLauncher>,
        release: VerifiedRuntime,
        grant: Id,
        models: Vec<LocalModelEntry>,
        settings: PoolSettings,
    ) -> Self {
        let configured_idle_timeout = settings.idle_unload_timeout;
        Self {
            pool: LocalModelPool::with_launcher(launcher, release, grant, settings),
            catalog: LocalModelCatalog::new(models),
            handles: Vec::new(),
            configured_idle_timeout,
        }
    }

    /// The same runtime with a device worker beside its model files: a call of one of `handles` is a `generate` on
    /// that handle, and `load` loads them into the worker after every start.
    pub fn with_device(mut self, handles: Vec<DeviceHandle>, load: LoadHandles) -> Self {
        self.pool.set_device(load);
        self.handles = handles;
        self
    }

    /// The callers let every call of the device worker go that was asked so far: none of its text is kept.
    pub fn cancel_talks(&self) {
        self.pool.cancel_talks();
    }

    /// What the device worker takes for `model`, when it holds it under a handle.
    fn encoding_of(&self, model: &str) -> Option<InputEncoding> {
        let held = self.handles.iter().find(|held| held.handle == model);
        held.map(|held| held.encoding)
    }

    /// Describes local models currently registered and present on this machine. A name that is both a file's and a
    /// handle's stands for two models, and is described as never ready.
    pub fn describe_models(&self) -> SlotDescribed {
        let process = self.process();
        let files = self.catalog.describe(process);
        let held = self.handles.iter().map(|held| {
            model_here(
                &held.handle,
                &WeightsState::Present,
                process,
                vec![CallKind::Generate],
            )
        });
        described(files.models.into_iter().chain(held).collect())
    }

    pub(super) fn process(&self) -> OrganProcess {
        match self.pool.epoch() {
            Some(epoch) => OrganProcess::Ready { epoch },
            None => OrganProcess::NotStarted,
        }
    }

    fn evict_model(&self, model: &str) {
        if let Some(hash) = self.catalog.evict(model) {
            self.pool.evict_model(hash);
        }
        if self.encoding_of(model).is_some() {
            self.pool.evict(WorkerKey::Device);
        }
    }

    /// Applies an idle unload timeout Setting to the pool.
    pub fn apply_idle_timeout(&self, setting: Option<Duration>) {
        let effective = setting.or(self.configured_idle_timeout);
        self.pool.set_idle_unload_timeout(effective);
    }

    /// Serves one text-generation request for a named local model on this machine.
    pub fn serve_named_model(
        &self,
        model: &str,
        ask: TextGenerateAsk,
        idle_setting: Option<Duration>,
    ) -> Result<TextGenerateOutcome, ServeError> {
        let effective_idle = idle_setting.or(self.configured_idle_timeout);
        let (resolved, evicted) = match self.catalog.resolve_with_previous(model) {
            Ok((resolved, previous)) => (Ok(resolved), previous),
            Err(ModelLookupError::Missing { evicted }) => (Err(ServeError::MissingModel), evicted),
            Err(ModelLookupError::HashMismatch { evicted }) => {
                (Err(ServeError::HashMismatch), evicted)
            }
        };
        if let Some(hash) = evicted {
            self.pool.evict_model(hash);
        }
        let resolved = resolved?;
        let mut preloaded = resolved.preloaded_bytes;
        let path = resolved.path;
        let expected_sha256 = resolved.expected_sha256;
        let expected_bytes = resolved.expected_bytes;
        let loader = Box::new(move || {
            if let Some(bytes) = preloaded.take() {
                return Ok(bytes);
            }
            read_and_verify_model_file(&path, expected_sha256, expected_bytes)
        });

        self.pool
            .generate_with_idle_timeout(resolved.hash, loader, ask, effective_idle)
            .map_err(map_generate_error)
    }

    /// Immediately revokes this runtime's worker grant.
    pub fn revoke(&self) -> usize {
        self.pool.revoke()
    }

    /// Returns current worker pool spawn and live-PID statistics.
    pub fn stats(&self) -> PoolStats {
        self.pool.stats()
    }
}

impl LocalPort for LocalModelRuntime {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let req = vault_bytes::decode_request(operation, request).map_err(|err| match err {
            VaultRefusal::Operation => Refusal::new(
                core_gate::words::NOT_AVAILABLE_HERE,
                format!("model.slot local port does not serve operation {operation}"),
            ),
            VaultRefusal::Frame
            | VaultRefusal::Parameters
            | VaultRefusal::File
            | VaultRefusal::Answer => Refusal::new(
                core_gate::words::INPUT_UNREADABLE,
                "model.slot.continue request failed validation",
            ),
        })?;

        let shared_bytes = Arc::new(req.bytes.clone());
        let mut branches = Vec::with_capacity(req.n as usize);
        let mut seed = req.seed;
        for _ in 0..req.n {
            let ask = TextGenerateAsk {
                text: req.text.clone(),
                temperature: f64::from(req.temperature),
                top_k: Some(req.top_k),
                top_p: Some(f64::from(req.top_p)),
                max_tokens: u64::from(req.max_output_tokens),
                seed: Some(u64::from(seed)),
            };
            let bytes_ref = Arc::clone(&shared_bytes);
            let outcome = self
                .pool
                .generate(req.hash, Box::new(move || Ok((*bytes_ref).clone())), ask)
                .map_err(|err| match err {
                    GenerateError::Revoked(refusal) => refusal,
                    GenerateError::RequestRefused(code) => Refusal::new(
                        words::NOT_READY,
                        format!("local worker refused continuation request: {code}"),
                    ),
                    GenerateError::ModelLoad(_) => {
                        Refusal::new(words::HASH_MISMATCH, "model bytes failed verification")
                    }
                    GenerateError::NotReady(why) => Refusal::new(words::NOT_READY, why),
                })?;
            let finish = match outcome.finish {
                TextFinish::Stop => BranchFinish::Stop,
                TextFinish::Length => BranchFinish::Length,
            };
            branches.push(Branch {
                seed,
                text: outcome.text,
                finish,
            });
            seed = if seed == u32::MAX - 1 { 0 } else { seed + 1 };
        }

        let reply = ContinuationReply {
            hash: req.hash,
            branches,
        };
        vault_bytes::encode_answer(&req, &reply).map_err(|_| {
            Refusal::new(
                words::NOT_READY,
                "local worker reply did not match continuation contract",
            )
        })
    }
}

fn map_generate_error(err: GenerateError) -> ServeError {
    match err {
        GenerateError::Revoked(refusal) => ServeError::Revoked(refusal),
        GenerateError::RequestRefused(code) => ServeError::InvalidRequest(code),
        GenerateError::ModelLoad(ModelLookupError::Missing { .. }) => ServeError::MissingModel,
        GenerateError::ModelLoad(ModelLookupError::HashMismatch { .. }) => ServeError::HashMismatch,
        GenerateError::NotReady(why) => ServeError::NotReady(why),
    }
}

/// Gate/organ host entry for `pack-local-inference`.
pub struct LocalInferenceBody {
    declaration: Declaration,
    runtime: Option<Arc<LocalModelRuntime>>,
    weights_cache: Option<PathBuf>,
}

impl LocalInferenceBody {
    /// Entry wired with no verified local runtime and no weights cache (every serve returns
    /// structured `local.not_ready`, and a fetch refuses rather than marking weights present
    /// with no bytes on disk).
    pub fn unavailable() -> Self {
        Self::new(None)
    }

    /// Entry wired to an optional verified [`LocalModelRuntime`], with fetches persisting
    /// nowhere (`with_weights_cache` is the persisting entry).
    pub fn new(runtime: Option<Arc<LocalModelRuntime>>) -> Self {
        Self::with_weights_cache(runtime, None)
    }

    /// Entry wired to an optional verified [`LocalModelRuntime`] whose fetches persist
    /// verified weight files under `weights_cache`, one `<root>/<pin_digest>/<path>` file
    /// per pinned file. With `None`, a fetch refuses: a pin is never marked present
    /// without its bytes on disk.
    pub fn with_weights_cache(
        runtime: Option<Arc<LocalModelRuntime>>,
        weights_cache: Option<PathBuf>,
    ) -> Self {
        Self {
            declaration: declaration(),
            runtime,
            weights_cache,
        }
    }

    fn handle_status(&self, view: &dyn View) -> Result<Answer, Refusal> {
        let rows = read_weights_rows(view);
        Ok(Answer {
            output: encode(&status(&rows)),
            ..Answer::default()
        })
    }

    fn handle_describe(&self, cx: &ActContext) -> Result<Answer, Refusal> {
        let machine = machine_settings(&cx.settings);
        let out = match (machine.on, &self.runtime) {
            (true, Some(rt)) => rt.describe_models(),
            _ => described(Vec::new()),
        };
        Ok(Answer {
            output: encode(&out),
            ..Answer::default()
        })
    }

    fn handle_serve(&self, cx: &ActContext, args: &[u8]) -> Result<Answer, Refusal> {
        let machine = machine_settings(&cx.settings);
        let idle_setting = idle_unload_timeout(&cx.settings);
        let here = match (machine.on, &self.runtime) {
            (true, Some(rt)) => rt.describe_models().models,
            _ => Vec::new(),
        };
        let asked = match serve_admits(args, &here) {
            Ok(asked) => asked,
            Err(answer) => return Ok(slot_answer(answer)),
        };
        if asked.deadline.is_some_and(|deadline| cx.at >= deadline) {
            return Ok(slot_answer(unserved_answer(Unserved::TimeSpent)));
        }
        let Some(rt) = &self.runtime else {
            return Ok(slot_answer(not_ready_answer()));
        };
        if let Some(encoding) = rt.encoding_of(&asked.model) {
            let effective_idle = idle_setting.or(rt.configured_idle_timeout);
            let left = |until: Moment| Duration::from_millis(until.0.saturating_sub(cx.at.0));
            return talk(
                rt,
                &asked,
                encoding,
                asked.deadline.map(left),
                effective_idle,
            );
        }
        let ask = match slot_request_to_text_generate(&asked) {
            Ok(ask) => ask,
            Err(answer) => return Ok(slot_answer(answer)),
        };
        match rt.serve_named_model(&asked.model, ask, idle_setting) {
            Ok(outcome) => Ok(slot_answer(text_generate_to_slot_answer(outcome))),
            Err(err) => not_served(err),
        }
    }

    fn handle_want(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let asked: WantAsked = decode_exact(args)?;
        let rows = read_weights_rows(view);
        let pin_digest = core_base::hex::encode(&ContentHash::of(&pin_stored_bytes(&asked.pin)).0);
        let card = match card_path(&asked.pin) {
            Some(path) => {
                let (request, answer) = source_file(core, path);
                match answer {
                    PortAnswer::Answered(bytes) => {
                        FarAnswer::read(&bytes).map(|answer| CardFetched { request, answer })
                    }
                    PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                    _ => None,
                }
            }
            None => None,
        };
        let machine = machine_settings(&cx.settings);
        match want(
            &asked,
            card.as_ref(),
            &rows,
            pin_digest,
            machine.licences_noncommercial,
        ) {
            WantOutcome::Taken { row } => {
                let key = weights_key(&row.pin_digest);
                Ok(put_weights(key.clone(), cx.place, &row)?.arming(jobs::FETCH, key, cx.at))
            }
            WantOutcome::Unchanged(named) => Ok(Answer {
                output: encode(&named),
                ..Answer::default()
            }),
            WantOutcome::LicenceShown { line } => Err(Refusal::new(words::LICENCE_SHOWN, line)),
            WantOutcome::PinRefused(refusal) => {
                Err(Refusal::new(words::PIN_REFUSED, pin_refusal_text(&refusal)))
            }
        }
    }

    fn handle_drop(&self, view: &dyn View, args: &[u8]) -> Result<Answer, Refusal> {
        let target: WeightsNamed = decode_exact(args)?;
        let key = weights_key(&target.pin_digest);
        let standing = view
            .get(&key)
            .and_then(|row| row.read_in_form::<WeightsRow>().ok());
        let Some(undo) = drop_row(standing.as_ref()) else {
            return Err(Refusal::new(
                words::PIN_REFUSED,
                "no local weights row stands for this pin digest",
            ));
        };
        if let Some(runtime) = &self.runtime {
            runtime.evict_model(&undo.pin.model);
        }
        Ok(Answer {
            output: encode(&undo),
            batch: Batch::new().delete(key.clone()),
            ..Answer::default()
        }
        .disarming(jobs::FETCH, key))
    }

    fn handle_fetch(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let key = fetch_key(args)?;
        let missing = || Refusal::new(words::PIN_REFUSED, "no local weights row stands for fetch");
        let stored = view
            .get(&key)
            .filter(|stored| stored.kind == kinds::WEIGHTS && stored.place == cx.place)
            .ok_or_else(missing)?;
        let row = stored
            .read_in_form::<WeightsRow>()
            .ok()
            .filter(|row| row.pin_digest.as_bytes() == key.key.as_slice())
            .ok_or_else(missing)?;
        // Never use a stored key as a cache path without rechecking its pin.
        check_pin(&row.pin)
            .map_err(|why| Refusal::new(words::PIN_REFUSED, pin_refusal_text(&why)))?;
        if core_base::hex::encode(&ContentHash::of(&pin_stored_bytes(&row.pin)).0) != row.pin_digest
        {
            return Err(Refusal::new(
                words::PIN_REFUSED,
                "weights pin digest mismatch",
            ));
        }
        let root = self.weights_cache.as_deref().ok_or_else(|| {
            Refusal::new(words::NOT_READY, "local weights cache is not configured")
        })?;
        let unavailable = |_: std::io::Error| {
            Refusal::new(words::NOT_READY, "cannot read or persist local weights")
        };
        let (mut run, mut step) = fetch_starts(&row);
        while let FetchStep::Get { path, request_path } = step {
            let pinned = next_file(&run).ok_or_else(missing)?;
            let entry =
                weights_cache::Entry::open(root, &row.pin_digest, pinned).map_err(unavailable)?;
            if let Some(hash) = entry.verified().map_err(unavailable)? {
                run = file_held(&run, &path, pinned.bytes, &hash);
                step = fetch_next(&run);
                continue;
            }
            let (_, answer) = source_file(core, request_path);
            let body = match answer {
                PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                PortAnswer::Refused(refusal) => return Err(refusal),
                PortAnswer::Answered(bytes) => fetched_body(&bytes)?,
                PortAnswer::Journalled(_) | PortAnswer::DoneNotAtHand(_) => {
                    return Err(Refusal::new(words::NOT_READY, "no weight file answer"));
                }
            };
            let sha256: [u8; 32] = digest(&SHA256, &body)
                .as_ref()
                .try_into()
                .expect("SHA-256 is 32 bytes");
            let checked = file_held(&run, &path, body.len() as u64, &sha256);
            if !matches!(checked.state, WeightsState::Failed { .. }) {
                entry.publish(&body).map_err(unavailable)?;
            }
            run = checked;
            step = fetch_next(&run);
        }
        // A slow fetch must not put a pin back after a drop or overwrite a new want.
        let mut answer = put_weights(key.clone(), stored.place, run.row())?;
        answer.batch = answer
            .batch
            .expect(key, Expected::Version(stored.version()));
        Ok(answer)
    }
}

// read_input has already unwrapped the ActInput. Schedule puts a postcard RowKey in its args;
// a direct call instead gives the digest itself. Neither may select another table.
fn fetch_key(args: &[u8]) -> Result<RowKey, Refusal> {
    match decode_exact::<RowKey>(args) {
        Ok(key) if key.table == kinds::WEIGHTS => Ok(key),
        Ok(_) => Err(Refusal::new(
            words::PIN_REFUSED,
            "fetch subject is not local weights",
        )),
        Err(_) => std::str::from_utf8(args)
            .map(weights_key)
            .map_err(|_| Refusal::new(words::PIN_REFUSED, "invalid fetch subject")),
    }
}

fn source_file(core: &dyn CoreCalls, path: String) -> (RequestFrame, PortAnswer) {
    let request = RequestFrame {
        host: WEIGHTS_SOURCE_HOST.into(),
        method: "GET".into(),
        path,
        ..RequestFrame::default()
    };
    let answer = core.call_port(
        &PortCall::new(ports::SOURCE, ports::SOURCE_FILE),
        &request.encode(),
        None,
    );
    (request, answer)
}

fn fetched_body(bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    let answer = FarAnswer::read(bytes)
        .ok_or_else(|| Refusal::new(words::NOT_READY, "unreadable weight file answer"))?;
    if !(200..=299).contains(&answer.status) {
        return Err(Refusal::new(
            words::NOT_READY,
            format!("weight source returned HTTP {}", answer.status),
        ));
    }
    Ok(answer.body)
}

fn put_weights(key: RowKey, place: Place, row: &WeightsRow) -> Result<Answer, Refusal> {
    let draft = Draft::in_form(key, kinds::WEIGHTS, place, row)
        .map_err(|_| Refusal::new(words::PIN_REFUSED, "could not encode weights row"))?;
    let named = WeightsNamed {
        pin_digest: row.pin_digest.clone(),
        state: row.state.clone(),
    };
    Ok(Answer {
        output: encode(&named),
        batch: Batch::new().put(draft),
        ..Answer::default()
    })
}

impl CompiledBody for LocalInferenceBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| {
                Refusal::new(
                    core_gate::words::NO_SUCH_VERB,
                    format!("local pack has no verb {name}"),
                )
            })?;
        let read = read_input(verb, &cx.place, input)?;
        match name {
            n if n == &verbs::STATUS => self.handle_status(view),
            n if n == &verbs::SLOT_DESCRIBE => self.handle_describe(cx),
            n if n == &verbs::SLOT_SERVE => self.handle_serve(cx, &read.args),
            n if n == &verbs::WANT => self.handle_want(cx, view, &read.args, core),
            n if n == &verbs::DROP => self.handle_drop(view, &read.args),
            n if n == &jobs::FETCH => self.handle_fetch(cx, view, &read.args, core),
            other => Err(Refusal::new(
                core_gate::words::NO_SUCH_VERB,
                format!("local pack has no verb {other}"),
            )),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One call of a model the device worker holds. The act's receipt names the model by the hash its worker gave.
fn talk(
    rt: &LocalModelRuntime,
    asked: &SlotRequest,
    encoding: InputEncoding,
    time_left: Option<Duration>,
    idle_timeout: Option<Duration>,
) -> Result<Answer, Refusal> {
    let call = match DeviceCall::of(asked, encoding) {
        Ok(call) => call,
        Err(answer) => return Ok(slot_answer(answer)),
    };
    match rt
        .pool
        .talk_with_idle_timeout(call, time_left, idle_timeout)
    {
        Ok(Ended::Answered(answered)) => {
            let name = answered.receipt.model_name(&asked.model);
            let answer = slot_answer(answered.into_slot_answer());
            Ok(match name {
                Some(name) => answer.served_by(&name, None),
                None => answer,
            })
        }
        Ok(Ended::NotServed(answer)) => Ok(slot_answer(answer)),
        Ok(Ended::Cancelled) => {
            let nothing = served(Vec::new(), Finish::Cancelled, None, None);
            Ok(slot_answer(nothing))
        }
        Err(err) => not_served(map_generate_error(err)),
    }
}

/// The answer to a call the runtime did not serve; only a revoked grant is a refusal.
fn not_served(err: ServeError) -> Result<Answer, Refusal> {
    let answer = match err {
        ServeError::MissingModel => missing_model_answer(),
        ServeError::HashMismatch => hash_mismatch_answer(),
        ServeError::NotReady(_) => not_ready_answer(),
        ServeError::InvalidRequest(code) => SlotAnswer::Failed(Failure {
            class: FailureClass::InvalidRequest,
            retry_after_secs: None,
            resets_at: Vec::new(),
            spent: None,
            detail: truncate_detail(&code),
        }),
        ServeError::Revoked(refusal) => return Err(refusal),
    };
    Ok(slot_answer(answer))
}

fn slot_answer(answer: SlotAnswer) -> Answer {
    Answer {
        output: encode(&answer),
        ..Answer::default()
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("local inference value encodes")
}

fn decode_exact<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    let (value, tail) = postcard::take_from_bytes(bytes).map_err(|_| {
        Refusal::new(
            core_gate::words::INPUT_UNREADABLE,
            "local inference input does not read as its form",
        )
    })?;
    if !tail.is_empty() {
        return Err(Refusal::new(
            core_gate::words::INPUT_UNREADABLE,
            "local inference input carries trailing bytes",
        ));
    }
    Ok(value)
}

fn read_weights_rows(view: &dyn View) -> Vec<WeightsRow> {
    view.scan(&kinds::WEIGHTS, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<WeightsRow>().ok())
        .collect()
}

fn weights_key(pin_digest: &str) -> RowKey {
    RowKey::new(kinds::WEIGHTS, pin_digest.as_bytes().to_vec())
}

fn truncate_detail(detail: &str) -> String {
    let mut out = detail.to_string();
    if out.len() > DETAIL_MAX_BYTES {
        let mut end = DETAIL_MAX_BYTES;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

fn pin_refusal_text(refusal: &PinRefusal) -> String {
    format!("local.pin_refused: {refusal:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::local_models::tests::{
        MockLauncher, serve_slot, slot_request, verified_runtime,
    };
    use proofs_host::{models::id, program::wait_within};
    use std::thread;

    #[test]
    fn wave5a_fix_hold_device_talk_deadline_and_cancel_honored_during_idle_setting_change() {
        let (launcher, started, release) = MockLauncher::paused_device();
        let mut verified = verified_runtime("cpu");
        verified.pins.features = "device".into();
        let request = slot_request();
        let handle = DeviceHandle {
            handle: request.model.clone(),
            encoding: InputEncoding::TextJson,
        };
        let runtime = LocalModelRuntime::with_launcher(
            launcher.clone(),
            verified,
            id("device grant"),
            Vec::new(),
            PoolSettings::default(),
        )
        .with_device(vec![handle], Box::new(|_| Ok(())));
        let rt = Arc::new(runtime);
        let body = LocalInferenceBody::new(Some(rt.clone()));
        assert_eq!(rt.pool.idle_unload_timeout(), None);

        let timeout = Duration::from_secs(5);
        for (n, at, prior, next) in [(1u64, 1_000, None, 60), (2, 2_000, Some(60), 120)] {
            let expires = prior.is_none();
            let mut queued = slot_request();
            let budget = 25;
            queued.deadline = expires.then_some(Moment(at + budget));
            let (first, second) = thread::scope(|scope| {
                let first = scope.spawn(|| serve_slot(&body, &request, at, prior));
                started
                    .recv_timeout(timeout)
                    .expect("device entered generate");
                assert_eq!(launcher.generated(), n as usize);
                let second = scope.spawn(|| serve_slot(&body, &queued, at, Some(next)));
                wait_within(timeout, "second device talk queued", || {
                    (rt.pool.talks_queued() == 2 * n).then_some(())
                });
                if expires {
                    // The deadline already runs by the time the request reaches the queue.
                    thread::sleep(Duration::from_millis(budget));
                    release.send(()).unwrap();
                } else {
                    rt.cancel_talks();
                }
                (first.join().unwrap(), second.join().unwrap())
            });
            if expires {
                assert!(
                    matches!(first, SlotAnswer::Served { terminal, .. } if terminal.finish == Finish::Stop)
                );
                assert_eq!(second, unserved_answer(Unserved::TimeSpent));
            } else {
                for answer in [first, second] {
                    assert!(matches!(
                        answer, SlotAnswer::Served { parts, terminal } if
                            terminal.finish == Finish::Cancelled && parts.is_empty()
                    ));
                }
            }
            assert_eq!(
                launcher.generated(),
                n as usize,
                "queued call cannot generate"
            );
            assert_eq!(
                rt.pool.idle_unload_timeout(),
                Some(Duration::from_secs(next as u64))
            );
            assert_eq!(rt.stats().device.starts, 1);
        }

        let epoch = || match rt.process() {
            OrganProcess::Ready { epoch } => epoch,
            _ => panic!("runtime should remain ready"),
        };
        let before = epoch();
        let call = DeviceCall::of(&request, InputEncoding::TextJson).unwrap();
        let zero = Some(Duration::ZERO);
        let ended = rt.pool.talk_with_idle_timeout(call, zero, zero).unwrap();
        assert_eq!(
            ended,
            Ended::NotServed(unserved_answer(Unserved::TimeSpent))
        );
        assert_eq!(rt.pool.idle_unload_timeout(), zero);
        assert_eq!(launcher.generated(), 2);
        assert_eq!(launcher.spawns(), 1);
        assert_eq!(rt.stats().device.starts, 1);
        assert!(
            epoch() > before,
            "zero idle must evict without another launch"
        );
    }
}

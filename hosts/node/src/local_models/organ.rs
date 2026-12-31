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
    use crate::child::native::{NativeLaunchSpec, NativePins};
    use crate::child::{CHILD_ENDED, PinnedBuild};
    use crate::local_models::{RuntimePins, WorkerChannel};
    use core_base::fingerprint::Purpose;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::ScopeValue;
    use pack_local_inference::exl3_frame::SCHEMA_VERSION;
    use pack_local_inference::forms::slot::{Message, ModelLimits, Part, Role, Route};
    use pack_local_inference::keys;
    use pack_local_inference::leans_on::CODEC_LOCAL;
    use serde_json::json;
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, mpsc};
    use std::thread;
    use std::time::Instant;

    struct BlockingDeviceChannel {
        epoch: &'static str,
        model: &'static str,
        outbound: VecDeque<Vec<u8>>,
        pending_generate_id: Option<u64>,
        generate_frames: Arc<AtomicUsize>,
        in_flight_tx: mpsc::Sender<u64>,
        release_rx: mpsc::Receiver<()>,
    }

    impl BlockingDeviceChannel {
        fn frame_bytes(
            &self,
            op: &str,
            request_id: u64,
            seq: Option<u64>,
            body: serde_json::Value,
        ) -> Vec<u8> {
            let mut obj = json!({
                "v": SCHEMA_VERSION,
                "op": op,
                "request_id": request_id,
                "epoch": self.epoch,
                "body": body,
            });
            if let Some(seq) = seq {
                obj["seq"] = json!(seq);
            }
            serde_json::to_vec(&obj).expect("encode mock device frame")
        }
    }

    impl WorkerChannel for BlockingDeviceChannel {
        fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
            let frame: serde_json::Value = serde_json::from_slice(payload).unwrap();
            let op = frame["op"].as_str().unwrap();
            let request_id = frame["request_id"].as_u64().unwrap();
            match op {
                "hello" => {
                    self.outbound.push_back(self.frame_bytes(
                        "hello",
                        request_id,
                        None,
                        json!({ "mode": "device" }),
                    ));
                }
                "cancel" => {
                    self.pending_generate_id = None;
                    self.outbound.push_back(self.frame_bytes(
                        "cancel_ack",
                        request_id,
                        Some(0),
                        json!({}),
                    ));
                    self.outbound.push_back(self.frame_bytes(
                        "released",
                        request_id,
                        Some(1),
                        json!({ "outcome": "cancelled" }),
                    ));
                }
                other => panic!("unexpected control frame op {other}"),
            }
            Ok(())
        }

        fn send_frame_with_region(
            &mut self,
            payload: &[u8],
            _region_bytes: &[u8],
        ) -> Result<(), Refusal> {
            let frame: serde_json::Value = serde_json::from_slice(payload).unwrap();
            assert_eq!(frame["op"].as_str(), Some("generate"));
            let request_id = frame["request_id"].as_u64().unwrap();
            self.generate_frames.fetch_add(1, Ordering::SeqCst);
            self.pending_generate_id = Some(request_id);
            let _ = self.in_flight_tx.send(request_id);
            Ok(())
        }

        fn frame_waits(&mut self, timeout: Duration) -> Result<bool, Refusal> {
            if !self.outbound.is_empty() {
                return Ok(true);
            }
            if let Some(request_id) = self.pending_generate_id {
                match self.release_rx.recv_timeout(timeout) {
                    Ok(()) => {
                        self.pending_generate_id = None;
                        self.outbound.push_back(self.frame_bytes(
                            "accepted",
                            request_id,
                            Some(0),
                            json!({}),
                        ));
                        self.outbound.push_back(self.frame_bytes(
                            "admitted",
                            request_id,
                            Some(1),
                            json!({}),
                        ));
                        self.outbound.push_back(self.frame_bytes(
                            "first_token",
                            request_id,
                            Some(2),
                            json!({}),
                        ));
                        self.outbound.push_back(self.frame_bytes(
                            "final",
                            request_id,
                            Some(3),
                            json!({
                                "outcome": "done",
                                "model": self.model,
                                "message": { "role": "assistant", "content": "ok" },
                                "finish_reason": "stop",
                                "usage": {
                                    "prompt_tokens": 1,
                                    "completion_tokens": 1,
                                    "inference_calls": [{ "worker": { "kind": "mock" } }]
                                }
                            }),
                        ));
                        return Ok(true);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout)
                    | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(false),
                }
            }
            Ok(false)
        }

        fn recv_frame(&mut self, _timeout: Duration) -> Result<Vec<u8>, Refusal> {
            self.outbound
                .pop_front()
                .ok_or_else(|| Refusal::new(CHILD_ENDED, "no mock device frame ready"))
        }

        fn is_alive(&self) -> bool {
            true
        }

        fn process_id(&self) -> u32 {
            77
        }

        fn guest_id(&self) -> Option<u32> {
            None
        }

        fn reap(self: Box<Self>) -> Result<(), Refusal> {
            Ok(())
        }
    }

    struct BlockingDeviceLauncher {
        model: &'static str,
        generate_frames: Arc<AtomicUsize>,
        in_flight_tx: mpsc::Sender<u64>,
        release_rx: Mutex<Option<mpsc::Receiver<()>>>,
    }

    impl WorkerLauncher for BlockingDeviceLauncher {
        fn serve(
            &self,
            _spec: &NativeLaunchSpec,
            _pins: &NativePins,
            _model_bytes: &[u8],
        ) -> Result<Box<dyn WorkerChannel>, Refusal> {
            unreachable!("device test uses serve_device")
        }

        fn serve_device(
            &self,
            _spec: &NativeLaunchSpec,
        ) -> Result<Box<dyn WorkerChannel>, Refusal> {
            let release_rx = self
                .release_rx
                .lock()
                .unwrap()
                .take()
                .expect("device worker spawned once");
            Ok(Box::new(BlockingDeviceChannel {
                epoch: "dev-epoch-1",
                model: self.model,
                outbound: VecDeque::new(),
                pending_generate_id: None,
                generate_frames: Arc::clone(&self.generate_frames),
                in_flight_tx: self.in_flight_tx.clone(),
                release_rx,
            }))
        }

        fn revoke(&self, _grant: &Id) -> usize {
            0
        }
    }

    fn device_request(model: &str, deadline: Option<Moment>) -> SlotRequest {
        SlotRequest {
            kind: CallKind::Generate,
            model: model.into(),
            route: Route {
                provider: "this-machine".into(),
                codec: CODEC_LOCAL.into(),
                host: None,
                base_path: String::new(),
                login: None,
            },
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text {
                    text: "ping".into(),
                    signature: None,
                }],
            }],
            tools: Vec::new(),
            params: BTreeMap::from([("max_tokens".into(), "4".into())]),
            provider_options: BTreeMap::new(),
            schema: None,
            deadline,
            limits: ModelLimits::default(),
            voice: None,
            raw_controls: Vec::new(),
        }
    }

    fn serve_context(at: Moment, idle_secs: Option<i64>) -> ActContext {
        let mut settings = BTreeMap::new();
        if let Some(secs) = idle_secs {
            settings.insert(keys::IDLE_STOP, Value::Bool(true));
            settings.insert(keys::SESSION_PARK_IDLE_AFTER_SECS, Value::Int(secs));
        }
        let machine = Id::of(Purpose::new("test.wave5a.machine"), &[b"m"]);
        ActContext {
            act: Id::of(Purpose::new("test.wave5a.act"), &[b"a"]),
            actor: core_pack_api::decls::grant::Holder::machine(machine),
            for_whom: core_pack_api::decls::grant::Holder::machine(machine),
            place: Place::whole_world(Id::of(Purpose::new("test.wave5a.world"), &[b"w"])),
            at,
            settings,
            scope: ScopeValue::nothing(machine, at),
        }
    }

    fn wait_for_queued(rt: &LocalModelRuntime, target: u64) {
        let limit = Instant::now() + Duration::from_secs(5);
        while rt.pool.talks_queued() < target {
            assert!(
                Instant::now() < limit,
                "queued device talk stalled before reaching pool channel (expected {target}, got {})",
                rt.pool.talks_queued()
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn wave5a_fix_hold_device_talk_deadline_and_cancel_honored_during_idle_setting_change() {
        const MODEL: &str = "dev-model";

        let (in_flight_tx, in_flight_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let generate_frames = Arc::new(AtomicUsize::new(0));
        let launcher = Arc::new(BlockingDeviceLauncher {
            model: MODEL,
            generate_frames: Arc::clone(&generate_frames),
            in_flight_tx,
            release_rx: Mutex::new(Some(release_rx)),
        });
        let release = VerifiedRuntime {
            build: PinnedBuild {
                hash: ContentHash::of(b"mock-device-runtime"),
                program: PathBuf::from("/fake/device-runtime"),
                args: Vec::new(),
            },
            pins: RuntimePins {
                runtime: "neon-decode/0.1.0/mock".into(),
                features: "device".into(),
                backend: "cpu".into(),
                library_version: "f32/1".into(),
                kernel_sha256: "b".repeat(64),
            },
        };
        let rt = Arc::new(
            LocalModelRuntime::with_launcher(
                launcher,
                release,
                Id::of(Purpose::new("test.wave5a.grant"), &[b"g"]),
                Vec::new(),
                PoolSettings::default(),
            )
            .with_device(
                vec![DeviceHandle {
                    handle: MODEL.into(),
                    encoding: InputEncoding::TextJson,
                }],
                Box::new(|_| Ok(())),
            ),
        );
        let body = LocalInferenceBody::new(Some(Arc::clone(&rt)));
        assert_eq!(rt.pool.idle_unload_timeout(), None);

        // Case A: Queued device call with CHANGED idle_setting (None -> 60s) and a short deadline
        // captures its deadline before any pool wait, returns Unserved::TimeSpent without ever
        // sending a second generate frame to the worker, and still applies the new idle timeout.
        let (first_answer, second_answer) = thread::scope(|scope| {
            let body_ref = &body;
            let first = scope.spawn(move || {
                let cx = serve_context(Moment(1_000), None);
                let args = encode(&device_request(MODEL, None));
                body_ref
                    .handle_serve(&cx, &args)
                    .expect("first handle_serve")
            });
            in_flight_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("first device talk entered worker");
            assert_eq!(generate_frames.load(Ordering::SeqCst), 1);

            let second = scope.spawn(move || {
                let cx = serve_context(Moment(1_000), Some(60));
                let args = encode(&device_request(MODEL, Some(Moment(1_025))));
                body_ref
                    .handle_serve(&cx, &args)
                    .expect("second handle_serve")
            });
            // Must enqueue onto the pool channel immediately while Call 1 is still in-flight.
            wait_for_queued(&rt, 2);
            // Wait past Call 2's 25ms deadline while Call 1 still occupies the pool thread.
            thread::sleep(Duration::from_millis(45));
            release_tx.send(()).expect("release first call");

            (
                first.join().expect("first thread"),
                second.join().expect("second thread"),
            )
        });

        let first_slot: SlotAnswer = postcard::from_bytes(&first_answer.output).unwrap();
        assert!(
            matches!(
                first_slot,
                SlotAnswer::Served { ref terminal, .. } if terminal.finish == Finish::Stop
            ),
            "first call must succeed, got {first_slot:?}"
        );
        let second_slot: SlotAnswer = postcard::from_bytes(&second_answer.output).unwrap();
        assert_eq!(
            second_slot,
            unserved_answer(Unserved::TimeSpent),
            "expired queued call must return TimeSpent"
        );
        assert_eq!(
            generate_frames.load(Ordering::SeqCst),
            1,
            "expired queued call must never send a generate frame to the worker"
        );
        assert_eq!(
            rt.pool.idle_unload_timeout(),
            Some(Duration::from_secs(60)),
            "changed idle_setting from queued call must be applied"
        );

        // Case B: Queued device call with CHANGED idle_setting (60s -> 120s) while another call is
        // in-flight snapshots let_go before waiting, so cancel_talks() cancels it cleanly without
        // ever sending a generate frame to the worker, and applies the new idle timeout.
        let (third_answer, fourth_answer) = thread::scope(|scope| {
            let body_ref = &body;
            let third = scope.spawn(move || {
                let cx = serve_context(Moment(2_000), Some(60));
                let args = encode(&device_request(MODEL, None));
                body_ref
                    .handle_serve(&cx, &args)
                    .expect("third handle_serve")
            });
            in_flight_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("third device talk entered worker");
            assert_eq!(generate_frames.load(Ordering::SeqCst), 2);

            let fourth = scope.spawn(move || {
                let cx = serve_context(Moment(2_000), Some(120));
                let args = encode(&device_request(MODEL, None));
                body_ref
                    .handle_serve(&cx, &args)
                    .expect("fourth handle_serve")
            });
            // Wait until Call 4 has snapshotted let_go and queued onto the pool channel.
            wait_for_queued(&rt, 4);
            // Cancel while Call 3 is still occupying the worker.
            rt.cancel_talks();

            (
                third.join().expect("third thread"),
                fourth.join().expect("fourth thread"),
            )
        });

        let third_slot: SlotAnswer = postcard::from_bytes(&third_answer.output).unwrap();
        assert!(
            matches!(
                third_slot,
                SlotAnswer::Served {
                    ref parts,
                    ref terminal,
                } if terminal.finish == Finish::Cancelled && parts.is_empty()
            ),
            "in-flight call must cancel cleanly, got {third_slot:?}"
        );
        let fourth_slot: SlotAnswer = postcard::from_bytes(&fourth_answer.output).unwrap();
        assert!(
            matches!(
                fourth_slot,
                SlotAnswer::Served {
                    ref parts,
                    ref terminal,
                } if terminal.finish == Finish::Cancelled && parts.is_empty()
            ),
            "queued call during idle setting change must cancel cleanly, got {fourth_slot:?}"
        );
        assert_eq!(
            generate_frames.load(Ordering::SeqCst),
            2,
            "cancelled queued call must never send a generate frame to the worker"
        );
        assert_eq!(
            rt.pool.idle_unload_timeout(),
            Some(Duration::from_secs(120)),
            "changed idle_setting from cancelled queued call must still be applied"
        );
        assert_eq!(rt.stats().device.starts, 1);

        // Also confirm talk_with_idle_timeout applies the timeout + sweep_idle on the pool thread
        // before handle_talk (evicting the idle worker without launching a new one on expiry).
        let OrganProcess::Ready {
            epoch: before_sweep,
        } = rt.process()
        else {
            panic!("runtime should be ready before idle sweep");
        };
        let sweep_call = DeviceCall::of(&device_request(MODEL, None), InputEncoding::TextJson)
            .expect("valid device call");
        let ended = rt
            .pool
            .talk_with_idle_timeout(sweep_call, Some(Duration::ZERO), Some(Duration::ZERO))
            .expect("expired talk returns NotServed");
        assert_eq!(
            ended,
            Ended::NotServed(unserved_answer(Unserved::TimeSpent))
        );
        assert_eq!(rt.pool.idle_unload_timeout(), Some(Duration::ZERO));
        assert_eq!(generate_frames.load(Ordering::SeqCst), 2);
        assert_eq!(rt.stats().device.starts, 1);
        let OrganProcess::Ready { epoch: after_sweep } = rt.process() else {
            panic!("runtime should remain ready after idle sweep");
        };
        assert!(
            after_sweep > before_sweep,
            "sweep_idle must evict the idle device worker when idle timeout is tightened"
        );
    }
}

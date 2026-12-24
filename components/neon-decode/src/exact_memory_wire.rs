// SPDX-License-Identifier: Apache-2.0
//! The exact memory on the wire: the `vault_index` binding of a session open, a sessionless `generate` and a
//! `session.generate`, and the round that runs the mode `csm8_cursor_mix_v2_text` over one generation of the
//! vault's index.
//!
//! The rules come from the letters between Neon and the Engine design seat of 23 and 24 Dec 2026:
//! - the binding is `"vault_index": {"vault", "scopes", "generation", "exact_memory": {"mode", "params"}}`
//!   (wire v2 and v3, session binding); without it a request decodes as before, and the mode is asked for by
//!   its name, never a default (rule page 4.1);
//! - `scopes` is the host's grant, a top-level field of the binding only; inside `params` it is refused as
//!   `unknown_param`, as is every key outside the 12 of 4.2 (answer 29, 4.1 and B1);
//! - a session follows the vault and reads its active generation at each round's start; `"generation": N`
//!   pins one (answer 19 A); a following round of a vault with no active generation is refused
//!   `no_active_generation` before its first token (answer 20 F); a forced detach ends a pinned session's
//!   rounds with `index_detached` (answer 19 A, v3.1);
//! - `min_len_bytes` below the largest stride of an attached part of the granted scopes is refused at the
//!   open and at an update, naming the key and the stride (answer 29, N2);
//! - the open echoes every effective param; every turn record names the mode (rule page 4.1).
//!
//! Bytes read from the index live no longer than the round: a [`MemoryRound`] holds the round's read and a
//! reader over it, and the reader is dropped before the read lets go of the generation.

use crate::{
    backend::TokenMix,
    device::Refusal,
    exact_memory::{Engine, ModeError, Outcome, Params, Step, TextEncoder, Vocab, MODE, PARAM_KEYS},
    index::Reader,
    index_wire::{hex16_word, parse_scopes, vault_name, GenerationPin, IndexRegistry, RoundCancel, RoundRead},
};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// The request field that binds a session or a round to a vault (wire v2 and v3).
pub const BINDING: &str = "vault_index";

/// The binding a request carries: `None` when it has no `vault_index` or a JSON `null` there, which decodes
/// as before.
pub fn binding_in(body: &Value) -> Option<&Value> {
    body.get(BINDING).filter(|value| !value.is_null())
}

/// The keys of a binding. `ngram_copy` is a key of the wire page that this worker does not build.
const BINDING_KEYS: [&str; 4] = ["vault", "scopes", "generation", "exact_memory"];
const NOT_BUILT: &str = "ngram_copy";

/// The keys of the binding's `exact_memory` object: one versioned mode name, no second version field.
const MEMORY_KEYS: [&str; 2] = ["mode", "params"];

/// Where the mode acts on the logits (wire v3): after the model's logits, before the pick.
pub const LOGITS_STAGE: &str = "post_mix";

/// The code of a round that the mode's step could not complete (an index read, the encoder of step A, a
/// token the table does not hold): the round ends there, never with the step skipped.
pub const MEMORY_FAILED: &str = "exact_memory_failed";

/// `hello.capabilities.exact_memory`: the modes this worker runs and the keys of their params.
pub fn capability() -> Value {
    json!({"modes": [MODE], "params": PARAM_KEYS})
}

fn refusal(code: &str, key: Option<&str>, detail: &str) -> Refusal {
    let mut body = json!({"code": code, "message": code, "detail": detail});
    if let Some(key) = key {
        body["key"] = json!(key);
    }
    Refusal::with_body(body)
}

/// The wire form of a refusal of the mode: its code, the key it names (if any) and the detail.
pub fn mode_refusal(error: &ModeError) -> Refusal {
    refusal(error.code(), error.key(), error.detail())
}

fn object<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>, Refusal> {
    value.as_object().ok_or_else(|| refusal("invalid_request", None, &format!("{what} must be a JSON object")))
}

/// The keys of a binding or of its `exact_memory` object that are not theirs, refused by name.
fn check_keys(object: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<(), Refusal> {
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        if what == BINDING && key == NOT_BUILT {
            return Err(refusal(crate::exact_memory::UNSUPPORTED_MODE, Some(key), &format!(
                "`{NOT_BUILT}` is not built in this worker; {MODE} is the one reader of the index")));
        }
        return Err(refusal("invalid_request", Some(key), &format!("`{key}` is not a key of {what}")));
    }
    Ok(())
}

/// The mode's object of a binding: its mode must be [`MODE`]; its params are returned unchecked.
fn memory_object(binding: &Map<String, Value>, required: bool) -> Result<Option<&Map<String, Value>>, Refusal> {
    let memory = match binding.get("exact_memory") {
        None | Some(Value::Null) if required => {
            return Err(refusal(crate::exact_memory::UNSUPPORTED_MODE, Some("mode"), &format!(
                "the binding asks for no mode; the index is read only by {MODE}, asked for by name")))
        }
        None | Some(Value::Null) => return Ok(None),
        Some(memory) => object(memory, "exact_memory")?,
    };
    check_keys(memory, &MEMORY_KEYS, "exact_memory")?;
    match memory.get("mode") {
        Some(Value::String(mode)) if mode == MODE => Ok(Some(memory)),
        None | Some(Value::Null) if !required => Ok(Some(memory)),
        None | Some(Value::Null) => Err(refusal(crate::exact_memory::UNSUPPORTED_MODE, Some("mode"), &format!(
            "exact_memory names no mode; this worker runs {MODE}"))),
        Some(other) => Err(refusal(crate::exact_memory::UNSUPPORTED_MODE, Some("mode"), &format!(
            "mode {other} is not built in this worker; it runs {MODE}"))),
    }
}

fn generation_number(value: Option<&Value>) -> Result<Option<u64>, Refusal> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            refusal("invalid_input", Some("generation"), &format!("`generation` must be null or a u64, not {value}"))
        }),
    }
}

/// A binding as a session open or a sessionless round carries it, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingRequest {
    pub vault: String,
    /// The host's grant, in the order given (distinct).
    pub scopes: Vec<u64>,
    /// `Some(n)` pins generation `n`; `None` follows the vault's active generation.
    pub generation: Option<u64>,
    pub params: Params,
}

/// Checks a whole binding. Refusals: a key outside the binding (`invalid_request`, or `unsupported_mode` for
/// `ngram_copy`); no `exact_memory`, no mode or another mode (`unsupported_mode`); a key outside the mode's
/// object (`invalid_request`); the params' own refusals (`unknown_param`, `invalid_input`); the vault, the
/// scopes and the generation (`invalid_request`, `invalid_input`). The mode is checked before its params.
pub fn parse_binding(value: &Value) -> Result<BindingRequest, Refusal> {
    let binding = object(value, BINDING)?;
    check_keys(binding, &BINDING_KEYS, BINDING)?;
    let memory = memory_object(binding, true)?.expect("a required mode object");
    let params = Params::from_json(memory.get("params")).map_err(|e| mode_refusal(&e))?;
    let vault = vault_name(binding.get("vault"))?.to_owned();
    let scopes = parse_scopes(binding.get("scopes"))?;
    let generation = generation_number(binding.get("generation"))?;
    Ok(BindingRequest { vault, scopes, generation, params })
}

fn scope_words(scopes: &[u64]) -> Vec<String> {
    scopes.iter().map(|&scope| hex16_word(scope)).collect()
}

/// N2, with the stride the refusal names as a field of its own.
fn check_stride(params: &Params, stride: u32) -> Result<(), Refusal> {
    params.check_stride(stride).map_err(|error| {
        let mut refusal = mode_refusal(&error);
        refusal.body["stride"] = json!(stride);
        refusal
    })
}

/// The binding of one open session: fixed at the open but for its params, which a round's update changes.
pub struct SessionBinding {
    vault: String,
    scopes: Vec<u64>,
    pin: Option<GenerationPin>,
    /// A pinned session's outstanding fork: its own pin on the same generation until a `session.generate`
    /// claims the branch, a later fork replaces it, or the session closes.
    branch_pin: Option<GenerationPin>,
    params: Params,
    opened: Value,
}

impl SessionBinding {
    /// Opens a binding: a pinned one pins its generation (`unknown_index`, `index_detaching` otherwise); a
    /// following one needs an active generation now (`no_active_generation`), so that N2 is checked at the
    /// open against the generation the session will read first. Every later round checks N2 again against
    /// the generation it reads.
    pub fn open(registry: &IndexRegistry, request: BindingRequest) -> Result<Self, Refusal> {
        let BindingRequest { vault, scopes, generation, params } = request;
        let pin = generation.map(|number| registry.pin(&vault, Some(number))).transpose()?;
        let round = match &pin {
            Some(pin) => pin.enter_round()?,
            None => registry.enter_round(&vault)?,
        };
        check_stride(&params, round.max_stride(&scopes))?;
        let opened = json!({
            "vault": vault,
            "scopes": scope_words(&scopes),
            "generation": generation,
            "pinned": pin.is_some(),
            "read_at_open": {
                "generation": round.number(),
                "handle": round.handle(),
                "index_digest": round.index_digest(),
            },
            "exact_memory": {"mode": MODE, "params": params.to_json()},
        });
        drop(round);
        Ok(Self { vault, scopes, pin, branch_pin: None, params, opened })
    }

    /// The binding as it stands: the open's echo with the current params.
    pub fn echo(&self) -> Value {
        let mut echo = self.opened.clone();
        echo["exact_memory"]["params"] = self.params.to_json();
        echo
    }

    /// A restated grant (`session.import` of a session that holds a binding) must name the same vault, scopes
    /// and generation (`invalid_request` naming the key); its params then replace the session's.
    pub fn check_grant(&self, request: &BindingRequest) -> Result<(), Refusal> {
        if request.vault != self.vault {
            return Err(refusal("invalid_request", Some("vault"), "the vault of a session cannot change"));
        }
        let (mut asked, mut granted) = (request.scopes.clone(), self.scopes.clone());
        asked.sort_unstable();
        granted.sort_unstable();
        if asked != granted {
            return Err(refusal("invalid_request", Some("scopes"), "the scopes of a session cannot change"));
        }
        if request.generation != self.pin.as_ref().map(GenerationPin::number) {
            return Err(refusal("invalid_request", Some("generation"), "the generation a session follows or \
                                pins cannot change"));
        }
        Ok(())
    }

    /// The pin of a pinned session's new fork, on the session's generation (`index_detached` once a forced
    /// detach has ended the session's pin); `None` for a following session.
    pub fn pin_for_fork(&self, registry: &IndexRegistry) -> Result<Option<GenerationPin>, Refusal> {
        let Some(pin) = &self.pin else { return Ok(None) };
        pin.max_stride(&self.scopes)?;
        registry.pin(&self.vault, Some(pin.number())).map(Some)
    }

    /// Holds `pin` for the session's outstanding fork (replacing an earlier one's).
    pub fn set_branch_pin(&mut self, pin: Option<GenerationPin>) {
        self.branch_pin = pin;
    }

    /// The fork is claimed or dropped: its pin is released.
    pub fn end_branch(&mut self) {
        self.branch_pin = None;
    }

    /// The echo of the open (rule page 4.1: every one of the 12 params with its effective value).
    pub fn opened(&self) -> &Value {
        &self.opened
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    pub fn set_params(&mut self, params: Params) {
        self.params = params;
    }

    /// The params of a round of this session: the binding's, with the update a `session.generate` carries.
    /// The update may restate the vault, the scopes, the generation and the mode, never change them
    /// (`invalid_request` naming the key); its params are checked as at the open.
    pub fn round_params(&self, update: Option<&Value>) -> Result<Params, Refusal> {
        let Some(update) = update.filter(|value| !value.is_null()) else { return Ok(self.params.clone()) };
        let binding = object(update, BINDING)?;
        check_keys(binding, &BINDING_KEYS, BINDING)?;
        if let Some(vault) = binding.get("vault") {
            if vault_name(Some(vault))? != self.vault {
                return Err(refusal("invalid_request", Some("vault"), "the vault of a session cannot change"));
            }
        }
        if let Some(scopes) = binding.get("scopes") {
            let mut asked = parse_scopes(Some(scopes))?;
            let mut granted = self.scopes.clone();
            asked.sort_unstable();
            granted.sort_unstable();
            if asked != granted {
                return Err(refusal("invalid_request", Some("scopes"), "the scopes of a session cannot change"));
            }
        }
        if binding.contains_key("generation")
            && generation_number(binding.get("generation"))? != self.pin.as_ref().map(GenerationPin::number)
        {
            return Err(refusal("invalid_request", Some("generation"), "the generation a session follows or \
                                pins cannot change"));
        }
        match memory_object(binding, false)? {
            None => Ok(self.params.clone()),
            Some(memory) => self.params.updated(memory.get("params")).map_err(|e| mode_refusal(&e)),
        }
    }

    /// Starts a round of this session with `params`: on the pinned generation (`index_detached` once a forced
    /// detach has ended the pin), or on the vault's active generation (`no_active_generation`).
    pub fn begin_round(&self, registry: &IndexRegistry, params: Params, vocab: Arc<Vocab>)
                       -> Result<MemoryRound, Refusal> {
        let round = match &self.pin {
            Some(pin) => pin.enter_round()?,
            None => registry.enter_round(&self.vault)?,
        };
        MemoryRound::begin(round, self.vault.clone(), self.scopes.clone(), self.pin.is_some(), params, vocab)
    }
}

/// Starts the round of a sessionless request: a pinned generation is pinned for the round's start only (the
/// round's read holds it to its end), a following one reads the active generation.
pub fn begin_sessionless(registry: &IndexRegistry, request: BindingRequest, vocab: Arc<Vocab>)
                         -> Result<MemoryRound, Refusal> {
    let BindingRequest { vault, scopes, generation, params } = request;
    let round = match generation {
        Some(number) => registry.pin(&vault, Some(number))?.enter_round()?,
        None => registry.enter_round(&vault)?,
    };
    MemoryRound::begin(round, vault, scopes, generation.is_some(), params, vocab)
}

/// The mode's work over one round, as its turn record reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryCounts {
    /// Steps of the mode: one per position the decode picked a token at.
    pub steps: u64,
    /// Steps whose logits the mix changed ([`Outcome::Mixed`]).
    pub steps_mixed: u64,
    /// Index occurrences examined, all steps added up.
    pub hits_examined: u64,
    /// Text pages the index opened, all steps added up.
    pub page_opens: u64,
}

impl MemoryCounts {
    pub fn add(&mut self, step: &Step) {
        self.steps += 1;
        self.steps_mixed += u64::from(step.outcome == Outcome::Mixed);
        self.hits_examined += u64::from(step.hits_examined);
        self.page_opens += u64::from(step.index.page_opens);
    }
}

/// One round of the mode: the engine over a reader of the round's generation, and the round's read. The
/// fields drop in their order: the engine (and the reader it boxes) before the read, so that the read's
/// end lets go of the generation's last reference held by this round.
pub struct MemoryRound {
    engine: Engine,
    counts: MemoryCounts,
    failure: Option<Refusal>,
    vault: String,
    pinned: bool,
    round: RoundRead,
}

impl MemoryRound {
    fn begin(round: RoundRead, vault: String, scopes: Vec<u64>, pinned: bool, params: Params, vocab: Arc<Vocab>)
             -> Result<Self, Refusal> {
        check_stride(&params, round.max_stride(&scopes))?;
        let reader = Reader::new(Arc::clone(round.generation()));
        let engine = Engine::new(params, vocab, scopes, Box::new(reader)).map_err(|e| mode_refusal(&e))?;
        Ok(Self { engine, counts: MemoryCounts::default(), failure: None, vault, pinned, round })
    }

    pub fn params(&self) -> &Params {
        self.engine.params()
    }

    pub fn counts(&self) -> MemoryCounts {
        self.counts
    }

    /// The flag a forced detach of the round's generation sets.
    pub fn cancel_signal(&self) -> RoundCancel {
        self.round.cancel_signal()
    }

    /// Why the round's mode stopped it, if it did: `index_detached` or [`MEMORY_FAILED`].
    pub fn failure(&self) -> Option<&Refusal> {
        self.failure.as_ref()
    }

    /// For a decode that ended in an error: the mode's refusal, or `index_detached` when a forced detach
    /// cancelled the round and a cancel check saw it before the mode's step did. `None`: the error is not
    /// the mode's.
    pub fn stopped(&self) -> Option<Refusal> {
        match &self.failure {
            Some(refusal) => Some(Refusal::with_body(refusal.body.clone())),
            None if self.round.cancelled() => Some(self.round.detached()),
            None => None,
        }
    }

    /// The decode's hook over this round, with the model's own encoder for step A.
    pub fn mixer<'a>(&'a mut self, encoder: &'a dyn TextEncoder) -> Mixer<'a> {
        Mixer { round: self, encoder }
    }

    fn fail(&mut self, refusal: Refusal) -> String {
        let code = refusal.body["code"].as_str().unwrap_or(MEMORY_FAILED).to_owned();
        self.failure.get_or_insert(refusal);
        code
    }

    /// The turn record of the round (rule page 4.1: it names the mode): the generation and the digest it
    /// read, the effective params and the counts of the mode's work. `generations_read` and `logits_stage`
    /// are the v3 page's fields: a round reads the one generation it entered at its start, and the mix
    /// changes the logits before the pick.
    pub fn turn_record(&self) -> Value {
        let c = self.counts;
        let read = json!({
            "generation": self.round.number(),
            "handle": self.round.handle(),
            "index_digest": self.round.index_digest(),
        });
        json!({
            "vault": self.vault,
            "scopes": scope_words(self.engine.scopes()),
            "pinned": self.pinned,
            "generation": self.round.number(),
            "handle": self.round.handle(),
            "index_digest": self.round.index_digest(),
            "generations_read": [read],
            "exact_memory": {
                "mode": MODE,
                "logits_stage": LOGITS_STAGE,
                "params": self.engine.params().to_json(),
                "steps": c.steps,
                "steps_mixed": c.steps_mixed,
                "hits_examined": c.hits_examined,
                "page_opens": c.page_opens,
            },
        })
    }

    /// The final body of a round the mode stopped: the refusal as its `error`, and the turn record so far.
    pub fn failed_body(&self, refusal: &Refusal) -> Value {
        let mut error = refusal.body.clone();
        error["type"] = error["code"].clone();
        json!({"outcome": "error", "error": error, BINDING: self.turn_record()})
    }
}

/// [`TokenMix`] over a [`MemoryRound`]: the engine's step before each pick, the commit after it. A forced
/// detach ends the round at its next step with `index_detached`; an error of the engine with
/// [`MEMORY_FAILED`].
pub struct Mixer<'a> {
    round: &'a mut MemoryRound,
    encoder: &'a dyn TextEncoder,
}

impl TokenMix for Mixer<'_> {
    fn mix(&mut self, logits: &mut [f32]) -> crate::Result<()> {
        if self.round.round.cancelled() {
            let detached = self.round.round.detached();
            return Err(self.round.fail(detached));
        }
        match self.round.engine.mix(self.encoder, logits) {
            Ok(step) => {
                self.round.counts.add(&step);
                Ok(())
            }
            Err(error) => Err(self.round.fail(refusal(MEMORY_FAILED, None, &error))),
        }
    }

    fn commit(&mut self, id: u32) -> crate::Result<()> {
        self.round.engine.commit(id).map_err(|error| self.round.fail(refusal(MEMORY_FAILED, None, &error)))
    }
}

/// `no_active_generation` of a round or an import that belongs to a session names the session (wire v3,
/// Case F: `{"code", "vault", "session_id"}`); every other refusal is returned as it is.
pub fn for_session(mut refusal: Refusal, handle: &Value) -> Refusal {
    if refusal.body["code"] == "no_active_generation" {
        refusal.body["session_id"] = handle.clone();
    }
    refusal
}

/// The refusal of a request that carries a binding where this worker cannot read the index: the
/// single-model server (it holds no index) or an operation that does not take the mode in this cut.
pub fn not_served(op: &str, why: &str) -> Refusal {
    refusal(crate::exact_memory::UNSUPPORTED_MODE, Some(BINDING), &format!("{op} does not take `{BINDING}`: {why}"))
}

/// The refusal of a `session.generate` that carries a binding on a session opened without one: the memory
/// binds at the open.
pub fn unbound_session() -> Refusal {
    refusal("invalid_request", Some(BINDING), "the session was opened without `vault_index`; the exact memory \
                                               binds at the session's open")
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "000000000000000a";
    const B: &str = "0000000000000014";

    fn binding(memory: Value) -> Value {
        json!({"vault": "v", "scopes": [A, B], "exact_memory": memory})
    }

    fn code(result: Result<BindingRequest, Refusal>) -> (String, Option<String>) {
        let body = result.expect_err("a refusal").body;
        (body["code"].as_str().unwrap().to_owned(), body["key"].as_str().map(str::to_owned))
    }

    #[test]
    fn a_whole_binding_and_its_defaults() {
        let request = parse_binding(&binding(json!({"mode": MODE}))).unwrap();
        assert_eq!(request.vault, "v");
        assert_eq!(request.scopes, vec![10, 20]);
        assert_eq!(request.generation, None);
        assert_eq!(request.params, Params::default());
        let mut pinned = binding(json!({"mode": MODE, "params": {"min_len_bytes": 24, "entropy_gate": false}}));
        pinned["generation"] = json!(7);
        let request = parse_binding(&pinned).unwrap();
        assert_eq!(request.generation, Some(7));
        assert_eq!(request.params.min_len_bytes, 24);
        assert!(!request.params.entropy_gate);
        pinned["generation"] = Value::Null;
        assert_eq!(parse_binding(&pinned).unwrap().generation, None);
    }

    #[test]
    fn the_mode_is_asked_for_by_name() {
        let unsupported = Some("unsupported_mode".to_owned());
        assert_eq!(code(parse_binding(&json!({"vault": "v", "scopes": [A]}))).0, "unsupported_mode");
        assert_eq!(code(parse_binding(&binding(json!({})))).0, "unsupported_mode");
        assert_eq!(code(parse_binding(&binding(Value::Null))).0, "unsupported_mode");
        let other = code(parse_binding(&binding(json!({"mode": "csm8_cursor_mix_v1_text"}))));
        assert_eq!((Some(other.0), other.1), (unsupported.clone(), Some("mode".to_owned())));
        let not_built = code(parse_binding(&json!({"vault": "v", "scopes": [A], "ngram_copy": {"enabled": true},
                                                   "exact_memory": {"mode": MODE}})));
        assert_eq!((Some(not_built.0), not_built.1), (unsupported, Some("ngram_copy".to_owned())));
    }

    #[test]
    fn keys_outside_their_objects_are_refused_by_name() {
        for key in ["scope_ids", "scopes", "agreement", "agreement_floor", "bogus"] {
            let mut params = Map::new();
            params.insert(key.to_owned(), json!(1));
            let refused = code(parse_binding(&binding(json!({"mode": MODE, "params": params}))));
            assert_eq!(refused, ("unknown_param".to_owned(), Some(key.to_owned())), "{key}");
        }
        let refused = code(parse_binding(&binding(json!({"mode": MODE, "rule_version": 2}))));
        assert_eq!(refused, ("invalid_request".to_owned(), Some("rule_version".to_owned())));
        let mut outer = binding(json!({"mode": MODE}));
        outer["scope_ids"] = json!([A]);
        assert_eq!(code(parse_binding(&outer)), ("invalid_request".to_owned(), Some("scope_ids".to_owned())));
        let refused = code(parse_binding(&binding(json!({"mode": MODE, "params": {"min_len_bytes": 2}}))));
        assert_eq!(refused, ("invalid_input".to_owned(), Some("min_len_bytes".to_owned())));
        let refused = code(parse_binding(&binding(json!({"mode": MODE, "params": {"policy": "oldest"}}))));
        assert_eq!(refused, ("invalid_input".to_owned(), Some("policy".to_owned())));
    }

    #[test]
    fn the_vault_the_scopes_and_the_generation() {
        let m = || json!({"mode": MODE});
        for (bad, expected) in [
            (json!({"scopes": [A], "exact_memory": m()}), "invalid_request"),
            (json!({"vault": "", "scopes": [A], "exact_memory": m()}), "invalid_request"),
            (json!({"vault": "v", "exact_memory": m()}), "invalid_request"),
            (json!({"vault": "v", "scopes": [], "exact_memory": m()}), "invalid_input"),
            (json!({"vault": "v", "scopes": ["000000000000000A"], "exact_memory": m()}), "invalid_input"),
            (json!({"vault": "v", "scopes": [10], "exact_memory": m()}), "invalid_input"),
            (json!({"vault": "v", "scopes": [A, A], "exact_memory": m()}), "invalid_input"),
            (json!({"vault": "v", "scopes": [A], "generation": -1, "exact_memory": m()}), "invalid_input"),
            (json!({"vault": "v", "scopes": [A], "generation": "7", "exact_memory": m()}), "invalid_input"),
            (json!([1]), "invalid_request"),
        ] {
            assert_eq!(code(parse_binding(&bad)).0, expected, "{bad}");
        }
    }

    #[test]
    fn counts_add_up_the_steps() {
        let mut counts = MemoryCounts::default();
        let mut step = Step { hits_examined: 3, ..Step::default() };
        step.index.page_opens = 2;
        counts.add(&step);
        step.outcome = Outcome::Mixed;
        counts.add(&step);
        assert_eq!(counts, MemoryCounts { steps: 2, steps_mixed: 1, hits_examined: 6, page_opens: 4 });
    }

    #[test]
    fn the_capability_and_the_refusal_forms() {
        assert_eq!(capability()["modes"], json!([MODE]));
        assert_eq!(capability()["params"].as_array().unwrap().len(), 12);
        let n2 = check_stride(&Params { min_len_bytes: 8, ..Params::default() }, 12).unwrap_err().body;
        assert_eq!((n2["code"].as_str(), n2["key"].as_str(), n2["stride"].as_u64()),
                   (Some("invalid_input"), Some("min_len_bytes"), Some(12)));
        assert!(check_stride(&Params::default(), 12).is_ok());
        let served = not_served("eval.run", "not in this cut").body;
        assert_eq!((served["code"].as_str(), served["key"].as_str()), (Some("unsupported_mode"), Some(BINDING)));
    }
}

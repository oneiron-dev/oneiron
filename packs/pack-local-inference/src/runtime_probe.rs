// PORTED FROM crates/oneiron-server/src/models/worker_host/probe.rs (lines 1-32 the rules, 61-87 the two
// qualification inputs, 521-638 the judgement of the pins) @ fc850abbb26
//! THE PROBE. A runtime is ready only after one actual answer, one token long, whose identity is judged against the
//! pins (INFERENCE R2 of the old code). A pinned value the answer contradicts is `Failed` (model or tokenizer:
//! `ModelMismatch`; runtime: `BuildMismatch`; template: `TemplateMismatch`; a draft that another draft answers:
//! `ModelMismatch`, FIX 14976); with no contradiction, `Ready` needs every required field pinned AND observed (the
//! tokenizer too when it is pinned, the draft when one is pinned), an epoch, and artifacts that were verified;
//! anything less is `Unverified`. A chat runtime requires model, runtime and template; a reranker (L9-15) needs no
//! chat template unless one is pinned, and a pinned one still binds it.
//! Not kept: the HTTP and socket exchanges, the manifest fetched from the runtime's origin and its hash (the organ
//! host's channel and the core's fingerprint), the media workers' probe (`W/media_worker.rs`, not read in this run).
//! Digests and epochs are plain text here: the spine checks their form where it reads them.

use serde_json::{Value as JsonValue, json};

/// The fixed prompt of the qualification.
pub const QUALIFICATION_PROMPT: &str = "Reply with one word.";

/// The one qualification input of a chat runtime: a one-token answer to a fixed prompt, with thinking off.
pub fn qualification_request(wire_model: &str) -> JsonValue {
    json!({
        "model": wire_model,
        "messages": [{"role": "user", "content": QUALIFICATION_PROMPT}],
        "max_tokens": 1,
        "temperature": 0,
        "stream": false,
        "chat_template_kwargs": {"enable_thinking": false},
    })
}

/// The reranker's qualification input: one query over one document, naming no model, so the reply names the
/// launch's own alias.
pub fn rerank_qualification_request() -> JsonValue {
    json!({
        "query": QUALIFICATION_PROMPT,
        "documents": ["one word"],
        "top_n": 1,
        "return_documents": false,
    })
}

/// A runtime's identity, as pinned or as an answer names it (old `CacheIdentity`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuntimeIdentity {
    pub model: Option<String>,
    pub tokenizer: Option<String>,
    pub runtime: Option<String>,
    pub template: Option<String>,
    pub draft_weights_digest: Option<String>,
    pub backend_epoch: Option<String>,
}

/// One pinned field of an identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityField {
    Model,
    Tokenizer,
    Runtime,
    Template,
}

impl IdentityField {
    fn of(self, identity: &RuntimeIdentity) -> &Option<String> {
        match self {
            IdentityField::Model => &identity.model,
            IdentityField::Tokenizer => &identity.tokenizer,
            IdentityField::Runtime => &identity.runtime,
            IdentityField::Template => &identity.template,
        }
    }
}

/// What an answer showed: its identity and whether its build's artifacts were verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub identity: RuntimeIdentity,
    pub artifacts_verified: bool,
}

/// Why a probe failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeFailure {
    ModelMismatch,
    BuildMismatch,
    TemplateMismatch,
}

/// The judgement of a probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    Unverified,
    Failed(ProbeFailure),
}

/// A chat runtime's judgement: model, runtime and template required.
pub fn judge_chat(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>) -> Readiness {
    judge_pins(observed, config, launch, &[IdentityField::Model, IdentityField::Runtime, IdentityField::Template])
}

/// A reranker's judgement: model and runtime required, the template only where the config or the launch pins one.
pub fn judge_reranker(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>) -> Readiness {
    if config.template.is_some() || launch.is_some_and(|launch| launch.template.is_some()) {
        return judge_chat(observed, config, launch);
    }
    judge_pins(observed, config, launch, &[IdentityField::Model, IdentityField::Runtime])
}

/// Whether `observed` serves as pinned by the config and this launch's pins (old `judge_pins`, in its order).
pub fn judge_pins(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>, required: &[IdentityField]) -> Readiness {
    let pins: Vec<&RuntimeIdentity> = std::iter::once(config).chain(launch).collect();
    let seen = &observed.identity;
    let checks = [
        (IdentityField::Model, ProbeFailure::ModelMismatch),
        (IdentityField::Tokenizer, ProbeFailure::ModelMismatch),
        (IdentityField::Runtime, ProbeFailure::BuildMismatch),
        (IdentityField::Template, ProbeFailure::TemplateMismatch),
    ];
    for (field, failure) in checks {
        let contradicted = pins.iter().filter_map(|pin| field.of(pin).as_ref()).any(|want| field.of(seen).as_ref().is_some_and(|got| got != want));
        if contradicted {
            return Readiness::Failed(failure);
        }
    }
    let draft_pins: Vec<&String> = pins.iter().filter_map(|pin| pin.draft_weights_digest.as_ref()).collect();
    if draft_pins.iter().any(|want| seen.draft_weights_digest.as_ref().is_some_and(|got| got != *want)) {
        return Readiness::Failed(ProbeFailure::ModelMismatch);
    }
    let pinned = |field: IdentityField| pins.iter().any(|pin| field.of(pin).is_some());
    let complete = required.iter().all(|&field| pinned(field) && field.of(seen).is_some())
        && (draft_pins.is_empty() || seen.draft_weights_digest.is_some())
        && (!pinned(IdentityField::Tokenizer) || seen.tokenizer.is_some())
        && seen.backend_epoch.is_some()
        && observed.artifacts_verified;
    if complete { Readiness::Ready } else { Readiness::Unverified }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn digest(nibble: char) -> Option<String> {
        Some(nibble.to_string().repeat(64))
    }

    /// An answer naming model `a`, runtime `b` and `template`, with an epoch and verified artifacts.
    fn answered(template: Option<String>) -> Observed {
        Observed { identity: RuntimeIdentity { model: digest('a'), runtime: digest('b'), template, backend_epoch: Some("e".repeat(32)), ..Default::default() }, artifacts_verified: true }
    }

    fn pinned(template: Option<String>) -> RuntimeIdentity {
        RuntimeIdentity { model: digest('a'), runtime: digest('b'), template, ..Default::default() }
    }

    #[test]
    fn the_qualification_asks_one_token_with_thinking_off() {
        let request = qualification_request("example-model");
        assert_eq!(request["max_tokens"], 1);
        assert_eq!(request["temperature"], 0);
        assert_eq!(request["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(request["model"], "example-model");
        assert!(rerank_qualification_request().get("model").is_none(), "the reranker's input names no model");
    }

    #[test]
    fn a_socket_reranker_without_a_chat_template_qualifies_on_its_model_and_runtime() {
        assert_eq!(judge_reranker(&answered(None), &pinned(None), None), Readiness::Ready);
        assert_eq!(judge_chat(&answered(None), &pinned(None), None), Readiness::Unverified, "a chat runtime needs its template");
    }

    #[test]
    fn a_pinned_template_still_binds_a_socket_reranker() {
        assert_eq!(judge_reranker(&answered(digest('c')), &pinned(digest('c')), None), Readiness::Ready);
        assert_eq!(judge_reranker(&answered(digest('d')), &pinned(digest('c')), None), Readiness::Failed(ProbeFailure::TemplateMismatch));
        assert_eq!(judge_reranker(&answered(None), &pinned(None), Some(&pinned(digest('c')))), Readiness::Unverified);
    }

    #[test]
    fn a_socket_reranker_answering_another_model_fails() {
        let mut other = answered(None);
        other.identity.model = digest('f');
        assert_eq!(judge_reranker(&other, &pinned(None), None), Readiness::Failed(ProbeFailure::ModelMismatch));
    }

    #[test]
    fn a_launch_naming_its_draft_is_ready_only_when_the_answer_names_it() {
        let launch = RuntimeIdentity { draft_weights_digest: digest('9'), ..Default::default() };
        let mut answer = answered(digest('c'));
        assert_eq!(judge_chat(&answer, &pinned(digest('c')), Some(&launch)), Readiness::Unverified);
        answer.identity.draft_weights_digest = digest('8');
        assert_eq!(judge_chat(&answer, &pinned(digest('c')), Some(&launch)), Readiness::Failed(ProbeFailure::ModelMismatch));
        answer.identity.draft_weights_digest = digest('9');
        assert_eq!(judge_chat(&answer, &pinned(digest('c')), Some(&launch)), Readiness::Ready);
    }

    proptest! {
        /// A contradiction of any pinned field fails, whatever else holds; no epoch or unverified artifacts never
        /// read as ready.
        #[test]
        fn a_contradiction_fails_and_ready_needs_epoch_and_verified_artifacts(field in 0usize..4, epoch: bool, verified: bool) {
            let mut answer = answered(digest('c'));
            answer.identity.tokenizer = digest('t');
            let mut pins = pinned(digest('c'));
            pins.tokenizer = digest('t');
            let fields = [IdentityField::Model, IdentityField::Tokenizer, IdentityField::Runtime, IdentityField::Template];
            let mut contradicted = answer.clone();
            match fields[field] {
                IdentityField::Model => contradicted.identity.model = digest('0'),
                IdentityField::Tokenizer => contradicted.identity.tokenizer = digest('0'),
                IdentityField::Runtime => contradicted.identity.runtime = digest('0'),
                IdentityField::Template => contradicted.identity.template = digest('0'),
            }
            prop_assert!(matches!(judge_chat(&contradicted, &pins, None), Readiness::Failed(_)));
            if !epoch { answer.identity.backend_epoch = None; }
            answer.artifacts_verified = verified;
            prop_assert_eq!(judge_chat(&answer, &pins, None) == Readiness::Ready, epoch && verified);
        }
    }
}

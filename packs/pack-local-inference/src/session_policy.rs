// PORTED FROM crates/oneiron-server/src/models/worker_host/session/policy.rs @ fc850abbb26
//! The rules of sessions that keep a model's state between turns, one function each: which workers get sessions,
//! what keys a session besides the tokens, where the canonical cut falls, when a suffix commit runs, and why a session
//! is dropped.
//!
//! Not kept here: the two digests (the conditioning and a message's stamp) are made by the spine with the core's
//! fingerprint from the plain values these functions give ([`conditioning_bytes`], [`wire_message_parts`]); the op
//! ids (the act's own ids).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as JsonValue;

/// Ceiling on the messages and segments of one call (the caller chooses them).
pub const MESSAGES_AT_MOST: usize = 1 << 16;

/// A session op of the native channel (codec v1.1 and later).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SessionOp {
    Create,
    Fork,
    Generate,
    Append,
    SuffixCommit,
    Checkpoint,
    Drop,
    Restore,
    Export,
    Import,
}

/// Every op a turn and its commit send: a worker that does not serve them all gets no session. `Restore` is sent
/// only where served.
pub const REQUIRED_OPS: [SessionOp; 7] = [
    SessionOp::Create,
    SessionOp::Fork,
    SessionOp::Generate,
    SessionOp::Append,
    SessionOp::SuffixCommit,
    SessionOp::Checkpoint,
    SessionOp::Drop,
];

/// Whether a worker that serves `served` gets sessions.
pub fn serves_sessions(served: &BTreeSet<SessionOp>) -> bool {
    REQUIRED_OPS.iter().all(|op| served.contains(op))
}

/// Call fields that steer sampling or the reply's length alone, never the prompt's tokens or what a prefix computes.
/// Every other field (template arguments, reasoning switches, the response format, anything unknown) is conditioning,
/// and keys the session.
pub const SAMPLING_FIELDS: [&str; 18] = [
    "temperature",
    "top_p",
    "top_k",
    "min_p",
    "typical_p",
    "seed",
    "max_tokens",
    "max_completion_tokens",
    "n",
    "stop",
    "presence_penalty",
    "frequency_penalty",
    "repetition_penalty",
    "logit_bias",
    "logprobs",
    "top_logprobs",
    "user",
    "metadata",
];

/// The bytes of the call's non-token conditioning: its fields less [`SAMPLING_FIELDS`], in name order, and its tool
/// definitions, so token equality alone never claims a match. The spine fingerprints them under the domain
/// `oneiron.llm.session.conditioning.v1`.
pub fn conditioning_bytes(params: &JsonValue, tools: Option<&JsonValue>) -> Vec<u8> {
    let kept: BTreeMap<&str, &JsonValue> = params
        .as_object()
        .map(|fields| {
            fields
                .iter()
                .filter(|(key, _)| !SAMPLING_FIELDS.contains(&key.as_str()))
                .map(|(key, value)| (key.as_str(), value))
                .collect()
        })
        .unwrap_or_default();
    serde_json::to_vec(&(kept, tools)).unwrap_or_default()
}

/// One wire message as a manifest binds it: its role, whether it is plain, and its text. A part that is not text (or
/// reasoning, tool framing or a tool result) makes it not plain. The spine stamps these with the message digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireMessageParts {
    pub role: String,
    pub plain: bool,
    pub text: String,
}

pub fn wire_message_parts(message: &JsonValue) -> WireMessageParts {
    let role = message.get("role").and_then(JsonValue::as_str).unwrap_or("");
    let framed = ["tool_calls", "reasoning_content", "tool_call_id"].iter().any(|key| message.get(key).is_some());
    let mut plain = role != "tool" && !framed;
    let mut text = String::new();
    match message.get("content") {
        Some(JsonValue::String(content)) => text.push_str(content),
        Some(JsonValue::Array(parts)) => {
            for part in parts {
                match (part.get("type").and_then(JsonValue::as_str), part.get("text")) {
                    (Some("text"), Some(JsonValue::String(piece))) => text.push_str(piece),
                    _ => plain = false,
                }
            }
        }
        _ => plain = false,
    }
    WireMessageParts { role: role.to_owned(), plain, text }
}

/// The parts of `conversation`'s wire messages, in order: the path a successor published from it holds (FIX 10632).
/// `None` over [`MESSAGES_AT_MOST`].
pub fn conversation_parts(conversation: &JsonValue) -> Option<Vec<WireMessageParts>> {
    let messages = conversation.get("messages").and_then(JsonValue::as_array).map(Vec::as_slice).unwrap_or_default();
    (messages.len() <= MESSAGES_AT_MOST).then(|| messages.iter().map(wire_message_parts).collect())
}

/// A segment's class: canonical (part of the conversation's path) or ephemeral (the board, the newest user message,
/// a continuation suffix).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentClass {
    Canonical,
    Ephemeral,
}

/// One segment of a call's manifest: the message it is in, its class, and whether it is the newest user message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub message: usize,
    pub class: SegmentClass,
    pub newest_user: bool,
}

/// Where the canonical path ends: the manifest's canonical prefix, when it holds at least one message and everything
/// after it is ephemeral. A canonical message past the cut (a log line of unknown provenance) gets the call no
/// session.
pub fn canonical_cut(canonical_prefix: usize, message_count: usize, segments: &[Segment]) -> Option<usize> {
    let tail_ephemeral = segments
        .iter()
        .filter(|segment| segment.message >= canonical_prefix)
        .all(|segment| segment.class == SegmentClass::Ephemeral);
    (canonical_prefix > 0 && canonical_prefix < message_count && tail_ephemeral).then_some(canonical_prefix)
}

/// The newest user message's index, which joins the canonical path once the reply is committed.
pub fn newest_user(segments: &[Segment]) -> Option<usize> {
    segments.iter().find(|segment| segment.newest_user).map(|segment| segment.message)
}

/// Why a session was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionInvalidation {
    /// The read scope or the vault changed: what was shown is not the same.
    DisclosureOrScope,
    /// A fold moved the frontier.
    FoldBeforeFrontier,
    /// The model or its conditioning changed.
    Identity,
    /// The worker no longer holds the state.
    ResidencyLost,
    /// Another path of the conversation was selected.
    PathChanged,
    /// The prefix's tokens changed.
    PrefixTokens,
    /// Another publish moved the session.
    StaleHead,
    /// The worker no longer holds it as the host does.
    Evicted,
}

/// What anchors a session's key: who reads, which vault, which fold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionAnchor<Scope, Vault> {
    pub read_scope: Scope,
    pub vault: Vault,
    pub fold_epoch: u64,
}

/// Why a session of `old`'s key no longer serves a turn keyed `new` in the same conversation: the read, the fold, or
/// the model and its conditioning.
pub fn replaced<S: Eq, V: Eq>(old: &SessionAnchor<S, V>, new: &SessionAnchor<S, V>) -> SessionInvalidation {
    if old.read_scope != new.read_scope || old.vault != new.vault {
        SessionInvalidation::DisclosureOrScope
    } else if old.fold_epoch != new.fold_epoch {
        SessionInvalidation::FoldBeforeFrontier
    } else {
        SessionInvalidation::Identity
    }
}

/// A published checkpoint: the tokens of its frontier and the head of the path it was published on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublishedCheckpoint<Head> {
    pub frontier_tokens: u64,
    pub head: Option<Head>,
}

/// Whether a fork showed the published checkpoint stale: the worker lost it, or the turn's canonical path keeps less
/// than its frontier (another path selected, or the prefix's tokens changed). The turn still runs on its branch; the
/// session goes.
pub fn stale_after_fork<H: Eq>(
    published: Option<&PublishedCheckpoint<H>>,
    head: Option<&H>,
    forked_resident: bool,
    forked_canonical_lcp_tokens: u64,
) -> Option<SessionInvalidation> {
    let published = published?;
    if !forked_resident {
        Some(SessionInvalidation::ResidencyLost)
    } else if forked_canonical_lcp_tokens >= published.frontier_tokens {
        None
    } else if published.head.as_ref() != head {
        Some(SessionInvalidation::PathChanged)
    } else {
        Some(SessionInvalidation::PrefixTokens)
    }
}

/// Why a refused session op drops its session.
pub fn invalidation_of_refusal(code: &str) -> SessionInvalidation {
    match code {
        "stale_generation" => SessionInvalidation::StaleHead,
        "binding_mismatch" => SessionInvalidation::DisclosureOrScope,
        "lost_residency" => SessionInvalidation::ResidencyLost,
        _ => SessionInvalidation::Evicted,
    }
}

/// What a staged successor calls for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuffixPlan {
    /// Compute its new suffix and publish it.
    Compute,
    /// It adds no token to what is published.
    Nothing,
    /// It does not extend what is published: the session goes.
    Drop(SessionInvalidation),
}

/// The suffix commit runs only when the staged path keeps the whole published checkpoint and adds to it.
pub fn suffix_plan(base_frontier_tokens: Option<u64>, lcp_tokens: u64, staged_tokens: u64) -> SuffixPlan {
    let kept = base_frontier_tokens.unwrap_or(0);
    if lcp_tokens < kept {
        SuffixPlan::Drop(SessionInvalidation::PrefixTokens)
    } else if staged_tokens <= lcp_tokens {
        SuffixPlan::Nothing
    } else {
        SuffixPlan::Compute
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_worker_missing_one_required_op_gets_no_session() {
        let mut served: BTreeSet<SessionOp> = REQUIRED_OPS.into_iter().collect();
        assert!(serves_sessions(&served));
        served.remove(&SessionOp::SuffixCommit);
        assert!(!serves_sessions(&served));
    }

    #[test]
    fn sampling_fields_do_not_key_a_session_and_everything_else_does() {
        let base = conditioning_bytes(&json!({"temperature": 0.1, "chat_template_kwargs": {"x": 1}}), None);
        let resampled = conditioning_bytes(&json!({"temperature": 0.9, "chat_template_kwargs": {"x": 1}}), None);
        let reconditioned = conditioning_bytes(&json!({"temperature": 0.1, "chat_template_kwargs": {"x": 2}}), None);
        assert_eq!(base, resampled);
        assert_ne!(base, reconditioned);
        assert_ne!(base, conditioning_bytes(&json!({"chat_template_kwargs": {"x": 1}}), Some(&json!([{"name": "t"}]))));
    }

    #[test]
    fn fix_10632_a_message_with_framing_or_a_non_text_part_is_not_plain() {
        let text = wire_message_parts(&json!({"role": "user", "content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]}));
        assert_eq!(text, WireMessageParts { role: "user".into(), plain: true, text: "ab".into() });
        assert!(!wire_message_parts(&json!({"role": "user", "content": [{"type": "image_url"}]})).plain);
        assert!(!wire_message_parts(&json!({"role": "tool", "content": "x"})).plain);
        assert!(!wire_message_parts(&json!({"role": "assistant", "content": "x", "tool_calls": []})).plain);
        let parts = conversation_parts(&json!({"messages": [{"role": "user", "content": "x"}]})).unwrap();
        assert_eq!(parts.len(), 1);
    }

    #[test]
    fn the_cut_needs_a_canonical_prefix_and_an_ephemeral_tail() {
        let seg = |message, class, newest_user| Segment { message, class, newest_user };
        let segments = [
            seg(0, SegmentClass::Canonical, false),
            seg(1, SegmentClass::Canonical, false),
            seg(2, SegmentClass::Ephemeral, true),
        ];
        assert_eq!(canonical_cut(2, 3, &segments), Some(2));
        assert_eq!(newest_user(&segments), Some(2));
        assert_eq!(canonical_cut(0, 3, &segments), None);
        assert_eq!(canonical_cut(3, 3, &segments), None);
        let log_line = [seg(0, SegmentClass::Canonical, false), seg(2, SegmentClass::Canonical, false)];
        assert_eq!(canonical_cut(1, 3, &log_line), None);
    }

    #[test]
    fn a_replaced_key_names_scope_then_fold_then_identity() {
        let anchor = |scope: u8, vault: u8, fold_epoch| SessionAnchor { read_scope: scope, vault, fold_epoch };
        assert_eq!(replaced(&anchor(1, 1, 1), &anchor(2, 1, 2)), SessionInvalidation::DisclosureOrScope);
        assert_eq!(replaced(&anchor(1, 1, 1), &anchor(1, 2, 1)), SessionInvalidation::DisclosureOrScope);
        assert_eq!(replaced(&anchor(1, 1, 1), &anchor(1, 1, 2)), SessionInvalidation::FoldBeforeFrontier);
        assert_eq!(replaced(&anchor(1, 1, 1), &anchor(1, 1, 1)), SessionInvalidation::Identity);
    }

    #[test]
    fn a_fork_that_keeps_less_than_the_frontier_drops_the_session() {
        let published = PublishedCheckpoint { frontier_tokens: 100, head: Some(7_u32) };
        assert_eq!(stale_after_fork(None, Some(&7), true, 0), None);
        assert_eq!(stale_after_fork(Some(&published), Some(&7), false, 200), Some(SessionInvalidation::ResidencyLost));
        assert_eq!(stale_after_fork(Some(&published), Some(&7), true, 100), None);
        assert_eq!(stale_after_fork(Some(&published), Some(&8), true, 99), Some(SessionInvalidation::PathChanged));
        assert_eq!(stale_after_fork(Some(&published), Some(&7), true, 99), Some(SessionInvalidation::PrefixTokens));
    }

    #[test]
    fn a_suffix_commit_runs_only_when_it_keeps_and_extends_the_checkpoint() {
        assert_eq!(suffix_plan(Some(100), 99, 200), SuffixPlan::Drop(SessionInvalidation::PrefixTokens));
        assert_eq!(suffix_plan(Some(100), 150, 150), SuffixPlan::Nothing);
        assert_eq!(suffix_plan(None, 0, 1), SuffixPlan::Compute);
        assert_eq!(invalidation_of_refusal("stale_generation"), SessionInvalidation::StaleHead);
        assert_eq!(invalidation_of_refusal("binding_mismatch"), SessionInvalidation::DisclosureOrScope);
        assert_eq!(invalidation_of_refusal("lost_residency"), SessionInvalidation::ResidencyLost);
        assert_eq!(invalidation_of_refusal("anything"), SessionInvalidation::Evicted);
    }
}

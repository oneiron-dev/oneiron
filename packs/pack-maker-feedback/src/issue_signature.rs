// PORTED FROM crates/oneiron/src/edit_distance/publisher/signature.rs @ fc850abbb26 (lines 1-120), with
// crates/oneiron/src/edit_distance/publisher/vocab.rs (lines 1-42), the closed categories of
// crates/oneiron-verb-wire/src/edit_distance/publisher/vocab.rs (lines 11-70), the wire form of
// crates/oneiron/src/feedback/report/delivery/wire.rs (lines 22-35, 120-185), the stack id codec and exact version
// of crates/oneiron/src/feedback/report/delivery/metadata.rs (lines 143-200) and the schema test of
// crates/oneiron/src/feedback/inbox.rs (lines 26-36), and the packet's facts of
// crates/oneiron/src/feedback/report/delivery/packet_signature.rs (lines 1-110)
//! Rung 3: the signature of an issue. It has one constructor whose arguments are a closed category, an id, a
//! version, a model id the vault knows, closed counts and a hash, so free text has nowhere to sit. Its wire body
//! is canonical JSON; a body is read back only when it is a signature byte for byte (FIX 739).

use std::collections::BTreeMap;

use core_pack_api::base::hex;
use serde::{Deserialize, Serialize};

/// The schema token of the wire body.
pub const SIGNATURE_SCHEMA: &str = "oneiron.issue_signature.v1";
/// The length of a content hash: lower-case hex of 32 bytes.
pub const CONTENT_HASH_LEN: usize = 64;
/// Ceiling on a received body's bytes; a canonical signature is a few hundred.
pub const MAX_SIGNATURE_BYTES: usize = 8 * 1024;
/// Ceiling on a model id's bytes in a stack id.
pub const MAX_MODEL_ID_BYTES: usize = 512;

/// The closed defect categories; the attribution judge's verdict is the category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueCategory {
    /// The shipped artifact's own content was wrong.
    SkillDefect,
    /// The executor fumbled an artifact that was correct.
    ExecutionLapse,
    /// The artifact was missing content the attempt needed.
    Discovery,
    /// An outside fact moved under an artifact that was right when made.
    Environment,
    /// The decider's taste moved; the artifact was not wrong.
    PreferenceShift,
    /// The judge could not attribute it.
    Unclear,
}

impl IssueCategory {
    pub const ALL: [Self; 6] =
        [Self::SkillDefect, Self::ExecutionLapse, Self::Discovery, Self::Environment, Self::PreferenceShift, Self::Unclear];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SkillDefect => "skill_defect",
            Self::ExecutionLapse => "execution_lapse",
            Self::Discovery => "discovery",
            Self::Environment => "environment",
            Self::PreferenceShift => "preference_shift",
            Self::Unclear => "unclear",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|arm| arm.as_str() == value)
    }
}

/// The closed count names. "Approved untouched" has no arm on purpose: it is judged minus amended minus rejected,
/// and a redundant count is a second place for the two to disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CountKey {
    Judged,
    Amended,
    Rejected,
}

impl CountKey {
    pub const ALL: [Self; 3] = [Self::Judged, Self::Amended, Self::Rejected];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Judged => "judged",
            Self::Amended => "amended",
            Self::Rejected => "rejected",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|arm| arm.as_str() == value)
    }
}

/// Why the constructor refused, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureRefused {
    /// The model id is no stack the vault knows: an unknown model id is how free text would get out.
    UnknownModelStack,
    /// The content hash is not exactly 64 lower-case hex characters.
    MalformedContentHash,
    /// A count key was offered twice: the one shape left for smuggling a second value under one name.
    DuplicateCountKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueSignature {
    category: IssueCategory,
    artifact: [u8; 16],
    version: u32,
    model_id: String,
    counts: BTreeMap<CountKey, u32>,
    content_hash: String,
}

impl IssueSignature {
    /// The one constructor. `is_known_model` answers whether `model_id` is a stack the vault serves (the spine
    /// asks model routing; for a received body, also [`host_stack_model`]).
    pub fn new(
        category: IssueCategory,
        artifact: [u8; 16],
        version: u32,
        model_id: &str,
        is_known_model: impl FnOnce(&str) -> bool,
        counts: &[(CountKey, u32)],
        content_hash: &str,
    ) -> Result<Self, SignatureRefused> {
        if model_id.len() > MAX_MODEL_ID_BYTES || !is_known_model(model_id) {
            return Err(SignatureRefused::UnknownModelStack);
        }
        if !hex::is_lower_hex(content_hash, Some(CONTENT_HASH_LEN)) {
            return Err(SignatureRefused::MalformedContentHash);
        }
        let mut tallies = BTreeMap::new();
        for (key, value) in counts {
            if tallies.insert(*key, *value).is_some() {
                return Err(SignatureRefused::DuplicateCountKey);
            }
        }
        Ok(Self { category, artifact, version, model_id: model_id.to_owned(), counts: tallies, content_hash: content_hash.to_owned() })
    }

    #[must_use]
    pub const fn category(&self) -> IssueCategory {
        self.category
    }
    #[must_use]
    pub const fn artifact(&self) -> [u8; 16] {
        self.artifact
    }
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }
    #[must_use]
    pub fn model_id(&self) -> &str {
        &self.model_id
    }
    #[must_use]
    pub fn content_hash(&self) -> &str {
        &self.content_hash
    }
    #[must_use]
    pub fn count(&self, key: CountKey) -> Option<u32> {
        self.counts.get(&key).copied()
    }
}

/// The wire form: the signature's fields and the schema token, nothing else; fields in name order, so the
/// compact encoding is the canonical one.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireSignature {
    artifact: String,
    category: String,
    content_hash: String,
    counts: BTreeMap<String, u32>,
    model_id: String,
    schema: String,
    version: u32,
}

/// The canonical wire body of a signature.
#[must_use]
pub fn wire_body(signature: &IssueSignature) -> String {
    let wire = WireSignature {
        artifact: hex::encode(&signature.artifact),
        category: signature.category.as_str().to_owned(),
        content_hash: signature.content_hash.clone(),
        counts: signature.counts.iter().map(|(key, value)| (key.as_str().to_owned(), *value)).collect(),
        model_id: signature.model_id.clone(),
        schema: SIGNATURE_SCHEMA.to_owned(),
        version: signature.version,
    };
    // Every field is a closed token, hex, a number or a known model id: the encoding cannot fail.
    serde_json::to_string(&wire).unwrap_or_default()
}

/// The signature a body is, checked again through the constructor; `None` unless it is one byte for byte.
pub fn read_wire_signature(body: &str, is_known_model: impl FnOnce(&str) -> bool) -> Option<IssueSignature> {
    if body.len() > MAX_SIGNATURE_BYTES {
        return None;
    }
    let wire = serde_json::from_str::<WireSignature>(body).ok()?;
    if wire.schema != SIGNATURE_SCHEMA {
        return None;
    }
    let counts = wire
        .counts
        .iter()
        .map(|(key, value)| Some((CountKey::parse(key)?, *value)))
        .collect::<Option<Vec<_>>>()?;
    let signature = IssueSignature::new(
        IssueCategory::parse(&wire.category)?,
        hex::decode::<16>(&wire.artifact)?,
        wire.version,
        &wire.model_id,
        is_known_model,
        &counts,
        &wire.content_hash,
    )
    .ok()?;
    (wire_body(&signature) == body).then_some(signature)
}

/// Whether `body` declares itself a signature: a JSON object whose `schema` is [`SIGNATURE_SCHEMA`]. Such a body
/// lands only as a signature, once [`read_wire_signature`] reads it.
#[must_use]
pub fn declares_issue_signature(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Schema<'a> {
        #[serde(borrow)]
        schema: Option<std::borrow::Cow<'a, str>>,
    }
    body.len() <= MAX_SIGNATURE_BYTES
        && serde_json::from_slice::<Schema<'_>>(body).is_ok_and(|s| s.schema.as_deref() == Some(SIGNATURE_SCHEMA))
}

/// The version text as a `u32`, only when it is exactly that number (no sign, no leading zero, no space).
#[must_use]
pub fn exact_u32(text: &str) -> Option<u32> {
    let value: u32 = text.parse().ok()?;
    (value.to_string() == text).then_some(value)
}

/// A model id as the id of its one-model stack, spelled in a stack id's alphabet (`_` as `__`, `/` as `_.`, `@` as
/// `_-`), so it reads back to exactly that model and to nothing else.
#[must_use]
pub fn host_stack_id(model_id: &str) -> String {
    let mut id = String::with_capacity(model_id.len() + 4);
    for character in model_id.chars() {
        match character {
            '_' => id.push_str("__"),
            '/' => id.push_str("_."),
            '@' => id.push_str("_-"),
            other => id.push(other),
        }
    }
    id
}

/// The model id a stack id spells in [`host_stack_id`]'s form; `None` for any other id. The spine checks the
/// model id is well formed (model routing's rule).
#[must_use]
pub fn host_stack_model(stack: &str) -> Option<String> {
    if stack.len() > MAX_MODEL_ID_BYTES * 2 {
        return None;
    }
    let mut model = String::with_capacity(stack.len());
    let mut characters = stack.chars();
    while let Some(character) = characters.next() {
        if character != '_' {
            model.push(character);
            continue;
        }
        model.push(match characters.next()? {
            '_' => '_',
            '.' => '/',
            '-' => '@',
            _ => return None,
        });
    }
    (host_stack_id(&model) == stack).then_some(model)
}

/// A packet's signature facts: the version, the executor, the counts.
pub type PacketSignatureFacts<'a> = (u32, &'a str, [(CountKey, u32); 3]);

/// What a triage packet's subject is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketSubjectKind {
    Skill,
    Actor,
}

/// One receipt of a triage packet, as the spine read it from correction-record's packet.
#[derive(Debug, Clone, Copy)]
pub struct PacketReceipt<'a> {
    /// The skill's version the run pinned by its attempt; `None` when the version is the live record's or absent
    /// (never presented as the failing run's).
    pub skill_version_by_attempt: Option<&'a str>,
    pub executor: Option<&'a str>,
    pub rejected: bool,
}

/// The facts of a signature a packet earns (FIX 11634), from the packet alone: the version is the failing runs'
/// own (a skill's version pinned by the newest attempt, or the newest agent definition of the subject), and only
/// when it is exactly a `u32`; the executor is the newest receipt's; the counts span the packet's receipts. `None`:
/// a fact does not resolve exactly, so no signature (never a guess). Receipts and definitions are oldest first.
#[must_use]
pub fn packet_signature_facts<'a>(
    kind: PacketSubjectKind,
    subject: &str,
    receipts: &[PacketReceipt<'a>],
    definitions: &[(&str, &'a str)],
) -> Option<PacketSignatureFacts<'a>> {
    let version = match kind {
        PacketSubjectKind::Skill => receipts.iter().rev().find_map(|receipt| receipt.skill_version_by_attempt),
        PacketSubjectKind::Actor => {
            definitions.iter().rev().find(|(definition, _)| *definition == subject).map(|(_, version)| *version)
        }
    };
    let version = version.and_then(exact_u32)?;
    let executor = receipts.iter().rev().find_map(|receipt| receipt.executor)?;
    let judged = u32::try_from(receipts.len()).unwrap_or(u32::MAX);
    let rejected = u32::try_from(receipts.iter().filter(|receipt| receipt.rejected).count()).unwrap_or(u32::MAX);
    // As the old packet's signature counted: every receipt not rejected is counted as amended.
    let counts = [(CountKey::Judged, judged), (CountKey::Amended, judged.saturating_sub(rejected)), (CountKey::Rejected, rejected)];
    Some((version, executor, counts))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn known(id: &str) -> bool {
        id == "stack-a"
    }

    fn signature() -> IssueSignature {
        IssueSignature::new(
            IssueCategory::SkillDefect,
            [7; 16],
            3,
            "stack-a",
            known,
            &[(CountKey::Judged, 4), (CountKey::Rejected, 1)],
            HASH,
        )
        .expect("well formed")
    }

    #[test]
    fn the_constructor_refuses_in_its_order() {
        let new = |model: &str, counts: &[(CountKey, u32)], hash: &str| {
            IssueSignature::new(IssueCategory::Unclear, [0; 16], 1, model, known, counts, hash)
        };
        let twice = [(CountKey::Judged, 1), (CountKey::Judged, 2)];
        assert_eq!(new("free text here", &twice, "x"), Err(SignatureRefused::UnknownModelStack));
        assert_eq!(new("stack-a", &twice, &HASH.to_uppercase()), Err(SignatureRefused::MalformedContentHash));
        assert_eq!(new("stack-a", &twice, &HASH[1..]), Err(SignatureRefused::MalformedContentHash));
        assert_eq!(new("stack-a", &twice, HASH), Err(SignatureRefused::DuplicateCountKey));
        assert!(new("stack-a", &[], HASH).is_ok());
    }

    #[test]
    fn the_wire_body_is_canonical_and_reads_back_only_byte_for_byte() {
        let body = wire_body(&signature());
        assert_eq!(
            body,
            format!(
                r#"{{"artifact":"{}","category":"skill_defect","content_hash":"{HASH}","counts":{{"judged":4,"rejected":1}},"model_id":"stack-a","schema":"oneiron.issue_signature.v1","version":3}}"#,
                "07".repeat(16)
            )
        );
        assert_eq!(read_wire_signature(&body, known), Some(signature()));
        let spaced = body.replace(",\"category\"", ", \"category\"");
        assert_eq!(read_wire_signature(&spaced, known), None, "not canonical");
        assert_eq!(read_wire_signature(&body, |_| false), None, "an unknown model");
        let extra = body.replacen('{', r#"{"note":"free words","#, 1);
        assert_eq!(read_wire_signature(&extra, known), None, "no field for free text");
        let free_count = body.replace("\"judged\"", "\"words here\"");
        assert_eq!(read_wire_signature(&free_count, known), None, "the count keys are closed");
        let upper = body.replace(&"07".repeat(16), &"0A".repeat(16));
        assert_eq!(read_wire_signature(&upper, known), None);
        assert_eq!(read_wire_signature(&" ".repeat(MAX_SIGNATURE_BYTES + 1), known), None);
    }

    #[test]
    fn a_body_declares_a_signature_by_its_schema_alone() {
        assert!(declares_issue_signature(br#"{"schema":"oneiron.issue_signature.v1","x":1}"#));
        assert!(!declares_issue_signature(br#"{"schema":"other"}"#));
        assert!(!declares_issue_signature(b"plain words"));
    }

    #[test]
    fn a_packet_resolves_its_facts_exactly_or_earns_no_signature() {
        let receipt = |version: Option<&'static str>, executor: Option<&'static str>, rejected: bool| PacketReceipt {
            skill_version_by_attempt: version,
            executor,
            rejected,
        };
        let receipts = [receipt(Some("3"), Some("model-a"), true), receipt(Some("4"), None, false)];
        let facts = packet_signature_facts(PacketSubjectKind::Skill, "s", &receipts, &[]).expect("resolves");
        assert_eq!(facts, (4, "model-a", [(CountKey::Judged, 2), (CountKey::Amended, 1), (CountKey::Rejected, 1)]));
        let unpinned = [receipt(None, Some("model-a"), false)];
        assert_eq!(packet_signature_facts(PacketSubjectKind::Skill, "s", &unpinned, &[]), None, "no live version");
        let not_exact = [receipt(Some("04"), Some("model-a"), false)];
        assert_eq!(packet_signature_facts(PacketSubjectKind::Skill, "s", &not_exact, &[]), None);
        let no_executor = [receipt(Some("4"), None, false)];
        assert_eq!(packet_signature_facts(PacketSubjectKind::Skill, "s", &no_executor, &[]), None);
        let definitions = [("agent-1", "1"), ("agent-2", "9"), ("agent-1", "2")];
        let actor = packet_signature_facts(PacketSubjectKind::Actor, "agent-1", &unpinned, &definitions);
        assert_eq!(actor.map(|(version, _, _)| version), Some(2), "the newest definition of the subject");
    }

    #[test]
    fn a_version_is_exactly_a_number() {
        assert_eq!(exact_u32("12"), Some(12));
        assert_eq!(exact_u32("012"), None);
        assert_eq!(exact_u32("+12"), None);
        assert_eq!(exact_u32(" 12"), None);
        assert_eq!(exact_u32("4294967296"), None);
    }

    #[test]
    fn a_host_stack_id_reads_back_to_exactly_its_model() {
        let model = "provider/model_name@rev-1";
        let id = host_stack_id(model);
        assert_eq!(id, "provider_.model__name_-rev-1");
        assert_eq!(host_stack_model(&id).as_deref(), Some(model));
        assert_eq!(host_stack_model("bad_x"), None);
        assert_eq!(host_stack_model("trailing_"), None);
        assert_eq!(host_stack_model("plain-model").as_deref(), Some("plain-model"));
    }
}

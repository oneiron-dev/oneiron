// PORTED FROM crates/oneiron/src/feedback/bundle.rs @ fc850abbb26 (lines 36-524), with the checks of
// crates/oneiron/src/feedback/error.rs (lines 145-206) and the constants and categories of
// crates/oneiron-records/src/feedback/bundle.rs and crates/oneiron-verb-wire/src/feedback/bundle.rs
//! The bundle: a whitelist of non-secret scalars and the person's own words, encoded as named MessagePack, and one
//! digest that binds the exact bytes. A send replays the previewed bytes; the filter is not run a second time, so
//! the digest of what was shown is the digest of what leaves. A bundle with no proposal is v1, with one v2; the
//! encoding's token travels beside the bytes, never inside them, and a reader names the one it expects.

use std::collections::BTreeSet;
use std::io::Cursor;

use core_pack_api::base::fingerprint::{Id, Purpose};
use serde::{Deserialize, Serialize};

pub const BUNDLE_ENCODING_V1: &str = "oneiron.feedback.bundle.v1";
pub const BUNDLE_ENCODING_V2: &str = "oneiron.feedback.bundle.v2";
/// Ceiling on a reference, a platform token or a diagnosis's id.
pub const REF_MAX_BYTES: usize = 256;
/// Ceiling on the engine's version text.
pub const ENGINE_VERSION_MAX_BYTES: usize = 64;
/// Ceiling on an embedding model's id.
pub const EMBEDDING_MODEL_MAX_BYTES: usize = 128;
/// Ceiling on a bundle's encoded bytes (outside bytes are read only under a ceiling).
pub const MAX_BUNDLE_BYTES: usize = 4 * 1024 * 1024;
/// Ceiling on a diagnosis's subject references and on its hops, each.
pub const MAX_DIAGNOSIS_ITEMS: usize = 4096;

const DIGEST_V1: Purpose = Purpose::new("feedback.bundle.v1");
const DIGEST_V2: Purpose = Purpose::new("feedback.bundle.v2");

/// What kind of feedback a bundle is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FeedbackCategory {
    /// Something is broken.
    Bug,
    /// Something works but hurts.
    Papercut,
    /// Something is unclear.
    Confusion,
    /// Something is missing.
    FeatureWish,
}

/// The encoding a bundle's bytes were made under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleEncoding {
    V1,
    V2,
}

impl BundleEncoding {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V1 => BUNDLE_ENCODING_V1,
            Self::V2 => BUNDLE_ENCODING_V2,
        }
    }

    /// The encoding of a token; any token this pack cannot read is refused before a byte is decoded.
    pub fn from_token(token: &str) -> Result<Self, BundleRefused> {
        match token {
            BUNDLE_ENCODING_V1 => Ok(Self::V1),
            BUNDLE_ENCODING_V2 => Ok(Self::V2),
            _ => Err(BundleRefused::UnknownEncoding),
        }
    }
}

/// Why a bundle was refused. Each names the rule, never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleRefused {
    UnknownEncoding,
    /// A field breaks its rule (blank, whitespace or a control character in a token, over its ceiling, a relation
    /// that is no edge's name, a model id that is a location).
    InvalidField(&'static str),
    /// The bytes are no bundle of the named encoding.
    Decode,
    /// Bytes follow the bundle.
    TrailingBytes,
    /// The bytes are over [`MAX_BUNDLE_BYTES`].
    TooLarge,
    /// A v1 reader met a proposal, or a v2 reader none.
    EncodingMismatch,
}

/// Build-target facts from compile-time constants: no host name, user name or device identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackPlatform {
    pub os: String,
    pub arch: String,
    pub family: String,
}

impl FeedbackPlatform {
    /// The platform this build was compiled for.
    #[must_use]
    pub fn of_this_build() -> Self {
        Self {
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            family: std::env::consts::FAMILY.to_owned(),
        }
    }

    fn validate(&self) -> Result<(), BundleRefused> {
        checked_token("platform.os", &self.os, REF_MAX_BYTES)?;
        checked_token("platform.arch", &self.arch, REF_MAX_BYTES)?;
        checked_token("platform.family", &self.family, REF_MAX_BYTES)
    }
}

/// The whitelisted configuration facts. Every field is named; nothing is copied by reflection, wildcard or
/// default, so a field added to a configuration later is absent here until someone adds it on purpose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackConfigSnapshot {
    pub dimensions: usize,
    pub fast_dims: Option<u16>,
    pub embedding_model: Option<String>,
    pub map_size_bytes: usize,
    pub max_readers: u32,
    pub hnsw: FeedbackHnswSnapshot,
    pub skip_text_index_manifest_check: bool,
    pub off_record_enabled: bool,
    pub off_record_overlay_budget_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackHnswSnapshot {
    pub m_max_0: usize,
    pub ef_construction: usize,
    pub ef_search: usize,
}

/// One hop of the healer's reasoning: a relation of the closed edge vocabulary between two references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackDagHop {
    pub from_ref: String,
    pub relation: String,
    pub to_ref: String,
}

/// What the self-healer concluded: references and an ordered reasoning path; no prose, since a healer's own
/// sentence could quote the rows it reasoned over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackHealerDiagnosis {
    pub diagnosis_ref: String,
    pub subject_refs: BTreeSet<String>,
    pub dag: Vec<FeedbackDagHop>,
}

/// A suggested fix beside the problem it answers; both shown to the person byte for byte before they leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackProposal {
    pub problem: String,
    pub fix: String,
}

/// The wire contract. Under v1 six keys, always present, in this order; an absent value is nil. A bundle with a
/// proposal is v2: the same six, then `proposal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackBundle {
    pub category: FeedbackCategory,
    pub engine_version: String,
    pub platform: FeedbackPlatform,
    pub config: Option<FeedbackConfigSnapshot>,
    pub healer_diagnosis: Option<FeedbackHealerDiagnosis>,
    /// What the person wrote, as they wrote it. The pack never fills it.
    pub user_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<FeedbackProposal>,
}

/// The six keys of v1, in their order.
pub const BUNDLE_KEYS: [&str; 6] = ["category", "engine_version", "platform", "config", "healer_diagnosis", "user_note"];

impl FeedbackBundle {
    #[must_use]
    pub const fn encoding(&self) -> BundleEncoding {
        if self.proposal.is_some() { BundleEncoding::V2 } else { BundleEncoding::V1 }
    }

    /// Bytes of the longest free text it carries (the note, a proposal's problem or fix): measured, never a bound.
    #[must_use]
    pub fn longest_text(&self) -> usize {
        let proposal = self.proposal.iter().flat_map(|p| [&p.problem, &p.fix]);
        self.user_note.iter().chain(proposal).map(String::len).max().unwrap_or_default()
    }

    /// Every rule of the contract. `is_edge_kind` answers whether a hop's relation is the name of an edge of
    /// Memory's closed vocabulary (the spine's read). Free text is checked for its shape, not its length.
    pub fn validate(&self, is_edge_kind: &dyn Fn(&str) -> bool) -> Result<(), BundleRefused> {
        checked_token("engine_version", &self.engine_version, ENGINE_VERSION_MAX_BYTES)?;
        self.platform.validate()?;
        if let Some(model) = self.config.as_ref().and_then(|c| c.embedding_model.as_deref()) {
            checked_embedding_model(model)?;
        }
        if let Some(diagnosis) = &self.healer_diagnosis {
            checked_token("healer.diagnosis_ref", &diagnosis.diagnosis_ref, REF_MAX_BYTES)?;
            if diagnosis.subject_refs.len() > MAX_DIAGNOSIS_ITEMS || diagnosis.dag.len() > MAX_DIAGNOSIS_ITEMS {
                return Err(BundleRefused::InvalidField("healer.items"));
            }
            for subject in &diagnosis.subject_refs {
                checked_token("healer.subject_ref", subject, REF_MAX_BYTES)?;
            }
            for hop in &diagnosis.dag {
                checked_token("hop.from_ref", &hop.from_ref, REF_MAX_BYTES)?;
                if !is_edge_kind(&hop.relation) {
                    return Err(BundleRefused::InvalidField("hop.relation"));
                }
                checked_token("hop.to_ref", &hop.to_ref, REF_MAX_BYTES)?;
            }
        }
        if let Some(note) = self.user_note.as_deref() {
            checked_note("user_note", note)?;
        }
        if let Some(proposal) = &self.proposal {
            checked_note("proposal.problem", &proposal.problem)?;
            checked_note("proposal.fix", &proposal.fix)?;
        }
        Ok(())
    }
}

/// A checked bundle as named MessagePack, under the encoding [`FeedbackBundle::encoding`] names. Named, so no
/// reader leans on the order of the keys.
pub fn encode_bundle(bundle: &FeedbackBundle, is_edge_kind: &dyn Fn(&str) -> bool) -> Result<Vec<u8>, BundleRefused> {
    bundle.validate(is_edge_kind)?;
    let bytes = rmp_serde::to_vec_named(bundle).map_err(|_| BundleRefused::Decode)?;
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(BundleRefused::TooLarge);
    }
    Ok(bytes)
}

/// The bundle of bytes made under `encoding`: unknown or repeated fields, a trailing byte, a v1 with a proposal and
/// a v2 without one are refused.
pub fn decode_bundle(
    encoding: BundleEncoding,
    bytes: &[u8],
    is_edge_kind: &dyn Fn(&str) -> bool,
) -> Result<FeedbackBundle, BundleRefused> {
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(BundleRefused::TooLarge);
    }
    let mut reader = rmp_serde::Deserializer::new(Cursor::new(bytes));
    let bundle = FeedbackBundle::deserialize(&mut reader).map_err(|_| BundleRefused::Decode)?;
    if reader.position() != bytes.len() as u64 {
        return Err(BundleRefused::TrailingBytes);
    }
    bundle.validate(is_edge_kind)?;
    if bundle.encoding() != encoding {
        return Err(BundleRefused::EncodingMismatch);
    }
    Ok(bundle)
}

/// The digest that binds the exact bytes a maker receives, under the encoding's own purpose, so the same bytes
/// named by two tokens never share a digest. The core's fingerprint frames the length.
#[must_use]
pub fn bundle_digest(encoding: BundleEncoding, bytes: &[u8]) -> String {
    let purpose = match encoding {
        BundleEncoding::V1 => DIGEST_V1,
        BundleEncoding::V2 => DIGEST_V2,
    };
    Id::of(purpose, &[bytes]).to_hex()
}

/// A token: not blank, no whitespace anywhere, no control character, at most `max_bytes`.
fn checked_token(field: &'static str, value: &str, max_bytes: usize) -> Result<(), BundleRefused> {
    let fine = !value.is_empty()
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && value.len() <= max_bytes;
    if fine { Ok(()) } else { Err(BundleRefused::InvalidField(field)) }
}

/// Free text a person wrote, of any length: not blank; newlines allowed, no other control character.
fn checked_note(field: &'static str, value: &str) -> Result<(), BundleRefused> {
    if value.trim().is_empty() || value.chars().any(|c| c.is_control() && c != '\n') {
        return Err(BundleRefused::InvalidField(field));
    }
    Ok(())
}

/// A model id is a token and not a location: one that carries `://` is a leak, not a version.
fn checked_embedding_model(model: &str) -> Result<(), BundleRefused> {
    checked_token("config.embedding_model", model, EMBEDDING_MODEL_MAX_BYTES)?;
    if model.contains("://") {
        return Err(BundleRefused::InvalidField("config.embedding_model"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(name: &str) -> bool {
        matches!(name, "derived_from" | "supports")
    }

    fn bundle() -> FeedbackBundle {
        FeedbackBundle {
            category: FeedbackCategory::Bug,
            engine_version: "1.2.3".to_owned(),
            platform: FeedbackPlatform { os: "linux".to_owned(), arch: "x86_64".to_owned(), family: "unix".to_owned() },
            config: None,
            healer_diagnosis: Some(FeedbackHealerDiagnosis {
                diagnosis_ref: "diag-1".to_owned(),
                subject_refs: BTreeSet::from(["row-1".to_owned()]),
                dag: vec![FeedbackDagHop {
                    from_ref: "row-1".to_owned(),
                    relation: "derived_from".to_owned(),
                    to_ref: "row-2".to_owned(),
                }],
            }),
            user_note: Some("it broke\nwhen I clicked".to_owned()),
            proposal: None,
        }
    }

    #[test]
    fn a_bundle_round_trips_under_its_encoding_and_v1_keeps_six_keys() {
        let bytes = encode_bundle(&bundle(), &edges).expect("valid");
        assert_eq!(decode_bundle(BundleEncoding::V1, &bytes, &edges), Ok(bundle()));
        let value: rmpv::Value = rmp_serde::from_slice(&bytes).expect("named map");
        let keys: Vec<_> = value.as_map().expect("map").iter().map(|(k, _)| k.as_str().expect("text").to_owned()).collect();
        assert_eq!(keys, BUNDLE_KEYS);
    }

    #[test]
    fn a_proposal_makes_v2_and_the_token_and_shape_cannot_disagree() {
        let mut v2 = bundle();
        v2.proposal = Some(FeedbackProposal { problem: "slow".to_owned(), fix: "cache less".to_owned() });
        let bytes = encode_bundle(&v2, &edges).expect("valid");
        assert_eq!(v2.encoding(), BundleEncoding::V2);
        assert_eq!(decode_bundle(BundleEncoding::V1, &bytes, &edges), Err(BundleRefused::EncodingMismatch));
        let v1 = encode_bundle(&bundle(), &edges).expect("valid");
        assert_eq!(decode_bundle(BundleEncoding::V2, &v1, &edges), Err(BundleRefused::EncodingMismatch));
        assert_eq!(BundleEncoding::from_token("oneiron.feedback.bundle.v3"), Err(BundleRefused::UnknownEncoding));
    }

    #[test]
    fn a_trailing_byte_an_unknown_field_and_oversized_bytes_are_refused() {
        let mut bytes = encode_bundle(&bundle(), &edges).expect("valid");
        bytes.push(0xc0);
        assert_eq!(decode_bundle(BundleEncoding::V1, &bytes, &edges), Err(BundleRefused::TrailingBytes));
        #[derive(Serialize)]
        struct WithExtra {
            category: FeedbackCategory,
            secret: String,
        }
        let extra = rmp_serde::to_vec_named(&WithExtra { category: FeedbackCategory::Bug, secret: "x".to_owned() })
            .expect("encodes");
        assert_eq!(decode_bundle(BundleEncoding::V1, &extra, &edges), Err(BundleRefused::Decode));
        assert_eq!(decode_bundle(BundleEncoding::V1, &vec![0; MAX_BUNDLE_BYTES + 1], &edges), Err(BundleRefused::TooLarge));
    }

    #[test]
    fn tokens_relations_and_model_ids_keep_their_rules() {
        let mut b = bundle();
        b.engine_version = "1.2 beta".to_owned();
        assert_eq!(b.validate(&edges), Err(BundleRefused::InvalidField("engine_version")));
        let mut b = bundle();
        b.healer_diagnosis.as_mut().expect("set").dag[0].relation = "the user said hello".to_owned();
        assert_eq!(b.validate(&edges), Err(BundleRefused::InvalidField("hop.relation")));
        let mut b = bundle();
        b.user_note = Some("bell\u{7}".to_owned());
        assert_eq!(b.validate(&edges), Err(BundleRefused::InvalidField("user_note")));
        b.user_note = Some("  \n ".to_owned());
        assert_eq!(b.validate(&edges), Err(BundleRefused::InvalidField("user_note")));
        b.user_note = Some("x".repeat(1_000_000));
        assert_eq!(b.validate(&edges), Ok(()), "a note is never refused for its length");
        assert_eq!(checked_embedding_model("https://host/model"), Err(BundleRefused::InvalidField("config.embedding_model")));
        assert_eq!(checked_embedding_model("model-v1"), Ok(()));
    }

    #[test]
    fn the_digest_binds_the_bytes_and_the_encoding() {
        let bytes = encode_bundle(&bundle(), &edges).expect("valid");
        let digest = bundle_digest(BundleEncoding::V1, &bytes);
        assert_eq!(digest, bundle_digest(BundleEncoding::V1, &bytes));
        assert_ne!(digest, bundle_digest(BundleEncoding::V2, &bytes));
        let mut changed = bytes.clone();
        *changed.last_mut().expect("bytes") ^= 1;
        assert_ne!(digest, bundle_digest(BundleEncoding::V1, &changed));
    }
}

//! Wire forms for `pack-keepsake`: exact postcard field order and strict JSON representation.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{FormWalker, SettingsInForce};
use serde::{Deserialize, Serialize};

pub use crate::stated::{Base, Stated};

/// Declared wire form names for all keepsake verbs.
pub mod names {
    use core_pack_api::base::register::Name;

    pub const PLACE: Name = Name::new("keepsake.form.place");
    pub const WHICH: Name = Name::new("keepsake.form.which");
    pub const PROPOSAL: Name = Name::new("keepsake.form.proposal");
    pub const DECISION: Name = Name::new("keepsake.form.decision");
    pub const REPLY: Name = Name::new("keepsake.form.reply");
    pub const SUMMARY: Name = Name::new("keepsake.form.summary");
    pub const LIST: Name = Name::new("keepsake.form.list");
    pub const ONE: Name = Name::new("keepsake.form.one");
    pub const COPY: Name = Name::new("keepsake.form.copy");
}

/// Serde adapter for plain 32-byte BLAKE3 hashes (`BlobHash`):
/// 64-character lowercase hex in human-readable formats (JSON), and a 32-byte binary in
/// binary formats (postcard / canonical stored forms).
pub mod plain_hash {
    use core_pack_api::base::hex;
    use core_pack_api::rows::store::BlobHash;
    use serde::de::{self, Visitor};
    use serde::{Deserializer, Serializer};
    use std::fmt;

    pub fn serialize<S: Serializer>(hash: &BlobHash, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            to.serialize_str(&hash.to_hex())
        } else {
            to.serialize_bytes(&hash.0)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<BlobHash, D::Error> {
        if from.is_human_readable() {
            struct HexHash;
            impl<'de> Visitor<'de> for HexHash {
                type Value = BlobHash;

                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("a 64-character lowercase hex BLAKE3 digest")
                }

                fn visit_str<E: de::Error>(self, text: &str) -> Result<BlobHash, E> {
                    if text.len() != 64
                        || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                    {
                        return Err(E::custom(
                            "expected a 64-character lowercase hex BLAKE3 digest",
                        ));
                    }
                    let bytes = hex::decode::<32>(text)
                        .ok_or_else(|| E::custom("invalid hex BLAKE3 digest"))?;
                    Ok(BlobHash(bytes))
                }
            }
            from.deserialize_str(HexHash)
        } else {
            struct RawHash;
            impl<'de> Visitor<'de> for RawHash {
                type Value = BlobHash;

                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("a 32-byte BLAKE3 digest")
                }

                fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<BlobHash, E> {
                    let arr: [u8; 32] = bytes
                        .try_into()
                        .map_err(|_| E::invalid_length(bytes.len(), &self))?;
                    Ok(BlobHash(arr))
                }
            }
            from.deserialize_bytes(RawHash)
        }
    }
}

/// Input of `keepsake.list`. `false`, which `{}` also means, selects pending drafts and active
/// kept models; `true` selects archived models alone. The binary form always carries the bool.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceArgs {
    #[serde(default)]
    pub archived: bool,
}

/// Input of `keepsake.read`, `keepsake.parent_copy`, and `keepsake.copy`. Input and, echoed on
/// success, output of `keepsake.archive`, `keepsake.restore`, and `keepsake.delete`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhichArgs {
    pub id: Id,
}

/// Proposed model file payload on `keepsake.propose`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalFile {
    pub name: String,
    #[serde(with = "plain_hash")]
    pub hash: BlobHash,
    pub size: u64,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// Input of `keepsake.propose`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalArgs {
    pub name: String,
    pub parents: Vec<Id>,
    #[serde(with = "plain_hash")]
    pub corpus_hash: BlobHash,
    pub items: u64,
    pub file: ProposalFile,
    /// The keeper's own account of the training. Omitted or null states none.
    pub stated: Option<Stated>,
}

/// Input of `keepsake.yes` and `keepsake.no`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionArgs {
    pub id: Id,
    pub words: String,
}

/// Outcome state returned by `keepsake.propose`, `keepsake.yes`, and `keepsake.no`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplyState {
    Proposed,
    Kept,
    Ended,
}

/// Output of `keepsake.propose`, `keepsake.yes`, and `keepsake.no`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub id: Id,
    pub state: ReplyState,
}

/// Visible listed state in `keepsake.form.summary` (never `ended`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SummaryState {
    Proposed,
    Kept,
}

/// Provenance marker on a keepsake summary: always an outside-proposed copy in this row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Made {
    pub outside: Id,
}

/// Summary of one pending or kept keepsake at a place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub id: Id,
    pub name: Option<String>,
    pub parents: Vec<Id>,
    pub place: Place,
    pub date: Moment,
    pub made: Option<Made>,
    pub size: u64,
    pub state: SummaryState,
    pub parent_count: u64,
}

/// Output of `keepsake.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListReply {
    pub items: Vec<Summary>,
}

/// File metadata returned by `keepsake.read` (never includes raw bytes or a loader handle).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileMeta {
    pub name: String,
    #[serde(with = "plain_hash")]
    pub hash: BlobHash,
    pub size: u64,
}

/// One parent's decision, in the parent's own words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub parent: Id,
    pub at: Moment,
    pub yes: bool,
    pub words: String,
}

/// Output of `keepsake.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadReply {
    pub summary: Summary,
    #[serde(with = "plain_hash")]
    pub corpus_hash: BlobHash,
    pub items: u64,
    pub keeper: Option<Id>,
    pub proposed_at: Moment,
    pub kept_at: Option<Moment>,
    pub file: FileMeta,
    pub agreed: Vec<Id>,
    pub words: String,
    pub settings_at_keep: Option<SettingsInForce>,
    pub decisions: Vec<Decision>,
    pub copies: Vec<CopyTaken>,
    /// As the keeper gave it, or `None` when none was given or the keeper's part is gone.
    pub stated: Option<Stated>,
    /// Always `false` while pending: only a kept model can be archived.
    pub archived: bool,
}

/// One answered release, in recording order with ties broken by act id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyTaken {
    pub who: Id,
    pub at: Moment,
}

/// The record at release and the complete verified model file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyReply {
    pub record: ReadReply,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
}

/// Walks every verb input/output form declared by `keepsake`, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<PlaceArgs>(names::PLACE);
    w.form::<WhichArgs>(names::WHICH);
    w.form::<ProposalArgs>(names::PROPOSAL);
    w.form::<DecisionArgs>(names::DECISION);
    w.form::<Reply>(names::REPLY);
    w.form::<ListReply>(names::LIST);
    w.form::<ReadReply>(names::ONE);
    w.form::<CopyReply>(names::COPY);
}

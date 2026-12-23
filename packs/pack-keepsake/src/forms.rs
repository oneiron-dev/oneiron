//! Wire forms for `pack-keepsake`: exact postcard field order and strict JSON representation.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{FormWalker, SettingsInForce};
use serde::de::{IntoDeserializer, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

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
    pub const TALK: Name = Name::new("keepsake.form.talk");
    pub const BRANCHES: Name = Name::new("keepsake.form.branches");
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
    /// The training run of this vault whose model file is kept. Omitted or null uploads `file`.
    /// The run gives `corpus_hash`, `items` and `file`, which are then sent empty.
    pub run: Option<Id>,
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

/// The training run a model was taken from, as the vault holds it and not as a keeper says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunLink {
    pub run: Id,
    /// The digest of the run's whole result, of which the model file is one file.
    pub result_pin: Id,
    /// Words that are not the run starter's own joined in the run's data set.
    pub foreign_source: bool,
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
    /// The run that made the file, or `None` for an uploaded one. With a run, `corpus_hash` and
    /// `items` are the hash and the row count of the part it was trained on.
    pub run_link: Option<RunLink>,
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

/// Input of `keepsake.talk`: the model, the text that every branch continues, and how to draw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, remote = "Self")]
pub struct TalkArgs {
    pub id: Id,
    pub text: String,
    pub temperature: f32,
    /// `0` turns it off.
    pub top_k: u32,
    pub top_p: f32,
    /// For each branch.
    pub max_output_tokens: u32,
    /// The seed of the first branch.
    pub seed: u32,
    /// How many branches.
    pub n: u32,
}

/// How a branch ended: the model stopped, or the branch reached its most tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", remote = "Self")]
pub enum Finish {
    Stop,
    Length,
}

/// What the model wrote after the text for one seed. The text itself is not repeated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, remote = "Self")]
pub struct Branch {
    pub seed: u32,
    pub text: String,
    pub finish: Finish,
}

/// Output of `keepsake.talk`: every branch that was asked for, in the order of the seeds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, remote = "Self")]
pub struct BranchesReply {
    pub id: Id,
    pub branches: Vec<Branch>,
}

/// A form of `keepsake.talk` keeps its derived codec, and its JSON is read only as it is written.
macro_rules! strict_json {
    ($($form:ident)*) => {$(
        impl Serialize for $form {
            fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                Self::serialize(self, to)
            }
        }

        impl<'de> Deserialize<'de> for $form {
            fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
                if from.is_human_readable() {
                    Self::deserialize(AsWritten(from))
                } else {
                    Self::deserialize(from)
                }
            }
        }
    )*};
}

strict_json! { TalkArgs Finish Branch BranchesReply }

/// A derived reader would also take a struct as an array of its fields by position, and a bare
/// name as an object. This hands it neither. The field names and the bare names are still told,
/// since a host makes the schema of a form from what its reader asks for.
struct AsWritten<D>(D);

impl<'de, D: Deserializer<'de>> Deserializer<'de> for AsWritten<D> {
    type Error = D::Error;

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        reader: V,
    ) -> Result<V::Value, D::Error> {
        self.0.deserialize_struct(name, fields, Object(reader))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        names: &'static [&'static str],
        reader: V,
    ) -> Result<V::Value, D::Error> {
        self.0.deserialize_any(BareName { names, reader })
    }

    fn deserialize_any<V: Visitor<'de>>(self, reader: V) -> Result<V::Value, D::Error> {
        self.0.deserialize_any(reader)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option
        unit unit_struct newtype_struct seq tuple tuple_struct map identifier ignored_any
    }
}

struct Object<V>(V);

impl<'de, V: Visitor<'de>> Visitor<'de> for Object<V> {
    type Value = V::Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.expecting(f)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<V::Value, A::Error> {
        self.0.visit_map(map)
    }
}

struct BareName<V> {
    names: &'static [&'static str],
    reader: V,
}

impl<'de, V: Visitor<'de>> Visitor<'de> for BareName<V> {
    type Value = V::Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.names.join(" or "))
    }

    fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<V::Value, E> {
        self.reader.visit_enum(name.into_deserializer())
    }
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
    w.form::<TalkArgs>(names::TALK);
    w.form::<BranchesReply>(names::BRANCHES);
}

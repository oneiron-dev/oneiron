//! Internal forms of `model.slot.continue`, separate from ordinary routed calls.

use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};

/// A file and the text to continue. Field order is the postcard contract.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(remote = "Self")]
pub struct ContinuationRequest {
    #[serde(with = "plain_hash")]
    pub hash: BlobHash,
    pub size: u64,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub bytes: Vec<u8>,
    pub text: String,
    pub temperature: f32,
    pub top_k: u32,
    pub top_p: f32,
    pub max_output_tokens: u32,
    pub seed: u32,
    pub n: u32,
}

/// One suffix per independent draw, in request order, even when the suffixes agree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(remote = "Self")]
pub struct ContinuationReply {
    #[serde(with = "plain_hash")]
    pub hash: BlobHash,
    pub branches: Vec<Branch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(remote = "Self")]
pub struct Branch {
    pub seed: u32,
    pub text: String,
    pub finish: BranchFinish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchFinish {
    Stop,
    Length,
}

// Keep BlobHash's binary codec. Only its human-readable form changes.
mod plain_hash {
    use super::*;
    use core_pack_api::base::hex;
    use serde::{Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(hash: &BlobHash, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            to.serialize_str(&hash.to_hex())
        } else {
            hash.serialize(to)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<BlobHash, D::Error> {
        if !from.is_human_readable() {
            return BlobHash::deserialize(from);
        }
        hex::decode(&String::deserialize(from)?)
            .map(BlobHash)
            .ok_or_else(|| D::Error::custom("expected 64 lowercase hex digits"))
    }
}

// In binary, use the positional derives. In JSON require objects, not positional
// arrays (which a derived Deserialize for a struct would also accept).
macro_rules! object {
    ($ty:ident) => {
        impl Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                Self::serialize(self, to)
            }
        }

        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
                use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
                if !from.is_human_readable() {
                    return Self::deserialize(from);
                }
                struct Object;
                impl<'de> Visitor<'de> for Object {
                    type Value = $ty;

                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str(concat!(stringify!($ty), " object"))
                    }

                    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<$ty, A::Error> {
                        $ty::deserialize(MapAccessDeserializer::new(Fields {
                            map,
                            key: String::new(),
                        }))
                    }
                }
                from.deserialize_map(Object)
            }
        }
    };
}

object!(ContinuationRequest);
object!(ContinuationReply);
object!(Branch);

// JSON's bytes must be an octet array (never a string), and its unit enum a
// string (never an externally tagged object). Keep duplicate keys visible to Serde.
struct Fields<A> {
    map: A,
    key: String,
}

impl<'de, A: serde::de::MapAccess<'de>> serde::de::MapAccess<'de> for Fields<A> {
    type Error = A::Error;

    fn next_key_seed<K: serde::de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        use serde::de::IntoDeserializer;
        let Some(key) = self.map.next_key::<String>()? else {
            return Ok(None);
        };
        self.key = key;
        seed.deserialize(self.key.as_str().into_deserializer())
            .map(Some)
    }

    fn next_value_seed<V: serde::de::DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, A::Error> {
        use serde::de::IntoDeserializer;
        match self.key.as_str() {
            "bytes" => seed.deserialize(self.map.next_value::<Vec<u8>>()?.into_deserializer()),
            "finish" => seed.deserialize(self.map.next_value::<String>()?.into_deserializer()),
            _ => self.map.next_value_seed(seed),
        }
    }
}

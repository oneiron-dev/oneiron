use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub request: Id,
    pub asker: Id,
    pub source: String,
    pub publisher: Id,
    /// The exact grant chain, including its order. Empty means no grants.
    pub under: Vec<Id>,
    pub target: String,
    pub audience: String,
    pub payload: String,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResultKind {
    Clean,
    Hit,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verdict {
    pub manifest: String,
    pub result: ResultKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filing {
    pub manifest: Manifest,
    pub verdict: Verdict,
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

impl Manifest {
    /// Only the parts are unordered. Hash a sorted copy, not the verdict or the filing order.
    pub fn digest_at(&self, place: Place) -> Option<String> {
        for digest in [&self.source, &self.target, &self.audience, &self.payload] {
            hex::decode::<32>(digest)?;
        }
        for part in &self.parts {
            hex::decode::<32>(&part.digest)?;
            if !valid_name(&part.name) {
                return None;
            }
        }

        let mut canonical = self.clone();
        canonical.parts.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        if canonical.parts.windows(2).any(|w| w[0].name == w[1].name) {
            return None;
        }
        let bytes = postcard::to_allocvec(&("release.manifest", place, canonical)).ok()?;
        Some(hex::encode(&file_hash(&bytes)))
    }
}

impl Filing {
    /// A verdict about another manifest is still evidence, but does not cover this filing.
    pub fn well_formed_at(&self, place: Place) -> bool {
        self.manifest.digest_at(place).is_some()
            && hex::decode::<32>(&self.verdict.manifest).is_some()
    }
}

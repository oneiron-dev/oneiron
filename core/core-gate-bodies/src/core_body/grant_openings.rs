//! Retired `owner_open` opening enumeration on `grant.show`.
//!
//! Live `owner_open` keys are retired; `grant.show` keeps [`GrantOpening`] and [`read_list`]
//! strictly for decoding older `Shown` bytes while returning an empty `openings` list without
//! losing Grant history or live Grant ids.

use crate::types::CoreFacts;
use core_base::register::Name;
use core_grant::{Grant, GrantId, GrantState};
use core_rows::scope::Moment;
use core_rows::store::View;
use serde::de::{SeqAccess, Visitor, value::SeqAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

/// Historical opening entry shape kept solely for wire compatibility of older `grant.show` bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantOpening {
    pub grant: GrantId,
    pub key: Name,
    /// Authority time of the introducing give, when the evidence is available.
    pub since: Option<Moment>,
}

pub(super) fn shown(
    _view: &dyn View,
    _facts: &CoreFacts<'_>,
    _grants: &[(Grant, GrantState)],
) -> Vec<GrantOpening> {
    Vec::new()
}

/// Serde's field default handles a missing map field. Positional postcard instead
/// reports EOF reading the list length when the old reply stops after `ends`.
/// Once the list has started, a truncated entry must still fail to decode.
pub(super) fn read_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<GrantOpening>, D::Error> {
    let mut started = false;
    match d.deserialize_seq(OpeningList(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(Vec::new())
        }
        result => result,
    }
}

struct OpeningList<'a>(&'a mut bool);

impl<'de> Visitor<'de> for OpeningList<'_> {
    type Value = Vec<GrantOpening>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a list of Grant openings")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        *self.0 = true;
        Vec::deserialize(SeqAccessDeserializer::new(seq))
    }
}

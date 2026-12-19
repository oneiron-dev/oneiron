//! Read named socket offers from supplied data. Loading a set changes no setting.

use core_pack_api::outside::socket::SocketTerms;
use serde::Deserializer;
use serde::de::{Error, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::fmt;

/// Load an object of named terms, refusing duplicate names rather than hiding an earlier offer.
pub fn load(data: &str) -> serde_json::Result<BTreeMap<String, SocketTerms>> {
    let mut input = serde_json::Deserializer::from_str(data);
    let sets = input.deserialize_map(Offers)?;
    input.end()?;
    Ok(sets)
}

struct Offers;

impl<'de> Visitor<'de> for Offers {
    type Value = BTreeMap<String, SocketTerms>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of named socket terms")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut sets = BTreeMap::new();
        while let Some((name, raw)) = map.next_entry::<String, &RawValue>()? {
            if name.trim().is_empty() {
                return Err(M::Error::custom("a socket offer needs a name"));
            }
            // A positional array can deserialize as a Rust struct, but is not an offer object.
            if !raw.get().starts_with('{') {
                return Err(M::Error::custom("socket terms must be an object"));
            }
            let terms = serde_json::from_str(raw.get()).map_err(M::Error::custom)?;
            if sets.insert(name, terms).is_some() {
                return Err(M::Error::custom("duplicate socket offer name"));
            }
        }
        Ok(sets)
    }
}

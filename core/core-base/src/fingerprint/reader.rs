//! The strict reader of the canonical byte form: the one place where stored canonical bytes become a value.
//!
//! [`canonical_bytes`] writes a value one way. [`read_canonical`] takes only those bytes back: no trailing byte, no
//! key twice, no other encoding of the same value (keys in another order, a longer spelling of a number, a field
//! written that the type leaves out when it is unset, a field the type does not know). So one value has one run
//! of bytes and one id, on the way in as on the way out.

use super::record::canonical_bytes;
use std::fmt;

/// Why bytes are not the canonical bytes of a value of the type asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanonicalReadError {
    /// The bytes do not read as the type asked for.
    Unreadable(String),
    /// The bytes read, and are not the one way the value they hold is written.
    NotCanonical,
}

impl fmt::Display for CanonicalReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(reason) => write!(formatter, "canonical bytes: the bytes do not read: {reason}"),
            Self::NotCanonical => formatter.write_str("canonical bytes: the bytes are not the canonical form of what they hold"),
        }
    }
}

impl std::error::Error for CanonicalReadError {}

/// The value whose canonical bytes are exactly `bytes`.
///
/// Two properties hold for every type: what [`canonical_bytes`] wrote reads back equal, and whatever reads writes
/// back to the same bytes.
///
/// # Errors
/// [`CanonicalReadError::Unreadable`] when the bytes are no value of `T`;
/// [`CanonicalReadError::NotCanonical`] when they are, and are not the bytes [`canonical_bytes`] writes for it.
// CHOICE[strict-by-writing-again]: only a type's own `Serialize` says which unset fields it leaves out, so the
// bytes are judged against what the value writes; a walk over the bytes alone would take a defaulted field
// spelled out, and one value would have two runs of bytes.
pub fn read_canonical<T: serde::Serialize + serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, CanonicalReadError> {
    let value: T = rmp_serde::from_slice(bytes).map_err(|error| CanonicalReadError::Unreadable(error.to_string()))?;
    match canonical_bytes(&value) {
        Ok(written) if written == bytes => Ok(value),
        _ => Err(CanonicalReadError::NotCanonical),
    }
}

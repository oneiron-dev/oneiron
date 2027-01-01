//! Private wire rules shared by the detached-job pack, Node and Home.

use core_pack_api::base::hex;
use serde::{Serialize, de::DeserializeOwned};

pub(crate) const PLAN_V1_PREFIX: &str = "plan-v1:";
pub(crate) const VERDICT_FILE: &str = "VERDICT";

pub(crate) fn is_plain_rel(path: &str) -> bool {
    !path.trim().is_empty()
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// A malformed postcard payload and a noncanonical rule have distinct Gate refusals.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DecodeError {
    Rule,
    Payload,
}

/// The caller decides whether a lane suffix is allowed and strips it before decoding.
pub(crate) fn decode_plan_v1<T: DeserializeOwned + Serialize>(
    rule: &str,
) -> Result<T, DecodeError> {
    let encoded = rule.strip_prefix(PLAN_V1_PREFIX).ok_or(DecodeError::Rule)?;
    let bytes = hex::decode_vec(encoded)
        .filter(|b| !b.is_empty())
        .ok_or(DecodeError::Rule)?;
    let (selection, []) =
        postcard::take_from_bytes::<T>(&bytes).map_err(|_| DecodeError::Payload)?
    else {
        return Err(DecodeError::Payload);
    };
    let canonical = postcard::to_allocvec(&selection).map_err(|_| DecodeError::Rule)?;
    (canonical == bytes)
        .then_some(selection)
        .ok_or(DecodeError::Rule)
}

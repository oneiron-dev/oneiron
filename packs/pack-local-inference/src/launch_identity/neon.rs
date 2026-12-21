//! A keepsake launch pins one file and the release's CPU build, not the process epoch.

use crate::exl3_frame::{SCHEMA_VERSION, TEXT_JSON};
use crate::weights_pin::is_sha256_hex;
use serde_json::Value as JsonValue;

pub(crate) fn text_only(capabilities: &JsonValue) -> bool {
    capabilities["input_encodings"]
        .as_array()
        .is_some_and(|encodings| encodings.as_slice() == [TEXT_JSON])
        && capabilities.get("sessions").is_none()
}

fn file_pin(model: &str) -> bool {
    matches!(model.split_once(':'), Some(("blake3" | "sha256", hex)) if is_sha256_hex(hex))
}

fn known(value: &JsonValue) -> bool {
    value
        .as_str()
        .is_some_and(|s| !matches!(s.trim(), "" | "unknown"))
}

fn identity_agrees(identity: &JsonValue, pins: &JsonValue, epoch: &str) -> bool {
    let (Some(seen), Some(expected)) = (identity.as_object(), pins.as_object()) else {
        return false;
    };
    expected.len() == 8
        && pins["model"].as_str().is_some_and(file_pin)
        && pins["tokenizer"] == pins["model"]
        && pins["template"] == "none"
        && pins["backend"] == "cpu"
        && known(&pins["runtime"])
        && known(&pins["library_version"])
        && known(&pins["kernel_sha256"])
        && (known(&pins["features"])
            || pins["features"]
                .as_array()
                .is_some_and(|list| list.iter().all(known)))
        && seen.len() == expected.len() + 1
        && identity["backend_epoch"] == epoch
        && expected.iter().all(|(key, pin)| seen.get(key) == Some(pin))
}

/// Compare the hello to independent launch pins and the caller's artifact verification.
pub fn hello_agrees(
    hello: &JsonValue,
    expected_epoch: Option<&str>,
    pins: &JsonValue,
    artifacts_verified: bool,
) -> bool {
    let Some(epoch) = hello["epoch"].as_str() else {
        return false;
    };
    let worker = &hello["worker"];
    artifacts_verified
        && hello["v"] == SCHEMA_VERSION
        && !epoch.is_empty()
        && expected_epoch.is_none_or(|expected| epoch == expected)
        && hello["model"] == pins["model"]
        && text_only(&hello["capabilities"])
        && worker["kind"] == "neon-decode"
        && worker["backend"] == pins["backend"]
        && identity_agrees(&worker["identity"], pins, epoch)
}

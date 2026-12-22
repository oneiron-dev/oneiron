//! The sentences the second reading found not proved, and the rules it found dropped, each proved once through the
//! base host and the real Gate.

use core_gate::types::CallAnswer;
use proofs_host::decode;

fn done_as<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

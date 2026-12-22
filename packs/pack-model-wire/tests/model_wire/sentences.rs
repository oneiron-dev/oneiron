//! The doors of the gate (brief section 6) that the core as built lets through, one test each, named as the
//! sentence; the others are NOT PASSED in `NOTES.md` with the need's id.

use crate::caller::{Attempt};
use pack_model_wire::Wire;
use pack_model_wire::forms::{Part, SlotRequest};

const OPENAI: &str = "api.openai.com";

fn attempt(request: &SlotRequest) -> Attempt {
    Attempt { filler: Wire::Chat.pack(), request: postcard::to_allocvec(request).expect("plain data") }
}

fn words() -> Part {
    Part::Text { text: "the-request-words-41c7".to_string(), signature: None }
}

//! The portable form of a definition: fetched bytes in, a definition or a refusal out. Pure: no Memory, no Gate, and
//! nothing in the bytes gives anybody anything (ADEF-I7: what a hub hands over lands as a version that is off).
//!
//! PART: the bytes are read as this pack's own encoding of [`Definition`]. The old shared form (the typed, inert
//! facets of `crates/oneiron/src/agent_def/portable.rs`, `portable_knowledge.rs` and
//! `crates/oneiron/src/skill_hub/pack_catalog/agent_facets.rs`) is ported here when `hubs` publishes the forms of
//! `hubs.taker` (NAMES[hubs]); NOTES.md says what of it is not carried yet.

use crate::forms::Definition;
use crate::words;
use core_pack_api::base::register::Refusal;

/// The ceiling in code of the fetched bytes one take reads (bytes the outside chose; the chief's rule 5).
pub const FETCHED_BYTES: usize = 4 << 20;

/// Reads fetched bytes as a definition, or refuses: over the ceiling, or not a definition.
pub fn read_portable(bytes: &[u8]) -> Result<Definition, Refusal> {
    if bytes.len() > FETCHED_BYTES {
        return Err(Refusal::new(
            words::OVER_CEILING,
            format!(
                "the fetched bytes are {}, over the ceiling FETCHED_BYTES ({FETCHED_BYTES}) of the pack's code",
                bytes.len()
            ),
        ));
    }
    postcard::from_bytes(bytes).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "the fetched bytes do not read as a definition",
        )
    })
}

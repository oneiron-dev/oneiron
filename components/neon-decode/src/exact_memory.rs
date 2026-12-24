// SPDX-License-Identifier: Apache-2.0
//! The exact-memory mode `csm8_cursor_mix_v2_text`: the Wonder company's rule page, version 2 (answer 29,
//! section A), with the Engine design seat's lines N1 to N3 and M1 to M3 of answer 29, which bind where they
//! differ from the page and from the reference `csm8_runtime_modes.py`.
//!
//! - [`Params`]: the 12 keys of 4.2, their defaults, ranges and the tops this runtime needs (B1, M2, N2).
//! - [`Vocab`]: `vocab_token_bytes` built once per model in mid-sequence context (N3 a), with the emptied
//!   entries of B3 as N3 b states them, and the static byte trie of step B ([`VocabByteTrie`]).
//! - [`lookup`]: the bounded lookup of one step (4.3 with N1) over the seam [`crate::index::ExactText`].
//! - [`map_tail`]: continuation bytes to a token (4.4, steps A and B).
//! - [`csm_distribution`] and [`mix_logits`]: the FP64 mix of 4.5 (M1 for the ranks).
//! - [`Engine`]: the cursor of one session and the step the token loop calls before the pick.
//!
//! The mode reads only the seam: it never sees a page, a segment or a codec of the index.

mod engine;
mod lookup;
mod mix;
mod params;
mod vocab;
mod wiped;

pub use engine::{map_tail, valid_utf8_prefix, Engine, MapPath, Outcome, Step, TextEncoder};
pub use lookup::{lookup, window, Lookup, ScoredHit};
pub use mix::{
    csm_distribution, mix_logits, mix_logits_threaded, pairwise_sum, python_sum, MixResult, LN_P_FLOOR, P_FLOOR,
};
pub use params::{
    ModeError, Params, Policy, INVALID_INPUT, MAX_COUNT, MAX_SUFFIX_WINDOW_BYTES, PARAM_KEYS, UNKNOWN_PARAM,
    UNSUPPORTED_MODE,
};
pub use vocab::{byte_level_bytes, EntryKind, Vocab, VocabByteTrie};

/// The mode's name on the wire (4.1): asked for by name at session open, never a default.
pub const MODE: &str = "csm8_cursor_mix_v2_text";

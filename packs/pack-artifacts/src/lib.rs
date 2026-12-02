//! The **artifacts** pack. This part holds the pure rules ported ahead of the pack's first build (see `PORTED.md`):
//! values in, values out; no row, no call of the core, no clock. The declaration and the body come with the spine.

pub mod anchor_text;
pub mod block_pairing;
pub mod reattach_rules;
pub mod restored_anchor;
pub mod serve_check;
pub mod thread_text;
pub mod version_numbering;

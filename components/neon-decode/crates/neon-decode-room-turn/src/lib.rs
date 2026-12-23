// SPDX-License-Identifier: Apache-2.0
//! In-process CPU conformance engine. Not a wire server or a model benchmark.
#![forbid(unsafe_code)]
pub mod batch_suffix;
pub mod context_copy;
pub mod cow_pool;
pub mod digest;
pub mod draft_list;
pub mod generate;
pub mod identity;
pub mod room_replay;
pub mod session_score;
pub mod snapshot_oirs;
pub mod verify;

pub type Result<T> = std::result::Result<T, &'static str>;
pub use cow_pool::{Branch, Checkpoint, Pool, Session};
pub use identity::{CacheIdentity, CacheMode};
pub use verify::DraftKind;

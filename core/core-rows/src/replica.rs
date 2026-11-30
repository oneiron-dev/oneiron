//! What is known of this copy of the vault, as a value.
//!
//! Owner: Replica (`core-replica`), which keeps the rows it is read from and every rule of joining. Run and the
//! Gate are handed the value; they do not name Replica for it.

use core_base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// What Run and the Gate must know of this copy, as a value (seam 11): on a copy that has not
/// joined a live machine, `tick` claims no work that came with the image and `call` lets no send
/// leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyState {
    /// The storage id of this copy (made in the first commit; it is not the vault's id).
    #[serde(with = "crate::form::id33")]
    pub storage: Id,
    /// True when this copy is a machine of the vault that has joined a live machine, or is the
    /// one machine of a vault that was made here.
    pub joined: bool,
}

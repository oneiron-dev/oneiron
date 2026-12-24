//! The one walked form of `dispatch.spawn` and the forms it holds, under this
//! pack's own path: they stand in `forms-dispatch` and `forms-agentdef`, written
//! once. Below them the seal that a forked child's row keeps.
use core_pack_api::ContentHash;
pub use forms_agentdef::{Edit, Entry, Patch, VersionRef};
pub use forms_dispatch::{ForkArgs, SpawnInput};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ForkSeal {
    pub request: ContentHash,
    pub resolution: ContentHash,
}

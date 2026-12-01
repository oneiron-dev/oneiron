//! The pack `hubs`. This first part holds the pure modules ported ahead of the pack's first build (values in,
//! values out); the declaration and the body come with the spine. `PORTED.md` says what each module stands for.

pub mod advisory;
pub mod first_hub;
pub mod hub_index;
pub mod package_tree;
pub mod ref_policy;
pub mod signal;
pub mod skill_archive;
pub mod static_scan;
pub mod update_proposal;

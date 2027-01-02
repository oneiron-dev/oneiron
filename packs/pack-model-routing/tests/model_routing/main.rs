//! Model routing through the real Gate with scripted fillers.
#[path = "../../../test_model.rs"]
pub mod model;
#[path = "../../../test_slot.rs"]
pub mod slot;

mod cloud_allowlist;
mod fillers;
mod gate;
mod heals;
mod held_fill;
mod kept_here;
mod leave_route;
mod made_with;
mod outside_agent;
mod owed;
mod provider_host;

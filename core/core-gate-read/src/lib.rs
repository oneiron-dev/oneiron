//! Read-only side of the Gate. Every judgement and fold proposal uses a
//! snapshot paired with the folded state for that snapshot. The writer,
//! signing and commit checks belong to `core-gate`.

pub mod carry;
pub mod crypto_policy;
pub mod fold;
pub mod folded;
pub mod jobs;
pub mod judge;
pub mod memory_door;
pub mod missing_power; // which core writes park a Check-in when the caller lacks their power
pub mod model_routes;
pub mod opening;
pub mod overlay;
pub mod quote;
pub mod setting_authority;
pub mod shipped_text;
pub mod types;
pub mod verbs;
pub mod view;
pub mod words;

#[cfg(test)]
mod test_vault;
#[cfg(test)]
mod word_tests;

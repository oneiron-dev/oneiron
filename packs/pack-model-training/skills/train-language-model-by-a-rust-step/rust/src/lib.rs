//! The training program of the recipe `train-language-model-by-a-rust-step`: row 3's small transformer, trained by
//! a Rust step that owns the whole step on a card (forward, backward, optimizer). No Python and no tensor library
//! runs inside the timed span.
//!
//! - [`kernels`]: the kernels of the step, by name. Each is a small entry of the tree's one kernel crate
//!   (`components/cuda-kernels`), kept there as built text.
//! - [`plan`]: the step as a LIST of launches of those kernels, none a whole layer, and the model's tensors in one
//!   flat buffer.
//! - [`on_card`]: the list on a card, through the tree's one host crate for CUDA (`leaves/leaf-cuda`); the kept
//!   modules are loaded before any timed span.
//! - [`reference`] and [`on_cpu`]: the plain CPU reference of every kernel, and the same list run on it. For
//!   proofs only, never timed.
//! - [`planted`]: planted inputs for the proofs.
//! - [`profile`]: where a step's time goes on a card, kernel by kernel, by the card's own clock.
//! - [`settings`], [`data`], [`result`]: row 3's settings, row 3's data by its pins, and the result in row 3's
//!   form, which row 3's `evaluate.py` reads unchanged.

pub mod data;
pub mod kernels;
pub mod on_card;
pub mod on_cpu;
pub mod plan;
pub mod planted;
pub mod profile;
pub mod reference;
pub mod result;
pub mod run;
pub mod settings;

//! The **agent-loop** pack: for one try of one agent it builds what the model reads, calls a model, keeps the
//! reply, runs the reply's program call by call through the Gate as that agent, posts what was said, and rests.
//!
//! This first run holds the pure modules only (PORTED.md): each takes values and gives values. The declaration,
//! the body and the verbs come with the pack's spine.

pub mod reply_heal;
pub mod step_signals;
pub mod model_request;
pub mod step_moves;
pub mod speech;
pub mod continuation;

//! `core-decls`: the declared forms each notion owns, as data.
//!
//! One module per owner, named after it:
//! - [`checkin`]: the names of the core's act classes and of the nine guarded effects.
//! - [`grant`]: who holds a Grant.
//! - [`schedule`]: the declaration of a job.
//! - [`secret`]: a pack's table of request classes.
//! - [`setting`]: a value, and the declaration of a key.
//!
//! A pack's declaration (`core-pack-api`) is made of these. Each form is defined once, here; its owner names it
//! again for the crates that hold rules. Checking a declaration against the rules, building a table in force and
//! every judgement stay in the owner's crate.

pub mod checkin;
pub mod grant;
pub mod schedule;
pub mod secret;
pub mod setting;

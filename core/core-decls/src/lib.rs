//! `core-decls`: the declared forms each notion owns, as data.
//!
//! One module per owner, named after it:
//! - [`checkin`]: the names of the core's act classes and of the nine guarded effects.
//! - [`grant`]: who holds a Grant, where it reaches, its kinds, and the input form of `grant.give`.
//! - [`pack`]: Pack's Setting key (the hold of code until its tests pass) and the warning words of its answers.
//! - [`people`]: the id and the kind of a person, and the forms of `people.invite` and of the accept.
//! - [`schedule`]: the declaration of a job.
//! - [`secret`]: a pack's table of request classes.
//! - [`setting`]: a value, the declaration of a key, the place of a value, and the forms of `setting.set` and
//!   `setting.read`.
//!
//! THE INPUT FORMS OF THE CORE'S OWN VERBS that a pack's body calls nested are named here, once, and their
//! notion's crate uses them from here (the packs' needs ADEF-NEW-2 and TRAIN-N1). Such a form is written
//! positionally (`postcard`), so reordering a field or adding one changes its bytes: `core-pack-api` holds the
//! bytes of each in a test.
//!
//! A pack's declaration (`core-pack-api`) is made of these. Each form is defined once, here; its owner names it
//! again for the crates that hold rules. Checking a declaration against the rules, building a table in force and
//! every judgement stay in the owner's crate.

pub mod checkin;
pub mod grant;
pub mod pack;
pub mod people;
pub mod schedule;
pub mod secret;
pub mod setting;

#[cfg(test)]
mod wire_golden;

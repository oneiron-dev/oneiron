//! The meetings pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this build can prove is one test, named as the sentence.
//! Every test runs with the REAL pack `calendar` installed beside this one (`vault`), but four: those run against a
//! test pack in its place (`stand_in_vault`, `calendar_stand_in`), each saying why the real pack cannot make the case.

mod arrange;
mod calendar_stand_in;
mod record_place;
mod brief;
mod question;
mod outcomes;
mod hearing;
mod doors;
mod readers;
mod real_calendar;

use arrange::*;

//! Plain facts a pack says of its own verbs and kinds, so that the core reads a fact in the places where it would
//! otherwise have to know the pack by its name. A mark is there or it is not: none holds a condition, an expression
//! or a word on how. The core keeps every check it has around the place where it reads one, so a mark lets in only
//! what passes them.

use serde::{Deserialize, Serialize};

/// What a pack says of a verb of its own ([`crate::Declaration::verb_marks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum VerbMark {
    /// It lists rows: a machine that holds only the index of some of them brings those from the home for the answer.
    ListsRows,
    /// It may be read beside others at a start, when it writes nothing, logs nothing, pays nothing, uses no port and
    /// meets no hook.
    ReadBeside,
    /// As [`VerbMark::ReadBeside`], and it is first tried on the Gate's own thread.
    ReadBesideOnTheGatesThread,
    /// Its body may ask whether a person is a live agent ([`crate::CoreCalls::person_is_live_agent`]).
    AsksLiveAgent,
    /// Its answer may be watched while it is made.
    WatchedLive,
    /// It runs an armer's pinned program for a firing of a `runs_armers_program` job
    /// (`CoreCalls::run_armers_program`). Must also be listed in `Declaration::runs_caller_program`.
    RunsArmersProgram,
    /// Its readers (every holder on the way and every audience reader, met into one) must hold
    /// live read sight overlapping the act's place (`Place::stricter`), or the Gate refuses the
    /// act with `grant.missing_power` at judging before any Store content reads.
    RequiresReadSight,
}

/// What a pack says of a kind of its own ([`crate::Declaration::kind_marks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum KindMark {
    /// A text-entity kind holding a callable skill that a `runs_armers_program` job may pin as its
    /// program beside a Memory record.
    ArmersProgramSkill,
}

/// How a row of a pack's own kind is cited to a model ([`crate::Declaration::cited`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Citation {
    /// By these letters and a number: `tk` gives `tk1`, `tk2`. Letters are small letters, `a` to `z`. Letters that are
    /// not, that the core has for a kind of its own, or that a pack in force longer asks for are not refused: the
    /// rows are cited by the ordinary letters of their table.
    As(String),
    /// It is no thing to cite: its rows take no number.
    NotAThing,
}

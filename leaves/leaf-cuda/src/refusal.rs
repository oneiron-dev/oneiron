//! Why the crate said no. Every way the driver, a module or a launch can be refused is a value of [`Refusal`];
//! nothing in the crate panics on them.

use std::fmt;

use crate::module::Arch;

/// A plain refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The driver library could not be loaded: this machine has no CUDA driver (or not under that name).
    NoDriver { library: String, why: String },
    /// The driver library was loaded and lacks a call the crate needs (a driver older than the crate speaks to).
    DriverLacks { library: String, call: &'static str },
    /// The driver answered a call with an error: its code and the driver's own name for it.
    Driver {
        call: &'static str,
        code: i32,
        name: String,
    },
    /// The driver refused to load a module: its code, its name for it, and the error log the driver printed for
    /// this load (for PTX text, the lines of its assembler; empty when the driver printed none).
    Load {
        call: &'static str,
        code: i32,
        name: String,
        log: String,
    },
    /// The bytes are neither PTX text nor a cubin.
    NotAModule { why: &'static str },
    /// A module built for one arch was handed in for another (as its own text names it, or for a card of another).
    OtherArch { built_for: Arch, wanted: Arch },
    /// The loaded module holds no function of that name.
    NoEntry { name: String },
    /// The arguments of a launch are not what the function takes, or belong to another card.
    Arguments { why: String },
    /// A length or a size that cannot be: an empty buffer, a host slice of another length, a shape that does not fit.
    Size { why: &'static str },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NoDriver { library, why } => write!(
                f,
                "no CUDA driver library on this machine: {library} could not be loaded ({why})"
            ),
            Refusal::DriverLacks { library, call } => {
                write!(f, "the driver library {library} lacks the call {call}")
            }
            Refusal::Driver { call, code, name } => {
                write!(f, "the driver refused {call}: {name} ({code})")
            }
            Refusal::Load {
                call,
                code,
                name,
                log,
            } => {
                write!(f, "the driver refused {call}: {name} ({code})")?;
                if log.is_empty() {
                    write!(f, "; it printed no error log")
                } else {
                    write!(f, "; the driver's log: {log}")
                }
            }
            Refusal::NotAModule { why } => write!(f, "not a built module: {why}"),
            Refusal::OtherArch { built_for, wanted } => {
                write!(
                    f,
                    "a module built for {built_for} was handed in for {wanted}"
                )
            }
            Refusal::NoEntry { name } => write!(f, "the module holds no function named {name}"),
            Refusal::Arguments { why } => write!(f, "the launch was refused: {why}"),
            Refusal::Size { why } => write!(f, "a size that cannot be: {why}"),
        }
    }
}

impl std::error::Error for Refusal {}

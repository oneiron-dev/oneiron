//! The capsule as a list of parts: the list form of the header's exchange field.
//!
//! Under the one reserved exchange id [`SuiteId::KEM_PART_LIST_V1`] the header
//! carries, in place of the fixed pair of `0x0101`:
//!
//! `class (1) || count (1) || count x ( algorithm id (2) || key record reference (16)
//! || length (4) || encapsulation (length) )`
//!
//! with the parts in rising order of algorithm id. A list has one encoding: a
//! reordered list is refused, never sorted. Every byte is part of the canonical
//! header, so it is input to the key schedule and checked by the payload cipher.
//!
//! Design: the adaptive switch, version 2, part 3 ("The record a capsule carries").

use crate::catalogue::AlgorithmId;
use crate::error::{Error, Result};

/// What a capsule is for and how long it lives: which rule it answers to. Wire form:
/// one byte; the numbers are stored and never move. The leaf stamps and compares the
/// class; which class a capsule has is worked out above the leaf, from the purpose
/// and the recipient's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum CapsuleClass {
    /// Written into backups and held by others for years.
    KeptForYears = 1,
    /// Sealed to another machine of the same Owner, or to a key that lives for one
    /// session.
    BetweenYourMachines = 2,
    /// Sealed to a key that another party published.
    ToSomeoneElse = 3,
}

impl CapsuleClass {
    /// Every class, in the order of the wire numbers.
    pub const ALL: [CapsuleClass; 3] = [
        Self::KeptForYears,
        Self::BetweenYourMachines,
        Self::ToSomeoneElse,
    ];

    /// The class of this wire byte, or [`Error::UnknownClass`].
    pub fn from_wire(byte: u8) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|class| *class as u8 == byte)
            .ok_or(Error::UnknownClass(byte))
    }

    /// The stored name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::KeptForYears => "kept-for-years",
            Self::BetweenYourMachines => "between-your-machines",
            Self::ToSomeoneElse => "to-someone-else",
        }
    }
}

/// Length of a key record reference: the first 16 bytes of the digest of the
/// recipient's signed key record for the part's algorithm.
pub const KEY_RECORD_REFERENCE_LEN: usize = 16;

/// One part of a capsule in the list form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapsulePart {
    pub algorithm: AlgorithmId,
    /// Which of the recipient's signed key records this part was sealed to.
    pub key_record: [u8; KEY_RECORD_REFERENCE_LEN],
    /// What the part put into the capsule; its length is the catalogue's for the id.
    pub encapsulation: Vec<u8>,
}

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

use crate::catalogue::{self, Algorithm, AlgorithmFacts, AlgorithmId};
use crate::codec::{Reader, check_len};
use crate::error::{Error, Result};
use crate::suite::SuiteId;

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

/// The most parts one capsule may carry.
pub const MAX_PARTS: usize = 8;

/// Bytes of framing before each part's encapsulation: the algorithm id, the key
/// record reference and the length.
const PART_FRAMING_LEN: usize = 2 + KEY_RECORD_REFERENCE_LEN + 4;

/// The most bytes the exchange field of a header takes in the list form: every row of
/// the engine's catalogue once, since a list names an id at most once.
pub(super) const LIST_FIELD_MAX: usize = {
    let rows = &catalogue::ROWS;
    assert!(rows.len() <= MAX_PARTS, "more rows than a list has places");
    let mut len = 2 + 1 + 1;
    let mut i = 0;
    while i < rows.len() {
        len += PART_FRAMING_LEN + rows[i].facts.sizes.encapsulation;
        i += 1;
    }
    len
};

/// The record a capsule in the list form carries: its class and its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapsuleList {
    pub class: CapsuleClass,
    /// 1 to [`MAX_PARTS`] parts, in rising order of algorithm id, each id once.
    pub parts: Vec<CapsulePart>,
}

impl CapsuleList {
    /// The exchange id every capsule in the list form is written under.
    pub const EXCHANGE: SuiteId = SuiteId::KEM_PART_LIST_V1;

    /// Refuses a capsule whose stamped class is not the one its reader worked out
    /// from the purpose and the recipient's role. The reader calls this before any
    /// key is touched.
    pub fn require_class(&self, expected: CapsuleClass) -> Result<()> {
        if self.class == expected {
            Ok(())
        } else {
            Err(Error::ClassMismatch {
                expected,
                found: self.class,
            })
        }
    }

    /// The count and the law of the list: 1 to [`MAX_PARTS`] parts, every id known,
    /// in rising order, none twice, every encapsulation of its row's length. `extra`
    /// are parts the caller hands in beside the engine's catalogue; a row is never
    /// replaced by one.
    pub fn check(&self, extra: &[Algorithm<'_>]) -> Result<()> {
        check_count(self.parts.len())?;
        let mut before = None;
        for part in &self.parts {
            let facts = known(part.algorithm, extra)?;
            check_order(before.replace(part.algorithm), part.algorithm)?;
            check_encapsulation(&facts, part.encapsulation.len())?;
        }
        Ok(())
    }

    /// The canonical bytes after the exchange id. The caller has checked the list.
    pub(super) fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.class as u8);
        out.push(u8::try_from(self.parts.len()).unwrap_or(u8::MAX));
        for part in &self.parts {
            out.extend_from_slice(&part.algorithm.0.to_be_bytes());
            out.extend_from_slice(&part.key_record);
            let len = u32::try_from(part.encapsulation.len()).unwrap_or(u32::MAX);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(&part.encapsulation);
        }
    }

    /// Reads the bytes after the exchange id, refusing at the first field that breaks
    /// the list's law. A part's length is compared with its row's before a byte of
    /// the encapsulation is read or copied.
    pub(super) fn decode(r: &mut Reader<'_>, extra: &[Algorithm<'_>]) -> Result<Self> {
        let class = CapsuleClass::from_wire(r.u8("capsule class")?)?;
        let count = usize::from(r.u8("part count")?);
        check_count(count)?;
        let mut parts = Vec::with_capacity(count);
        let mut before = None;
        for _ in 0..count {
            let algorithm = AlgorithmId(r.u16("part algorithm")?);
            let facts = known(algorithm, extra)?;
            check_order(before.replace(algorithm), algorithm)?;
            let key_record = r.array::<KEY_RECORD_REFERENCE_LEN>("part key record")?;
            let len = r.u32("part length")? as usize;
            check_encapsulation(&facts, len)?;
            parts.push(CapsulePart {
                algorithm,
                key_record,
                encapsulation: r.take(len, "part encapsulation")?.to_vec(),
            });
        }
        Ok(Self { class, parts })
    }
}

fn check_count(count: usize) -> Result<()> {
    if (1..=MAX_PARTS).contains(&count) {
        Ok(())
    } else {
        Err(Error::PartCount {
            count,
            max: MAX_PARTS,
        })
    }
}

/// A list has one encoding: a reordered list is refused, never sorted.
fn check_order(before: Option<AlgorithmId>, next: AlgorithmId) -> Result<()> {
    match before {
        Some(before) if before == next => Err(Error::PartRepeated(next.0)),
        Some(before) if before > next => Err(Error::PartsOutOfOrder),
        _ => Ok(()),
    }
}

fn check_encapsulation(facts: &AlgorithmFacts, len: usize) -> Result<()> {
    let exact = facts.sizes.encapsulation;
    check_len("part encapsulation", len, exact, exact)
}

/// The facts of an id: the engine's row, else a part the caller handed in.
fn known(id: AlgorithmId, extra: &[Algorithm<'_>]) -> Result<AlgorithmFacts> {
    catalogue::facts_of(id).copied().or_else(|unknown| {
        extra
            .iter()
            .find(|part| part.facts.id == id)
            .map(|part| part.facts)
            .ok_or(unknown)
    })
}

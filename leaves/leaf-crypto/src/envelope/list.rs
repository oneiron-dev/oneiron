//! The capsule as a list of parts: the list form of the header's exchange field.
//!
//! Under the one reserved exchange id [`SuiteId::KEM_PART_LIST_V1`] the header
//! carries, in place of the fixed pair of `0x0101`:
//!
//! `class (1) || count (1) || extent (4) || count x ( algorithm id (2) || key record
//! reference (16) || length (4) || encapsulation (length) )`
//!
//! with the parts in rising order of algorithm id. The extent is the number of bytes
//! all the parts take; the counted parts must use it up exactly, so the count alone
//! never says where the list ends and what follows it is never read as a part. A list has one encoding: a
//! reordered list is refused, never sorted. Every byte is part of the canonical
//! header, so it is input to the key schedule and checked by the payload cipher.
//!
//! Design: the adaptive switch, version 2, part 3 ("The record a capsule carries").

use crate::catalogue::{self, Algorithm, AlgorithmFacts, AlgorithmId};
use crate::codec::Reader;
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

/// Bytes of framing before each part's encapsulation: the algorithm id, the key
/// record reference and the length.
const PART_FRAMING_LEN: usize = 2 + KEY_RECORD_REFERENCE_LEN + 4;

/// The most bytes the exchange field of a header takes in the list form: every row of
/// the engine's catalogue once, since a list names an id at most once.
pub(super) const LIST_FIELD_MAX: usize = {
    let rows = &catalogue::ROWS;
    assert!(
        rows.len() <= u8::MAX as usize,
        "more rows than a list count byte holds"
    );
    let mut len = 2 + 1 + 1 + 4;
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
    /// Non-empty list of parts, in rising order of algorithm id, each id once.
    pub parts: Vec<CapsulePart>,
}

impl CapsuleList {
    /// The exchange id every capsule in the list form is written under.
    pub const EXCHANGE: SuiteId = SuiteId::KEM_PART_LIST_V1;

    /// Refuses a capsule whose stamped class is not the one its reader worked out
    /// from the purpose and the recipient's role. The reader calls this before any
    /// key is touched.
    pub fn require_class(&self, expected: CapsuleClass) -> Result<()> {
        require_class(self.class, expected)
    }

    /// The count and the law of the list: 1 to 255 parts (one wire count byte), every id known,
    /// in rising order, none twice, every encapsulation of its row's length. `extra`
    /// are stand-ins of this crate's own tests beside the engine's catalogue; a row
    /// is never replaced by one, and a part a caller made is not looked at.
    pub fn check(&self, extra: &[Algorithm<'_>]) -> Result<()> {
        self.check_by(&|id| handed_in(extra, id))
    }

    /// [`Self::check`] with the parts beside the catalogue as a look-up.
    pub(super) fn check_by(&self, extra: Extra<'_>) -> Result<()> {
        check_count(self.parts.len())?;
        let mut before = None;
        for part in &self.parts {
            let facts = known(part.algorithm, extra)?;
            check_order(before.replace(part.algorithm), part.algorithm)?;
            facts.check_encapsulation(part.encapsulation.len())?;
        }
        Ok(())
    }

    /// The bytes all the parts take: the list's extent.
    fn extent(&self) -> usize {
        let part = |part: &CapsulePart| PART_FRAMING_LEN + part.encapsulation.len();
        self.parts.iter().map(part).sum()
    }

    /// The canonical bytes after the exchange id. The caller has checked the list.
    pub(super) fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.class as u8);
        out.push(u8::try_from(self.parts.len()).unwrap_or(u8::MAX));
        out.extend_from_slice(
            &u32::try_from(self.extent())
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        );
        for part in &self.parts {
            out.extend_from_slice(&part.algorithm.0.to_be_bytes());
            out.extend_from_slice(&part.key_record);
            let len = u32::try_from(part.encapsulation.len()).unwrap_or(u32::MAX);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(&part.encapsulation);
        }
    }

    /// Judges the bytes after the exchange id without copying one: the class (and
    /// the class its reader worked out, when the reader hands it in), the count, the
    /// extent, then every part's id, order, repeat and length, refusing at the first
    /// field that breaks the list's law. A part's length is compared with its row's
    /// before a byte of the encapsulation is read. The counted parts must use up the
    /// extent exactly ([`Error::PartListExtent`]). What comes back borrows the bytes;
    /// [`AcceptedList::copy`] makes the list of it.
    pub(super) fn accept<'a>(
        r: &mut Reader<'a>,
        extra: Extra<'_>,
        expected: Option<CapsuleClass>,
    ) -> Result<AcceptedList<'a>> {
        let class = CapsuleClass::from_wire(r.u8("capsule class")?)?;
        if let Some(expected) = expected {
            require_class(class, expected)?;
        }
        let count = usize::from(r.u8("part count")?);
        check_count(count)?;
        let mut left = r.u32("part list extent")? as usize;
        let start = r.position();
        let mut before = None;
        for _ in 0..count {
            if left < PART_FRAMING_LEN {
                return Err(Error::PartListExtent);
            }
            let algorithm = AlgorithmId(r.u16("part algorithm")?);
            let facts = known(algorithm, extra)?;
            check_order(before.replace(algorithm), algorithm)?;
            let _key_record = r.take(KEY_RECORD_REFERENCE_LEN, "part key record")?;
            let len = r.u32("part length")? as usize;
            facts.check_encapsulation(len)?;
            left = (left - PART_FRAMING_LEN)
                .checked_sub(len)
                .ok_or(Error::PartListExtent)?;
            let _encapsulation = r.take(len, "part encapsulation")?;
        }
        if left != 0 {
            return Err(Error::PartListExtent);
        }
        Ok(AcceptedList {
            class,
            count,
            bytes: r.slice_from(start),
        })
    }
}

/// A list that passed [`CapsuleList::accept`], still borrowing the bytes it was read
/// from: nothing has been allocated or copied for it.
#[derive(Clone, Copy, Debug)]
pub(super) struct AcceptedList<'a> {
    class: CapsuleClass,
    count: usize,
    /// Verified bytes of the `count` parts (length equals the list's extent).
    bytes: &'a [u8],
}

impl<'a> AcceptedList<'a> {
    pub(super) fn class(&self) -> CapsuleClass {
        self.class
    }

    fn entries(&self) -> impl Iterator<Item = (AlgorithmId, &'a [u8], &'a [u8])> + 'a {
        let mut rest = self.bytes;
        let mut left = self.count;
        std::iter::from_fn(move || {
            if left == 0 {
                return None;
            }
            left -= 1;
            let algorithm = AlgorithmId(u16::from_be_bytes([rest[0], rest[1]]));
            let len_at = 2 + KEY_RECORD_REFERENCE_LEN;
            let key_record = &rest[2..len_at];
            let len = u32::from_be_bytes([
                rest[len_at],
                rest[len_at + 1],
                rest[len_at + 2],
                rest[len_at + 3],
            ]) as usize;
            let encap_end = PART_FRAMING_LEN + len;
            let encapsulation = &rest[PART_FRAMING_LEN..encap_end];
            rest = &rest[encap_end..];
            Some((algorithm, key_record, encapsulation))
        })
    }

    /// The algorithm of each part, in the order the bytes carry them.
    pub(super) fn algorithms(&self) -> impl Iterator<Item = AlgorithmId> + '_ {
        self.entries().map(|(algorithm, _, _)| algorithm)
    }

    /// The accepted list as a value of its own.
    pub(super) fn copy(&self) -> CapsuleList {
        let part = |(algorithm, key_record, encapsulation): (AlgorithmId, &[u8], &[u8])| {
            let mut reference = [0u8; KEY_RECORD_REFERENCE_LEN];
            reference.copy_from_slice(key_record);
            CapsulePart {
                algorithm,
                key_record: reference,
                encapsulation: encapsulation.to_vec(),
            }
        };
        CapsuleList {
            class: self.class,
            parts: self.entries().map(part).collect(),
        }
    }
}

fn require_class(found: CapsuleClass, expected: CapsuleClass) -> Result<()> {
    if found == expected {
        Ok(())
    } else {
        Err(Error::ClassMismatch { expected, found })
    }
}

pub(super) fn check_count(count: usize) -> Result<()> {
    let max = usize::from(u8::MAX);
    if (1..=max).contains(&count) {
        Ok(())
    } else {
        Err(Error::PartCount { count, max })
    }
}

/// A list has one encoding: a reordered list is refused, never sorted.
pub(super) fn check_order(before: Option<AlgorithmId>, next: AlgorithmId) -> Result<()> {
    match before {
        Some(before) if before == next => Err(Error::PartRepeated(next.0)),
        Some(before) if before > next => Err(Error::PartsOutOfOrder),
        _ => Ok(()),
    }
}

/// The facts of the parts a caller holds beside the engine's catalogue, by id: a
/// reader's handed-in parts, or the parts a sender seals to.
pub(super) type Extra<'a> = &'a dyn Fn(AlgorithmId) -> Option<AlgorithmFacts>;

/// The facts of `id` among the parts a caller handed in: a stand-in of this crate's
/// own tests. A part a caller made is not looked at, so its id stays unknown.
pub(super) fn handed_in(extra: &[Algorithm<'_>], id: AlgorithmId) -> Option<AlgorithmFacts> {
    let stands_in = |part: &&Algorithm<'_>| part.facts.id == id && part.is_stand_in();
    let part = extra.iter().find(stands_in)?;
    Some(part.facts)
}

/// The facts of an id: the engine's row, else a part the caller holds.
fn known(id: AlgorithmId, extra: Extra<'_>) -> Result<AlgorithmFacts> {
    catalogue::facts_of(id)
        .copied()
        .or_else(|unknown| extra(id).ok_or(unknown))
}

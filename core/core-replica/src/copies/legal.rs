//! The sealed copy for a legal order: "a sealed, separate hold store" with exactly what the order
//! covers (ARCH-0038 `#legal-hold-clone-ruling`). It has no way back in: no function of this crate
//! takes one, and it cannot be read back as a saved image or an archive. It pins nothing in the
//! vault: an erase still reaches the live rows ("it does not pin the vault's live, cached or
//! archived copies against erase").

use super::rows::{LegalCopyRecord, legal_copy_draft};
use super::{COPY_BACK_LIFE, CopyBackMove, CopyBackState, WholeView, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_secret::FileKey;
use core_rows::store::{Batch, Expected, Row, RowKey};
use std::collections::BTreeSet;
use std::fmt;

pub const PURPOSE_LEGAL_COPY: Purpose = Purpose::new("replica.legal_copy");

/// What a legal order covers: rows by key, and every row inside one of its places ("the ordered
/// records or partitions"). Who may make the copy is the order's rule, judged at the Gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalOrder {
    pub order: Id,
    pub rows: BTreeSet<RowKey>,
    pub places: Vec<Place>,
}

impl LegalOrder {
    fn covers(&self, key: &RowKey, row: &Row) -> bool {
        self.rows.contains(key) || self.places.iter().any(|p| row.place.is_inside(p))
    }
}

/// The sealed copy. Its fields are private and it has no reader: the bytes go to the separate
/// store whose key sealed them, and nothing in the core turns them back into rows.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedCopyForLegalOrder {
    order: Id,
    made: Moment,
    rows: u64,
    content: Id,
    sealed: Vec<u8>,
}

impl SealedCopyForLegalOrder {
    pub fn order(&self) -> Id {
        self.order
    }
    pub fn made(&self) -> Moment {
        self.made
    }
    pub fn rows(&self) -> u64 {
        self.rows
    }
    pub fn content(&self) -> Id {
        self.content
    }
    /// The sealed bytes, for the separate hold store.
    pub fn sealed(&self) -> &[u8] {
        &self.sealed
    }
}

impl fmt::Debug for SealedCopyForLegalOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SealedCopyForLegalOrder(order {}, {} rows, {} bytes)", self.order.short(), self.rows, self.sealed.len())
    }
}

/// Makes the sealed copy: exactly the rows the order covers, of any kind, bytes untouched, sealed
/// under the key of the separate hold store. The batch writes only Replica's record of it (the
/// order, the count, a fingerprint), never its content.
pub fn make_sealed_copy(view: &dyn WholeView, order: &LegalOrder, hold_key: &FileKey, now: Moment) -> Result<(SealedCopyForLegalOrder, Batch), Refusal> {
    COPY_BACK_LIFE.go(CopyBackState::SealedCopyForLegalOrder, CopyBackMove::Make, CopyBackState::KeptApart)?;
    let rows: Vec<(RowKey, Row)> = view.every_row().into_iter().filter(|(k, r)| order.covers(k, r)).collect();
    if rows.is_empty() {
        return Err(Refusal::new(words::ORDER_COVERS_NOTHING, "the order covers no row of this vault"));
    }
    let plain = postcard::to_allocvec(&(order.order, rows.clone())).expect("a legal copy encodes");
    let sealed = hold_key.seal(0, &plain);
    let content = Id::of(PURPOSE_LEGAL_COPY, &[&sealed]);
    let copy = SealedCopyForLegalOrder { order: order.order, made: now, rows: rows.len() as u64, content, sealed };
    let record = LegalCopyRecord { order: order.order, made: now, rows: copy.rows, content };
    let draft = legal_copy_draft(&record);
    Ok((copy, Batch::new().expect(draft.key.clone(), Expected::Absent).put(draft)))
}

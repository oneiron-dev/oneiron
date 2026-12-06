//! The sealed copy for a legal order: "a sealed, separate hold store" with exactly what the order
//! covers (ARCH-0038 `#legal-hold-clone-ruling`). It has no way back in: no function of this crate
//! takes one, and it cannot be read back as a saved image or an archive. It pins nothing in the
//! vault: an erase still reaches the live rows ("it does not pin the vault's live, cached or
//! archived copies against erase").
//!
//! Sealed for the Owner alone (the owner's ruling of 1 Dec 2026: "a sealed row is sealed from
//! everyone else, and the Owner opens it"): the machine that makes the copy holds only the Owner's
//! public key ([`SealForOwner`]) and cannot open what it sealed; no file key of a store seals it.
// PORTED FROM crates/oneiron-crypto/src/legal_clone.rs @ fc850abbb26 (public-recipient encryption: "the collector holds only the host order's public key"; the binding of the order and the source vault, never in clear) and crates/oneiron/src/deletion/legal_hold/clone/artifact.rs (FIX 13863: the hold is a clone, LEGAL-HOLD-USE = B). The recipient is the Owner, by the ruling above, not a host's per-order key. FIX 13866, 13867 and 21898 (the host's live capture over a connection, its outbox and final drain) fall away: no transport in the core, and a clone captures once.

use super::rows::{LegalCopyRecord, legal_copy_draft};
use super::{COPY_BACK_LIFE, CopyBackMove, CopyBackState, WholeView, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, Row, RowKey};
use crate::unit::{RowBefore, RowForm, RowWithReaders};
use std::collections::BTreeSet;
use std::fmt;

pub const PURPOSE_LEGAL_COPY: Purpose = Purpose::new("replica.legal_copy");
pub const PURPOSE_LEGAL_COPY_BINDING: Purpose = Purpose::new("replica.legal_copy_binding");

/// Secret's seal for the Owner's public receiving key: `plain` sealed under a fresh key wrapped for
/// the Owner, bound to `binding`. The maker holds no key that opens it. The Gate hands it in.
// TRIAL[join-secret-seal]: Secret's `seal_for_machine` over the Owner's receiving key (hand-in b05-1); until it is merged the Gate (or a test) implements this.
pub trait SealForOwner {
    fn seal_for_owner(&self, binding: &[u8], plain: &[u8]) -> Result<Vec<u8>, Refusal>;
}

/// What a legal copy's seal binds: the order and the copy it was taken from, so a copy opened under
/// another order's or another source's binding does not open.
pub fn legal_copy_binding(order: Id, source: Id) -> Vec<u8> {
    Id::of(PURPOSE_LEGAL_COPY_BINDING, &[&order.to_stored(), &source.to_stored()]).to_stored().to_vec()
}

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
    /// The storage id of the copy it was taken from.
    source: Id,
    made: Moment,
    rows: u64,
    content: Id,
    sealed: Vec<u8>,
}

impl SealedCopyForLegalOrder {
    pub fn order(&self) -> Id {
        self.order
    }
    /// What the Owner opens it with, beside the sealed bytes ([`legal_copy_binding`]).
    pub fn binding(&self) -> Vec<u8> {
        legal_copy_binding(self.order, self.source)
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

/// The first byte of the plain rows of a legal copy at least one of whose rows names readers (the served floor): every
/// row is then written with its readers ALWAYS, positionally. A copy whose rows name none is written in the layout of a
/// build from before, byte for byte, which begins with the length of the order's id (33) and never with this byte; a
/// build from before reads this byte as that length and refuses the copy, so no held row opens there as open.
pub const LEGAL_COPY_FORMAT_NAMES_READERS: u8 = 2;

fn legal_copy_plain(order: Id, rows: &[(RowKey, Row)]) -> Vec<u8> {
    if rows.iter().any(|(_, r)| r.readers.is_some()) {
        let rows: Vec<(RowKey, RowWithReaders)> = rows.iter().map(|(k, r)| (k.clone(), RowWithReaders::of(r))).collect();
        [vec![LEGAL_COPY_FORMAT_NAMES_READERS], postcard::to_allocvec(&(order, rows)).expect("a legal copy encodes")].concat()
    } else {
        let rows: Vec<(RowKey, RowBefore)> = rows.iter().map(|(k, r)| (k.clone(), RowBefore::of(r))).collect();
        postcard::to_allocvec(&(order, rows)).expect("a legal copy encodes")
    }
}

/// The order and the rows of a legal copy's plain bytes, once the Owner has opened its seal: a copy of a build from
/// before, or one whose rows name readers ([`LEGAL_COPY_FORMAT_NAMES_READERS`]), each row with its readers. Bytes in
/// neither layout are refused (`replica.legal_copy_unreadable`). It opens no seal and reaches no store.
pub fn read_legal_copy(plain: &[u8]) -> Result<(Id, Vec<(RowKey, Row)>), Refusal> {
    fn read<R: RowForm + serde::de::DeserializeOwned>(plain: &[u8]) -> Option<(Id, Vec<(RowKey, Row)>)> {
        let (order, rows) = postcard::from_bytes::<(Id, Vec<(RowKey, R)>)>(plain).ok()?;
        Some((order, rows.into_iter().map(|(k, r)| (k, r.into_row())).collect()))
    }
    match plain.split_first() {
        // The one way this build writes it: only a copy a row of which names readers.
        Some((&LEGAL_COPY_FORMAT_NAMES_READERS, rest)) => read::<RowWithReaders>(rest).filter(|(_, rows)| rows.iter().any(|(_, r)| r.readers.is_some())),
        _ => read::<RowBefore>(plain),
    }
    .ok_or_else(|| Refusal::new(words::LEGAL_COPY_UNREADABLE, "the legal copy's rows do not read"))
}

/// Makes the sealed copy: exactly the rows the order covers, of any kind, bytes untouched, sealed
/// for the Owner alone ([`SealForOwner`]), bound to the order and this copy. The batch writes only
/// Replica's record of it (the order, the count, a fingerprint), never its content.
pub fn make_sealed_copy(view: &dyn WholeView, order: &LegalOrder, seal: &dyn SealForOwner, now: Moment) -> Result<(SealedCopyForLegalOrder, Batch), Refusal> {
    COPY_BACK_LIFE.go(CopyBackState::SealedCopyForLegalOrder, CopyBackMove::Make, CopyBackState::KeptApart)?;
    let rows: Vec<(RowKey, Row)> = view.every_row().into_iter().filter(|(k, r)| order.covers(k, r)).collect();
    if rows.is_empty() {
        return Err(Refusal::new(words::ORDER_COVERS_NOTHING, "the order covers no row of this vault"));
    }
    let source = core_rows::store::read_storage_id(view).ok_or_else(|| Refusal::new(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let plain = legal_copy_plain(order.order, &rows);
    let sealed = seal.seal_for_owner(&legal_copy_binding(order.order, source), &plain)?;
    let content = Id::of(PURPOSE_LEGAL_COPY, &[&sealed]);
    let copy = SealedCopyForLegalOrder { order: order.order, source, made: now, rows: rows.len() as u64, content, sealed };
    let record = LegalCopyRecord { order: order.order, made: now, rows: copy.rows, content };
    let draft = legal_copy_draft(&record);
    Ok((copy, Batch::new().expect(draft.key.clone(), Expected::Absent).put(draft)))
}

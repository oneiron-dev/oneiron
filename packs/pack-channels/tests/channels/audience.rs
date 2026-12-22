//! Sentence 5, the level and the source of a turn, AS FAR AS THIS PACK PROVES IT: a turn that Memory gives to
//! fewer readers than the thread's place has is not sent to the thread's contacts. The Gate's own judgment of the
//! audience a send reaches is not built (request CHAN-R4); until it stands the send fails closed.
//!
//! The turns here are written by a test pack: the notes pack writes one level and names no source.

use super::platform::{Taken, table_taken};
use super::*;

const PUT: Name = Name::new("turn-writer.put");

/// The requests the platform took and the delivery rows that stand.
fn left(vault: &mut Vault) -> (usize, usize) {
    (vault.rows_of::<Taken>(&table_taken("test-platform")).len(), deliveries(vault).len())
}

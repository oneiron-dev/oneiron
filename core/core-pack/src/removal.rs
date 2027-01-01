//! Removal and route closure belong to one write (PK-7). Every held version counts, since
//! routes may still use a port from an older pin. [`route_open`] checks the catalogue in the
//! call's own view even before the verb table has been rebuilt.
use crate::catalogue::{CatalogueRow, PACK_LIFE, PackMove, PackState, WORK_REBUILD_VERB_TABLE, row_key, write};
use crate::declaration::{ContentHash, Pin};
use crate::words;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, Row};
use std::collections::BTreeSet;

/// What a removal writes and what it halts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub batch: Batch,
    /// The ports the pack offered or filled under any declaration the row held, in name order.
    pub halted: Vec<Name>,
}

/// Takes the pack of `row` out. `live` is the held declarations with rows of their kinds in the act's view
/// ([`crate::catalogue::live_held`]). A candidate whose row holds no live declaration leaves no row; any other row
/// stays, `Removed`, holding its declarations for as long as rows of their kinds may remain (PK1). A reinstall into a
/// candidate carries the bytes of the pins before it, and a replace keeps the bytes rows are read by: a candidate's
/// removal keeps them while those rows remain.
pub fn removal(found: &Row, mut row: CatalogueRow, live: &BTreeSet<ContentHash>, place: Place) -> Result<Removal, Refusal> {
    let mut halted = BTreeSet::new();
    for hash in row.held.keys() {
        let decl = row.declaration(hash)?;
        halted.extend(decl.ports_offered.iter().map(|p| p.name.clone()));
        halted.extend(decl.ports_filled.iter().cloned());
    }
    let pack = row.name().clone();
    let batch = match row.state {
        PackState::Candidate | PackState::RefusedCandidate if !row.held.keys().any(|h| live.contains(h)) => {
            PACK_LIFE.go(row.state, PackMove::Remove, PackState::Absent)?;
            let key = row_key(&pack);
            Batch::new().expect(key.clone(), Expected::Version(found.version())).delete(key).owe(WORK_REBUILD_VERB_TABLE, pack.as_str().as_bytes())
        }
        state => {
            row.state = PACK_LIFE.go(state, PackMove::Remove, PackState::Removed)?;
            row.gives.clear();
            row.release_upgrade(live);
            write(Some(found), &mut row, place, true)
        }
    };
    Ok(Removal { batch, halted: halted.into_iter().collect() })
}

/// Whether a route through a pack (a port it offers or fills) is open, judged on the pack's catalogue row as read in
/// the call's own view and the pin the tables of this call were built from: open only while the row is active with
/// exactly that pin in force. A removal, a switch-off or a new pin closes it in the write that makes it (PK6, PK7).
pub fn route_open(row: Option<&CatalogueRow>, built_from: &Pin) -> Result<(), Refusal> {
    let halted = |why: String| Err(Refusal::new(words::ROUTE_HALTED, why));
    match row {
        None => halted(format!("the pack {} is not installed in this vault", built_from.name)),
        Some(row) if row.state != PackState::Active => halted(format!("the pack {} is {:?}: its routes are halted", built_from.name, row.state)),
        Some(row) if row.pin_in_force().as_ref() != Some(built_from) => {
            halted(format!("the pack {} has another pin in force than the one this call was built from", built_from.name))
        }
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod live_bytes_tests;
#[cfg(test)]
mod tests;

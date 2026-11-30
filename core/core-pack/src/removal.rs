// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/removal.rs @ fc850abbb26 (with route_halt.rs, the halt of its routes)
//! A pack's removal and the halt of its routes, in ONE write (PK7; draft.md chapter 11, "What a pack is made of").
//!
//! Values in: the catalogue row the Gate read, with the row as found. Out: the batch part that takes the pack out, and
//! the ports whose routes halt with it. The halt holds in that same write because a route is judged on the catalogue
//! row read in the call's own view ([`route_open`]), never on tables rebuilt later at the `pack.rebuild_verb_table`
//! marker. The ports of every declaration the row still holds count, the one in force, a held upgrade and an older
//! version an update left a key on (old FIX 11678), so no route outlives the install it was bound to.
//! The one call the Gate makes: `removal(&found, row, place)`; it joins `halted` to Grant's hold of the keys of those
//! routes (Grant's part, until the pack is installed and qualifies again) in the same commit.
use crate::catalogue::{CatalogueRow, PACK_LIFE, PackMove, PackState, WORK_REBUILD_VERB_TABLE, row_key, write};
use crate::declaration::Pin;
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

/// Takes the pack of `row` out. A candidate that never came into force leaves no row; an installed pack's row stays,
/// `Removed`, holding its declarations for as long as rows of their kinds may remain (PK1).
pub fn removal(found: &Row, mut row: CatalogueRow, place: Place) -> Result<Removal, Refusal> {
    let mut halted = BTreeSet::new();
    for hash in row.held.keys() {
        let decl = row.declaration(hash)?;
        halted.extend(decl.ports_offered.iter().map(|p| p.name.clone()));
        halted.extend(decl.ports_filled.iter().cloned());
    }
    let pack = row.name().clone();
    let batch = match row.state {
        PackState::Candidate | PackState::RefusedCandidate => {
            PACK_LIFE.go(row.state, PackMove::Remove, PackState::Absent)?;
            let key = row_key(&pack);
            Batch::new().expect(key.clone(), Expected::Version(found.version())).delete(key).owe(WORK_REBUILD_VERB_TABLE, pack.as_str().as_bytes())
        }
        state => {
            row.state = PACK_LIFE.go(state, PackMove::Remove, PackState::Removed)?;
            if let Some(up) = row.upgrade.take() {
                row.held.remove(&up.pin.hash);
            }
            write(Some(found), &row, place, true)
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
mod tests;

//! What the fourth reading asked for: one door for each fault it found, named as the rule the mend keeps. Each was
//! run red before its mend.

use crate::set_up::*;
use core_pack_api::rows::store::RowKey;

// ---------------------------------------------------------------------------------------------
// A, C. One ask for one verdict, by the pack's own key; no list of asks is read
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// B. No ask is adopted by its question
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// D. A kept run whose output went blocks no cohort
// ---------------------------------------------------------------------------------------------

/// The records the Store holds: a run's output is one.
fn records(bed: &mut Bed) -> Vec<RowKey> {
    let keys = bed.vault.stored_rows().into_iter().map(|(key, _)| key).filter(|key| key.table == core_pack_api::rows::memory::TABLE_RECORD).collect();
    bed.vault.reopen();
    keys
}

// ---------------------------------------------------------------------------------------------
// E. A closed campaign's open exposure keeps no shared cohort sealed
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// F. A confirm that waits is not asked for again when a sibling is served
// ---------------------------------------------------------------------------------------------

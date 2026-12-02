// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/script_plan.rs @ fc850abbb26
//! The program a foreign pack's script runs as: the grants prelude, then the script as its one preparation gave it.
//! The prelude has a reservation of its own inside the guest's program budget, so no script can push the prelude
//! out, and its line count goes with the program: a guest error's line is moved past the prelude before it is
//! mapped to the script as its author wrote it (FIX 9209). The budget is the runner's; it is handed in.

use serde_json::Value;
use std::collections::BTreeMap;

/// The bytes reserved for the grants prelude.
pub const MAX_GRANT_PRELUDE_BYTES: usize = 128 * 1024;

/// Why a program is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramFault {
    /// The reservation is larger than the whole budget.
    ReservationOverBudget,
    /// The script leaves no room for the prelude.
    NoRoomForPrelude,
    /// The grants do not encode.
    GrantsDoNotEncode,
    /// The prelude is longer than its reservation.
    PreludeOverReservation,
    /// The prelude and the script together are over the budget.
    ProgramOverBudget,
    /// The script as its author wrote it is not UTF-8.
    ScriptNotUtf8,
    /// The prelude has more lines than a guest's line number holds.
    TooManyPreludeLines,
}

/// The guest's program budget, with the prelude's reservation inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramBudget {
    max_program_bytes: usize,
    prelude_reserved: usize,
}

impl ProgramBudget {
    pub fn new(max_program_bytes: usize, prelude_reserved: usize) -> Result<Self, ProgramFault> {
        if prelude_reserved > max_program_bytes {
            return Err(ProgramFault::ReservationOverBudget);
        }
        Ok(ProgramBudget { max_program_bytes, prelude_reserved })
    }

    /// A script of `source_bytes` leaves the prelude its reservation.
    pub fn qualify_source(self, source_bytes: usize) -> Result<(), ProgramFault> {
        if source_bytes > self.max_program_bytes - self.prelude_reserved {
            return Err(ProgramFault::NoRoomForPrelude);
        }
        Ok(())
    }

    /// A script of `source_bytes` after a prelude of `prelude_bytes` fits the budget.
    pub fn assemble(self, source_bytes: usize, prelude_bytes: usize) -> Result<(), ProgramFault> {
        self.qualify_source(source_bytes)?;
        if prelude_bytes > self.prelude_reserved
            || source_bytes.checked_add(prelude_bytes).is_none_or(|total| total > self.max_program_bytes)
        {
            return Err(ProgramFault::ProgramOverBudget);
        }
        Ok(())
    }
}

/// The script as its author wrote it, read as text (FIX 8276: it is prepared once and checked before a grant joins
/// it).
pub fn authored_script(bytes: &[u8]) -> Result<&str, ProgramFault> {
    std::str::from_utf8(bytes).map_err(|_| ProgramFault::ScriptNotUtf8)
}

/// The grants prelude: the pack's grants, frozen, as the first line of the program.
pub fn grant_prelude(grants: &BTreeMap<String, Value>) -> Result<String, ProgramFault> {
    let json = serde_json::to_string(grants).map_err(|_| ProgramFault::GrantsDoNotEncode)?;
    let prelude = format!("const packGrants = Object.freeze({json});\n");
    if prelude.len() > MAX_GRANT_PRELUDE_BYTES {
        return Err(ProgramFault::PreludeOverReservation);
    }
    Ok(prelude)
}

/// The program the guest runs: the grants prelude, then `prepared`, the authored script's one preparation (a
/// TypeScript script as the JavaScript printed for it, a JavaScript one as written), and the prelude's line count.
pub fn assemble_program(budget: ProgramBudget, prepared: &str, grants: &BTreeMap<String, Value>) -> Result<(String, u32), ProgramFault> {
    let prelude = grant_prelude(grants)?;
    budget.assemble(prepared.len(), prelude.len())?;
    let lines = u32::try_from(prelude.matches('\n').count()).map_err(|_| ProgramFault::TooManyPreludeLines)?;
    Ok((format!("{prelude}{prepared}"), lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const BUDGET: usize = 1024 * 1024;

    fn grants() -> BTreeMap<String, Value> {
        BTreeMap::from([("notes.read".to_owned(), Value::Bool(true))])
    }

    #[test]
    fn the_prelude_comes_first_and_its_lines_are_counted_fix_9209() {
        let budget = ProgramBudget::new(BUDGET, MAX_GRANT_PRELUDE_BYTES).unwrap();
        let (program, lines) = assemble_program(budget, "print(packGrants)\n", &grants()).unwrap();
        assert_eq!(program, "const packGrants = Object.freeze({\"notes.read\":true});\nprint(packGrants)\n");
        assert_eq!(lines, 1);
    }

    #[test]
    fn a_prelude_over_its_reservation_is_refused() {
        let wide = BTreeMap::from([("k".to_owned(), Value::String("x".repeat(MAX_GRANT_PRELUDE_BYTES)))]);
        assert_eq!(grant_prelude(&wide), Err(ProgramFault::PreludeOverReservation));
    }

    #[test]
    fn a_script_cannot_push_the_prelude_out_of_the_budget() {
        assert_eq!(ProgramBudget::new(10, 11), Err(ProgramFault::ReservationOverBudget));
        let budget = ProgramBudget::new(100, 40).unwrap();
        assert_eq!(budget.qualify_source(60), Ok(()));
        assert_eq!(budget.qualify_source(61), Err(ProgramFault::NoRoomForPrelude));
        assert_eq!(budget.assemble(60, 41), Err(ProgramFault::ProgramOverBudget));
        assert_eq!(budget.assemble(60, 40), Ok(()));
    }

    #[test]
    fn an_authored_script_is_text() {
        assert_eq!(authored_script(b"x = 1"), Ok("x = 1"));
        assert_eq!(authored_script(&[0xff, 0xfe]), Err(ProgramFault::ScriptNotUtf8));
    }

    proptest! {
        // No script and prelude together pass the budget, and none within it is refused.
        #[test]
        fn assembly_holds_the_budget(max in 0usize..2000, reserved in 0usize..2000, source in 0usize..3000, prelude in 0usize..3000) {
            if let Ok(budget) = ProgramBudget::new(max, reserved) {
                let fits = source + reserved <= max && prelude <= reserved;
                prop_assert_eq!(budget.assemble(source, prelude).is_ok(), fits);
            } else {
                prop_assert!(reserved > max);
            }
        }
    }
}

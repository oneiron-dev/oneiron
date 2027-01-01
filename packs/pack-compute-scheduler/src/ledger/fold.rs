//! What one balance owes at a moment: everything of ours that the provider's reading of it does not hold yet.
//!
//! COPY: the count of `pack_gpu_jobs::quote::credit::statement`. The two are held against each other, and against a
//! wide count of their own, in the tests. A pack depends on no other pack, so the rule stands twice until it has a
//! crate of its own. What the other one counts beside it is counted in [`super`] here, over the whole chain: the credit
//! and its floor, the processors, and that every entry is of this one balance.

use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Own,
    Independent,
    Retained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    Settled { at: Moment, amount: u64 },
    Held { kind: Kind, bound: u64 },
    Unreadable { kind: Kind, cap: Option<u64> },
}

/// Everything that is not in the reading yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statement {
    pub spent: u64,
    pub committed: u64,
    pub independent: u64,
    pub retained: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    Stale,
    Conflict,
    Unbounded,
    Overflow,
}

impl Statement {
    pub fn owed(&self) -> Option<u64> {
        let parts = [self.spent, self.committed, self.independent, self.retained];
        parts.into_iter().try_fold(0u64, u64::checked_add)
    }

    fn add(&mut self, charge: Charge, through: Moment) -> Result<(), Denial> {
        let (part, amount) = match charge {
            Charge::Settled { at, .. } if at <= through => return Ok(()),
            Charge::Settled { amount, .. } => (None, amount),
            Charge::Held { kind, bound } => (Some(kind), bound),
            Charge::Unreadable { kind, cap } => (Some(kind), cap.ok_or(Denial::Unbounded)?),
        };
        let part = match part {
            None => &mut self.spent,
            Some(Kind::Own) => &mut self.committed,
            Some(Kind::Independent) => &mut self.independent,
            Some(Kind::Retained) => &mut self.retained,
        };
        *part = part.checked_add(amount).ok_or(Denial::Overflow)?;
        Ok(())
    }
}

/// One charge for each effect. A settlement replaces its hold, also one the reading holds already; so a hold nobody
/// can read is priced only once every entry was seen. Of two denials the same one is told in whatever order the entries
/// came: a conflict first, then the first effect by its name that has no count.
fn reconcile<'a>(entries: &[(&'a str, Charge)]) -> Result<BTreeMap<&'a str, Charge>, Denial> {
    let (mut holds, mut settlements) = (BTreeMap::new(), BTreeMap::new());
    for (effect, charge) in entries {
        let book = match charge {
            Charge::Settled { .. } => &mut settlements,
            Charge::Held { .. } | Charge::Unreadable { .. } => &mut holds,
        };
        if *book.entry(*effect).or_insert(*charge) != *charge {
            return Err(Denial::Conflict);
        }
    }
    holds.append(&mut settlements);
    Ok(holds)
}

/// What is owed at `now` beside a reading of `as_of` that holds every charge up to and including `through`, each
/// effect counted at most once.
pub fn statement(
    (as_of, through): (Moment, Moment),
    entries: &[(&str, Charge)],
    max_age_ms: u64,
    now: Moment,
) -> Result<Statement, Denial> {
    let age = now.0.checked_sub(as_of.0).ok_or(Denial::Stale)?;
    if age > max_age_ms {
        return Err(Denial::Stale);
    }
    let mut stmt = Statement::default();
    for charge in reconcile(entries)?.into_values() {
        stmt.add(charge, through)?;
    }
    stmt.owed().ok_or(Denial::Overflow)?;
    Ok(stmt)
}

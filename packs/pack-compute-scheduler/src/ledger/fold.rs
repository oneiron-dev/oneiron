//! What one balance has left at a moment: the provider's reading, less everything that is not in it yet.
//!
//! COPY: `pack_gpu_jobs::quote::credit::statement`, without the quote that stands beside it there. The two are held
//! against each other, and against a wide count of their own, in the tests. A pack depends on no other pack, so the
//! rule stands twice until it has a crate of its own.

use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope<'a> {
    pub project: &'a str,
    pub account: &'a str,
    pub period: &'a str,
    pub unit: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot<'a> {
    pub scope: Scope<'a>,
    pub as_of: Moment,
    /// The credit is less every charge up to and including this moment.
    pub through: Moment,
    pub ends_at: Moment,
    pub credit: u64,
    pub vcpu_cap: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub max_age_ms: u64,
    pub margin_ms: u64,
    pub floor: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Own,
    Independent,
    Retained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    Settled {
        at: Moment,
        amount: u64,
    },
    Held {
        kind: Kind,
        bound: u64,
        vcpus: u32,
    },
    Unreadable {
        kind: Kind,
        cap: Option<u64>,
        vcpus: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub scope: Scope<'a>,
    pub effect: &'a str,
    pub charge: Charge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub credit: u64,
    pub spent: u64,
    pub committed: u64,
    pub independent: u64,
    pub retained: u64,
    pub floor: u64,
    /// Below 0 when what is owed and the floor are more than the credit.
    pub free: i128,
    pub used_vcpus: u32,
    pub vcpu_cap: u32,
    pub stop_at: Moment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    Scope,
    Unit,
    Stale,
    Conflict,
    Unbounded,
    Overflow,
    End,
}

impl Statement {
    /// Everything that is not in the reading yet.
    pub fn owed(&self) -> Option<u64> {
        let parts = [self.spent, self.committed, self.independent, self.retained];
        parts.into_iter().try_fold(0u64, u64::checked_add)
    }

    fn hold(&mut self, kind: Kind, amount: u64, vcpus: u32) -> Result<(), Denial> {
        let component = match kind {
            Kind::Own => &mut self.committed,
            Kind::Independent => &mut self.independent,
            Kind::Retained => &mut self.retained,
        };
        *component = component.checked_add(amount).ok_or(Denial::Overflow)?;
        self.used_vcpus = self.used_vcpus.checked_add(vcpus).ok_or(Denial::Overflow)?;
        Ok(())
    }

    fn deduct(&mut self, charge: Charge, through: Moment) -> Result<(), Denial> {
        match charge {
            Charge::Settled { at, .. } if at <= through => Ok(()),
            Charge::Settled { amount, .. } => {
                self.spent = self.spent.checked_add(amount).ok_or(Denial::Overflow)?;
                Ok(())
            }
            Charge::Held { kind, bound, vcpus } => self.hold(kind, bound, vcpus),
            Charge::Unreadable { kind, cap, vcpus } => {
                self.hold(kind, cap.ok_or(Denial::Unbounded)?, vcpus)
            }
        }
    }
}

fn same(scope: Scope<'_>, of: Scope<'_>) -> Result<(), Denial> {
    if (of.project, of.account, of.period) != (scope.project, scope.account, scope.period) {
        return Err(Denial::Scope);
    }
    if of.unit != scope.unit {
        return Err(Denial::Unit);
    }
    Ok(())
}

/// One charge for each effect. A settlement replaces its hold, also one the reading holds already; so a hold nobody
/// can read is priced only once every entry was seen.
fn reconcile<'a>(
    scope: Scope<'_>,
    entries: &[Entry<'a>],
) -> Result<BTreeMap<&'a str, Charge>, Denial> {
    let mut holds = BTreeMap::new();
    let mut settlements = BTreeMap::new();
    for entry in entries {
        same(scope, entry.scope)?;
        let book = match entry.charge {
            Charge::Settled { .. } => &mut settlements,
            Charge::Held { .. } | Charge::Unreadable { .. } => &mut holds,
        };
        if *book.entry(entry.effect).or_insert(entry.charge) != entry.charge {
            return Err(Denial::Conflict);
        }
    }
    holds.append(&mut settlements);
    Ok(holds)
}

/// One balance at `now`, each effect counted at most once.
pub fn statement(
    snapshot: &Snapshot<'_>,
    entries: &[Entry<'_>],
    policy: Policy,
    now: Moment,
) -> Result<Statement, Denial> {
    let scope = snapshot.scope;
    if [scope.project, scope.account, scope.period].contains(&"") {
        return Err(Denial::Scope);
    }
    if scope.unit.is_empty() {
        return Err(Denial::Unit);
    }
    let age = now.0.checked_sub(snapshot.as_of.0).ok_or(Denial::Stale)?;
    if age > policy.max_age_ms {
        return Err(Denial::Stale);
    }
    let stop = snapshot.ends_at.0.checked_sub(policy.margin_ms);
    let mut stmt = Statement {
        credit: snapshot.credit,
        spent: 0,
        committed: 0,
        independent: 0,
        retained: 0,
        floor: policy.floor,
        free: 0,
        used_vcpus: 0,
        vcpu_cap: snapshot.vcpu_cap,
        stop_at: Moment(stop.ok_or(Denial::End)?),
    };
    for charge in reconcile(scope, entries)?.into_values() {
        stmt.deduct(charge, snapshot.through)?;
    }
    let owed = stmt.owed().and_then(|owed| owed.checked_add(stmt.floor));
    stmt.free = i128::from(stmt.credit) - i128::from(owed.ok_or(Denial::Overflow)?);
    Ok(stmt)
}

//! Spendable credit for one project, account, period and unit, across all consumers.

use super::{Quote, quote};
use crate::forms::RentTerms;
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
    /// Credit already reflects settlements up to and including this moment.
    pub through: Moment,
    pub ends_at: Moment,
    pub credit: u64,
    pub vcpu_cap: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub max_age_ms: u64,
    pub margin_ms: u64,
    pub max_span_ms: u64,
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
    /// Negative when obligations and the floor exceed the snapshot credit.
    pub free: i128,
    pub used_vcpus: u32,
    pub vcpu_cap: u32,
    pub stop_at: Moment,
    project: String,
    account: String,
    period: String,
    unit: String,
    now: Moment,
    max_span_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    Scope,
    Unit,
    Stale,
    Conflict,
    Unbounded,
    Overflow,
    Funds,
    Quota,
    Span,
    End,
}

impl Statement {
    fn check_scope(&self, scope: Scope<'_>) -> Result<(), Denial> {
        if self.project != scope.project
            || self.account != scope.account
            || self.period != scope.period
        {
            return Err(Denial::Scope);
        }
        if self.unit != scope.unit {
            return Err(Denial::Unit);
        }
        Ok(())
    }

    // Keep both definitions until all replays have been checked. Even a settlement already
    // in the snapshot replaces its hold, so only price unreadable holds after this merge.
    fn reconcile<'a>(&self, entries: &[Entry<'a>]) -> Result<BTreeMap<&'a str, Charge>, Denial> {
        let mut holds = BTreeMap::new();
        let mut settlements = BTreeMap::new();
        for entry in entries {
            self.check_scope(entry.scope)?;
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

/// Fold one scoped book at `now`, counting each effect at most once.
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
    let stop = snapshot
        .ends_at
        .0
        .checked_sub(policy.margin_ms)
        .ok_or(Denial::End)?;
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
        stop_at: Moment(stop),
        project: scope.project.into(),
        account: scope.account.into(),
        period: scope.period.into(),
        unit: scope.unit.into(),
        now,
        max_span_ms: policy.max_span_ms,
    };
    for charge in stmt.reconcile(entries)?.into_values() {
        stmt.deduct(charge, snapshot.through)?;
    }
    let deductions = [stmt.spent, stmt.committed, stmt.independent, stmt.retained]
        .into_iter()
        .try_fold(stmt.floor, u64::checked_add)
        .ok_or(Denial::Overflow)?;
    stmt.free = i128::from(stmt.credit) - i128::from(deductions);
    Ok(stmt)
}

/// Admit a quote at the statement's clock. The quota, span, end and credit limits are inclusive.
pub fn allow(
    stmt: &Statement,
    scope: Scope<'_>,
    terms: &RentTerms,
    run_ms: u64,
    keep_ms: u64,
    vcpus: u32,
) -> Result<Quote, Denial> {
    stmt.check_scope(scope)?;
    let used = stmt.used_vcpus.checked_add(vcpus).ok_or(Denial::Overflow)?;
    if used > stmt.vcpu_cap {
        return Err(Denial::Quota);
    }
    if run_ms == 0 {
        return Err(Denial::Span);
    }
    let quoted = quote(terms, run_ms, keep_ms, stmt.now).ok_or(Denial::Overflow)?;
    if quoted.span_ms > stmt.max_span_ms {
        return Err(Denial::Span);
    }
    if quoted.ends_at > stmt.stop_at {
        return Err(Denial::End);
    }
    if i128::from(quoted.amount) > stmt.free {
        return Err(Denial::Funds);
    }
    Ok(quoted)
}

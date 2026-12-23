//! Home's trusted issuer for named inference sends (`Ports::named_issuer`): reads the vault's
//! signed provider limits (`budget.limits.read`) verified by the Gate, maps `IssuerFacts` field
//! for field onto `pack_budget_presets::policy::QueryContext`, and delegates the verdict to
//! `policy::show_amount` without adding a second verdict language or fallback cap.

use core_gate::Ports;
use core_gate::host::named::{ActiveUse, Facts, Issued, Issuer, IssuerFacts, Line, Verified};
use core_line::{Unit, UnitClass};
use core_pack_api::base::register::{Name, Refusal};
use pack_budget_presets::policy::{
    self, Class, LineKey, QueryContext, Scope, Shown, Snapshot, Use,
};
use pack_budget_presets::{verbs, words};
use std::sync::Arc;

/// Home's stateless issuer of named inference sends. Reads the verified `budget.limits.read`
/// snapshot on every admission so appended or tightened limits take effect immediately.
#[derive(Clone, Copy, Debug, Default)]
pub struct InferenceIssuer;

/// Installs Home's inference issuer on `ports`.
pub fn configure_ports(ports: &mut Ports) {
    ports.named_issuer = Some(Arc::new(InferenceIssuer));
}

impl Issuer for InferenceIssuer {
    fn reads(&self) -> Name {
        verbs::LIMITS_READ
    }

    fn issue(
        &self,
        read: &Verified,
        _facts: &Facts,
        issuer: &IssuerFacts,
    ) -> Result<Issued, Refusal> {
        let snapshot = decode_snapshot(read)?;
        let scope = map_scope(&issuer.line, issuer);
        let usage: Vec<Use> = issuer.active_uses.iter().map(map_use).collect();
        let query = QueryContext {
            scope: &scope,
            ancestors: &issuer.ancestors,
            at: issuer.at,
            line_cap: issuer.line.cap,
            usage: &usage,
        };
        let shown =
            policy::show_amount(&snapshot, &query, issuer.amount).map_err(policy_refusal)?;
        let active_limits = || shown.effective.iter().flat_map(|e| &e.change.limits);
        if active_limits().any(|l| l.kind == policy::Kind::Pause) {
            return Err(Refusal::new(
                core_line::words::OVER_CAP,
                format!(
                    "signed inference limits pause this scope: quote {} exceeds room 0 (shortfall {})",
                    shown.quote, shown.quote
                ),
            ));
        }
        if scope.line.class == Class::Cash
            && !active_limits().any(|l| l.kind == policy::Kind::Authority)
        {
            return Err(Refusal::new(
                core_line::words::OVER_CAP,
                format!(
                    "signed inference limits grant no Cash authority for this scope: quote {} exceeds room 0 (shortfall {})",
                    shown.quote, shown.quote
                ),
            ));
        }
        if !shown.allowed {
            let why = if let Some(room) = shown.room
                && shown.quote > room
            {
                let shortfall = shown.quote - room;
                format!(
                    "signed inference limits do not admit this send: quote {} exceeds room {} (shortfall {})",
                    shown.quote, room, shortfall
                )
            } else if shown.slots_left == Some(0) {
                format!(
                    "signed inference limits do not admit this send: no open slot (quote {}, shortfall 1 slot)",
                    shown.quote
                )
            } else {
                format!(
                    "signed inference limits do not admit this send (quote {})",
                    shown.quote
                )
            };
            return Err(Refusal::new(core_line::words::OVER_CAP, why));
        }
        issued_from(shown)
    }
}

fn decode_snapshot(read: &Verified) -> Result<Snapshot, Refusal> {
    if read.read != verbs::LIMITS_READ {
        return Err(Refusal::new(
            words::LIMITS_UNAUTHENTICATED,
            "verified read does not match budget.limits.read",
        ));
    }
    let (snapshot, tail) = postcard::take_from_bytes::<Snapshot>(&read.bytes).map_err(|_| {
        Refusal::new(
            words::LIMITS_INVALID,
            "verified limits snapshot is missing or malformed",
        )
    })?;
    if !tail.is_empty() {
        return Err(Refusal::new(
            words::LIMITS_INVALID,
            "verified limits snapshot carries trailing bytes",
        ));
    }
    Ok(snapshot)
}

fn map_class(class: UnitClass) -> Class {
    match class {
        UnitClass::Cash => Class::Cash,
        UnitClass::Credit => Class::Credit,
        UnitClass::ComputeSeconds => Class::ComputeSeconds,
    }
}

fn unit_class(class: &Class) -> UnitClass {
    match class {
        Class::Cash => UnitClass::Cash,
        Class::Credit => UnitClass::Credit,
        Class::ComputeSeconds => UnitClass::ComputeSeconds,
    }
}

fn map_line(line: &Line) -> LineKey {
    LineKey {
        provider: line.provider.clone(),
        payer: line.payer,
        class: map_class(line.class),
        unit: line.unit.clone(),
    }
}

fn map_scope(line: &Line, issuer: &IssuerFacts) -> Scope {
    Scope {
        line: map_line(line),
        place: issuer.place,
        account: issuer.account.clone(),
        person: issuer.person,
        tree: issuer.tree,
        project: issuer.project.clone(),
        purpose: issuer.purpose.clone(),
    }
}

fn map_use(active: &ActiveUse) -> Use {
    Use {
        key: active.key,
        scope: Scope {
            line: map_line(&active.line),
            place: active.place,
            account: active.account.clone(),
            person: active.person,
            tree: active.tree,
            project: active.project.clone(),
            purpose: active.purpose.clone(),
        },
        ancestors: active.ancestors.clone(),
        at: active.at,
        held: active.held,
        spent: active.spent,
        occupied: active.occupies_slot,
    }
}

fn issued_from(shown: Shown) -> Result<Issued, Refusal> {
    let evidence = postcard::to_allocvec(&shown).map_err(|_| {
        Refusal::new(
            words::LIMITS_INVALID,
            "could not encode policy decision evidence",
        )
    })?;
    Ok(Issued {
        scope: shown.scope.place,
        amount: shown.quote,
        unit: Unit::new(unit_class(&shown.scope.line.class), shown.scope.line.unit),
        evidence,
    })
}

fn policy_refusal(error: policy::Error) -> Refusal {
    let word = match error {
        policy::Error::Unauthenticated => words::LIMITS_UNAUTHENTICATED,
        policy::Error::Invalid => words::LIMITS_INVALID,
        policy::Error::Conflict => words::LIMITS_CONFLICT,
        policy::Error::Widening => words::LIMITS_WIDENING,
        policy::Error::WrongUnit => words::LIMITS_WRONG_UNIT,
        policy::Error::Overflow => words::LIMITS_OVERFLOW,
    };
    Refusal::new(
        word,
        format!("budget.limits: policy check failed ({error:?})"),
    )
}

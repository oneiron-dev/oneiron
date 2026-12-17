// PORTED FROM crates/oneiron/src/voice_call/reach.rs and crates/oneiron/src/phone_line/answer.rs @ fc850abbb26
//! What a caller may be told: the reach of a call, read in ONE place so a circle of trust can take its place later
//! (the brief's added section). PORT of old `voice_call/reach.rs` and `phone_line/answer.rs` (`CallReach`): the three
//! reaches; the reach in force is the meet of the reach at the answer and the reach of now, so a narrowing during a
//! call holds from that moment (PHONE-I6), and the agent's own wider Grant widens nothing (PHONE-I4). The filter
//! itself is Scope's (G31): this module decides which reach stands, never which row a read gives.
// CHOICE[phone-2]: the caller's reach is Scope's, not a filter here. Design choice 3: the old filter's 256 documents,
// depth 4 and 64 steps are not carried: `phone.reach` is a name.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SettingPlace, SlotStanding, Source, Value, ValueInForce};
use std::collections::BTreeSet;

/// The default: the caller's own history with this line (old `PhoneReach::Default`).
pub const CALLER_HISTORY: Name = Name::new("caller_history");
/// Everything the line's agent reads (old `PhoneReach::WholeVault`).
pub const WHOLE_VAULT: Name = Name::new("whole_vault");

/// An item read can fall back to a wider place. Only this line's own row can widen its reach.
pub fn for_line(found: Option<&ValueInForce>, line: Id) -> Name {
    match found {
        Some(v) if v.source == Source::Row(SettingPlace::Item(line)) => name_of(Some(&v.value)),
        _ => CALLER_HISTORY,
    }
}

/// References only, never authority to read. Lists may contain other kinds of values.
pub fn picked_documents_of(value: Option<&Value>) -> Vec<String> {
    let Some(Value::List(items)) = value else {
        return Vec::new();
    };
    let picked: BTreeSet<_> = items
        .iter()
        .filter_map(Value::as_text)
        .filter(|text| !text.is_empty())
        .collect();
    picked.into_iter().map(str::to_owned).collect()
}

/// Never inherit another place's picks, even when the item read falls back to it.
pub fn picked_for_line(found: Option<&ValueInForce>, line: Id) -> Vec<String> {
    let Some(found) = found else {
        return Vec::new();
    };
    if found.source != Source::Row(SettingPlace::Item(line))
        || matches!(found.standing, SlotStanding::Conflict | SlotStanding::Unreadable)
    {
        return Vec::new();
    }
    picked_documents_of(Some(&found.value))
}

/// The scope half of a reach (old `CallReach::scope`): every row, a named scope of the Owner's, or none.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Whole,
    Named(Name),
    /// The meet of two named scopes that differ: no row is in both, as far as this pack can tell.
    Nothing,
}

/// One reach (old `CallReach`): its scope, whether a row reads only in the current caller's thread, and whether the
/// call is confined to the caller's history and the documents the Owner picked (old `confined`).
// NEED G31: `confined` is read by no filter until Scope narrows the run's reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallReach {
    pub scope: Scope,
    pub caller_rule: bool,
    pub confined: bool,
    pub picked_documents: Vec<String>,
}

impl CallReach {
    /// The reach a value of `phone.reach` stands for (old `CallReach::of`): the caller's history is the whole scope
    /// held to the caller's thread; the whole vault has no caller rule; a named scope keeps the caller rule (the old
    /// `include_other_callers` has no place in a name: the narrower reading, REACH-CUSTOM-CALLER-RULE = A).
    /// A value that does not read as a name is the default, never a wider reach.
    pub fn of(value: Option<&Value>) -> CallReach {
        let (scope, caller_rule, confined) = match value {
            Some(Value::Name(name)) if name == &WHOLE_VAULT => (Scope::Whole, false, false),
            Some(Value::Name(name)) if name != &CALLER_HISTORY => {
                (Scope::Named(name.clone()), true, false)
            }
            _ => (Scope::Whole, true, true),
        };
        CallReach { scope, caller_rule, confined, picked_documents: Vec::new() }
    }

    /// Only caller history uses the Owner's picks.
    pub fn of_with_picked(value: Option<&Value>, picked: Vec<String>) -> CallReach {
        let mut reach = Self::of(value);
        if reach.confined {
            let unique: BTreeSet<_> = picked.into_iter().filter(|doc| !doc.is_empty()).collect();
            reach.picked_documents = unique.into_iter().collect();
        }
        reach
    }

    /// The narrower of two reaches (old `CallReach::meet`): the met scope, either caller rule, either confinement.
    // NEED G31: no caller in the body until Scope narrows the run's reads; kept as the ported rule, with its property.
    pub fn meet(&self, other: &CallReach) -> CallReach {
        let scope = match (&self.scope, &other.scope) {
            (Scope::Whole, other) | (other, Scope::Whole) => other.clone(),
            (Scope::Named(a), Scope::Named(b)) if a == b => Scope::Named(a.clone()),
            _ => Scope::Nothing,
        };
        let picked_documents = match (self.confined, other.confined) {
            (true, true) => {
                let left: BTreeSet<_> = self.picked_documents.iter().collect();
                let right: BTreeSet<_> = other.picked_documents.iter().collect();
                left.intersection(&right).map(|&doc| doc.clone()).collect()
            }
            (true, false) => self.picked_documents.clone(),
            (false, true) => other.picked_documents.clone(),
            (false, false) => Vec::new(),
        };
        CallReach {
            scope,
            caller_rule: self.caller_rule || other.caller_rule,
            confined: self.confined || other.confined,
            picked_documents,
        }
    }

    /// No wider than `other`: every row this reach gives, `other` gives too.
    // NEED G31: as `meet`.
    pub fn within(&self, other: &CallReach) -> bool {
        self.meet(other) == *self
    }
}

/// The reach in force during a call: the one at the answer met with the one of now (old `current_reach_in`).
// NEED G31: as `CallReach::meet`.
pub fn in_force(at_answer: &CallReach, now: &CallReach) -> CallReach {
    at_answer.meet(now)
}

/// The name kept on a call's row at its answer for a value of `phone.reach`: the value's name, or the default when
/// it does not read as a name (never a wider reach; the same reading as [`CallReach::of`]).
pub fn name_of(value: Option<&Value>) -> Name {
    match value {
        Some(Value::Name(name)) => name.clone(),
        _ => CALLER_HISTORY,
    }
}

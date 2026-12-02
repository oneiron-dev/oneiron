// PORTED FROM crates/oneiron/src/connector_key/slate_revision.rs, connector_key/lifecycle/staged_slate.rs @ fc850abbb26
//! The delta after a drift. PORT of the old `connector_key/slate_revision.rs`, `lifecycle/staged_slate.rs` and the
//! widening rules of `slate.rs` (`declaration_expands`, `slate_expands`): only a widening asks again; what is the
//! same or narrower carries with its accepted mode; what was removed drops (SLATE-I3). A row at "never allow"
//! reaches nothing and asks nothing. Also the checks of a description against the form's ceilings, and the two
//! hashes an accept must name (FIX 988, FIX 9304).

use crate::forms::{ActorKind, Description, Mode, RowAsk, SlateRow, Subject, Thing, bounds};
use core_pack_api::base::fingerprint::{Id, Purpose};
use std::collections::{BTreeMap, BTreeSet};

pub const DESCRIPTION_HASH: Purpose = Purpose::new("slate.description");
pub const ROWS_HASH: Purpose = Purpose::new("slate.rows");

/// The hash of a description as the caller sent it (its encoded form).
pub fn description_hash(d: &Description) -> Id {
    Id::of(DESCRIPTION_HASH, &[&postcard::to_allocvec(d).expect("a description encodes: plain data")])
}

/// The hash of a slate's rows.
pub fn rows_hash(rows: &[SlateRow]) -> Id {
    Id::of(ROWS_HASH, &[&postcard::to_allocvec(rows).expect("slate rows encode: plain data")])
}

/// Why a description is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    TooLarge,
    DuplicateThing,
    /// A tool server that declares no tool (the old `validate`).
    NoThing,
}

fn name_fits(n: &str) -> bool {
    (1..=bounds::NAME_BYTES).contains(&n.len())
}

/// A description within the form's ceilings, with no two things of one name.
pub fn check(d: &Description) -> Result<(), Unfit> {
    let fits = d.things.len() <= bounds::THINGS
        && d.powers.len() <= bounds::POWERS
        && d.powers.iter().all(|p| name_fits(p))
        && d.things.iter().all(|t| {
            name_fits(&t.name) && t.header_parameters.len() <= bounds::HEADER_PARAMETERS && t.header_parameters.iter().all(|h| name_fits(h))
        });
    if !fits {
        return Err(Unfit::TooLarge);
    }
    if d.kind == ActorKind::ToolServer && d.things.is_empty() {
        return Err(Unfit::NoThing);
    }
    let mut names = BTreeSet::new();
    if d.things.iter().all(|t| names.insert(t.name.as_str())) { Ok(()) } else { Err(Unfit::DuplicateThing) }
}

/// The thing reaches further than before: a wider data class, a new header, a new effect, or a changed shape (the
/// caller's hash covers its text, schema and where it sends; a thing admitted by hand is kept out again, #8903).
pub fn thing_widens(old: &Thing, next: &Thing) -> bool {
    next.data_class > old.data_class
        || next.header_parameters.iter().any(|h| !old.header_parameters.contains(h))
        || next.destroys && !old.destroys
        || next.spends && !old.spends
        || next.sends_outward && !old.sends_outward
        || next.shape != old.shape
}

/// A mode looser than before. `None` (the mode of its class) stands where the class puts it: a move from or to it
/// is read as a widening unless both are `None`.
fn mode_loosens(old: Option<Mode>, next: Option<Mode>) -> bool {
    match (old, next) {
        (Some(o), Some(n)) => n < o,
        (None, None) => false,
        _ => true,
    }
}

/// The Grant would name a power the accepted one did not (the old `facets_widen`).
pub fn powers_widen(old: &Description, next: &Description) -> bool {
    next.powers.iter().any(|p| !old.powers.contains(p))
}

/// The result of a diff: the rows of the new slate and the rows of the old that drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub rows: Vec<SlateRow>,
    pub dropped: Vec<Subject>,
}

impl Delta {
    pub fn count(&self, ask: RowAsk) -> u32 {
        self.rows.iter().filter(|r| r.ask == ask).count() as u32
    }

    /// FIX 8681, FIX 6041: a revision that reaches no further than the accepted slate is covered by his yes on it,
    /// as a narrowing needs no yes.
    pub fn reaches_no_further(&self, powers_widened: bool) -> bool {
        !powers_widened && self.count(RowAsk::AskedAgain) == 0
    }
}

fn by_name(d: &Description) -> BTreeMap<&str, &Thing> {
    d.things.iter().map(|t| (t.name.as_str(), t)).collect()
}

/// The new slate against the accepted one: `drafted` are the drafter's rows for `next`.
pub fn diff(old: &Description, accepted: &[SlateRow], next: &Description, drafted: Vec<SlateRow>) -> Delta {
    let (was, now) = (by_name(old), by_name(next));
    let before: BTreeMap<&Subject, &SlateRow> = accepted.iter().map(|r| (&r.subject, r)).collect();
    let rows = drafted
        .into_iter()
        .map(|mut row| {
            let carried = match (before.get(&row.subject), &row.subject) {
                (None, _) => None,
                (Some(b), Subject::Elicitation) => (!mode_loosens(b.mode, row.mode) || row.mode == Some(Mode::NeverAllow)).then_some(*b),
                (Some(b), Subject::Thing(name)) => match (was.get(name.as_str()), now.get(name.as_str())) {
                    (Some(o), Some(n)) if !thing_widens(o, n) => Some(*b),
                    _ => None,
                },
            };
            match carried {
                // The same or narrower: the accepted row carries as he answered it.
                Some(b) => SlateRow { ask: RowAsk::Carried, ..b.clone() },
                None if row.mode == Some(Mode::NeverAllow) => SlateRow { ask: RowAsk::Carried, ..row },
                None => {
                    row.ask = RowAsk::AskedAgain;
                    row
                }
            }
        })
        .collect::<Vec<_>>();
    let kept: BTreeSet<&Subject> = rows.iter().map(|r| &r.subject).collect();
    let dropped = accepted.iter().map(|r| &r.subject).filter(|s| !kept.contains(*s)).cloned().collect();
    Delta { rows, dropped }
}

//! THE judge of a row's readers field (the served floor, decision D1): does this reader, now, pass this value.
//!
//! A row's readers (`core_rows::readers::Readers`) are a conjunction of terms, set where the act that wrote the row
//! committed. A reader passes when EVERY term admits it: NAMED (the reader's person is in the set), ROSTER (the
//! reader's person is on that room's or thread's roster now, or was at the row's own moment) and LEVEL (the reader's
//! sight at the row's place reaches the band). A value whose terms admit nobody but the Owner (`owner_alone`: an empty
//! named set, the sealed band, a term this build does not know) admits nobody else, whatever its other terms say.
//! The vault's Owner reads BESIDE the judge, as `crate::reader::held_row_readable` reads him: every row, through
//! `crate::reader::owner_access` (the owner's ruling PERSONBAND-OWNER-READ; his access record is the Gate's).
//!
//! The judge is one more narrowing beside the place, the moment, the band of a content row and every source: it
//! never widens what those admit. An absent field (`None`) adds no term: the row is not held.

use crate::audience::AudienceEpoch;
use crate::disclosure::{Clamp, DisclosureSurface, DisclosureVerdict, Tier};
use crate::room::RoomRoster;
use crate::thread::PrivateThread;
use crate::{Moment, Place, ScopeValue, ScopeValueRules, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::readers::{Readers, Term};

/// The row the judge is asked about: where it sits and its own moment (`Stamp::when`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldAt {
    pub place: Place,
    pub written: Moment,
}

/// THE judge: true when `reader` passes `readers` for a row at `at`. `person` is the person the reader IS or acts for
/// (an agent's person; never the agent's own id: an agent passes as its person and never as itself); `None` for a
/// reader that acts for no person (a machine, a job with no person, a contact), who passes no named and no roster term.
/// `on_roster(roster, person, written)` says whether `person` is on that roster now or was at `written`; the caller
/// reads the roster rows ([`member_now_or_at`]). The Owner passes beside the terms ([`crate::reader::owner_access`]).
/// It can NOT admit a reader the place, the moment or the band of the row do not: the caller asks those beside it.
pub fn row_readers_admit(reader: &ScopeValue, person: Option<Id>, readers: &Readers, at: HeldAt, on_roster: &dyn Fn(Id, Id, Moment) -> bool) -> bool {
    if crate::reader::owner_access(reader, &at.place, at.written) {
        return true;
    }
    if reader.sights.is_empty() || readers.owner_alone() {
        return false;
    }
    readers.terms().iter().all(|term| match term {
        Term::Named(persons) => person.is_some_and(|p| persons.contains(&p)),
        Term::Roster(of) => person.is_some_and(|p| on_roster(*of, p, at.written)),
        Term::Level(band) => reader.admits(&at.place, at.written, *band),
        Term::Later { .. } => false,
    })
}

/// [`row_readers_admit`] over a row's field: an absent field (not held) admits every reader the place and band admit.
pub fn field_admits(reader: &ScopeValue, person: Option<Id>, field: Option<&Readers>, at: HeldAt, on_roster: &dyn Fn(Id, Id, Moment) -> bool) -> bool {
    field.is_none_or(|readers| row_readers_admit(reader, person, readers, at, on_roster))
}

/// [`field_admits`] for a reader on the way of an act its CALLER started (a pack's own Grant in a port call or a
/// filler act): the terms that name people (named, roster, and the empty named set of `owner_alone`) are judged
/// against `caller`, the value of the act's first caller, who keeps its name through every pack on the way (or who
/// is the Owner by [`crate::reader::owner_access`]); the band against `reader`'s own value. With `caller` the reader
/// itself it is [`field_admits`] with the reader's own person. It can NOT skip a term for any reader.
pub fn field_admits_as(reader: &ScopeValue, caller: &ScopeValue, field: Option<&Readers>, at: HeldAt, on_roster: &dyn Fn(Id, Id, Moment) -> bool) -> bool {
    field.is_none_or(|readers| {
        if crate::reader::owner_access(reader, &at.place, at.written) {
            return true;
        }
        let callers_owner = crate::reader::owner_access(caller, &at.place, at.written);
        if reader.sights.is_empty() || (readers.owner_alone() && !callers_owner) {
            return false;
        }
        readers.terms().iter().all(|term| match term {
            Term::Named(persons) => callers_owner || persons.contains(&caller.reader),
            Term::Roster(of) => callers_owner || on_roster(*of, caller.reader, at.written),
            Term::Level(band) => reader.admits(&at.place, at.written, *band),
            Term::Later { .. } => false,
        })
    })
}

/// [`field_admits`] for a PACK's own Grant on an act's way, which acts for the people on that way (each of them is
/// judged by the whole field beside it), or reads a row of its own pack's kind in its own act: every term but those
/// that name people (named, roster, and the empty named set of `owner_alone`), which name people and never a pack.
/// The Gate asks it only so (`core_gate_read::view::NarrowedView`). It can NOT admit a reader the band does not, a
/// scope of no sight, or a term this build does not know.
pub fn field_admits_acting_for_its_holder(reader: &ScopeValue, field: Option<&Readers>, at: HeldAt) -> bool {
    field.is_none_or(|readers| {
        crate::reader::owner_access(reader, &at.place, at.written)
            || (!reader.sights.is_empty()
                && readers.terms().iter().all(|term| match term {
                    Term::Named(_) | Term::Roster(_) => true,
                    Term::Level(band) => *band < crate::level::SEALED && reader.admits(&at.place, at.written, *band),
                    Term::Later { .. } => false,
                }))
    })
}

/// The roster term's judge over the roster's own row: true when `person` is in the room or the private thread now, or
/// was in it at `written` (one who left keeps what was written while in). `room` and `thread` are the bodies of the
/// rows keyed by the term's id in the room table and the thread table; a body that does not read admits no one, and
/// so does a term whose id names neither.
pub fn member_now_or_at(of: Id, room: Option<&[u8]>, thread: Option<&[u8]>, person: Id, written: Moment) -> bool {
    let fold = match (room, thread) {
        (Some(bytes), _) => RoomRoster::from_bytes(bytes).ok().filter(|r| r.room() == of).map(|r| r.fold()),
        (None, Some(bytes)) => PrivateThread::of_thread(&of, bytes).ok().map(|t| t.fold()),
        (None, None) => None,
    };
    fold.and_then(|mut fold| fold.remove(&person)).is_some_and(|f| f.is_in || f.stretches.iter().any(|s| s.contains(written)))
}

/// Enforces BOTH the central disclosure [`Clamp`] on `surface` AND [`field_admits`] over a row's
/// `readers` field. Never widens what either rule admits.
pub fn field_admits_clamped(
    clamp: &Clamp,
    surface: DisclosureSurface,
    tier: Tier,
    person: Option<Id>,
    field: Option<&Readers>,
    at: HeldAt,
    level: u8,
    on_roster: &dyn Fn(Id, Id, Moment) -> bool,
) -> DisclosureVerdict {
    let effective = if field.is_some() { Tier::A } else { tier };
    let mut verdict = clamp.admits_row(surface, effective, &at.place, at.written, level);
    if verdict.admitted && !field_admits(clamp.scope(Tier::A), person, field, at, on_roster) {
        verdict.admitted = false;
        verdict.presence_notice = false;
    }
    verdict
}

/// Live revocation-aware row-readers check: fails closed with [`words::AUDIENCE_REVOKED`] if the
/// projected audience epoch is stale relative to `live_epoch` before checking [`row_readers_admit`].
pub fn row_readers_admit_live(
    reader: &ScopeValue,
    person: Option<Id>,
    readers: &Readers,
    at: HeldAt,
    projected_epoch: AudienceEpoch,
    live_epoch: AudienceEpoch,
    on_roster: &dyn Fn(Id, Id, Moment) -> bool,
) -> Result<bool, Refusal> {
    if projected_epoch != live_epoch {
        return Err(Refusal::new(
            words::AUDIENCE_REVOKED,
            format!(
                "projected audience epoch {:?} is stale against live {:?}; revalidate before read",
                projected_epoch, live_epoch
            ),
        ));
    }
    Ok(row_readers_admit(reader, person, readers, at, on_roster))
}

#[cfg(test)]
#[path = "tests_row_readers.rs"]
mod tests;

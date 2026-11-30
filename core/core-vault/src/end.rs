//! The whole vault deleted, or erased (step 3, 1.4): the vault's own row of its end.
//!
//! Who may ask is judged at the Gate (a guarded act of an Owner); what is known of other copies
//! is said by the Gate before the ask (ME-11); the end of the wait is a due row of the Schedule,
//! which the Gate writes from [`VaultEnd::wait_ends`]; the bytes are destroyed by Memory, the
//! Store, Replica and Secret. Vault keeps only which end was asked and where it stands.

use crate::life::{END_LIFE, EndMove, EndState};
use crate::log::log_place;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The vault's end, one row. Travels: every live machine must learn of the ask.
pub const TABLE_END: Name = Name::new("vault.end");
pub const KIND_END: Name = Name::new("vault.end");
const END_KEY: &[u8] = b"vault";

/// Which end was asked: "delete, fully delete. erase, meganuke" [his, 9 Oct 2026].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndAct {
    Delete,
    Erase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultEnd {
    pub act: EndAct,
    pub state: EndState,
    /// When the wait ends: the moment of the ask plus the wait, a Setting handed in. An erase in
    /// a vault of one Owner is handed a wait of nothing: "in a personal vault it lands at once".
    pub wait_ends: Moment,
    /// The Owners whose objection holds it.
    pub objections: BTreeSet<Id>,
}

fn end_key() -> RowKey {
    RowKey::new(TABLE_END, END_KEY)
}

/// The vault's end row, read through the one reader of its stored form. `None` also when the row does not read: a
/// caller that decides whether the vault serves uses [`read_end`] or [`serves`].
pub fn end(view: &dyn View) -> Option<VaultEnd> {
    read_end(view).ok().flatten()
}

/// The vault's end row; a row that is there and does not read is a refusal, never "no end asked" (VA4).
pub fn read_end(view: &dyn View) -> Result<Option<VaultEnd>, Refusal> {
    match view.get(&end_key()) {
        None => Ok(None),
        Some(row) => row
            .read_in_form()
            .map(Some)
            .map_err(|e| Refusal::new(words::END_UNREADABLE, format!("the vault's end row does not read: {e}"))),
    }
}

// PORTED FROM crates/oneiron-server/src/server/deletion.rs @ fc850abbb26 (the deletion marker read before serving).
/// VA4: whether the vault serves requests and ordinary background work, judged on the end row as read
/// (`serves(read_end(view)?.as_ref())`: an end row that cannot be read fails closed there). A deleted, gone or erased
/// vault does not serve; while an end waits or is held, the vault still serves.
pub fn serves(end: Option<&VaultEnd>) -> Result<(), Refusal> {
    match end.map(|e| e.state) {
        None | Some(EndState::Rooted | EndState::Waiting | EndState::Held) => Ok(()),
        Some(state) => Err(Refusal::new(words::DELETED, format!("the vault is {state:?}: it serves nothing"))),
    }
}

fn write(view: &dyn View, value: &VaultEnd) -> Batch {
    let is = view.get(&end_key()).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent);
    let row = Draft::in_form(end_key(), KIND_END, log_place(), value).expect("the end row has a stored form");
    Batch::new().expect(end_key(), is).put(row)
}

fn state(view: &dyn View) -> Result<(EndState, Option<VaultEnd>), Refusal> {
    Ok(match read_end(view)? {
        Some(e) => (e.state, Some(e)),
        None => (EndState::Rooted, None),
    })
}

/// An Owner asks to delete or to erase the vault.
pub fn ask(view: &dyn View, act: EndAct, wait_ends: Moment) -> Result<Batch, Refusal> {
    let (from, _) = state(view)?;
    let by = match act {
        EndAct::Delete => EndMove::AskDelete,
        EndAct::Erase => EndMove::AskErase,
    };
    let to = END_LIFE.go(from, by, EndState::Waiting)?;
    Ok(write(view, &VaultEnd { act, state: to, wait_ends, objections: BTreeSet::new() }))
}

/// Another Owner objects: "An objection holds it until the live Owners agree."
pub fn object(view: &dyn View, by: Id) -> Result<Batch, Refusal> {
    let (from, e) = state(view)?;
    let mut e = e.ok_or_else(|| Refusal::new(words::NO_END_ASKED, "no end of the vault was asked"))?;
    e.objections.insert(by);
    if from == EndState::Waiting {
        e.state = END_LIFE.go(from, EndMove::Object, EndState::Held)?;
    } else if from != EndState::Held {
        END_LIFE.go(from, EndMove::Object, EndState::Held)?;
    }
    Ok(write(view, &e))
}

/// Objections end: the Owners who objected took them back or stopped being Owners, or the live
/// Owners agreed (the Gate names them). When none is left, the wait goes on.
pub fn objections_end(view: &dyn View, withdrawn: &[Id]) -> Result<Batch, Refusal> {
    let (from, e) = state(view)?;
    let mut e = e.ok_or_else(|| Refusal::new(words::NO_END_ASKED, "no end of the vault was asked"))?;
    for w in withdrawn {
        e.objections.remove(w);
    }
    if e.objections.is_empty() {
        e.state = END_LIFE.go(from, EndMove::ObjectionEnds, EndState::Waiting)?;
    }
    Ok(write(view, &e))
}

/// The wait ends, at `tick`: the vault is deleted, or erased, as it was asked.
pub fn land(view: &dyn View, now: Moment) -> Result<Batch, Refusal> {
    let (from, e) = state(view)?;
    let mut e = e.ok_or_else(|| Refusal::new(words::NO_END_ASKED, "no end of the vault was asked"))?;
    if now < e.wait_ends {
        return Err(Refusal::new(words::WAIT_NOT_OVER, "the wait has not ended"));
    }
    let (by, to) = match e.act {
        EndAct::Delete => (EndMove::Delete, EndState::Deleted),
        EndAct::Erase => (EndMove::Erase, EndState::Erased),
    };
    e.state = END_LIFE.go(from, by, to)?;
    Ok(write(view, &e))
}

/// A deleted vault is returned by a restore while its backups are kept (VA-13).
pub fn return_deleted(view: &dyn View) -> Result<Batch, Refusal> {
    let (from, _) = state(view)?;
    END_LIFE.go(from, EndMove::Return, EndState::Rooted)?;
    Ok(Batch::new().delete(end_key()))
}

/// The kept time of a deleted vault ends: nothing more to return.
pub fn kept_time_ends(view: &dyn View) -> Result<Batch, Refusal> {
    let (from, e) = state(view)?;
    let mut e = e.ok_or_else(|| Refusal::new(words::NO_END_ASKED, "no end of the vault was asked"))?;
    e.state = END_LIFE.go(from, EndMove::KeptTimeEnds, EndState::Gone)?;
    Ok(write(view, &e))
}

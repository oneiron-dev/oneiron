//! The sudo mode of card T23 (the owner's ruling T23-FIRST-KEY, 2 Dec 2026): on a vault we host, an Owner who has
//! no key of their own and no second factor proves a risky change by a FRESH LOGIN (the password typed again, or
//! the outside provider's login done again). The fresh login opens a sudo mode: while it lasts, every risky change
//! of that person goes through without another login. A key of the person's own (a passkey is one) opens the same
//! mode. It lapses after its length WITHOUT USE, the Setting `checkin.sudo_idle_ms` (default two hours). No wait
//! stands before a change.
//!
//! What Check-in keeps: one row per person on the machine that judged the proof (the lead's ruling on MED 9: the mode
//! stands for the login that opened it where the machine that signs people in names one; the core names no login
//! today, so the row is the person's on that machine, and every sign-in of theirs there shares it), with the proof that opened it and its last use; the moves that open it
//! and use it, each answering with a `Batch` that only the Gate applies. What it does NOT do: it proves no login
//! (the machine that signs people in attests the fresh login, the person's device signs with their key), it
//! prompts nobody (the prompt to log in again, and to make a passkey, is a surface's), and it widens no power: a
//! mode in force only stands in for the login a risky change asks of a person proved by a sign-in alone; who may
//! change the key at all is still Grant's and Setting's judgement.

use crate::act::ProofKind;
use crate::words;
use core_base::register::{Name, Refusal};
use core_people::{PersonId, Strength};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

/// The sudo modes, one row per person, keyed by the person's id. It stays on the machine that judged the proof.
pub const TABLE_SUDO: Name = Name::new("checkin.sudo");
pub const KIND_SUDO: Name = Name::new("checkin.sudo");

/// One person's sudo mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SudoRow {
    pub person: PersonId,
    /// The proof that opened it: [`ProofKind::FreshLogin`] or [`ProofKind::HolderKey`].
    pub opened_by: ProofKind,
    pub opened_at: Moment,
    /// The last risky change made under it; the mode lapses `checkin.sudo_idle_ms` after this moment.
    pub last_use: Moment,
}

pub fn sudo_key(person: PersonId) -> RowKey {
    RowKey::by_id(TABLE_SUDO, person.0)
}

/// The person's sudo row as stored, in force or not; `None` when there is none or it cannot be read.
pub fn read_sudo(view: &dyn View, person: PersonId) -> Option<SudoRow> {
    view.get(&sudo_key(person))?.read::<SudoRow>()
}

/// The mode as read ([`read_sudo`]) when it is in force at `now`: its last use is not later than `now` and less than
/// `idle_ms` before it. A last use ahead of this machine's clock is not in force.
pub fn sudo_in_force(row: Option<SudoRow>, now: Moment, idle_ms: u64) -> Option<SudoRow> {
    row.filter(|row| row.last_use <= now && now.0 - row.last_use.0 < idle_ms)
}

/// How long after the moment our host attests a fresh login ([`core_people::proof::FreshLogin`]) it still opens a sudo
/// mode: five minutes.
pub const FRESH_LOGIN_WINDOW_MS: u64 = 5 * 60_000;

/// Opens the person's sudo mode, or opens it again, on a proof that opens one: a fresh login or a key of their
/// own. Any other proof is refused with [`words::NOT_A_SUDO_PROOF`], and so is a holder key proved only by a host's
/// word ([`Strength::HostWord`]): it is no key of the person's. A passkey ([`Strength::LimitedKey`]) opens the mode, as
/// the owner's ruling T23-FIRST-KEY says. The caller (the Gate) has judged the proof and hands in its strength.
///
/// A fresh login is a PROOF, never the caller's word: `login_at` is the moment of the fresh login our host attested,
/// its signature already checked (`core_people::proof::prove_fresh_login`). It opens the mode only within
/// [`FRESH_LOGIN_WINDOW_MS`] after that moment, and only once: a login no later than the mode's last opening opens
/// nothing. With no attestation (`None`: a session's ordinary sign-in) the mode stays shut.
pub fn open_sudo(view: &dyn View, person: PersonId, by: ProofKind, strength: Strength, login_at: Option<Moment>, at: Moment, place: Place) -> Result<Batch, Refusal> {
    if !matches!(by, ProofKind::FreshLogin | ProofKind::HolderKey) {
        return Err(Refusal::new(words::NOT_A_SUDO_PROOF, "a sudo mode is opened by a fresh login or by a key of the person's own (a passkey is one)"));
    }
    if by == ProofKind::HolderKey && strength == Strength::HostWord {
        return Err(Refusal::new(words::NOT_A_SUDO_PROOF, "a holder's key proved only by a host's word is no key of the person's"));
    }
    if by == ProofKind::FreshLogin {
        let Some(login) = login_at else {
            return Err(Refusal::new(words::NOT_A_SUDO_PROOF, "a session's sign-in is no fresh login: the machine that signs people in attests one when the person logs in again"));
        };
        if login > at || at.0 - login.0 > FRESH_LOGIN_WINDOW_MS {
            return Err(Refusal::new(words::NOT_A_SUDO_PROOF, "the fresh login is older than five minutes, or later than now: log in again"));
        }
        if read_sudo(view, person).is_some_and(|row| login <= row.opened_at) {
            return Err(Refusal::new(words::NOT_A_SUDO_PROOF, "this fresh login already opened the mode, or came before its last opening: log in again"));
        }
    }
    Ok(write(view, &SudoRow { person, opened_by: by, opened_at: at, last_use: at }, place))
}

/// One risky change made under the person's mode: its last use moves to `now`. Refused with
/// [`words::SUDO_LAPSED`] when no mode is in force; the refusal names what opens one and the Setting of its length.
pub fn use_sudo(view: &dyn View, person: PersonId, now: Moment, idle_ms: u64, place: Place) -> Result<Batch, Refusal> {
    let Some(row) = sudo_in_force(read_sudo(view, person), now, idle_ms) else {
        return Err(Refusal::new(
            words::SUDO_LAPSED,
            "no sudo mode is in force: a fresh login (the password again, or the outside provider's login again) or a key of the person's own opens one; its length without use is the Setting checkin.sudo_idle_ms",
        ));
    };
    Ok(write(view, &SudoRow { last_use: now, ..row }, place))
}

/// CK23 for the mode: the erased person's row is deleted.
pub(crate) fn erase_person_sudo(view: &dyn View, person: PersonId) -> Batch {
    let key = sudo_key(person);
    match view.get(&key) {
        Some(_) => Batch::new().delete(key),
        None => Batch::new(),
    }
}

/// The one place a sudo row is written, expecting it as it is read now.
fn write(view: &dyn View, row: &SudoRow, place: Place) -> Batch {
    let key = sudo_key(row.person);
    let expected = view.get(&key).map_or(Expected::Absent, |found| Expected::Version(found.version()));
    Batch::new().expect(key.clone(), expected).put(Draft::of(key, KIND_SUDO, place, row))
}

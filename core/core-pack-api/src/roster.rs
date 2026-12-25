//! The core's read of who is in a room or a private thread (need "Roster"; the read of Scope's folded rosters, design
//! chapter 6, "Rooms and private threads"). A pack's body asks it by a nested call of [`READ_ROSTER`] with a
//! [`ScopeRosterQuery`] and is answered `Option<ScopeRoster>`.
//!
//! The Gate answers from Scope's fold, for the act's proved actor only: the caller must be in the room or the private
//! thread NOW (the vault's Owner reads a room's roster from outside it, never a private thread's people). Each member is
//! shown with only the part of their membership that falls inside BOTH the asked window and the caller's own sight of
//! that roster (the windows of the caller's own membership), so a join before what the caller may read of the history
//! is never dated, and someone in only outside that stretch is not listed at all.
//!
//! It can NOT: tell "no such room or thread" from "a roster the caller may not read" (both are `None`); show a private
//! thread's people to anyone outside the thread, the room's members and the vault's Owner included; give the room's
//! roster for a thread's id; hand out a roster line, who added whom, an authority or history row, or a membership
//! moment outside the caller's own sight; read a roster whose place is outside the act's place.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Window;
use serde::{Deserialize, Serialize};

/// The core's read of the people of a room or a private thread, as the act's proved actor may see them. Input:
/// [`ScopeRosterQuery`]. Output: `Option<ScopeRoster>` (`None`: no such roster, or one the caller may not read).
pub const READ_ROSTER: Name = Name::new("scope.read_roster");

/// The input of [`READ_ROSTER`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeRosterQuery {
    /// The room or the private thread, by its id.
    pub of: Id,
    /// The stretch of history the caller asks about: [`Window::ALWAYS`] for all it may see; a window from the act's
    /// moment on for "who is in now".
    pub within: Window,
    /// True: each member's `label` and `aliases` are read from People's row of them, and that row counts among the
    /// rows the act was shown (a post that addresses a typed handle). False: no People row is read (`label` is `None`
    /// and `aliases` is empty).
    pub labels: bool,
}

/// The answer of [`READ_ROSTER`]: the people of one room or one private thread, ordered by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeRoster {
    /// The room or the private thread asked about.
    pub of: Id,
    /// True for a private thread, false for a room.
    pub private_thread: bool,
    pub members: Vec<ScopeRosterMember>,
    /// Distinct non-empty aliases of listed members (`(who, alias)` ordered by `(who, alias)`),
    /// excluding each member's current shown `label`. Populated only when the query asked for
    /// `labels` and People's row was read (empty when `labels` is false, in hearing entries,
    /// when People's row cannot be read, or when decoding bytes written before this field).
    ///
    /// Kept at the end of `ScopeRoster` (leaving `ScopeRosterMember` unchanged) so packs built
    /// before this field still decode `Option<ScopeRoster>` via `postcard::from_bytes`.
    #[serde(default, deserialize_with = "read_aliases")]
    pub aliases: Vec<(Id, String)>,
}

fn read_aliases<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<(Id, String)>, D::Error> {
    use serde::de::{SeqAccess, Visitor, value::SeqAccessDeserializer};

    struct AliasList<'a>(&'a mut bool);

    impl<'de> Visitor<'de> for AliasList<'_> {
        type Value = Vec<(Id, String)>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a list of (person id, alias) pairs")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
            *self.0 = true;
            Vec::deserialize(SeqAccessDeserializer::new(seq))
        }
    }

    let mut started = false;
    match d.deserialize_seq(AliasList(&mut started)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(Vec::new())
        }
        result => result,
    }
}

/// One person of a [`ScopeRoster`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeRosterMember {
    /// The person's id (People's `PersonId`).
    pub who: Id,
    /// True for an agent, false for a human (People's answer for the person now).
    pub agent: bool,
    /// The name People shows for the person now (their row's label, as they were made or invited under it), when the
    /// query asked for labels; `None` when it did not, or People's row is out of the caller's sight, or the label is
    /// empty. A typed handle in a room names the member who carries it.
    pub label: Option<String>,
    /// True while the person is in now.
    pub in_now: bool,
    /// The role in the room now (`None` in a private thread, which has no roles, and for one who is out).
    pub role: Option<Name>,
    /// The stretches the person was in (Scope's name), cut to the asked window and to the caller's own sight; never
    /// empty. Not what the person may SEE: a stretch is a time they were in. They are the roster's own log: a person
    /// People put out of the vault, whom no move of the roster took out, keeps a last stretch with no end while
    /// `in_now` is false, and one let back in shows one stretch across the time they were out of the vault.
    pub stretches: Vec<Window>,
}

impl ScopeRoster {
    /// The person, when listed.
    pub fn member(&self, who: &Id) -> Option<&ScopeRosterMember> {
        self.members.iter().find(|m| &m.who == who)
    }

    /// The distinct aliases listed for `who`, in order.
    pub fn aliases_of(&self, who: &Id) -> impl Iterator<Item = &str> {
        self.aliases
            .iter()
            .filter(move |(id, _)| id == who)
            .map(|(_, alias)| alias.as_str())
    }
}

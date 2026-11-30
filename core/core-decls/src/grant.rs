//! Grant's declared forms: who holds a Grant.
//!
//! Owner: Grant (`core-grant`). Data only: a holder is a plain id with its kind. Giving, narrowing, passing on and
//! judging a Grant stay in `core-grant`; the typed id of a person stays in `core-people`.

use core_base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// What sort of thing holds a Grant (DESIGN.md 3.6: "a person or a machine or an installed pack").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HolderKind {
    Person,
    Machine,
    Pack,
}

/// Who holds a Grant.
// TRIAL[grant-1]: Machine and Pack sit above Grant, so a holder is a plain Id with a kind; Grant cannot tell a paired machine or an installed pack from a gone one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Holder {
    pub kind: HolderKind,
    pub id: Id,
}

impl Holder {
    /// A person; takes the person's id (a `PersonId` converts into an `Id`).
    pub fn person(person: impl Into<Id>) -> Holder {
        Holder { kind: HolderKind::Person, id: person.into() }
    }
    pub fn machine(machine: Id) -> Holder {
        Holder { kind: HolderKind::Machine, id: machine }
    }
    pub fn pack(pack: Id) -> Holder {
        Holder { kind: HolderKind::Pack, id: pack }
    }
    /// The id of the person, when a person holds it.
    pub fn person_id(&self) -> Option<Id> {
        (self.kind == HolderKind::Person).then_some(self.id)
    }
}

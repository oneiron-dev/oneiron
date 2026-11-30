//! Roles inside a room, as data (step 2, 3.12: "Scope keeps ... the roles inside a room").
//!
//! A role is a declared name and three powers over the room's roster: add, remove, set a role.
//! The list is ordered from the most powers to the fewest; that order is the one place where
//! "the stricter of two roles" is decided (the later one), for a merge of two machines' logs.
//! A role name the list does not hold has no power (fail closed).

use crate::stricter::{StrictEnd, stricter_by};
use crate::words;
use core_base::register::{Name, RegisterBuilder, Refusal};
use serde::{Deserialize, Serialize};

/// The role that holds every power (today's `RoomRole::Owner`).
pub const OWNER: Name = Name::new("scope.room_role.owner");
/// Today's `RoomRole::Admin`.
pub const ADMIN: Name = Name::new("scope.room_role.admin");
/// Today's `RoomRole::Member`, the role a new member gets unless the adder names another.
pub const MEMBER: Name = Name::new("scope.room_role.member");

/// One power over a room's roster: a move of step 3's table 1.1 that needs a role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Add,
    Remove,
    SetRole,
}

/// One declared role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomRole {
    pub name: Name,
    pub may_add: bool,
    pub may_remove: bool,
    pub may_set_role: bool,
}

impl RoomRole {
    pub fn may(&self, power: Power) -> bool {
        match power {
            Power::Add => self.may_add,
            Power::Remove => self.may_remove,
            Power::SetRole => self.may_set_role,
        }
    }
}

/// The roles of one room: declared once each, ordered from the most powers to the fewest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomRoles {
    roles: Vec<RoomRole>,
    /// The role a member gets when the adder names none.
    on_add: Name,
}

impl RoomRoles {
    /// A list of roles. A name declared twice is refused, and so is an `on_add` the list lacks.
    pub fn new(roles: Vec<RoomRole>, on_add: Name) -> Result<RoomRoles, Refusal> {
        let mut once = RegisterBuilder::new("room role");
        let owner = Name::new("scope");
        for r in &roles {
            once.declare(&owner, r.name.clone(), ())
                .map_err(|e| Refusal::new(words::ROLE_DECLARED_TWICE, e.to_string()))?;
        }
        if !roles.iter().any(|r| r.name == on_add) {
            return Err(Refusal::new(words::UNKNOWN_ROLE, format!("the role {on_add} given on add is not declared")));
        }
        Ok(RoomRoles { roles, on_add })
    }

    /// The roles a room has when nothing else is declared.
    // TRIAL[scope-5]: the design names no powers per role; built from today's shipped default (only the owner sets roles) plus: admin removes, every member adds (a mention adds an agent).
    pub fn shipped() -> RoomRoles {
        let role = |name, may_add, may_remove, may_set_role| RoomRole { name, may_add, may_remove, may_set_role };
        RoomRoles {
            roles: vec![role(OWNER, true, true, true), role(ADMIN, true, true, false), role(MEMBER, true, false, false)],
            on_add: MEMBER,
        }
    }

    pub fn get(&self, name: &Name) -> Option<&RoomRole> {
        self.roles.iter().find(|r| &r.name == name)
    }

    pub fn on_add(&self) -> &Name {
        &self.on_add
    }

    /// The first role: the one the maker of a room holds. `None` only for a list read from bytes
    /// that [`RoomRoles::check`] refuses.
    pub fn first(&self) -> Option<&Name> {
        self.roles.first().map(|r| &r.name)
    }

    /// Checks a list read from bytes as [`RoomRoles::new`] checks a new one.
    pub fn check(&self) -> Result<(), Refusal> {
        RoomRoles::new(self.roles.clone(), self.on_add.clone()).map(|_| ())
    }

    /// True when `role` holds `power`. An undeclared role holds none.
    pub fn allows(&self, role: Option<&Name>, power: Power) -> bool {
        role.and_then(|n| self.get(n)).is_some_and(|r| r.may(power))
    }

    /// The stricter of two roles: the one later in the list. An undeclared role is the strictest.
    pub fn stricter_role(&self, a: &Name, b: &Name) -> Name {
        let rank = |n: &Name| self.roles.iter().position(|r| &r.name == n).unwrap_or(usize::MAX);
        if stricter_by(rank(a), rank(b), StrictEnd::High) == rank(a) { a.clone() } else { b.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_are_data_declared_once() {
        let r = RoomRoles::shipped();
        assert!(r.allows(Some(&OWNER), Power::SetRole));
        assert!(r.allows(Some(&ADMIN), Power::Remove) && !r.allows(Some(&ADMIN), Power::SetRole));
        assert!(r.allows(Some(&MEMBER), Power::Add) && !r.allows(Some(&MEMBER), Power::Remove));
        assert!(!r.allows(Some(&Name::new("scope.room_role.guest")), Power::Add), "an undeclared role has no power");
        assert!(!r.allows(None, Power::Add));
        assert_eq!(r.stricter_role(&OWNER, &MEMBER), MEMBER);
        assert_eq!(r.stricter_role(&ADMIN, &Name::new("x.y")), Name::new("x.y"));
        let twice = RoomRoles::new(
            vec![
                RoomRole { name: OWNER, may_add: true, may_remove: true, may_set_role: true },
                RoomRole { name: OWNER, may_add: false, may_remove: false, may_set_role: false },
            ],
            OWNER,
        );
        assert_eq!(twice.unwrap_err().word, words::ROLE_DECLARED_TWICE);
        let no_default = RoomRoles::new(vec![RoomRole { name: OWNER, may_add: true, may_remove: true, may_set_role: true }], MEMBER);
        assert_eq!(no_default.unwrap_err().word, words::UNKNOWN_ROLE);
    }
}

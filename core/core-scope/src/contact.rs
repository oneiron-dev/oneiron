//! The scope given to a contact: a reader outside the vault (step 2, seam 4, mend 1 and 2).
//!
//! Memory keeps the contact (claims about a party outside the vault); Scope keeps the scope the
//! owner gave it, keyed by the contact's id. "A contact carries a CLEARANCE, and that clearance is
//! the contact's Scope"; "Unknown contact → empty clearance → public-only" [doc, ONE-1592-ILDF2
//! `#rule`]. A missing, withdrawn or unreadable scope reads as unknown.
// CHOICE[C9]: outside readers are contacts; Memory keeps them, Scope keeps the scope the owner gave them, unknown contacts see only what is public.
// CHOICE[C26]: an outsider's link stays a pack's token, so nothing here: its holder has no Grant and is read as an unknown contact.

use crate::stricter::SightRules;
use crate::{Moment, Place, ScopeValue, Sight, Window, decode, encode, level, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};

/// Who gives or narrows a contact's scope, as the Gate found it (People and Grant are above Scope,
/// so their answer is handed in as a value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Giver {
    pub who: Id,
    /// The giver holds the Owner's standing in this vault.
    pub is_owner: bool,
}

/// The stored scope of one contact (table [`crate::TABLE_CONTACT`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactScope {
    contact: Id,
    sights: Vec<Sight>,
    by: Id,
    at: Moment,
}

impl ContactScope {
    pub fn contact(&self) -> Id {
        self.contact
    }
    pub fn sights(&self) -> &[Sight] {
        &self.sights
    }
    pub fn by(&self) -> Id {
        self.by
    }
    pub fn at(&self) -> Moment {
        self.at
    }

    /// The owner gives a contact a scope, wider or narrower than before. A widening is the
    /// owner's own act (ONE-1592-ILDF2 pin P2: a clearance grant is a widening op).
    pub fn give(contact: Id, sights: Vec<Sight>, giver: &Giver, at: Moment) -> Result<ContactScope, Refusal> {
        if !giver.is_owner {
            return Err(Refusal::new(words::NOT_THE_OWNER, format!("only the owner gives the contact {contact} a scope")));
        }
        Ok(ContactScope { contact, sights, by: giver.who, at })
    }

    /// Narrows the scope: every new sight must sit inside one the contact holds. A narrowing may
    /// be applied by the vault on its own (P2: "Narrowing ... Auto-applied freely"); the Gate
    /// judges who may ask.
    pub fn narrow(&self, sights: Vec<Sight>, by: Id, at: Moment) -> Result<ContactScope, Refusal> {
        if let Some(wider) = sights.iter().position(|s| !self.sights.iter().any(|old| s.is_inside(old))) {
            return Err(Refusal::new(
                words::NOT_NARROWER,
                format!("sight {wider} of the new scope of the contact {} is not inside its old scope", self.contact),
            ));
        }
        Ok(ContactScope { contact: self.contact, sights, by, at })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        encode(self)
    }
    pub fn from_bytes(bytes: &[u8]) -> Result<ContactScope, Refusal> {
        decode(bytes, "a contact's scope")
    }
}

/// What a contact may see at `at`: what is public, and what its given scope holds. `given` is the
/// contact's stored scope, or `None` for an unknown contact (or one whose scope cannot be read).
/// `public` are the places whose public rows anyone may be shown. A contact is someone else: the
/// value is made by [`crate::reader::reader_scope`] from sights, so whatever band a given scope
/// claims, a stored one included, it reaches no sealed row.
// TRIAL[scope-7]: the design gives "what is public" no place; the Gate hands in the places whose band-0 rows anyone may see (the docs' public stamp is on a facet).
pub fn contact_scope_value(contact: Id, given: Option<&ContactScope>, at: Moment, public: &[Place]) -> ScopeValue {
    let mut sights: Vec<Sight> = public.iter().map(|p| Sight { place: *p, window: Window::ALWAYS, floor: level::PUBLIC }).collect();
    if let Some(g) = given.filter(|g| g.contact == contact) {
        sights.extend(g.sights.iter().copied());
    }
    crate::reader::reader_scope(contact, at, crate::reader::Proved::Sights(&sights))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, ScopeValueRules};
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope.contact");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[test]
    fn an_unknown_contact_sees_only_what_is_public() {
        let world = Place::whole_world(id("world"));
        let v = contact_scope_value(id("stranger"), None, Moment(10), &[world]);
        assert!(v.admits(&world, Moment(5), level::PUBLIC));
        assert!(!v.admits(&world, Moment(5), level::PRIVATE));
        assert!(!v.admits(&world, Moment(5), level::UNSTAMPED), "an unstamped row is never public");
        // Another contact's scope does not apply.
        let owner = Giver { who: id("owner"), is_owner: true };
        let other = ContactScope::give(id("hana"), vec![Sight { place: world, window: Window::ALWAYS, floor: level::SENSITIVE }], &owner, Moment(1)).unwrap();
        assert_eq!(contact_scope_value(id("stranger"), Some(&other), Moment(10), &[world]), v);
    }

    /// "A sealed row is sealed from everyone else": a contact's given scope, whatever band it
    /// claims, is a scope of someone else.
    #[test]
    fn a_contact_given_every_band_is_still_shown_no_sealed_row() {
        let world = Place::whole_world(id("world"));
        let owner = Giver { who: id("owner"), is_owner: true };
        let given = ContactScope::give(id("contact"), vec![Sight { place: world, window: Window::ALWAYS, floor: u8::MAX }], &owner, Moment(1)).unwrap();
        let v = contact_scope_value(id("contact"), Some(&given), Moment(2), &[]);
        assert!(v.admits(&world, Moment(1), level::RESTRICTED) && !v.admits(&world, Moment(1), level::SEALED));
    }

    #[test]
    fn the_owner_gives_a_scope_and_anyone_the_gate_lets_narrows_it() {
        let world = Place::whole_world(id("world"));
        let project = Place { project: Axis::One(id("p")), ..world };
        let owner = Giver { who: id("owner"), is_owner: true };
        let agent = Giver { who: id("agent"), is_owner: false };
        let wide = vec![Sight { place: project, window: Window::ALWAYS, floor: level::SENSITIVE }];
        assert_eq!(ContactScope::give(id("hana"), wide.clone(), &agent, Moment(1)).unwrap_err().word, words::NOT_THE_OWNER);
        let s = ContactScope::give(id("hana"), wide, &owner, Moment(1)).unwrap();
        let v = contact_scope_value(id("hana"), Some(&s), Moment(2), &[]);
        assert!(v.admits(&project, Moment(1), level::SENSITIVE));
        assert!(!v.admits(&world, Moment(1), level::PUBLIC), "no public place was named");
        let narrower = vec![Sight { place: project, window: Window::ALWAYS, floor: level::PRIVATE }];
        let n = s.narrow(narrower, agent.who, Moment(3)).unwrap();
        assert!(!contact_scope_value(id("hana"), Some(&n), Moment(4), &[]).admits(&project, Moment(1), level::SENSITIVE));
        let wider = vec![Sight { place: world, window: Window::ALWAYS, floor: level::PRIVATE }];
        assert_eq!(n.narrow(wider, agent.who, Moment(5)).unwrap_err().word, words::NOT_NARROWER);
        assert_eq!(ContactScope::from_bytes(&n.to_bytes()).unwrap(), n);
    }
}

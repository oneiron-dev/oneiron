//! Who an audience names, and who an addressed row is for (the old fixes SC25 and SC27).
//!
//! Built from the cases of the old code, which the design has no sentence for yet (`NOTES.md`,
//! "Sentences the design lacks"): `crates/oneiron/src/workspace_roster/rooms/audience.rs`
//! (`names_actor_in`), `rooms/audience_notices.rs`, and
//! `crates/oneiron/src/claim/scoped_read/admission/notice_recipient.rs`. People sits above Scope,
//! so who a pen is anchored to and which roles a reader holds now are handed in as values.

use crate::ScopeValue;
use crate::reader::{Asked, Readable, readable};
use core_base::fingerprint::Id;
use core_base::register::Name;
use std::collections::BTreeSet;

/// A pen (an identity an agent writes under) and the person it is anchored to now, as People says
/// at the read. A pen anchored to no person has no entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub pen: Id,
    pub person: Id,
    /// False once the pen was retired.
    pub live: bool,
}

// CHOICE[SC25]: an audience names a pen by the pen's own id or by the person it is anchored to now; naming a pen names neither its person nor that person's other pens.
/// Everyone an audience names, each once: every id named, and under its own id every live pen
/// anchored to a named person. A pen named alone brings neither its person nor its siblings.
pub fn named(names: &[Id], anchors: &[Anchor]) -> BTreeSet<Id> {
    let mut all: BTreeSet<Id> = names.iter().copied().collect();
    all.extend(anchors.iter().filter(|a| a.live && names.contains(&a.person)).map(|a| a.pen));
    all
}

/// Who a row is addressed to, bound when it was written (a notice to someone, a card about someone).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Addressed {
    /// The readers it is for. They stay its readers whatever role they hold later.
    pub recipients: Vec<Id>,
    /// The roles admitted by name: whoever holds one of them at the read.
    pub roles: Vec<Name>,
    /// Readers it is shown to under no role and no binding (the one a card is about).
    pub excluded: Vec<Id>,
}

impl Addressed {
    // CHOICE[SC27]: an addressed row is for its bound recipients and for whoever holds an admitted role now; a recorded exclusion wins over both; the address narrows the reader rule and widens nothing.
    /// True when the row is for a read that stands for `who` (its own actor, and the person it
    /// authenticates) and holds `roles_now`.
    pub fn is_for(&self, who: &[Id], roles_now: &[Name]) -> bool {
        let any = |of: &[Id]| who.iter().any(|w| of.contains(w));
        !any(&self.excluded) && (any(&self.recipients) || self.roles.iter().any(|r| roles_now.contains(r)))
    }
}

/// The reader rule over rows that may be addressed: a row with no address is read as any row; an
/// addressed row is given only when it is for this read and the reader rule gives it too. A row
/// that is not for the reader is absent, exactly as a row that never existed.
pub fn readable_addressed<T>(reader: &ScopeValue, who: &[Id], roles_now: &[Name], asked: impl IntoIterator<Item = (Option<Addressed>, Asked<T>)>) -> Vec<Readable<T>> {
    let for_reader = asked.into_iter().filter(|(to, _)| to.as_ref().is_none_or(|to| to.is_for(who, roles_now)));
    readable(reader, for_reader.map(|(_, row)| row))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audience::Shown;
    use crate::reader::Sources;
    use crate::test_values::id;
    use crate::{Moment, Place, Sight, Window, level};

    /// SC25: a named person brings each of their live pens once, under the pen's own id; a pen
    /// named alone brings neither its person nor its siblings.
    #[test]
    fn sc_25_a_named_person_brings_their_live_pens_once_and_a_pen_named_alone_brings_no_sibling() {
        let (person, other) = (id("person"), id("another person"));
        let pen = |name: &'static str, person, live| Anchor { pen: id(name), person, live };
        let anchors = [pen("first pen", person, true), pen("second pen", person, true), pen("retired pen", person, false), pen("pen of another", other, true)];
        let set = |ids: &[Id]| ids.iter().copied().collect::<BTreeSet<Id>>();
        assert_eq!(named(&[person], &anchors), set(&[person, id("first pen"), id("second pen")]));
        assert_eq!(named(&[id("first pen")], &anchors), set(&[id("first pen")]), "neither the person nor the sibling");
        assert_eq!(named(&[person, id("first pen"), person], &anchors).len(), 3, "each once, however often named");
        assert_eq!(named(&[id("pen anchored to nobody")], &anchors), set(&[id("pen anchored to nobody")]));
    }

    /// SC27: an addressed row is given to its bound recipients and to whoever holds an admitted
    /// role now, never to someone it excludes, and only where the reader rule gives it too.
    #[test]
    fn sc_27_an_addressed_row_is_for_its_recipients_and_admitted_roles_and_never_for_the_excluded() {
        let owner_role = Name::new("test.role.owner");
        let card = Addressed { recipients: vec![id("recipient"), id("agent that acknowledges")], roles: vec![owner_role.clone()], excluded: vec![id("subject")] };
        let owner = std::slice::from_ref(&owner_role);
        assert!(card.is_for(&[id("recipient")], &[]), "bound at the write: no role is asked of a recipient later");
        assert!(card.is_for(&[id("agent that acknowledges"), id("its person")], &[]), "a read stands for its actor and its person");
        assert!(card.is_for(&[id("someone")], owner) && !card.is_for(&[id("someone")], &[]));
        assert!(!card.is_for(&[id("subject")], owner), "the exclusion wins over a role held now");
        assert!(!card.is_for(&[id("its pen"), id("subject")], &[]) && !Addressed::default().is_for(&[id("someone")], owner));
        // The address narrows the reader rule and widens nothing.
        let place = Place::whole_world(id("world"));
        let row = |name: &'static str| Asked { row: Shown { row: id(name), place, written: Moment(5), level: level::PRIVATE }, sources: Sources::Proved(vec![]), body: name };
        let asked = || vec![(Some(card.clone()), row("the card")), (None, row("a row for everyone here"))];
        let sees = |sights: Vec<Sight>| ScopeValue { reader: id("reader"), at: Moment(9), sights };
        let here = sees(vec![Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED }]);
        let got = |v: &ScopeValue, who: Id| readable_addressed(v, &[who], &[], asked()).into_iter().map(Readable::into_body).collect::<Vec<_>>();
        assert_eq!(got(&here, id("recipient")), ["the card", "a row for everyone here"]);
        assert_eq!(got(&here, id("bystander")), ["a row for everyone here"]);
        assert!(got(&sees(vec![]), id("recipient")).is_empty(), "a recipient whose scope does not hold the row's place is given nothing");
    }
}

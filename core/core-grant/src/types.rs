//! The written yes: who holds it, what it gives, where, who gave it, and how it may end
//! (DESIGN.md 3.6 "Plain line"; step 3, 1.8).

use core_base::fingerprint::Id;
use core_people::PersonId;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// The forms a pack names (who holds a Grant, where it reaches, its kinds, its id) are the seam's: defined once there.
pub use core_decls::grant::{EndChoice, GrantId, GrantKind, Holder, HolderKind, Reach};
// A pact's forms are the seam's too (need G52): the fold of its moves is `crate::pact`.
pub use core_decls::grant::{GuestPower, PactId};
pub use core_decls::grant::{BindingId, CircleRef, Fallback, GiveV2, GrantTarget, Regime};

/// The typed id of the person who holds a Grant.
pub trait HolderPerson {
    fn as_person(&self) -> Option<PersonId>;
}

impl HolderPerson for Holder {
    fn as_person(&self) -> Option<PersonId> {
        self.person_id().map(PersonId)
    }
}


/// Grant's rule of a reach. The form of a reach is the seam's (`core_decls::grant::Reach`, which a pack names in
/// the input of `grant.give`); whether it reaches a place is judged here.
pub trait ReachRule {
    /// True when a Grant (or a narrowing) written at `self` reaches an act at `target`.
    ///
    /// Authority written at a project reaches into its sub-projects: `chain` holds the target's
    /// ancestors (step 2, 4.1: "the chain of a project's parents", handed down; distance 0 is the
    /// place itself). Projects form a graph, so every ancestor counts (ARCH-0079 `#stacking`).
    fn reaches(&self, target: &Reach, chain: &ParentChain) -> bool;
}

impl ReachRule for Reach {
    fn reaches(&self, target: &Reach, chain: &ParentChain) -> bool {
        match (self, target) {
            (Reach::Vault, _) => true,
            (Reach::At(_), Reach::Vault) => false,
            (Reach::At(outer), Reach::At(place)) => {
                place.is_inside(outer) || chain.ancestors.iter().any(|(_, a)| a.is_inside(outer))
            }
        }
    }
}

/// Who said yes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Giver {
    /// The vault's first act, or its first commit with no root yet: the first Owner. The one give
    /// that needs no Grant, because none exists (DESIGN.md 3.1; step 2, 4.5).
    // CHOICE[C42]: if no Owner is named, the maker of the vault is its Owner.
    Root,
    /// A default that arrives with a build, proved by the digest of the build's table of default
    /// Grants (GR-10; ARCH-0093 1.5 "The engine's defaults").
    Build { table: [u8; 32] },
    /// A person of the vault, proved by the key that signed the give.
    Person(PersonId),
}

/// How far an agent's Grant counts on the machine an act runs on (GR-8). Machine's value
/// `core_machine::naming::AgentReach`, handed to [`crate::judge_on_machine`] as a plain value of the
/// same name and the same two answers, because Machine sits above Grant: the Gate maps `Acts` to
/// `Acts` and `Proposes` to `Proposes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentReach {
    /// The machine is named for the agent (or the actor is no agent, or the vault has no root).
    Acts,
    /// "Where the answer is no, the agent's reach on that machine is 'propose': its writes wait,
    /// and a holder taps" (ARCH-0093 1.6).
    Proposes,
}

/// A narrowing of one Grant: these powers no longer count for acts that `at` reaches. Along a
/// chain of parents the strictest wins: a narrowing at any ancestor applies (DESIGN.md 5, "A
/// sub-project's slice of authority is no wider than each parent's").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowing {
    pub at: Reach,
    pub removes: BTreeSet<Name>,
}

/// A Grant: this holder may use these powers here, given by someone, until it is taken back.
///
/// A role is a ready-made set of powers (a row of the role table); `powers` are named on top of
/// it ("Extra powers come from a named Grant on top of the role", ARCH-0082 `#powers`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub id: GrantId,
    pub holder: Holder,
    pub role: Option<Name>,
    pub powers: BTreeSet<Name>,
    pub reach: Reach,
    pub giver: Giver,
    /// The giver's Grant the give was judged under: the next link of the chain back to an Owner
    /// (GR-10). `None` for a give by the root or a build.
    pub parent: Option<GrantId>,
    pub kind: GrantKind,
    /// A maximum on a line: the line's plain id and a number in that line's unit (step 2, seam 1;
    /// #8064). Grant only carries it; what it counts against is Line's rule.
    pub line_maxima: BTreeMap<Id, u64>,
    pub narrowings: Vec<Narrowing>,
}

impl Grant {
    /// A Grant as a give makes it: no line maximum and no narrowing yet. Every caller outside this
    /// crate makes a Grant here, so a field added later (a Grant's band) is one line.
    #[allow(clippy::too_many_arguments)]
    pub fn new(id: GrantId, holder: Holder, role: Option<Name>, powers: BTreeSet<Name>, reach: Reach, giver: Giver, parent: Option<GrantId>, kind: GrantKind) -> Grant {
        Grant { id, holder, role, powers, reach, giver, parent, kind, line_maxima: BTreeMap::new(), narrowings: Vec::new() }
    }
}

/// A Grant's standing (step 3, 1.8, the first table). `None` is "no Grant yet".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantState {
    None,
    Standing,
    Ended,
}

/// The moves of the first table of step 3, 1.8, in its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantMove {
    Give,
    /// "ask for one": a check-in of the kind "grant"; nothing stands until it is answered.
    AskForOne,
    Use,
    Narrow,
    /// Only by a new give from someone who holds the wider power; never by the holder.
    Widen,
    /// "take back, or give up".
    TakeBack,
    /// Only a Grant of a kind that ends by time.
    RunOut,
}

/// A person's say over their own data (DESIGN.md 3.6 "Two things stay apart"; ARCH-0082 "A
/// person's own data: that person"): a Grant whose giver IS the person the data is about.
///
/// The type has no giver field: `about` is the giver, so a yes over someone's data given by anyone
/// else cannot be written. It is judged only by [`crate::judge_own_data`], where no Owner, no
/// role and no ladder climbs past the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnDataGrant {
    pub id: GrantId,
    /// The person the data is about, who gave this yes.
    pub about: PersonId,
    pub holder: Holder,
    pub powers: BTreeSet<Name>,
    pub reach: Reach,
}

/// A guest Grant: held by someone of another vault, in the namespace of a pact. The vault's
/// roster never reads it and it never widens the host vault (the federation page
/// `#guest-federation`; ARCH-0043 `#guest-grants`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestGrant {
    pub id: GrantId,
    /// The accountable guest actor, an id of the other vault.
    pub guest: Id,
    pub powers: BTreeSet<GuestPower>,
    pub place: Place,
    pub state: GrantState,
}

/// A pact with another vault: the namespace its guest Grants live in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pact {
    pub id: PactId,
    /// The other vault's id.
    pub peer_vault: Id,
    /// The Owner who made it. For a pact of two-Owner terms: the least of this vault's Owners who moved it, or
    /// the other vault's id while only the other Owner has.
    pub made_by: PersonId,
    pub standing: bool,
    pub guests: BTreeMap<GrantId, GuestGrant>,
    /// The two-Owner moves folded for it (need G52), read by [`crate::pact::view`]. Empty for a pact made by
    /// `grant.act.pact_make`. Its row is a stored form with names, so a pact's row may grow.
    #[serde(default)]
    pub moves: crate::pact::PactMoves,
}

/// Labels are display data only. A manager can bind within this envelope but
/// cannot change the clauses, confer outside the area or remove obligations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Circle {
    pub id: CircleRef,
    pub label: String,
    pub reach: Reach,
    pub membership_envelope: BTreeSet<Name>,
    pub restrictions: BTreeSet<Name>,
    pub obligations: BTreeSet<Name>,
}

impl Circle {
    pub fn restrictive(&self) -> bool {
        !self.restrictions.is_empty() || !self.obligations.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clause {
    pub id: GrantId,
    pub give: GiveV2,
    pub giver: Giver,
    pub start: Option<Id>,
    pub revocations: BTreeSet<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingState {
    Active,
    RestrictionsOnly,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub subject: Holder,
    pub circle: CircleRef,
    /// A snapshot admits only these clause ids, never reviving a revoked clause.
    pub pin: Option<BTreeSet<GrantId>>,
    pub expires: Option<Moment>,
    pub timed_release: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub id: BindingId,
    pub member: Membership,
    pub state: BindingState,
    pub change_set_id: Id,
    pub add: Id,
    pub parents: BTreeSet<Id>,
    pub confirmations: BTreeMap<GrantId, BTreeSet<Id>>,
    pub ends: BTreeSet<Id>,
    pub releases: BTreeSet<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitKind {
    Restrict { removes: BTreeSet<Name> },
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub subject: Holder,
    pub reach: Reach,
    pub kind: LimitKind,
    pub expires: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuedLimit {
    pub id: Id,
    pub limit: Limit,
    pub issuer: PersonId,
    pub authored_under: GrantId,
    pub owner_basis: bool,
    pub change_set_id: Id,
    pub releases: BTreeSet<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeltaKind {
    Room,
    Share,
    Roster,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterializedDelta {
    pub id: Id,
    pub kind: DeltaKind,
    pub via: BTreeSet<BindingId>,
    pub kept: bool,
}

impl MaterializedDelta {
    pub fn standing(&self) -> bool {
        self.kept || !self.via.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndMembership {
    pub binding: BindingId,
    pub keep: BTreeSet<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Circle(Circle),
    Bind(Membership),
    Confirm(BindingId),
    Leave(EndMembership),
    Move { from: EndMembership, to: Membership },
    Block(Limit),
    ReleaseLimit(Id),
    ReleaseRestrictions(BindingId),
    Materialize(MaterializedDelta),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSet {
    pub change_set_id: Id,
    /// A self-leave need not cite a Grant.
    pub authored_under: Option<GrantId>,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Impact {
    Positive {
        subject: Holder,
        circle: CircleRef,
        added: bool,
    },
    Restrictive {
        subject: Holder,
        retained: bool,
    },
    Delta {
        id: Id,
        standing: bool,
        kept: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub change_set_id: Id,
    pub impacts: Vec<Impact>,
}

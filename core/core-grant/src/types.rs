//! The written yes: who holds it, what it gives, where, who gave it, and how it may end
//! (DESIGN.md 3.6 "Plain line"; step 3, 1.8).

use core_base::fingerprint::Id;
use core_people::PersonId;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

core_base::typed_id!(
    /// The id of a Grant: the fingerprint of the act that gave it. A widening keeps the id
    /// (step 3, 1.8: "the wider Grant replaces the earlier row").
    pub GrantId, "grant.grant"
);

core_base::typed_id!(
    /// The id of a pact with another vault, under which guest Grants are given.
    pub PactId, "grant.pact"
);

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
    pub fn person(person: PersonId) -> Holder {
        Holder { kind: HolderKind::Person, id: person.0 }
    }
    pub fn machine(machine: Id) -> Holder {
        Holder { kind: HolderKind::Machine, id: machine }
    }
    pub fn pack(pack: Id) -> Holder {
        Holder { kind: HolderKind::Pack, id: pack }
    }
    pub fn as_person(&self) -> Option<PersonId> {
        (self.kind == HolderKind::Person).then_some(PersonId(self.id))
    }
}

/// Where a Grant reaches: the whole vault, or one place and what lies under it.
// OPEN[C-07]: world against vault is his; a `Place` names exactly one world, so "the whole vault" is a reach of its own here.
// TRIAL[grant-2]: `core_rows::scope::Place` cannot name the whole vault, which an Owner's and an Admin's Grant need; built `Reach::Vault` beside `Reach::At(Place)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reach {
    Vault,
    At(Place),
}

impl From<Place> for Reach {
    fn from(place: Place) -> Reach {
        Reach::At(place)
    }
}

impl Reach {
    /// True when a Grant (or a narrowing) written at `self` reaches an act at `target`.
    ///
    /// Authority written at a project reaches into its sub-projects: `chain` holds the target's
    /// ancestors (step 2, 4.1: "the chain of a project's parents", handed down; distance 0 is the
    /// place itself). Projects form a graph, so every ancestor counts (ARCH-0079 `#stacking`).
    pub fn reaches(&self, target: &Reach, chain: &ParentChain) -> bool {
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

/// The closed list of kinds of Grant. A pack may ship presets for its own verbs; it may not ship a
/// kind of Grant (DESIGN.md 3.6 "Roles").
///
/// GR-7: an ordinary Grant has no end date, and this type gives it no field to hold one. Only the
/// three kinds the docs name carry an end (DESIGN.md 3.6 "No end date is added").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantKind {
    /// Stands until it is taken back.
    Ordinary,
    /// A Delegate's Grant: one hop, never passed on, ending within 90 days of the give, and met
    /// with its parent Grant at each use (ARCH-0093 1.2).
    Delegate { ends: Moment },
    /// A support Grant: given by an Owner only; ends at a real-time deadline, read on the recording
    /// clock (GR-9; DEC-0006 `#delegation-clock-support`).
    Support { ends: Moment },
    /// A free-form compute permit (DESIGN.md 3.6).
    // TRIAL[grant-6]: choice C65 keeps this permit's end in the compute pack, but a pack may not ship a kind of Grant; built here as the third kind step 1 3.6 names.
    ComputePermit { ends: Moment },
}

impl GrantKind {
    /// The end this kind carries, if it is one of the three that may.
    pub fn ends(&self) -> Option<Moment> {
        match self {
            GrantKind::Ordinary => None,
            GrantKind::Delegate { ends } | GrantKind::Support { ends } | GrantKind::ComputePermit { ends } => {
                Some(*ends)
            }
        }
    }
    /// Whether the holder may pass on what this Grant gives (step 3, 1.8 row "give": "a Delegate
    /// cannot"). Only an ordinary Grant lets its holder give.
    pub fn may_pass_on(&self) -> bool {
        matches!(self, GrantKind::Ordinary)
    }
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

/// What a guest Grant may give. "Cannot widen is an encoding fact" (ARCH-0043 `#guest-grants`):
/// the type holds only reading and proposing back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GuestPower {
    Read,
    Propose,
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
    /// The Owner who made it.
    pub made_by: PersonId,
    pub standing: bool,
    pub guests: BTreeMap<GrantId, GuestGrant>,
}

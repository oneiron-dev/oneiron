//! Grant's declared forms: who holds a Grant, where a Grant reaches, its kinds, the input form of `grant.give`
//! (the packs' need ADEF-NEW-2), and the names of the core's roles and powers.
//!
//! Owner: Grant (`core-grant`). Data only: a holder is a plain id with its kind. Giving, narrowing, passing on and
//! judging a Grant (also whether a reach reaches a place: `core_grant::ReachRule`) stay in `core-grant`; the typed
//! id of a person is People's form (`crate::people::PersonId`).

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::Batch;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod pact;
pub use pact::{
    GuestPower, PURPOSE_PACT_ENDING, PURPOSE_PACT_TERMS, PactEndKind, PactEnding, PactId, PactParty, PactProof, PactShare,
    PactState, PactTerms, PactView,
};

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

/// The single chosen Grant basis carried by the Gate to a verb's body (no `SettingOpen`,
/// no second authority decision inside bodies).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GrantBasis {
    /// Structural live Owner acting directly for self.
    Owner {
        grant: GrantId,
    },
    /// Role power cell + holder's standing membership Grant in that role.
    Role {
        role: Name,
        membership_grant: GrantId,
        giver: Option<crate::people::PersonId>,
        from_default: bool,
    },
    /// Explicit Grant naming the act power (directly or translated from a historical `setting.key.<K>`).
    Explicit {
        grant: GrantId,
        giver: Option<crate::people::PersonId>,
    },
    /// Revocable translated legacy vault opening Grant from a historical settled `owner_open` slot.
    LegacyOpening {
        grant: GrantId,
        giver: Option<crate::people::PersonId>,
    },
    /// Verified local single-use Check-in `ApproveOnce` spend.
    Once {
        ask: Id,
    },
    /// No privileged act-power basis stands for this call (ordinary branch only).
    None,
}

impl GrantBasis {
    /// True when this call carries an affirmative Grant basis (Owner, Role, Explicit,
    /// LegacyOpening, or Once spend).
    pub fn is_granted(&self) -> bool {
        !matches!(self, GrantBasis::None)
    }

    /// True ONLY when the caller is a live structural Owner acting directly for self.
    pub fn is_direct_owner(&self) -> bool {
        matches!(self, GrantBasis::Owner { .. })
    }

    /// Primary Grant id of this basis, when backed by a Grant (`Owner`, `Role`, `Explicit`,
    /// or `LegacyOpening`).
    pub fn grant(&self) -> Option<GrantId> {
        match self {
            GrantBasis::Owner { grant }
            | GrantBasis::Role {
                membership_grant: grant,
                ..
            }
            | GrantBasis::Explicit { grant, .. }
            | GrantBasis::LegacyOpening { grant, .. } => Some(*grant),
            GrantBasis::Once { .. } | GrantBasis::None => None,
        }
    }

    /// Giver person id when recorded on the underlying Grant source.
    pub fn giver(&self) -> Option<crate::people::PersonId> {
        match self {
            GrantBasis::Role { giver, .. }
            | GrantBasis::Explicit { giver, .. }
            | GrantBasis::LegacyOpening { giver, .. } => *giver,
            GrantBasis::Owner { .. } | GrantBasis::Once { .. } | GrantBasis::None => None,
        }
    }

    /// Check-in ask id when backed by a verified local `ApproveOnce` spend.
    pub fn once_ask(&self) -> Option<Id> {
        match self {
            GrantBasis::Once { ask } => Some(*ask),
            _ => None,
        }
    }
}

/// Historical Owner-access decision type (with `SettingOpen` retired by type).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OwnerAccess {
    /// Existing live Owner in their own direct call.
    Direct,
    /// Live person acting for self under an explicit Grant with strict Owner provenance.
    Named {
        grant: GrantId,
        giver: crate::people::PersonId,
    },
    /// No opening stands for this call.
    Closed,
}

impl OwnerAccess {
    /// True when the Owner branch is open (`Direct` or `Named`).
    pub fn is_open(self) -> bool {
        !matches!(self, OwnerAccess::Closed)
    }

    /// The opening Grant id when opened by a named Owner Grant.
    pub fn grant(self) -> Option<GrantId> {
        match self {
            OwnerAccess::Named { grant, .. } => Some(grant),
            OwnerAccess::Direct | OwnerAccess::Closed => None,
        }
    }
}

/// Internal representation enforcing by type that a bound Owner-access decision is either an
/// ordinary [`OwnerAccess`] decision (carrying no Check-in spend) or a verified local one-act
/// `Once` opening paired with a non-empty Check-in spend [`Batch`].
#[derive(Clone, Debug, PartialEq, Eq)]
enum OwnerAccessDecision<A> {
    Ordinary(OwnerAccess),
    Once { ask: A, spend: Batch },
}

/// Bound one-act Owner-access result carrying either an ordinary [`OwnerAccess`] decision or a
/// verified local one-act `Once` basis paired with its Check-in spend [`Batch`].
///
/// Leaves [`OwnerAccess`] unchanged so existing family adapters matching on ordinary decisions stay
/// compatible, while [`Self::is_open`] exposes the common affirmative branch and [`Self::once`]
/// exposes the local one-act basis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerAccessBound<A> {
    decision: OwnerAccessDecision<A>,
}

impl<A> OwnerAccessBound<A> {
    /// Wraps an ordinary [`OwnerAccess`] decision with an empty Check-in spend batch.
    pub fn from_ordinary(ordinary: OwnerAccess) -> Self {
        Self {
            decision: OwnerAccessDecision::Ordinary(ordinary),
        }
    }

    /// Closed decision carrying neither an ordinary opening nor a `Once` basis.
    pub fn closed() -> Self {
        Self::from_ordinary(OwnerAccess::Closed)
    }

    /// Constructs a local `Once` decision paired with its verified Check-in spend [`Batch`].
    /// Returns [`Self::closed`] if `spend` is empty so `Once` cannot stand without a Check-in
    /// spend change.
    pub fn from_once(ask: A, spend: Batch) -> Self {
        if spend.is_empty() {
            return Self::closed();
        }
        Self {
            decision: OwnerAccessDecision::Once { ask, spend },
        }
    }

    /// The ordinary [`OwnerAccess`] decision (`OwnerAccess::Closed` when opened only via `Once`).
    pub fn ordinary(&self) -> OwnerAccess {
        match self.decision {
            OwnerAccessDecision::Ordinary(ordinary) => ordinary,
            OwnerAccessDecision::Once { .. } => OwnerAccess::Closed,
        }
    }

    /// The `Once` basis (`core_checkin::AskId` at the Gate) when opened by a verified one-act
    /// local opening.
    pub fn once(&self) -> Option<A>
    where
        A: Copy,
    {
        match self.decision {
            OwnerAccessDecision::Ordinary(_) => None,
            OwnerAccessDecision::Once { ask, .. } => Some(ask),
        }
    }

    /// Common affirmative accessor: true for `Direct`, `Named`, or `Once`.
    pub fn is_open(&self) -> bool {
        match self.decision {
            OwnerAccessDecision::Ordinary(ordinary) => ordinary.is_open(),
            OwnerAccessDecision::Once { .. } => true,
        }
    }

    /// The opening Grant id when opened by a named Owner Grant; `None` for `Direct`,
    /// `Once`, and `Closed`.
    pub fn grant(&self) -> Option<GrantId> {
        self.ordinary().grant()
    }

    /// Consumes the bound decision and returns the Check-in spend [`Batch`] for `Once`, or an
    /// empty [`Batch`] otherwise.
    pub fn into_spend(self) -> Batch {
        match self.decision {
            OwnerAccessDecision::Ordinary(_) => Batch::new(),
            OwnerAccessDecision::Once { spend, .. } => spend,
        }
    }
}

/// Derives the registered privileged act power name `x.power.y` for verb `x.y` (inserting
/// `.power.` after the first dot). Rejects names without a dot, invalid names, or names already
/// under `.power.` or `.owner_open.`.
pub fn act_power_name(verb: &str) -> Option<Name> {
    let parsed_verb = Name::parse(verb).ok()?;
    let (first, rest) = verb.split_once('.')?;
    if first.is_empty()
        || rest.is_empty()
        || rest == "power"
        || rest.starts_with("power.")
        || rest == "owner_open"
        || rest.starts_with("owner_open.")
    {
        return None;
    }
    let power = Name::parse(&format!("{first}.power.{rest}")).ok()?;
    (power != parsed_verb).then_some(power)
}

/// Zero-allocation predicate: true iff `power` has the privileged act-power shape `<first>.power.<rest>`.
pub fn is_act_power_name(power: &Name) -> bool {
    power
        .as_str()
        .split_once('.')
        .is_some_and(|(first, tail)| {
            !first.is_empty()
                && tail
                    .strip_prefix("power.")
                    .is_some_and(|rest| !rest.is_empty())
        })
}

/// Inverse of [`act_power_name`]: returns the verb `x.y` for a valid `x.power.y` act power.
/// Returns `None` for ordinary powers like `x.y` or malformed strings.
pub fn verb_of_act_power(power: &Name) -> Option<Name> {
    let (first, tail) = power.as_str().split_once('.')?;
    let rest = tail.strip_prefix("power.")?;
    let verb = Name::parse(&format!("{first}.{rest}")).ok()?;
    (act_power_name(verb.as_str()).as_ref() == Some(power)).then_some(verb)
}

/// Historical risky Setting key spelling (`<first>.owner_open.<rest>`), retained ONLY for old
/// pin/log/receipt/request decoding and legacy translation. Never used for live registration.
pub fn owner_open_key(verb: &str) -> Option<Name> {
    let (first, rest) = verb.split_once('.')?;
    Name::parse(&format!("{first}.owner_open.{rest}")).ok()
}

/// The purpose of the receipt basis id recorded when an `owner_open` risky Setting opens a call.
pub const PURPOSE_OWNER_OPEN_SETTING: Purpose = Purpose::new("gate.owner_open_setting");

/// The deterministic receipt basis id recorded in the final basis slot when `key` opens a call via
/// historical `owner_open` Setting slots (old receipt decoding only).
pub fn owner_open_setting_basis(key: &Name) -> Id {
    Id::of(PURPOSE_OWNER_OPEN_SETTING, &[key.as_str().as_bytes()])
}

/// The purpose of the id of a pack as a holder of Grants.
pub const PURPOSE_PACK_HOLDER: Purpose = Purpose::new("gate.pack_holder");

/// A pack as the holder of its own Grant: the ONE rule by which a pack's name becomes a holder. The Gate proves
/// an act the core starts for a pack as this holder, and a body asks "is this act my pack's own" of the same rule
/// (`core_pack_api::ActContext::is_own_act_of`).
// TRIAL[gate-g3-5]: no notion says how a pack's name becomes the id of a Grant's holder (grant-1 gives a plain Id); built as an id of the name under the purpose `gate.pack_holder`.
pub fn pack_holder(pack: &Name) -> Holder {
    Holder::pack(Id::of(PURPOSE_PACK_HOLDER, &[pack.as_str().as_bytes()]))
}

core_base::typed_id!(
    /// The id of a Grant: the fingerprint of the act that gave it. A widening keeps the id
    /// (step 3, 1.8: "the wider Grant replaces the earlier row").
    pub GrantId, "grant.grant"
);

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

/// The closed list of kinds of Grant. A pack may ship presets for its own verbs; it may not ship a
/// kind of Grant (DESIGN.md 3.6 "Roles").
///
/// GR-7: an ordinary Grant has no end date unless the Owner sets `keys::PERSON_ACCESS_ENDS_AFTER_MS` or its
/// giver writes one (`OrdinaryEnding`, S19-PERSON, the owner's ruling of 2 Dec 2026 on how long access lasts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantKind {
    /// Stands until it is taken back.
    #[default]
    Ordinary,
    /// A Delegate's Grant: one hop, never passed on, ending at the end its giver writes, and met
    /// with its parent Grant at each use (ARCH-0093 1.2).
    Delegate { ends: Moment },
    /// A support Grant: given by an Owner only; ends at a real-time deadline, read on the recording
    /// clock (GR-9; DEC-0006 `#delegation-clock-support`).
    Support { ends: Moment },
    /// A free-form compute permit (DESIGN.md 3.6).
    // TRIAL[grant-6]: choice C65 keeps this permit's end in the compute pack, but a pack may not ship a kind of Grant; built here as the third kind step 1 3.6 names.
    ComputePermit { ends: Moment },
    /// An ordinary Grant whose end is chosen at its give (S19-PERSON): the vault's default for a person
    /// (`keys::PERSON_ACCESS_ENDS_AFTER_MS`), an end of the giver's, or none. Added last, so the bytes of
    /// every older kind read as before. It can NOT end a Grant given before it: a give carries its own end.
    OrdinaryEnding { end: EndChoice },
    /// A Delegate's Grant whose end is chosen at its give (S19-DELEGATE): the vault's default
    /// (`keys::DELEGATE_ENDS_AFTER_MS`), an end of the giver's, or none. One hop and met with its parent, as
    /// `Delegate`. Added last.
    DelegateEnding { end: EndChoice },
    /// A proposal-only Grant for an agent: explicit powers, no role, never passed on, whose writes
    /// wait for an independent Check-in even on a named machine. Added last so every older kind
    /// keeps its canonical and positional bytes.
    Proposal { end: EndChoice },
}

/// The end a giver writes on a give (S19). `Default` is resolved at the give into `At` or `Never` from the
/// vault's Setting for that kind of holder; a Grant that still says `Default` after its give has no end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndChoice {
    Default,
    At(Moment),
    Never,
}

impl GrantKind {
    /// The end this kind carries, if it is one of the three that may.
    pub fn ends(&self) -> Option<Moment> {
        match self {
            GrantKind::Ordinary => None,
            GrantKind::Delegate { ends } | GrantKind::Support { ends } | GrantKind::ComputePermit { ends } => {
                Some(*ends)
            }
            GrantKind::OrdinaryEnding { end }
            | GrantKind::DelegateEnding { end }
            | GrantKind::Proposal { end } => match end {
                EndChoice::At(ends) => Some(*ends),
                EndChoice::Default | EndChoice::Never => None,
            },
        }
    }
    /// Whether this is a Delegate's Grant: one hop, met with its parent Grant at each use.
    pub fn is_delegate(&self) -> bool {
        matches!(self, GrantKind::Delegate { .. } | GrantKind::DelegateEnding { .. })
    }
    /// Whether this is an ordinary Grant, with or without an end.
    pub fn is_ordinary(&self) -> bool {
        matches!(self, GrantKind::Ordinary | GrantKind::OrdinaryEnding { .. })
    }
    /// Whether this is a proposal-only Grant for an agent: writes wait for independent Check-in.
    pub fn is_proposal(&self) -> bool {
        matches!(self, GrantKind::Proposal { .. })
    }
    /// Whether the holder may pass on what this Grant gives (step 3, 1.8 row "give": "a Delegate
    /// cannot"). Only an ordinary Grant lets its holder give.
    pub fn may_pass_on(&self) -> bool {
        self.is_ordinary()
    }
}

/// The input of `grant.give`: a Grant written by hand, of named powers (or a role) to a holder at a reach. A body
/// sends it as the arguments of an input frame (`core_pack_api::ActInput::args`, encoded with `postcard`); the verb
/// answers nothing.
/// It can NOT give what the giver does not hold: the Gate asks the power `grant.give` of everyone the call
/// travels under, and Grant's own rule judges each power, the reach and the kind. It can NOT give the Owner role
/// (`grant.make_owner` is a verb of its own), narrow or take back a Grant, or go with no ask where a give by hand
/// would wait for one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Give {
    pub holder: Holder,
    pub role: Option<Name>,
    pub powers: BTreeSet<Name>,
    pub reach: Reach,
    pub kind: GrantKind,
    pub line_maxima: BTreeMap<Id, u64>,
    /// Set when this give widens a standing Grant: the wider Grant replaces the earlier row and
    /// keeps its id.
    pub widens: Option<GrantId>,
}

impl Give {
    /// A give of a role or powers to a holder at a reach: no maximum on a line, widening nothing.
    /// Every caller outside Grant makes a give here, so a field added later (a Grant's band)
    /// is one line.
    pub fn new(holder: Holder, role: Option<Name>, powers: BTreeSet<Name>, reach: Reach, kind: GrantKind) -> Give {
        Give { holder, role, powers, reach, kind, line_maxima: BTreeMap::new(), widens: None }
    }
    /// The same give as the widening of a standing Grant of the same holder.
    pub fn widening(self, grant: GrantId) -> Give {
        Give { widens: Some(grant), ..self }
    }
}

/// A reference, not a second circle namespace. For a Scope circle this is precisely
/// the id in the SettingPlace::Circle proved by the Gate (including personal scope).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CircleRef(pub Id);

impl CircleRef {
    pub fn place(self) -> crate::setting::SettingPlace {
        crate::setting::SettingPlace::Circle(self.0)
    }

    pub fn from_place(place: crate::setting::SettingPlace) -> Option<Self> {
        match place {
            crate::setting::SettingPlace::Circle(id) => Some(Self(id)),
            _ => None,
        }
    }
}

core_base::typed_id!(pub BindingId, "grant.binding");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantTarget {
    Direct(Holder),
    Conditional(CircleRef),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Regime {
    Independent,
    Bound { sponsor_basis: GrantId },
}

/// Each expansion is a new, independently revocable clause. Parents are checked
/// against signed ancestry; they are not themselves proof of having seen an act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveV2 {
    pub target: GrantTarget,
    pub powers: BTreeSet<Name>,
    pub reach: Reach,
    pub regime: Regime,
    pub authored_under: GrantId,
    pub parents: BTreeSet<Id>,
    pub change_set_id: Id,
    #[serde(default)]
    pub kind: GrantKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fallback {
    pub unverified: Option<CircleRef>,
    pub unclassified: Option<CircleRef>,
}

/// The names of the seven presets (ARCH-0043 `#seven-presets`; ROLES-CHECKIN = A, 10 Nov 2026).
pub mod roles {
    use core_base::register::Name;
    /// Fixed by structure: an Owner holds every power by its own proof, not by a row
    /// (ARCH-0093 1.5: "An Owner of the vault holds every class by his own proof").
    // TRIAL[grant-3]: the Owner is one of the seven rows of the Setting, yet fixed by structure; its row is shown and never read, so changing it changes nothing.
    pub const OWNER: Name = Name::new("owner");
    pub const DEPUTY: Name = Name::new("deputy");
    pub const ADMIN: Name = Name::new("admin");
    pub const STEWARD: Name = Name::new("steward");
    pub const MEMBER: Name = Name::new("member");
    pub const DELEGATE: Name = Name::new("delegate");
    pub const GUEST: Name = Name::new("guest");
}

/// The core's powers named by the default role table, one per act class of ARCH-0082 `#act-table`
/// and per capability of ARCH-0043 `#shared-vault-authority`.
// TRIAL[grant-5]: the docs give powers per act class, not per verb, and the other notions' verbs are not declared yet; these names are this crate's proposal, and each verb must declare which power it needs.
pub mod powers {
    use core_base::register::Name;
    /// Read (ARCH-0082 `#read-no-act-class`: "READ and DRAFT are powers").
    pub const READ: Name = Name::new("memory.read");
    /// Reversible work.
    pub const WORK: Name = Name::new("memory.write");
    /// Read and build (derive) across the vault root: the Steward's, never inherited.
    pub const DERIVE: Name = Name::new("memory.derive");
    pub const ARCHIVE: Name = Name::new("memory.archive");
    /// Delete one's own items: the baseline no role below Member lacks (`#delete-own-items`).
    pub const DELETE_OWN: Name = Name::new("memory.delete_own");
    /// Delete items in scope.
    pub const DELETE: Name = Name::new("memory.delete");
    pub const ERASE: Name = Name::new("memory.erase");
    /// Share one's own item (`#share-own-items`).
    pub const SHARE_OWN: Name = Name::new("memory.share_own");
    /// Outbound send under a delegated identity.
    pub const SEND_AS_IDENTITY: Name = Name::new("gate.send_as_identity");
    /// Read typed run evidence across the core evidence boundary (held by no non-Owner preset).
    pub const READ_RUN_EVIDENCE: Name = Name::new("gate.read_run_evidence");
    /// Add a member.
    pub const INVITE: Name = Name::new("people.invite");
    /// Remove a member.
    pub const REMOVE: Name = Name::new("people.remove");
    /// Raise or demote a member: give or take back a role.
    pub const ASSIGN_ROLE: Name = Name::new("grant.role.assign");
    /// Widen another's Grant, by named powers only: give powers one holds.
    pub const GIVE: Name = Name::new("grant.give");
    /// Take back or narrow a Grant one did not give.
    pub const TAKE_BACK: Name = Name::new("grant.take_back");
    pub const SPEND_ABOVE_CAP: Name = Name::new("line.spend_above_cap");
    pub const BILLING: Name = Name::new("line.billing");
    /// Sign as the vault.
    pub const SIGN_AS_VAULT: Name = Name::new("vault.sign");
    pub const VAULT_DELETE: Name = Name::new("vault.delete");

    /// Every power above, in one list.
    pub const CORE: &[Name] = &[
        READ, WORK, DERIVE, ARCHIVE, DELETE_OWN, DELETE, ERASE, SHARE_OWN, SEND_AS_IDENTITY, INVITE, REMOVE,
        ASSIGN_ROLE, GIVE, TAKE_BACK, SPEND_ABOVE_CAP, BILLING, SIGN_AS_VAULT, VAULT_DELETE,
        READ_RUN_EVIDENCE,
    ];

    // Second pass: powers the core's verbs declare as their own names (the Gate's notes
    // NOTES-VERBS-A and -B), named here so that a role row can hold them. Each keeps the meaning
    // of the verb of that name; the notion under whose prefix it sits owns the verb.

    /// Start a project inside a parent: Project's power (`core_project::powers::START`); "The tap
    /// is the Grant move" (ARCH-0067 `#agents`).
    // TRIAL[grant-13]: no page names a role for starting a project; read from "the tap is the Grant move" and ARCH-0082's row "Widen another's grant" (Admin go, Member own items go, Steward blocked by ARCH-0043), though the verb declares the class reversible work.
    pub const START_PROJECT: Name = Name::new("project.start");
    /// A person's yes over their own data ("A person's own data: that person", ARCH-0082).
    pub const GIVE_OWN_DATA: Name = Name::new("grant.give_own_data");
    /// One's own keys and way back in ("members hold their own keys by default", ARCH-0043
    /// `#owner-enrol`). People's rule asks the power to add people for a key of someone else.
    pub const ENROL_KEY: Name = Name::new("people.enrol_key");
    pub const REMOVE_KEY: Name = Name::new("people.remove_key");
    pub const SET_RECOVERY_ROOT: Name = Name::new("people.set_recovery_root");
    pub const START_WAY_BACK: Name = Name::new("people.start_way_back");
    pub const CANCEL_WAY_BACK: Name = Name::new("people.cancel_way_back");
    /// Answer an ask: "a holder may answer only what it could do itself without asking"
    /// (ARCH-0082 `#ladder`); who is on the ladder is Check-in's.
    pub const ANSWER: Name = Name::new("checkin.answer");
    /// Write a check-in mode row: "Tighten your own row: the actor itself" (ARCH-0082 `#changing`);
    /// which rows a writer may change is Check-in's.
    pub const WRITE_MODE_ROW: Name = Name::new("checkin.write_mode_row");
    /// Withdraw an ask (`checkin.withdraw`): an Owner any ask, anybody else only an ask they made
    /// themselves; that rule is Check-in's (`checkin.not_own_ask`).
    pub const WITHDRAW: Name = Name::new("checkin.withdraw");
    /// Erase the whole vault (the Erase row, C).
    pub const VAULT_ERASE: Name = Name::new("vault.erase");
    /// Erase a secret (the Erase row, C).
    pub const SECRET_ERASE: Name = Name::new("secret.erase");
    /// Line's billing moves beyond open, read and give back (the Billing row).
    pub const WRITE_OFF: Name = Name::new("line.write_off");
    pub const MOVE_ISSUER: Name = Name::new("line.move_issuer");

    /// Sign people in (card T23): a Grant to a MACHINE. An act that machine signs for an actor it
    /// names counts as that person's, when the person's record binds an account at that machine.
    /// The rooting gives it to the machine at the root of a hosted vault; any later give of it is
    /// an owning act (Grant asks the Owner's key). What it can NOT reach: it is in no role's row
    /// and in neither list below, so no person holds it by a role; it proves nobody whose record
    /// binds no account at that machine, and it never stands for an Owner's owning.
    pub const SIGN_PEOPLE_IN: Name = Name::new("people.sign_people_in");

    /// The powers of a person's own keys and way back in.
    pub const OWN_KEYS: &[Name] = &[ENROL_KEY, REMOVE_KEY, SET_RECOVERY_ROOT, START_WAY_BACK, CANCEL_WAY_BACK];

    /// Every power of the second pass, in one list.
    pub const OF_VERBS: &[Name] = &[
        START_PROJECT, GIVE_OWN_DATA, ENROL_KEY, REMOVE_KEY, SET_RECOVERY_ROOT, START_WAY_BACK, CANCEL_WAY_BACK, ANSWER,
        WRITE_MODE_ROW, WITHDRAW, VAULT_ERASE, SECRET_ERASE, WRITE_OFF, MOVE_ISSUER,
    ];

    /// The 17 open core act powers shipped to `deputy` and `admin` in the core default role rows.
    pub const VAULT_RECEIPTS: Name = Name::new("vault.power.receipts");
    pub const MEMORY_OWNER_ACCESS: Name = Name::new("memory.power.owner_access");
    pub const CHECKIN_ERASE_ENTRIES: Name = Name::new("checkin.power.erase_entries");
    pub const GRANT_RESUME: Name = Name::new("grant.power.resume");
    pub const MACHINE_SET_NAME: Name = Name::new("machine.power.set_name");
    pub const SCOPE_READ_ROSTER: Name = Name::new("scope.power.read_roster");
    pub const SCOPE_READ_ROOMS: Name = Name::new("scope.power.read_rooms");
    pub const SCOPE_LINK_ROOM_PROJECT: Name = Name::new("scope.power.link_room_project");
    pub const SCOPE_ADD_TO_ROOM: Name = Name::new("scope.power.add_to_room");
    pub const SCOPE_SET_ROOM_ROLE: Name = Name::new("scope.power.set_room_role");
    pub const SCOPE_REMOVE_FROM_ROOM: Name = Name::new("scope.power.remove_from_room");
    pub const SCOPE_START_THREAD: Name = Name::new("scope.power.start_thread");
    pub const SCOPE_ADD_TO_THREAD: Name = Name::new("scope.power.add_to_thread");
    pub const SCOPE_REMOVE_FROM_THREAD: Name = Name::new("scope.power.remove_from_thread");
    pub const SCOPE_GIVE_CONTACT_SCOPE: Name = Name::new("scope.power.give_contact_scope");
    pub const GRANT_PACT_DISCONNECT: Name = Name::new("grant.power.pact_disconnect");
    pub const GRANT_PACT_RESIGN: Name = Name::new("grant.power.pact_resign");

    /// Shut core act power for `scope.release` (`Loss::SecretLeaving`); never shipped in default
    /// roles.
    pub const SCOPE_RELEASE: Name = Name::new("scope.power.release");

    /// All 17 open core act powers shipped in `deputy` and `admin` core role rows.
    pub const CORE_ACT_POWERS: &[Name] = &[
        VAULT_RECEIPTS,
        MEMORY_OWNER_ACCESS,
        CHECKIN_ERASE_ENTRIES,
        GRANT_RESUME,
        MACHINE_SET_NAME,
        SCOPE_READ_ROSTER,
        SCOPE_READ_ROOMS,
        SCOPE_LINK_ROOM_PROJECT,
        SCOPE_ADD_TO_ROOM,
        SCOPE_SET_ROOM_ROLE,
        SCOPE_REMOVE_FROM_ROOM,
        SCOPE_START_THREAD,
        SCOPE_ADD_TO_THREAD,
        SCOPE_REMOVE_FROM_THREAD,
        SCOPE_GIVE_CONTACT_SCOPE,
        GRANT_PACT_DISCONNECT,
        GRANT_PACT_RESIGN,
    ];
}

/// Grant's Setting keys: how long access lasts when nobody writes an end (the owner's ruling on handing someone
/// access, the re-check's row S19). Each is risky, so the Owner changes it. `core_grant::setting_keys` declares them.
/// None of them can lengthen an end a giver writes into a Grant, and none can end a Grant: a pause is lifted by the
/// Owner, an end is a take-back or the end written.
pub mod keys {
    use core_base::register::Name;
    pub const MAX_HOPS: Name = Name::new("grant.delegation.max_hops");
    pub const LAST_OWNER_LOCKOUT: Name = Name::new("grant.last_owner_lockout");
    pub const CIRCLE_FALLBACK: Name = Name::new("grant.circle.fallback");
    pub const CIRCLE_VISIBILITY: Name = Name::new("grant.circle.visibility");
    /// The end a give to a PERSON gets when its giver writes none, in ms after the give. Absent (the default): none,
    /// a person keeps what they are given until it is taken back (GR-7). Set: written into the Grant at the give
    /// as `GrantKind::OrdinaryEnding`; a Grant given before it was set keeps no end.
    pub const PERSON_ACCESS_ENDS_AFTER_MS: Name = Name::new("grant.person_access_ends_after_ms");
    /// The end a Delegate's Grant gets when its giver writes none, in ms after the give. Absent (the default):
    /// no default end. The giver may write any end, or none (S19-DELEGATE).
    pub const DELEGATE_ENDS_AFTER_MS: Name = Name::new("grant.delegate_ends_after_ms");
    /// How long a Grant of an APP OR AGENT (a machine, a pack, a person of the agent kind) may go unused before it
    /// pauses, in ms. Absent (the default): no pause. Paused is not ended: the Owner resumes it with one act.
    pub const AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS: Name = Name::new("grant.agent_access_pauses_after_unused_ms");
    /// How long a ONE-OFF SHARE LINK lasts after it is made, in ms.
    pub const SHARE_LINK_LASTS_MS: Name = Name::new("grant.share_link_lasts_ms");
}

const DAY_MS: i64 = crate::schedule::DAY_MS as i64;
/// The default of [`keys::SHARE_LINK_LASTS_MS`]: seven days.
pub const SHARE_LINK_LASTS_DEFAULT_MS: i64 = 7 * DAY_MS;

#[cfg(test)]
mod owner_access_tests {
    use super::*;
    use crate::people::PersonId;

    #[test]
    fn owner_open_key_inserts_owner_open_after_first_dot() {
        assert_eq!(
            owner_open_key("vault.receipts"),
            Some(Name::new("vault.owner_open.receipts"))
        );
        assert_eq!(
            owner_open_key("demo.read.secret"),
            Some(Name::new("demo.owner_open.read.secret"))
        );
        assert_eq!(owner_open_key("nodot"), None);
        assert_eq!(owner_open_key(".leading"), None);
        assert_eq!(owner_open_key("trailing."), None);
        assert_eq!(owner_open_key("vault..receipts"), None);
    }

    #[test]
    fn owner_access_helpers_and_setting_basis() {
        let g = GrantId::of(&[b"g"]);
        let p = PersonId::of(&[b"p"]);
        assert!(OwnerAccess::Direct.is_open());
        assert_eq!(OwnerAccess::Direct.grant(), None);
        assert!(OwnerAccess::Named { grant: g, giver: p }.is_open());
        assert_eq!(OwnerAccess::Named { grant: g, giver: p }.grant(), Some(g));
        assert!(!OwnerAccess::Closed.is_open());
        assert_eq!(OwnerAccess::Closed.grant(), None);

        let k1 = owner_open_key("vault.receipts").expect("k1");
        let k2 = owner_open_key("memory.owner_access").expect("k2");
        assert_eq!(owner_open_setting_basis(&k1), owner_open_setting_basis(&k1));
        assert_ne!(owner_open_setting_basis(&k1), owner_open_setting_basis(&k2));
        assert_ne!(owner_open_setting_basis(&k1), g.0);
    }

    #[test]
    fn owner_access_bound_preserves_ordinary_and_enforces_once_spend() {
        use core_rows::store::{Expected, RowKey};

        let g = GrantId::of(&[b"g"]);
        let p = PersonId::of(&[b"p"]);
        for (ordinary, open, grant) in [
            (OwnerAccess::Direct, true, None),
            (OwnerAccess::Named { grant: g, giver: p }, true, Some(g)),
            (OwnerAccess::Closed, false, None),
        ] {
            let bound = OwnerAccessBound::<u64>::from_ordinary(ordinary);
            assert_eq!(bound.ordinary(), ordinary);
            assert_eq!(bound.once(), None);
            assert_eq!(bound.is_open(), open);
            assert_eq!(bound.grant(), grant);
            assert_eq!(bound.into_spend(), Batch::new());
        }

        let row_key = RowKey::by_id(
            Name::new("checkin.ask"),
            Id::of(Purpose::new("test.owner_access_bound"), &[b"ask"]),
        );
        let spend = Batch::new()
            .expect(row_key.clone(), Expected::Absent)
            .delete(row_key.clone());
        let once = OwnerAccessBound::from_once(42u64, spend.clone());
        assert_eq!(once.ordinary(), OwnerAccess::Closed);
        assert_eq!(once.once(), Some(42u64));
        assert!(once.is_open());
        assert_eq!(once.grant(), None);
        assert_eq!(once.into_spend(), spend);

        let empty = OwnerAccessBound::from_once(42u64, Batch::new());
        assert_eq!(empty.ordinary(), OwnerAccess::Closed);
        assert_eq!(empty.once(), None);
        assert!(!empty.is_open());
        assert_eq!(empty.into_spend(), Batch::new());

        let expect_only =
            OwnerAccessBound::from_once(42u64, Batch::new().expect(row_key, Expected::Absent));
        assert_eq!(expect_only.ordinary(), OwnerAccess::Closed);
        assert_eq!(expect_only.once(), None);
        assert!(!expect_only.is_open());
        assert_eq!(expect_only.into_spend(), Batch::new());
    }

    #[test]
    fn proposal_grant_kind_helpers() {
        let default_kind = GrantKind::Proposal {
            end: EndChoice::Default,
        };
        let at_kind = GrantKind::Proposal {
            end: EndChoice::At(Moment(42)),
        };
        let never_kind = GrantKind::Proposal {
            end: EndChoice::Never,
        };
        for kind in [default_kind, at_kind, never_kind] {
            assert!(kind.is_proposal());
            assert!(!kind.is_ordinary());
            assert!(!kind.is_delegate());
            assert!(!kind.may_pass_on());
        }
        assert_eq!(default_kind.ends(), None);
        assert_eq!(at_kind.ends(), Some(Moment(42)));
        assert_eq!(never_kind.ends(), None);
        assert!(!GrantKind::Ordinary.is_proposal());
        assert!(!GrantKind::OrdinaryEnding {
            end: EndChoice::Never,
        }
        .is_proposal());
        assert!(!GrantKind::DelegateEnding {
            end: EndChoice::Never,
        }
        .is_proposal());
    }

    // Guards against support access never running out by time.
    #[test]
    fn a_support_grant_ends_at_the_moment_it_names() {
        for kind in [
            GrantKind::Support { ends: Moment(42) },
            GrantKind::Delegate { ends: Moment(42) },
            GrantKind::ComputePermit { ends: Moment(42) },
        ] {
            assert_eq!(kind.ends(), Some(Moment(42)), "{kind:?}");
        }
        assert_eq!(GrantKind::Ordinary.ends(), None);
    }
}

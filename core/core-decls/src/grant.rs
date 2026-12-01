//! Grant's declared forms: who holds a Grant, and the names of the core's roles and powers.
//!
//! Owner: Grant (`core-grant`). Data only: a holder is a plain id with its kind. Giving, narrowing, passing on and
//! judging a Grant stay in `core-grant`; the typed id of a person stays in `core-people`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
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

/// The purpose of the id of a pack as a holder of Grants.
pub const PURPOSE_PACK_HOLDER: Purpose = Purpose::new("gate.pack_holder");

/// A pack as the holder of its own Grant: the ONE rule by which a pack's name becomes a holder. The Gate proves
/// an act the core starts for a pack as this holder, and a body asks "is this act my pack's own" of the same rule
/// (`core_pack_api::ActContext::is_own_act_of`).
// TRIAL[gate-g3-5]: no notion says how a pack's name becomes the id of a Grant's holder (grant-1 gives a plain Id); built as an id of the name under the purpose `gate.pack_holder`.
pub fn pack_holder(pack: &Name) -> Holder {
    Holder::pack(Id::of(PURPOSE_PACK_HOLDER, &[pack.as_str().as_bytes()]))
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
        WRITE_MODE_ROW, VAULT_ERASE, SECRET_ERASE, WRITE_OFF, MOVE_ISSUER,
    ];
}

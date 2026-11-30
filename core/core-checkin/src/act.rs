//! What Check-in is told about one act: its class, the effects it can reach, whether it can be
//! undone, the actor; and the core's declarations of act classes and of the nine guarded effects
//! (ARCH-0082 `#act-table`, `#catastrophe-floor`).
//!
//! A guarded act's row is bound to the EFFECT, not to a verb's name (DESIGN.md 3.7; A34): an act
//! says which declared effects it can reach, and every act that reaches a guarded effect meets the
//! same row, whatever its verb or class is called.

use core_base::fingerprint::Id;
use core_grant::Reach;
use core_people::{PersonId, PersonKind};
use core_base::register::Name;
use core_rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The core's act classes, one per row of ARCH-0082 `#act-table`. A pack declares its own classes
/// under its own prefix in the same form ([`ActClassDecl`]).
pub mod classes {
    use core_base::register::Name;
    pub const REVERSIBLE_WORK: Name = Name::new("checkin.class.reversible_work");
    pub const SPEND_ABOVE_CAP: Name = Name::new("checkin.class.spend_above_cap");
    /// An outbound send under a delegated identity (a send from one's own identity is go).
    pub const OUTBOUND_SEND: Name = Name::new("checkin.class.outbound_send");
    pub const MEMBER_ADD: Name = Name::new("checkin.class.member_add");
    pub const MEMBER_REMOVE: Name = Name::new("checkin.class.member_remove");
    pub const LEGAL_SEND: Name = Name::new("checkin.class.legal_send");
    pub const SIGN_AS_VAULT: Name = Name::new("checkin.class.sign_as_vault");
    pub const BILLING: Name = Name::new("checkin.class.billing");
    pub const DELETE_ITEMS: Name = Name::new("checkin.class.delete_items");
    pub const VAULT_DELETE: Name = Name::new("checkin.class.vault_delete");
    pub const ERASE: Name = Name::new("checkin.class.erase");
    pub const OWNERSHIP_TRANSFER: Name = Name::new("checkin.class.ownership_transfer");
    pub const WIDEN_OTHERS_GRANT: Name = Name::new("checkin.class.widen_others_grant");

    pub const ALL: &[Name] = &[
        REVERSIBLE_WORK, SPEND_ABOVE_CAP, OUTBOUND_SEND, MEMBER_ADD, MEMBER_REMOVE, LEGAL_SEND, SIGN_AS_VAULT,
        BILLING, DELETE_ITEMS, VAULT_DELETE, ERASE, OWNERSHIP_TRANSFER, WIDEN_OTHERS_GRANT,
    ];
}

/// The declared names of the nine guarded effects (the floor's C rows).
pub mod effects {
    use core_base::register::Name;
    pub const SIGN_AS_VAULT: Name = Name::new("checkin.effect.sign_as_vault");
    pub const VAULT_DELETE: Name = Name::new("checkin.effect.vault_delete");
    pub const ERASE: Name = Name::new("checkin.effect.erase");
    pub const OWNERSHIP_TRANSFER: Name = Name::new("checkin.effect.ownership_transfer");
    pub const KEYS_OR_RECOVERY_CHANGE: Name = Name::new("checkin.effect.keys_or_recovery_change");
    pub const SECURITY_CONTROL_OFF: Name = Name::new("checkin.effect.security_control_off");
    pub const SECRETS_OUT_IN_BULK: Name = Name::new("checkin.effect.secrets_out_in_bulk");
    pub const PROTECTED_REF_MOVE_OR_DELETE: Name = Name::new("checkin.effect.protected_ref_move_or_delete");
    pub const WORLD_WIDENING: Name = Name::new("checkin.effect.world_widening");
}

/// The version of the floor's list: "The floor ships as policy data, a default policy row with a
/// versioned list, not an engine constant" (ARCH-0082 `#catastrophe-floor`). A new member is a new
/// version; a stored version keeps its meaning.
pub const FLOOR_VERSION: u32 = 1;

// CHOICE[C16]: a guard is tied to what happens, not to a verb's name; core and packs declare effects, and no pack declares itself out.
/// The nine guarded effects of the catastrophe floor (ARCH-0082 `#catastrophe-floor`). Widening
/// one's own authority, the F row, is Grant's (GR-4: nobody widens their own Grant), not a row here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum GuardedEffect {
    SignAsVault,
    VaultDelete,
    Erase,
    OwnershipTransfer,
    KeysOrRecoveryChange,
    SecurityControlOff,
    SecretsOutInBulk,
    ProtectedRefMoveOrDelete,
    /// A guarded act only when the actor is an agent: "an agent's widen of a world".
    WorldWideningByAgent,
}

impl GuardedEffect {
    pub const ALL: [GuardedEffect; 9] = [
        GuardedEffect::SignAsVault,
        GuardedEffect::VaultDelete,
        GuardedEffect::Erase,
        GuardedEffect::OwnershipTransfer,
        GuardedEffect::KeysOrRecoveryChange,
        GuardedEffect::SecurityControlOff,
        GuardedEffect::SecretsOutInBulk,
        GuardedEffect::ProtectedRefMoveOrDelete,
        GuardedEffect::WorldWideningByAgent,
    ];

    /// The declared name of the effect, which a verb's declaration names among what it reaches.
    pub fn name(self) -> Name {
        match self {
            GuardedEffect::SignAsVault => effects::SIGN_AS_VAULT,
            GuardedEffect::VaultDelete => effects::VAULT_DELETE,
            GuardedEffect::Erase => effects::ERASE,
            GuardedEffect::OwnershipTransfer => effects::OWNERSHIP_TRANSFER,
            GuardedEffect::KeysOrRecoveryChange => effects::KEYS_OR_RECOVERY_CHANGE,
            GuardedEffect::SecurityControlOff => effects::SECURITY_CONTROL_OFF,
            GuardedEffect::SecretsOutInBulk => effects::SECRETS_OUT_IN_BULK,
            GuardedEffect::ProtectedRefMoveOrDelete => effects::PROTECTED_REF_MOVE_OR_DELETE,
            GuardedEffect::WorldWideningByAgent => effects::WORLD_WIDENING,
        }
    }

    pub fn of_name(name: &Name) -> Option<GuardedEffect> {
        GuardedEffect::ALL.into_iter().find(|g| &g.name() == name)
    }

    /// "The core declares the rows of its own verbs; the two that belong to a pack's verbs
    /// (signing; the protected ref) arrive with that pack" (DESIGN.md 3.7). The names are the
    /// core's either way, so a pack cannot name the effect otherwise.
    pub fn arrives_with_a_pack(self) -> bool {
        matches!(self, GuardedEffect::SignAsVault | GuardedEffect::ProtectedRefMoveOrDelete)
    }

    /// The effects an Owner's explicit row can never loosen.
    pub fn never_loosened(self) -> bool {
        matches!(self, GuardedEffect::WorldWideningByAgent)
    }
}

/// The guarded effects in `reached` that `declared` does not name: what the Gate checks at the
/// commit, when the effects an act really reached are known, so that a verb that did not declare
/// a guarded effect cannot reach it unasked. The core can see this only for effects inside the
/// Store on kinds the core owns (see `NOTES.md`, the first trial point).
// TRIAL[checkin-14]: "bound to the effect" holds only as far as each verb declares what it reaches (the Pack contract, above Check-in); a pack's own effect (signing, a protected ref) cannot be seen by the core at all.
pub fn undeclared_guarded(declared: &BTreeSet<Name>, reached: &BTreeSet<Name>) -> Vec<GuardedEffect> {
    reached.iter().filter(|n| !declared.contains(*n)).filter_map(GuardedEffect::of_name).collect()
}

/// The guarded effects one change of a Setting reaches, for the Gate to add to the act's
/// `reaches` before [`crate::decide`] (verbs-a-15). "Security-control disable" is a C row
/// (ARCH-0082 `#catastrophe-floor`); a change reaches it when its key is a security control and
/// the change loosens it, "cannot tell" included ("Anything else is loose", ARCH-0086 1.5). A
/// tightening reaches nothing, so it lands as before.
///
/// Which keys are security controls Check-in cannot know: the key's declaration can, and Setting's
/// `KeyDecl` has no field for it. The list is handed in, from the declarations of the keys.
// TRIAL[checkin-28]: no declaration says which Setting keys are security controls (a field of Setting's `KeyDecl` that does not exist); the Gate hands the list in, and until a declaration carries it the list is empty and the floor is not met through `setting.set`.
pub fn setting_change_reaches(key: &Name, direction: core_setting::Direction, security_controls: &BTreeSet<Name>) -> BTreeSet<Name> {
    if direction.is_loose() && security_controls.contains(key) {
        [effects::SECURITY_CONTROL_OFF].into_iter().collect()
    } else {
        BTreeSet::new()
    }
}

/// How an act is undone, as its verb says (ARCH-0082 `#act-table`, column "Undo class"). "Every
/// verb says how it is undone; one that does not holds on silence" (DESIGN.md 3.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Undo {
    Undoable,
    /// Undone from a backup that is kept this many days ("Delete items: backup-only, 90 days").
    BackupOnly { days: u32 },
    /// One-way once a send window closes (a send, a legal send).
    OneWayOnceSent,
    OneWay,
    /// "A write whose undo path is not shown carries `unstated`, which holds on silence"
    /// (ARCH-0082 `#unstated-class`).
    Unstated,
}

impl Undo {
    /// True when the act can be undone, so that silence may let it go ahead with an undo.
    // TRIAL[checkin-6]: "backup-only, 90 days" is read as an undo; the page does not say whether it counts for "go ahead with an undo".
    pub fn can_be_undone(self) -> bool {
        matches!(self, Undo::Undoable | Undo::BackupOnly { .. })
    }
}

/// The five proofs (DESIGN.md 3.7; ARCH-0082 `#act-table`: H, K, Q, D, M).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ProofKind {
    /// H: a person's authenticated confirm.
    ConfirmByHand,
    /// K: a signature by the holder's key over the effect digest.
    HolderKey,
    /// Q: a quorum of holders.
    Quorum,
    /// D: a delay window with notice.
    DelayWindow,
    /// M: the decision model's check. It routes an ask and is never proof of someone's right.
    ModelJudgement,
}

/// How the decision model's check is used for a class (the page's column M).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelUse {
    /// "unsure test": in AskWhenUnsure, sure goes and unsure asks.
    UnsureTest,
    /// "sampled audit after the fact": the act does not wait for it.
    SampledAuditAfter,
    /// "only after an explicit Owner row": on a guarded act, only under an Owner's loosening row.
    OnlyAfterOwnerRow,
    /// "never": the model never makes the act go.
    Never,
}

/// The declaration of one act class: which proofs an answer may carry, when a delay window is
/// part of the proof, and how the model's check is used. Data: the core ships its classes
/// ([`act_classes`]); a pack declares its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActClassDecl {
    pub class: Name,
    /// The proofs an answer of the ladder may carry (H, K, Q).
    pub answer_proofs: BTreeSet<ProofKind>,
    /// "7 days with two or more Owners": the act waits out the veto window when the vault has two
    /// or more Owners.
    pub veto_window_with_two_owners: bool,
    /// "a person's own statutory request skips it" (the erase row).
    pub statutory_request_skips_window: bool,
    pub model: ModelUse,
}

fn class(name: Name, proofs: &[ProofKind], window: bool, model: ModelUse) -> ActClassDecl {
    ActClassDecl {
        statutory_request_skips_window: name == classes::ERASE,
        class: name,
        answer_proofs: proofs.iter().copied().collect(),
        veto_window_with_two_owners: window,
        model,
    }
}

/// The core's act classes as the accepted page's act table has them (ARCH-0082 `#act-table`).
/// "optional" in column Q is kept as an accepted proof; "yes" in H and K likewise.
pub fn act_classes() -> Vec<ActClassDecl> {
    use ModelUse::*;
    use ProofKind::*;
    let hk: &[ProofKind] = &[ConfirmByHand, HolderKey];
    let hkq: &[ProofKind] = &[ConfirmByHand, HolderKey, Quorum];
    vec![
        class(classes::REVERSIBLE_WORK, hk, false, SampledAuditAfter),
        class(classes::SPEND_ABOVE_CAP, hkq, false, UnsureTest),
        class(classes::OUTBOUND_SEND, hk, false, UnsureTest),
        class(classes::MEMBER_ADD, hkq, false, UnsureTest),
        class(classes::MEMBER_REMOVE, hkq, false, UnsureTest),
        class(classes::LEGAL_SEND, hk, false, UnsureTest),
        class(classes::SIGN_AS_VAULT, &[ConfirmByHand, HolderKey, Quorum], false, OnlyAfterOwnerRow),
        class(classes::BILLING, hk, false, UnsureTest),
        class(classes::DELETE_ITEMS, hk, false, UnsureTest),
        class(classes::VAULT_DELETE, hkq, true, OnlyAfterOwnerRow),
        class(classes::ERASE, hkq, true, OnlyAfterOwnerRow),
        class(classes::OWNERSHIP_TRANSFER, hkq, false, OnlyAfterOwnerRow),
        class(classes::WIDEN_OTHERS_GRANT, hkq, false, Never),
    ]
}

/// The proofs an ask about a guarded effect accepts when the act's class says nothing of it.
pub(crate) fn floor_answer_proofs() -> BTreeSet<ProofKind> {
    [ProofKind::ConfirmByHand, ProofKind::HolderKey].into_iter().collect()
}

/// An act on a person's own data (ARCH-0082 `#unify`: "A person's own data needs that person: no ladder, no timeout").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnData {
    /// The person the data is about.
    pub about: PersonId,
    /// That person already gave the actor a standing yes for it (Grant's own-data Grant).
    pub standing_yes: bool,
}

/// The two acts of the Owner that skip the guarded ask (ARCH-0082 `#owner-own-acts`; N55, N58).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnerOwnAct {
    /// Turning off the Owner's own guard.
    OwnGuardOff,
    /// The Owner's own export ("his own export carries his secrets").
    OwnExport,
}

/// One act, as the Gate hands it to Check-in (step 2, 4.4 `call`: Check-in comes after the power,
/// the Settings and the audience, and before the body runs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Act {
    /// The id of the held act the Gate would keep (step 2, 3.5).
    pub held_act: Id,
    /// The fingerprint of the held act's frozen input: the exact effect asked about (CK-4).
    pub effect: Id,
    pub class: Name,
    /// The declared names of the effects the act can reach (its verb's declaration).
    pub reaches: BTreeSet<Name>,
    pub undo: Undo,
    /// Where the act is judged; the chain of its parents is handed in beside it.
    pub reach: Reach,
    /// The place its rows sit at (the Store's form).
    pub place: Place,
    /// A verb that only reads (`read` in its verb key): never asks (GA-8).
    pub reads_only: bool,
    pub own_data: Option<OwnData>,
    pub owner_own: Option<OwnerOwnAct>,
    /// A person's own statutory request to erase (the erase row's D column).
    pub statutory_request: bool,
}

impl Act {
    /// The guarded effects this act reaches, for an actor of this kind.
    pub fn guarded(&self, actor: PersonKind) -> BTreeSet<GuardedEffect> {
        self.reaches
            .iter()
            .filter_map(GuardedEffect::of_name)
            .filter(|g| *g != GuardedEffect::WorldWideningByAgent || actor == PersonKind::Agent)
            .collect()
    }
}

/// The actor, as the Gate proved and judged it: People's kind, and the role of the Grant the
/// power was found under (Grant's).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub person: PersonId,
    pub kind: PersonKind,
    /// The role of the Grant the power was found under, if a role Grant.
    pub role: Option<Name>,
    pub is_owner: bool,
}

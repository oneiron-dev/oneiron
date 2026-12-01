//! Check-in's declared names: the core's act classes and the nine guarded effects (card T15).
//!
//! Owner: Check-in (`core-checkin`), whose act table gives each class its proofs and each effect its row. The names
//! live here, below Pack, so that a verb, a pack and the Gate name a class or an effect by its constant and no crate
//! spells another's name as a string. A name a declaration uses must resolve in one of these lists (or under the
//! pack's own prefix) when a build is put together and when a pack is installed.

/// The core's act classes, one per row of ARCH-0082 `#act-table`. A pack declares its own classes under its own
/// prefix.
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
    /// The class of an entry only the core calls (need G2): the entry that hears committed changes, and the entry
    /// that hears the outcome of an effect outside. It is an act of the pack's own under the pack's standing Grant,
    /// started by the core alone with input the core made: inside that bound nothing asks again, so it is never
    /// held, and it must reach no guarded effect. A verb of this class that others than the core may call is
    /// refused at the install.
    // CHOICE[G2-class]: one class, "work a standing Grant bounds", for every entry only the core calls; it rests on the design's chapter "Three modes, auto mode, standing Grants, and asking less" ("A standing Grant is a bound: who, which class of act, and how far. Inside it nothing asks again") and ruling B50 ("a standing Grant acts, then tells").
    pub const STANDING_GRANT_WORK: Name = Name::new("checkin.class.standing_grant_work");

    /// The one list of the core's classes.
    pub const ALL: &[Name] = &[
        REVERSIBLE_WORK, SPEND_ABOVE_CAP, OUTBOUND_SEND, MEMBER_ADD, MEMBER_REMOVE, LEGAL_SEND, SIGN_AS_VAULT,
        BILLING, DELETE_ITEMS, VAULT_DELETE, ERASE, OWNERSHIP_TRANSFER, WIDEN_OTHERS_GRANT, STANDING_GRANT_WORK,
    ];
}

/// The names of the nine guarded effects (ARCH-0082 `#catastrophe-floor`, the C rows).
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
    /// Not a guarded effect, and not in [`ALL`]: the name an export's verb declares, so that the door can know the
    /// Owner's own export, which takes no confirm (card T10).
    pub const EXPORT: Name = Name::new("checkin.effect.export");

    /// The one list of the guarded effects.
    pub const ALL: &[Name] = &[
        SIGN_AS_VAULT, VAULT_DELETE, ERASE, OWNERSHIP_TRANSFER, KEYS_OR_RECOVERY_CHANGE, SECURITY_CONTROL_OFF,
        SECRETS_OUT_IN_BULK, PROTECTED_REF_MOVE_OR_DELETE, WORLD_WIDENING,
    ];
}

#[cfg(test)]
mod tests {
    use super::{classes, effects};
    use std::collections::BTreeSet;

    /// The door of card T15: a class or an effect resolves against one list, each name once, under its own prefix.
    #[test]
    fn each_class_and_effect_is_named_once_under_its_prefix() {
        for (list, prefix, count) in [(classes::ALL, "checkin.class.", 14), (effects::ALL, "checkin.effect.", 9)] {
            let names: BTreeSet<&str> = list.iter().map(|n| n.as_str()).collect();
            assert_eq!(names.len(), list.len(), "a name is listed twice");
            assert_eq!(list.len(), count);
            assert!(names.iter().all(|n| n.starts_with(prefix)), "a name outside {prefix}");
        }
    }
}

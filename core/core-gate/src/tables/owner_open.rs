//! Catalogue of vault-level risky `owner_open` Setting keys for the 21 core verbs
//! (reserving the pact key names without adding any new verb).

use core_decls::grant::owner_open_key;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};

/// All 21 core verbs with registered vault-level risky `<first>.owner_open.<rest>` keys.
pub const CORE_OWNER_OPEN_VERBS: &[&str] = &[
    "vault.receipts",
    "memory.owner_access",
    "checkin.erase_entries",
    "grant.resume",
    "pack.accept_upgrade",
    "machine.set_name",
    "people.let_back_in",
    "scope.read_roster",
    "scope.read_rooms",
    "scope.link_room_project",
    "scope.add_to_room",
    "scope.set_room_role",
    "scope.remove_from_room",
    "scope.start_thread",
    "scope.add_to_thread",
    "scope.remove_from_thread",
    "scope.give_contact_scope",
    "grant.hosted_guests",
    "grant.pact_scoped",
    "grant.pact_disconnect",
    "grant.pact_resign",
];

/// Vault-level risky `KeyDecl` (`false` default, `false` strictest, `FalseIsStricter`, `.risky()`)
/// for a verb's `owner_open` key built through [`owner_open_key`].
pub fn key_decl(verb: &str) -> KeyDecl {
    let name = owner_open_key(verb).expect("declared core verb produces a valid owner_open key");
    KeyDecl::new(
        name,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

/// The `owner_open` keys belonging to one core notion prefix (e.g. `"vault"`, `"scope"`, `"grant"`).
pub(super) fn keys_for(notion: &str) -> Vec<KeyDecl> {
    CORE_OWNER_OPEN_VERBS
        .iter()
        .copied()
        .filter(|verb| verb.split('.').next() == Some(notion))
        .map(key_decl)
        .collect()
}

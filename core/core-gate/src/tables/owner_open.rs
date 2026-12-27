//! Catalogue of declared privileged act powers (`x.power.y`) for the 22 core verbs, replacing
//! retired live `<first>.owner_open.<rest>` Setting keys.

use core_base::register::Name;
use core_decls::setting::Loss;
use core_pack_api::ActPowerDecl;

/// All 22 core verbs with declared privileged act powers (`(verb, shut_loss)`).
/// `None` = open (shipped to `deputy` and `admin` in `core_grant::default_role_table()`).
/// `Some(loss)` = shut (no shipped role; loss explains why).
pub const CORE_ACT_POWER_SPECS: &[(&str, Option<Loss>)] = &[
    ("vault.receipts", None),
    ("memory.owner_access", None),
    ("checkin.erase_entries", None),
    ("grant.resume", None),
    ("machine.set_name", None),
    ("scope.read_roster", None),
    ("scope.read_rooms", None),
    ("scope.link_room_project", None),
    ("scope.add_to_room", None),
    ("scope.set_room_role", None),
    ("scope.remove_from_room", None),
    ("scope.start_thread", None),
    ("scope.add_to_thread", None),
    ("scope.remove_from_thread", None),
    ("scope.give_contact_scope", None),
    ("grant.pact_disconnect", None),
    ("grant.pact_resign", None),
    ("people.let_back_in", Some(Loss::SecretLeaving)),
    ("grant.hosted_guests", Some(Loss::SecretLeaving)),
    ("grant.pact_scoped", Some(Loss::SecretLeaving)),
    ("pack.accept_upgrade", Some(Loss::SecretLeaving)),
    ("scope.release", Some(Loss::SecretLeaving)),
];

/// All 22 core verbs that declare privileged act powers.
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
    "scope.release",
    "grant.hosted_guests",
    "grant.pact_scoped",
    "grant.pact_disconnect",
    "grant.pact_resign",
];

/// Declared [`ActPowerDecl`]s belonging to one core notion prefix (e.g. `"vault"`, `"scope"`, `"grant"`).
pub(super) fn act_powers_for(notion: &str) -> Vec<ActPowerDecl> {
    CORE_ACT_POWER_SPECS
        .iter()
        .copied()
        .filter(|(verb, _)| verb.split('.').next() == Some(notion))
        .map(|(verb, loss)| match loss {
            None => ActPowerDecl::open(Name::new(verb)),
            Some(loss) => ActPowerDecl::shut(Name::new(verb), loss),
        })
        .collect()
}

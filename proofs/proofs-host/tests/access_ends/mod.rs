//! How long a Grant lasts, through the Gate's door on a rooted vault (the design's chapter on handing someone
//! access, row S19 of the re-check): a Delegate's end is the one its giver writes, with no ceiling of the core's,
//! and that end binds.

use crate::vault_place;
use core_gate::types::CallAnswer;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::scope::Moment;
use proofs_host::{Build, Vault};
use std::collections::BTreeSet;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const GIVE: Name = Name::new("grant.give");
const SHOW: Name = Name::new("grant.show");

/// The Owner gives a person a Delegate's Grant of `read` that ends 200 days on, past what the core once capped at
/// 90: it is given, the person reads under it until the end the Owner wrote, and from that end on they are refused.
#[test]
fn a_delegates_end_is_the_one_its_giver_writes_and_it_binds() {
    let mut vault = Vault::open(Build::default());
    let ben = vault.let_in("Ben", None);
    let ends = Moment(vault.now() + 200 * DAY_MS);
    let give = Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ]), Reach::Vault, GrantKind::Delegate { ends });
    let answer = vault.owner_answer(GIVE, &give, vault_place());
    vault.done_or_confirmed(answer, &GIVE);
    let read = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(read, CallAnswer::Done { .. }), "the Delegate reads under the Grant before its end: {read:?}");
    vault.tick_after(ends.0 - vault.now());
    let after = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(after, CallAnswer::Refused { .. }), "the end the giver wrote binds: {after:?}");
}

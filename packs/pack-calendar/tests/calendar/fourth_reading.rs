//! The doors of the fourth reading's lines on the import and the wire: a resource that is renamed, a detached
//! occurrence that vanishes, an id that is a feed's location, a decline on two machines, the review of what Memory
//! holds as proposed.

use crate::set_up::*;
use crate::wire_filler::{Far, SET};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_CLAIM;
use pack_calendar::forms::StatusSaid;
use proofs_host::Vault;

/// What the collection with sync tokens holds from now on: each resource by its own name, mark and text.
fn synced_holds_as(vault: &mut Vault, resources: &[(&str, &str, Vec<u8>)]) {
    let resources = resources.iter().map(|(name, mark, text)| (format!("/sync/team-0001/{name}.ics"), format!("\"etag-{mark}\""), text.clone())).collect();
    let _: Far = owner(vault, SET, &Far { login_refused: false, resources });
}

fn claim_rows(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, Id)> {
    stored(vault).into_iter().filter(|(key, _)| key.table == TABLE_CLAIM).map(|(key, row)| (key, row.version())).collect()
}

const RENAMED_UID: &str = "renamed-0001@example.com";

/// An unchanged event seen at ANOTHER resource (a rename at the service: the same UID, SEQUENCE and content under
/// a new href, the old href gone): the vault remembers the new resource and its revision with the cursor, and
/// rewrites no claim of the event. When that resource is gone later, the event is ended.
#[test]
fn an_unchanged_event_seen_at_another_resource_is_known_there_no_claim_is_rewritten_and_it_is_ended_when_that_resource_is_gone() {
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    let text = resource(RENAMED_UID, "the weekly review", "20260312T090000Z", "20260312T100000Z");
    synced_holds_as(&mut vault, &[("a", "1", text.clone())]);
    assert_eq!(pull(&mut vault, account).import.landed, 1);
    let event = event_of(RENAMED_UID);
    let claims = claim_rows(&mut vault);
    // The rename: A is gone, B holds the same text.
    synced_holds_as(&mut vault, &[("b", "2", text)]);
    let renamed = pull(&mut vault, account);
    assert_eq!((renamed.fetched, renamed.import.unchanged, renamed.import.updated, renamed.import.cancelled), (1, 1, 0, 0), "{renamed:?}");
    assert_eq!(read(&mut vault, event).status, StatusSaid::Confirmed, "the event stands: its text is carried at another resource");
    assert_eq!(claim_rows(&mut vault), claims, "no claim of the event is rewritten");
    // The listing names B at the revision the vault now holds it at: it is not fetched again.
    let quiet = pull(&mut vault, account);
    assert_eq!((quiet.fetched, quiet.import.cancelled), (0, 0), "{quiet:?}");
    // B disappears: the event is ended.
    synced_holds_as(&mut vault, &[]);
    let gone = pull(&mut vault, account);
    assert_eq!(gone.import.cancelled, 1, "the tombstone of the resource the event moved to ends it: {gone:?}");
    assert_eq!(read(&mut vault, event).status, StatusSaid::Cancelled);
}

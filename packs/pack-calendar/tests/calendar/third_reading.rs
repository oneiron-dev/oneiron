//! The doors of the mends after the third reading: one test for each rule a mend holds, through the base host.

use crate::set_up::*;
use crate::wire_filler::{Far, SET};
use proofs_host::{Vault};

const KEPT: &str = "kept-0001@example.com";
const LOST: &str = "lost-0001@example.com";

fn account_row(vault: &mut Vault) -> pack_calendar::forms::AccountRow {
    stored(vault).into_iter().find(|(key, _)| key.table == pack_calendar::kinds::ACCOUNT).and_then(|(_, row)| row.read_in_form().ok()).expect("the account's row is stored")
}

/// Line 25's twin, found in the mend: a listing from a cursor names a resource that changed; an event the vault
/// holds under that resource which its new text no longer carries (a detached occurrence taken out of its series'
/// resource) is ended by absence, as a whole view would end it. The series itself is carried and stays.
#[test]
fn an_event_that_a_changed_resource_no_longer_carries_is_ended_also_when_the_listing_comes_from_a_cursor() {
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    let series = "BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260302T090000Z\r\nDTEND:20260302T093000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:the stand-up\r\nEND:VEVENT\r\n";
    let moved = "BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nRECURRENCE-ID:20260309T090000Z\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260310T140000Z\r\nDTEND:20260310T143000Z\r\nSUMMARY:the stand-up, moved\r\nEND:VEVENT\r\n";
    let holds = |vault: &mut Vault, etag: &str, events: &str| {
        let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//caldav//EN\r\n{events}END:VCALENDAR\r\n").into_bytes();
        let _: Far = owner(vault, SET, &Far { login_refused: false, resources: vec![("/sync/team-0001/series.ics".to_owned(), etag.to_owned(), text)] });
    };
    holds(&mut vault, "\"etag-1\"", &format!("{series}{moved}"));
    let first = pull(&mut vault, account);
    assert_eq!((first.import.landed, stored_events(&mut vault)), (2, 2), "the series and its moved occurrence: {first:?}");
    holds(&mut vault, "\"etag-2\"", series);
    let delta = pull(&mut vault, account);
    assert_eq!((delta.listed, delta.fetched, delta.import.unchanged, delta.import.cancelled), (1, 1, 1, 1), "the series is as it was, its occurrence is ended: {delta:?}");
}

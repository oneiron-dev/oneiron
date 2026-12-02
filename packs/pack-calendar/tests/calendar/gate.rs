//! One test per sentence of the pack's gate (the brief `calendar.md`, section 6), named as the sentence.

use crate::set_up::*;
use pack_calendar::forms::{EventPut, OriginSaid, TimeKindSaid};
use pack_calendar::{verbs, words};
use proofs_host::refused;

/// Sentence 1.
#[test]
fn event_put_twice_with_one_uid_in_one_place_gives_one_event_a_put_with_no_origin_is_refused_and_read_returns_the_wall_time_the_zone_and_the_rule_word_for_word() {
    let mut vault = opened();
    let first = put(&mut vault, &standup());
    assert!(first.created && first.revision == 1, "{first:?}");
    let again = put(&mut vault, &EventPut { summary: "weekly stand-up, room 2".into(), ..standup() });
    assert_eq!((again.event, again.created, again.revision), (first.event, false, 2), "the same UID at the same place is the same event, written again");
    let same = put(&mut vault, &EventPut { summary: "weekly stand-up, room 2".into(), ..standup() });
    assert_eq!((same.event, same.revision), (first.event, 2), "a put that says nothing new writes nothing");
    assert_eq!(stored_events(&mut vault), 1, "one event row on disk");
    // The same UID at another place is another event.
    let other: pack_calendar::forms::EventPutOutput = done_as(vault.owner_answer(verbs::EVENT_PUT, &standup(), elsewhere()));
    assert!(other.created && other.event != first.event);

    let no_origin = vault.owner_answer(verbs::EVENT_PUT, &EventPut { origin: None, uid: Some("no-origin-0001@example.com".into()), ..standup() }, home());
    assert_eq!(refused(no_origin).word, words::ORIGIN_REQUIRED);
    assert_eq!(stored_events(&mut vault), 2, "the refused put made no event");
    let another_origin = vault.owner_answer(verbs::EVENT_PUT, &EventPut { origin: Some(OriginSaid::Imported), ..standup() }, home());
    assert_eq!(refused(another_origin).word, words::BAD_VALUE, "an event keeps the origin it was made with");

    let seen = read(&mut vault, first.event);
    assert_eq!((seen.start, seen.end), (clock(2026, 3, 2, 9, 0), Some(clock(2026, 3, 2, 9, 30))), "the wall time as it was said");
    assert_eq!(seen.zone.as_deref(), Some(BERLIN));
    assert_eq!(seen.rrule.as_deref(), Some(WEEKLY_ON_MONDAY), "the rule word for word");
    assert_eq!((seen.origin, seen.time_kind, seen.uid.as_str()), (OriginSaid::Native, TimeKindSaid::Zoned, STANDUP_UID));
    assert_eq!((seen.summary.as_str(), seen.description.as_str()), ("weekly stand-up, room 2", "what each of us does this week"));
}

/// Sentence 2.
#[test]
fn a_weekly_series_with_one_exception_and_one_cancelled_occurrence_occurrences_and_busy_over_a_window_give_the_right_spans_and_no_occurrence_row_and_no_busy_row_exists_on_disk() {
    let mut vault = opened();
    let (master, moved, _dropped) = standup_with_one_exception_and_one_cancelled_occurrence(&mut vault);
    let before = stored(&mut vault);

    let found = occurrences(&mut vault, BERLIN);
    let starts: Vec<_> = found.items.iter().map(|item| (item.event, item.start.utc, item.end.utc)).collect();
    // 2 March 09:00 CET; 9 March moved to 10 March 14:00; 16 March cancelled; 23 March; 30 March 09:00 CEST.
    let half_hour = 30 * 60 - 1;
    let expected = vec![(master, 1_772_438_400, 1_772_438_400 + half_hour), (moved, 1_773_147_600, 1_773_147_600 + half_hour), (master, 1_774_252_800, 1_774_252_800 + half_hour), (master, 1_774_854_000, 1_774_854_000 + half_hour)];
    assert_eq!(starts, expected, "the series, its moved occurrence in place of 9 March, and nothing on 16 March");
    assert_eq!(found.next, None, "the window is walked to its end");
    // The answer is in the zone the caller named: the wall time and the offset of each instant.
    let (first, last) = (found.items[0].start, found.items[3].start);
    assert_eq!((first.wall, first.offset_minutes), (clock(2026, 3, 2, 9, 0), 60));
    assert_eq!((last.wall, last.offset_minutes), (clock(2026, 3, 30, 9, 0), 120), "after the clocks change the stand-up is still at nine");
    let in_tokyo = occurrences(&mut vault, "Asia/Tokyo");
    assert_eq!((in_tokyo.items[0].start.utc, in_tokyo.items[0].start.wall, in_tokyo.items[0].start.offset_minutes), (1_772_438_400, clock(2026, 3, 2, 17, 0), 540));

    let spans: Vec<_> = busy(&mut vault, BERLIN).spans.iter().map(|span| (span.start.utc, span.end.utc)).collect();
    assert_eq!(spans, expected.iter().map(|(_, start, end)| (*start, *end)).collect::<Vec<_>>(), "busy is the same four half hours, merged, with no id and no title");

    // The reads left their receipts (the Gate's rows) and nothing else: no row of the pack's, none of Memory's.
    let after = stored(&mut vault);
    let content = |rows: &[(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)]| rows.iter().filter(|(key, _)| key.table.as_str().starts_with("calendar.") || key.table.as_str().starts_with("memory.")).map(|(key, _)| key.clone()).collect::<Vec<_>>();
    assert!(!content(&before).is_empty());
    assert_eq!(content(&after), content(&before), "the reads stored no row of the pack's and none of Memory's");
    assert!(after.iter().all(|(key, _)| !key.table.as_str().contains("occurrence") && !key.table.as_str().contains("busy")), "no occurrence row and no busy row exists on disk");
}

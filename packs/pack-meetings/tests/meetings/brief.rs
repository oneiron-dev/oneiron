//! The brief: delivered once at the start less the lead, followed across a move, citing each attendee's claim.

use super::*;
use core_pack_api::decls::setting::Value;
use pack_meetings::keys;

/// With nothing set an event with no attendee from outside is watched for a brief at its start less the lead, as every
/// event that can be a meeting is, though it is no meeting. The Owner's switch keeps the watch to meetings.
#[test]
fn an_event_with_no_attendee_from_outside_gets_a_brief_until_the_owner_keeps_briefs_to_meetings() {
    let mut vault = vault();
    let owner = owner_hex(&mut vault);
    let brief_before_the_start = |vault: &mut Vault, uid: &str| {
        let event = put_event(vault, uid, 2 * HOUR, &[owner.as_str()]);
        vault.ticks(3);
        let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event }, home());
        assert!(!seen.meeting, "{seen:?}");
        let watch = watch_of(vault, event);
        watch.and_then(|watch| Some(watch.start_ms - watch.brief_due_ms?))
    };
    let due = brief_before_the_start(&mut vault, "uid-alone");
    assert_eq!(due, Some(45 * MINUTE * 1_000));
    vault.put_setting(keys::BRIEF_EXTERNAL_ONLY, Value::Bool(true));
    let due = brief_before_the_start(&mut vault, "uid-alone-again");
    assert_eq!(due, None);
}

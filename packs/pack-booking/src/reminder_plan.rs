// PORTED FROM crates/oneiron/src/booking/reminder.rs @ fc850abbb26
//! When a confirmed booking's reminders fall due, and when a due one may still be sent.
//!
//! The leads are the Setting `booking.reminder.leads_secs` (today one day and two hours before); each planned
//! reminder is one armed job of the spine's (G81), keyed by the booking and its lead.

/// Today's value of `booking.reminder.leads_secs`.
pub const DEFAULT_REMINDER_LEADS_SECS: [u64; 2] = [86_400, 7_200];
/// The most leads one plan reads: a ceiling in code, far above use.
pub const REMINDER_LEADS_CEILING: usize = 64;

/// One reminder to arm: its lead, when it is due, and the start it was planned against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedReminder {
    pub lead_secs: u64,
    pub at_utc: u64,
    pub expected_start_utc: u64,
}

/// The reminders of a booking starting at `start_utc`, one per lead, in the order of the leads. A late booking
/// gets no reminder in the past, and a booking already started gets none.
#[must_use]
pub fn plan_reminders(leads_secs: &[u64], start_utc: u64, now_utc: u64) -> Vec<PlannedReminder> {
    leads_secs
        .iter()
        .take(REMINDER_LEADS_CEILING)
        .filter_map(|lead_secs| {
            let at_utc = start_utc.checked_sub(*lead_secs)?;
            (at_utc > now_utc).then_some(PlannedReminder { lead_secs: *lead_secs, at_utc, expected_start_utc: start_utc })
        })
        .collect()
}

/// Whether a reminder that fires now may be sent: the booking is still confirmed at the same start, the reminder is
/// one the current start plans, it is due and the meeting has not started. A reminder of a cancelled or moved
/// booking, or a late duplicate, is not sent; the send's own once-only is the Gate's.
#[must_use]
pub fn reminder_is_due(
    reminder: &PlannedReminder,
    leads_secs: &[u64],
    now_utc: u64,
    still_confirmed: bool,
    current_start_utc: u64,
) -> bool {
    plan_reminders(leads_secs, current_start_utc, 0).contains(reminder)
        && still_confirmed
        && current_start_utc == reminder.expected_start_utc
        && now_utc >= reminder.at_utc
        && now_utc < current_start_utc
}

/// An advisory for a booker's next booking, from the outcomes `calendar` recorded for them (never guessed from
/// elapsed time): two no-shows offer a confirm link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoShowEscalation {
    None,
    OfferConfirmLink,
}

#[must_use]
pub const fn no_show_escalation(recorded_no_shows: usize) -> NoShowEscalation {
    if recorded_no_shows >= 2 { NoShowEscalation::OfferConfirmLink } else { NoShowEscalation::None }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 10 * 86_400;

    #[test]
    fn a_booking_gets_one_reminder_per_lead_and_none_in_the_past() {
        let planned = plan_reminders(&DEFAULT_REMINDER_LEADS_SECS, START, 0);
        assert_eq!(planned.iter().map(|reminder| reminder.at_utc).collect::<Vec<_>>(), vec![START - 86_400, START - 7_200]);
        assert_eq!(plan_reminders(&DEFAULT_REMINDER_LEADS_SECS, START, START - 3_600), vec![]);
        assert_eq!(plan_reminders(&DEFAULT_REMINDER_LEADS_SECS, START, START - 86_400).len(), 1);
        assert_eq!(plan_reminders(&[START + 1], START, 0), vec![]);
    }

    #[test]
    fn a_reminder_of_a_moved_or_cancelled_or_started_booking_is_not_sent() {
        let leads = DEFAULT_REMINDER_LEADS_SECS;
        let reminder = plan_reminders(&leads, START, 0)[1];
        assert!(reminder_is_due(&reminder, &leads, START - 7_200, true, START));
        assert!(!reminder_is_due(&reminder, &leads, START - 7_201, true, START));
        assert!(!reminder_is_due(&reminder, &leads, START - 7_200, false, START));
        assert!(!reminder_is_due(&reminder, &leads, START - 7_200, true, START + 3_600));
        assert!(!reminder_is_due(&reminder, &leads, START, true, START));
        // A lead taken out of the Setting no longer sends.
        assert!(!reminder_is_due(&reminder, &[86_400], START - 7_200, true, START));
    }

    #[test]
    fn two_recorded_no_shows_offer_a_confirm_link() {
        assert_eq!(no_show_escalation(1), NoShowEscalation::None);
        assert_eq!(no_show_escalation(2), NoShowEscalation::OfferConfirmLink);
    }
}

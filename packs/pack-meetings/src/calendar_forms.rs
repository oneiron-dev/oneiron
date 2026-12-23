//! The forms of `calendar`'s two reads this pack calls: they are written once, in `forms-calendar`, and their path in
//! this pack is this module.

pub use forms_calendar::{
    AttendeeSaid, EventSeen, ExceptionOf, InstantSeen, OccurrenceSeen, Occurrences,
    OccurrencesQuery, OriginSaid, PassportSeen, StatusBasis, StatusSaid, TimeKindSaid, WallClock,
};

/// The value of an attendee's `calendar.attendee` claim in calendar's COUNTED form,
/// `<n>:<role><m>:<partstat><address as said>` (`n`, `m`: the lengths in bytes; no character ends a field).
pub fn claim_value(said: &AttendeeSaid) -> String {
    let AttendeeSaid { who, role, partstat } = said;
    format!("{}:{role}{}:{partstat}{who}", role.len(), partstat.len())
}

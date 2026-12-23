//! The forms of `calendar`'s verbs this pack calls: they are written once, in `forms-calendar`, and their path in this
//! pack is this module.

pub use forms_calendar::{
    AttendeeSaid, Busy, BusyQuery, BusySpan, EventPut, EventPutOutput, EventRef, EventSeen,
    ExceptionOf, InstantSeen, InviteArgs, InviteOutput, OriginSaid, PassportSeen, StatusBasis,
    StatusSaid, TimeKindSaid, WallClock,
};

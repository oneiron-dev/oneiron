//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-calendar` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_calendar as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::AttendeeSaid, pack_calendar::forms::AttendeeSaid>("AttendeeSaid");
    kept.holds::<forms::Busy, pack_calendar::forms::Busy>("Busy");
    kept.holds::<forms::BusyQuery, pack_calendar::forms::BusyQuery>("BusyQuery");
    kept.holds::<forms::BusySpan, pack_calendar::forms::BusySpan>("BusySpan");
    kept.holds::<forms::CivilSeen, pack_calendar::forms::CivilSeen>("CivilSeen");
    kept.holds::<forms::EventPut, pack_calendar::forms::EventPut>("EventPut");
    kept.holds::<forms::EventPutOutput, pack_calendar::forms::EventPutOutput>("EventPutOutput");
    kept.holds::<forms::EventRef, pack_calendar::forms::EventRef>("EventRef");
    kept.holds::<forms::EventSeen, pack_calendar::forms::EventSeen>("EventSeen");
    kept.holds::<forms::ExceptionOf, pack_calendar::forms::ExceptionOf>("ExceptionOf");
    kept.holds::<forms::InstantSeen, pack_calendar::forms::InstantSeen>("InstantSeen");
    kept.holds::<forms::InviteArgs, pack_calendar::forms::InviteArgs>("InviteArgs");
    kept.holds::<forms::InviteOutput, pack_calendar::forms::InviteOutput>("InviteOutput");
    kept.holds::<forms::OccurrenceSeen, pack_calendar::forms::OccurrenceSeen>("OccurrenceSeen");
    kept.holds::<forms::Occurrences, pack_calendar::forms::Occurrences>("Occurrences");
    kept.holds::<forms::OccurrencesQuery, pack_calendar::forms::OccurrencesQuery>(
        "OccurrencesQuery",
    );
    kept.holds::<Vec<forms::OriginSaid>, Vec<pack_calendar::forms::OriginSaid>>(
        "OriginSaid, every case",
    );
    kept.holds::<forms::PassportSeen, pack_calendar::forms::PassportSeen>("PassportSeen");
    kept.holds::<Vec<forms::StatusBasis>, Vec<pack_calendar::forms::StatusBasis>>(
        "StatusBasis, every case",
    );
    kept.holds::<Vec<forms::StatusSaid>, Vec<pack_calendar::forms::StatusSaid>>(
        "StatusSaid, every case",
    );
    kept.holds::<Vec<forms::TimeKindSaid>, Vec<pack_calendar::forms::TimeKindSaid>>(
        "TimeKindSaid, every case",
    );
    kept.holds::<forms::WallClock, pack_calendar::forms::WallClock>("WallClock");
    kept.all_were_read();
}

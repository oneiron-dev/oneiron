//! A seat whose grants do not give `gpu.report.page` is refused it at its first start, which notes so in its key
//! folder; the starts after leave the call out for six hours, so no refused read is kept for each of them. Once the
//! call is answered, the note goes (row hook-start-skips-a-refused-gpu-report-page).
use host_node::hook::{GPU_REPORT_SKIP, REPLY_VIEW_VAR};
use proofs_host::program::{Home, fed, said};
use std::fs;

/// What a seat's start reads and posts, and nothing of the job reports.
const POWERS: [&str; 5] = [
    "memory.read",
    "setting.read",
    "talk.read.room",
    "talk.read.turn",
    "talk.turn.post",
];

#[test]
fn a_seat_refused_its_job_reports_is_not_asked_for_them_again_until_the_note_is_old() {
    let home = Home::with(&["gpu", "talk", "notes"]);
    home.never_ask();
    let seat = home.seat("resident");
    home.give(seat.holder(), &POWERS);
    let room = home.room(&[&seat]);
    let start = |session: &str| {
        let args = ["start", "--session", session, "--query", "the ferns"];
        let mut start = home.hook(&seat, &room, &args);
        start.env(REPLY_VIEW_VAR, "whole");
        said(fed(&mut start, b""))
    };
    let asked = || {
        let calls = home.calls();
        let of_the_seat = calls.iter().filter(|c| c.is_by(&seat.id));
        of_the_seat.filter(|c| c.verb == "gpu.report.page").count()
    };
    let note = seat.folder.join(GPU_REPORT_SKIP);

    start("first");
    assert_eq!(asked(), 1, "the first start is refused it");
    let noted: u64 = fs::read_to_string(&note).unwrap().trim().parse().unwrap();
    assert!(noted > 0);
    start("second");
    start("third");
    assert_eq!(asked(), 1, "the starts after leave it out");

    // Six hours on, a start asks again; given the power now, it reads them, and the note goes.
    fs::write(&note, (noted - 6 * 60 * 60 * 1000).to_string()).unwrap();
    home.give(seat.holder(), &["gpu.report.page"]);
    start("fourth");
    assert_eq!(asked(), 2);
    assert!(!note.exists());
    start("fifth");
    assert_eq!(
        asked(),
        3,
        "a seat that may read them is asked at every start"
    );
}

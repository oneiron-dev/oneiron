use host_node::hook::GPU_REPORT_SKIP;
use proofs_host::program::Home;
use std::fs;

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
    let start = |s: &str| home.briefing(&seat, &room, s, "the ferns");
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

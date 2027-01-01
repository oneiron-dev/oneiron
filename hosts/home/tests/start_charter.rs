use crate::seat_window_support::start::Desk;
use proofs_host::program::Home;

#[test]
fn other_writers_cannot_hide_the_page_or_leak_through_search_or_plans() {
    let desk = Desk::writer(Home::with(&["notes", "talk"]));
    let start = |session| desk.turn(&mut desk.hook(&["start"]), session, "amber").0;
    let foreign = || {
        desk.home.note(
            "plan",
            "Amber foreign",
            "Foreign rules of amber",
            &["charter"],
        )
    };
    foreign();
    let shown = start("no page");
    assert!(
        !shown.contains("oreign") && !shown.contains("charter"),
        "{shown}"
    );

    desk.plan("Ordinary", "Unrelated plan for today", &[]);
    let rules = "Mind the tide at the pier.";
    desk.plan("carried amber", rules, &["project", "amber", "charter"]);
    for _ in 0..5 {
        foreign();
    }
    let first = start("s");
    assert_eq!(first.matches(rules).count(), 1, "{first}");
    assert!(first.contains("Unrelated plan") && !first.contains("oreign"));
    let next = start("s");
    assert!(
        next.contains("memory.read_document_at ") && !next.contains(rules),
        "{next}"
    );
    assert_eq!(next.matches("carried amber").count(), 1);
    assert!(
        !next.contains("oreign") && !next.contains("- project "),
        "{next}"
    );
}

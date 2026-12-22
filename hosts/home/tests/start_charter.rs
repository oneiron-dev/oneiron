//! The page of rules a seat keeps for its place is its own, and stands whole in its session's first start.
use proofs_host::program::Home;
use serde_json::json;

#[test]
fn other_writers_cannot_hide_the_page_or_leak_through_search_or_plans() {
    let home = Home::with(&["notes", "talk"]);
    home.never_ask();
    home.plans();
    let seat = home.seat("writer");
    home.member(&seat);
    let room = home.room(&[&seat]);
    let start = |session: &str| {
        let shown = home.hooked(
            &seat,
            &room,
            &["start"],
            json!({"session_id": session, "prompt": "amber"}),
        );
        let end = json!({"session_id": session, "asked": "amber", "said": "done"});
        assert!(
            home.hooked(&seat, &room, &["end"], end)
                .starts_with("kept turn ")
        );
        shown
    };
    let foreign = || {
        home.note(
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

    home.note_by(&seat, "plan", "Ordinary", "Unrelated plan for today", &[]);
    let rules = "Mind the tide at the pier.";
    home.note_by(
        &seat,
        "plan",
        "carried amber",
        rules,
        &["project", "amber", "charter"],
    );
    (0..5).for_each(|_| drop(foreign()));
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

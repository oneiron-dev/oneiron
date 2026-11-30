//! Card T15, Check-in's side: a change of a mode row meets the guard by what it does to the row as it stood.

use super::*;

#[test]
fn an_owners_row_reaches_the_guard_only_when_it_is_looser_than_it_stood() {
    let owner = person("owner");
    let row = |mode: Mode| {
        let (about, at, whom, author) = (Subject::Effect(effects::ERASE), Reach::At(project_place("p1")), Whom::Role(roles::DEPUTY), Author::OwnerLoosening(owner));
        ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode, author }
    };
    let reaches = |to: Mode, from: Option<Mode>| !row_change_reaches(&RowChange::Put(row(to)), from.map(row).as_ref()).is_empty();
    // A new row stands against the floor, always ask.
    assert!(reaches(Mode::NeverAsk, None) && reaches(Mode::AskWhenUnsure, None) && !reaches(Mode::AlwaysAsk, None));
    // The same row moved back towards asking, or left as it was, reaches nothing.
    assert!(!reaches(Mode::AskWhenUnsure, Some(Mode::NeverAsk)));
    assert!(!reaches(Mode::AlwaysAsk, Some(Mode::NeverAsk)));
    assert!(!reaches(Mode::NeverAsk, Some(Mode::NeverAsk)));
    // The same row made looser than it stood reaches the guard.
    assert!(reaches(Mode::NeverAsk, Some(Mode::AskWhenUnsure)) && reaches(Mode::AskWhenUnsure, Some(Mode::AlwaysAsk)));
}

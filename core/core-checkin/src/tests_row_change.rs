//! Card T15, Check-in's side: a change of a mode row meets the guard by what it does to the row as it stood.

use super::*;

// Guards against a mode row loosened in steps landing with no guard.
#[test]
fn an_owners_row_reaches_the_guard_only_when_it_is_looser_than_it_stood() {
    let owner = person("owner");
    let row = |mode: Mode| {
        let (about, at, whom, author) = (
            Subject::Effect(effects::ERASE),
            Reach::At(project_place("p1")),
            Whom::Role(roles::DEPUTY),
            Author::OwnerLoosening(owner),
        );
        ModeRow {
            id: mode_row_id(&about, &at, &whom, &author),
            about,
            at,
            whom,
            mode,
            author,
        }
    };
    let reaches = |to: Mode, from: Option<Mode>| {
        !row_change_reaches(&RowChange::Put(row(to)), from.map(row).as_ref()).is_empty()
    };
    assert!(
        reaches(Mode::NeverAsk, Some(Mode::AskWhenUnsure)),
        "loosened in steps still reaches the guard"
    );
    assert!(reaches(Mode::AskWhenUnsure, Some(Mode::AlwaysAsk)));
    assert!(
        !reaches(Mode::AskWhenUnsure, Some(Mode::NeverAsk)),
        "tightening reaches nothing"
    );
    assert!(!reaches(Mode::NeverAsk, Some(Mode::NeverAsk)));
}

//! The reads `code-workspace` asked for (its need CWS-N3, the half that is this pack's), since 0.2.0: a commit read
//! alone, with no tree, and a change's state, live and withdrawn.

use pack_code_history::forms::*;
use pack_code_history::{verbs, words};

use crate::{asked, call, commit, repository, vault, word};

/// `code.read` of `ReadWhat::Commit` gives the commit `at` names and no tree; `ReadWhat::Change` gives a change's
/// base, intent and state, `withdrawn` after its withdrawal; a change of another repository is not there.
#[test]
fn a_commit_is_read_alone_with_no_tree_and_a_change_is_read_with_its_base_its_intent_and_whether_it_was_withdrawn() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("src/lib.rs", "pub fn one() {}\n")]);
    let ReadAnswer::Commit(seen) = call(&mut vault, verbs::READ, &ReadArgs { repository, at: At::Commit(first), what: ReadWhat::Commit }) else { panic!("a commit alone was asked for") };
    assert_eq!((seen.commit, seen.message.as_str(), seen.parent), (first, "first", None));

    let ChangeNamed { change } = call(&mut vault, verbs::CHANGE_OPEN, &ChangeOpenArgs { repository, base: first, intent: "rename one".into() });
    let read = ReadArgs { repository, at: At::Commit(first), what: ReadWhat::Change { change } };
    let open = ChangeSeen { change, base: first, intent: "rename one".into(), withdrawn: false };
    assert_eq!(call::<_, ReadAnswer>(&mut vault, verbs::READ, &read), ReadAnswer::Change(open.clone()));
    let _: ChangeNamed = call(&mut vault, verbs::CHANGE_WITHDRAW, &ChangeNamed { change });
    assert_eq!(call::<_, ReadAnswer>(&mut vault, verbs::READ, &read), ReadAnswer::Change(ChangeSeen { withdrawn: true, ..open }));

    let other: RepositoryNamed = call(&mut vault, verbs::REPO_REGISTER, &RegisterArgs { name: "other".into(), kept: Kept::InVault, came_from: String::new() });
    let elsewhere = ReadArgs { repository: other.repository, at: At::Commit(first), what: ReadWhat::Change { change } };
    assert_eq!(word(asked(&mut vault, verbs::READ, &elsewhere)), words::NOT_THERE, "another repository's change is not there");
}

/// CODEH-N5 stands: `code.change.open` takes no id of the caller's (the rule by which Memory makes a record's id from
/// its origin is not offered to packs, and is not copied here), so the same open asked twice, as an inner call
/// repeated after a failed outer batch would ask it, opens a SECOND change. This test turns red the day it opens the
/// same one; then CODEH-N5 is met and withdrawn.
#[test]
fn codeh_n5_stands_the_same_change_open_asked_twice_opens_a_second_change_and_not_the_same_one() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let first = commit(&mut vault, repository, None, "first", &[("src/lib.rs", "pub fn one() {}\n")]);
    let open = ChangeOpenArgs { repository, base: first, intent: "rename one".into() };
    let ChangeNamed { change: once } = call(&mut vault, verbs::CHANGE_OPEN, &open);
    let ChangeNamed { change: again } = call(&mut vault, verbs::CHANGE_OPEN, &open);
    assert_ne!(once, again, "today a repeated open is a second change");
}

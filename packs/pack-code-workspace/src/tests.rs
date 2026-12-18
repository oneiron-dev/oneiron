//! The declaration's own tests, the forms leaned on compared byte for byte with the real packs', and the
//! properties of the save's plan (the ported rules carry theirs in their modules).

use crate::forms::{ChangedPath, PathChange};
use crate::save_plan::plan;
use crate::*;
use core_pack::validate;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::{CompiledBody, Declaration};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("workspace.unit_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let decl = declaration();
    validate(&decl).expect("the workspace pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS.iter().chain(&words::RECEIPTS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// The member's preset holds the verbs of one's own work; `workspace.drop` (data with no copy) is given by name, and
/// the pack's own Grant does not ask for it. The drop's class and undo are the true ones: it deletes, one way.
#[test]
fn a_member_holds_no_drop_and_the_drop_is_declared_one_way_delete_items() {
    let decl = declaration();
    let preset: Vec<_> = decl.words.role_presets.iter().flat_map(|preset| preset.powers.clone()).collect();
    assert!(!preset.contains(&verbs::DROP) && !decl.grant_asked.powers.contains(&verbs::DROP));
    let drop = decl.verbs.iter().find(|verb| verb.name == verbs::DROP).expect("the drop");
    let shown = format!("{drop:?}");
    assert!(shown.contains("OneWay") && shown.contains("checkin.class.delete_items"), "{shown}");
    assert_eq!(drop.losses, vec![core_pack_api::decls::setting::Loss::DataWithNoCopy], "the drop declares the loss of data with no copy");
}

/// A save that stops with no fresh list of unsaved paths leaves none of an older save's: the drop's receipt then
/// says `Lost::NotKnown`, never a shorter list read as the whole.
#[test]
fn a_save_that_stops_with_no_fresh_list_leaves_no_older_list_of_unsaved_paths() {
    use crate::forms::{AreaRow, AreaState};
    let mut area = AreaRow { area: id("area"), repository: id("repository"), commit: id("commit"), form: keys::FORM_FILES.into(), task: id("task"), held_by_try: id("try"), went_on_from: None, state: AreaState::Saving, change: Some(id("change")), saved: Vec::new(), unsaved: Some(vec!["src/old.rs".into()]), opened_at: core_pack_api::rows::scope::Moment::default(), machine: None };
    body::keep(&mut area, &words::SAVE_FAILED, None);
    assert_eq!((area.state.clone(), area.unsaved.clone()), (AreaState::Kept { why: words::SAVE_FAILED.as_str().to_owned() }, None));
    body::keep(&mut area, &words::SAVE_FAILED, Some(vec!["src/new.rs".into()]));
    assert_eq!(area.unsaved, Some(vec!["src/new.rs".to_owned()]));
}

/// The start of `tasks.get`'s answer reads as the real pack writes it: the try and its holder.
#[test]
fn the_start_of_tasks_get_reads_the_real_packs_try_and_holder() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    use pack_tasks::forms as tasks;
    let seen = tasks::TaskSeen {
        task: id("task"),
        line: "a line".into(),
        role: tasks::Role::Task,
        state: tasks::TaskState::Taken,
        ready: true,
        parent: None,
        waits_on: vec![id("dependency")],
        due: None,
        type_ref: None,
        owner: Some(id("owner")),
        assignee: Some(id("holder")),
        holder: Some(id("holder")),
        attempt: Some(id("try")),
        partner: None,
        open_to_take: true,
        watch: false,
        blocked_on: Vec::new(),
        fork: None,
        brief: None,
        result: None,
        ask: None,
        key: RowKey::by_id(TABLE_ENTITY, id("task")),
        done_at: None,
    };
    let bytes = postcard::to_allocvec(&seen).expect("plain data");
    let (held, _) = postcard::take_from_bytes::<leaned::TaskHeld>(&bytes).expect("the start reads");
    assert_eq!((held.holder, held.attempt), (Some(id("holder")), Some(id("try"))));
}

/// `code.read`'s request of a commit's tree is the real pack's bytes.
#[test]
fn the_read_of_a_commits_tree_is_the_real_code_packs_bytes() {
    use pack_code_history::forms as code;
    let ours = leaned::CodeReadArgs { repository: id("repository"), at: leaned::CodeAt::Commit(id("commit")), what: leaned::CodeReadWhat::Tree };
    let theirs = code::ReadArgs { repository: id("repository"), at: code::At::Commit(id("commit")), what: code::ReadWhat::Tree };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
}

/// `code.change.open`'s request and answer are the real pack's bytes.
#[test]
fn the_change_forms_are_the_real_code_packs_bytes() {
    use pack_code_history::forms as code;
    let ours = leaned::ChangeOpenArgs { repository: id("repository"), base: id("base"), intent: "an intent".into() };
    let theirs = code::ChangeOpenArgs { repository: id("repository"), base: id("base"), intent: "an intent".into() };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    let named = postcard::to_allocvec(&code::ChangeNamed { change: id("change") }).unwrap();
    assert_eq!(postcard::from_bytes::<leaned::ChangeNamed>(&named).unwrap().change, id("change"));
    assert_eq!((leaned::CODE_CHANGE_OPEN, leaned::CODE_CHANGE_OPEN_UNDO), (pack_code_history::verbs::CHANGE_OPEN, pack_code_history::verbs::CHANGE_WITHDRAW));
    assert_eq!(leaned::TASKS_GET, pack_tasks::verbs::GET);
}

/// The port's `PathChange` has `code`'s variants in `code`'s order: a filler may hand on `code.diff`'s answer.
#[test]
fn the_ports_path_change_is_codes_in_its_order() {
    use pack_code_history::forms::PathChange as Code;
    for (ours, theirs) in [(PathChange::Added, Code::Added), (PathChange::Removed, Code::Removed), (PathChange::Changed, Code::Changed)] {
        assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    }
}

fn path() -> impl Strategy<Value = String> {
    prop::sample::select(vec!["src/a.rs", "src/b.rs", "README.md", "docs/c.md", "d"]).prop_map(String::from)
}

fn change() -> impl Strategy<Value = PathChange> {
    prop::sample::select(vec![PathChange::Added, PathChange::Removed, PathChange::Changed])
}

proptest! {
    /// The save's plan: a path saved under the area's change is never read back or written again, and every other
    /// changed path is, once. (Not the old FIX 3520, which erases an actor from forks: not carried, see NOTES.md.)
    #[test]
    fn a_repeated_save_plans_no_second_fork_for_a_saved_path(changed in prop::collection::vec((path(), change()), 0..12), saved in prop::collection::vec(path(), 0..4)) {
        let changed: Vec<ChangedPath> = changed.into_iter().map(|(path, change)| ChangedPath { path, change }).collect();
        let planned = plan(&changed, &saved).expect("paths inside the repository");
        let written: Vec<&String> = planned.read_back.iter().chain(&planned.removed).collect();
        for path in &written {
            prop_assert!(!saved.contains(path), "{path} was saved before and is written again");
        }
        let mut once = written.clone();
        once.sort();
        once.dedup();
        prop_assert_eq!(once.len(), written.len());
        for one in &changed {
            prop_assert!(saved.contains(&one.path) || written.contains(&&one.path));
        }
        // A repeat after the first save names nothing new.
        let all_saved: Vec<String> = saved.iter().cloned().chain(planned.unsaved()).collect();
        prop_assert!(plan(&changed, &all_saved).unwrap().is_empty());
    }
}

/// A filler names no path outside the repository: the whole answer is refused (the one containment grammar).
#[test]
fn a_filler_that_names_a_path_outside_the_repository_is_refused() {
    for bad in ["../outside", "/etc/passwd", "src/../../x", ""] {
        let changed = [ChangedPath { path: bad.into(), change: PathChange::Changed }];
        assert!(plan(&changed, &[]).is_err(), "{bad:?} is refused");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 e98660c3b515d1fc61aba0583a4194ec9c86d245535f03a4a566c8d79c7e9e54");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

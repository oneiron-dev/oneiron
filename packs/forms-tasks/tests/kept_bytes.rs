//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-tasks` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_tasks as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::AskArgs, pack_tasks::forms::AskArgs>("AskArgs");
    kept.holds::<forms::AskArgsFirst, pack_tasks::forms::AskArgsFirst>("AskArgsFirst");
    kept.holds::<forms::AskOption, pack_tasks::ask_rule::AskOption>("AskOption");
    kept.holds::<forms::AskSeen, pack_tasks::forms::AskSeen>("AskSeen");
    kept.holds::<forms::AskSpec, pack_tasks::ask_rule::AskSpec>("AskSpec");
    kept.holds::<forms::AskSpecFirst, pack_tasks::ask_rule::AskSpecFirst>("AskSpecFirst");
    kept.holds::<forms::Asked, pack_tasks::forms::Asked>("Asked");
    kept.holds::<forms::Brief, pack_tasks::forms::Brief>("Brief");
    kept.holds::<forms::CreateArgs, pack_tasks::forms::CreateArgs>("CreateArgs");
    kept.holds::<forms::Created, pack_tasks::forms::Created>("Created");
    kept.holds::<Vec<forms::Decide>, Vec<pack_tasks::ask_rule::Decide>>("Decide, every case");
    kept.holds::<Vec<forms::DefaultBranch>, Vec<pack_tasks::ask_rule::DefaultBranch>>(
        "DefaultBranch, every case",
    );
    kept.holds::<forms::DispatchQuery, pack_tasks::forms::DispatchQuery>("DispatchQuery");
    kept.holds::<forms::DispatchSeen, pack_tasks::forms::DispatchSeen>("DispatchSeen");
    kept.holds::<forms::ExpectedState, pack_tasks::forms::ExpectedState>("ExpectedState");
    kept.holds::<forms::FinishArgs, pack_tasks::forms::FinishArgs>("FinishArgs");
    kept.holds::<forms::Judged, pack_tasks::forms::Judged>("Judged");
    kept.holds::<forms::KeyedAskArgs, pack_tasks::forms::KeyedAskArgs>("KeyedAskArgs");
    kept.holds::<forms::KeyedAsked, pack_tasks::forms::KeyedAsked>("KeyedAsked");
    kept.holds::<forms::ListQuery, pack_tasks::forms::ListQuery>("ListQuery");
    kept.holds::<forms::ListSeen, pack_tasks::forms::ListSeen>("ListSeen");
    kept.holds::<forms::ListSeen, pack_tasks::forms::ListSeen>("ListSeen, with `short_names`");
    kept.holds::<forms::Moved, pack_tasks::forms::Moved>("Moved");
    kept.holds::<Vec<forms::Outcome>, Vec<pack_tasks::state::Outcome>>("Outcome, every case");
    kept.holds::<forms::Rec, pack_tasks::ask_rule::Rec>("Rec");
    kept.holds::<forms::ResultRow, pack_tasks::forms::ResultRow>("ResultRow");
    kept.holds::<forms::ResultSeen, pack_tasks::forms::ResultSeen>("ResultSeen");
    kept.holds::<forms::ReviseArgs, pack_tasks::forms::ReviseArgs>("ReviseArgs");
    kept.holds::<forms::Revised, pack_tasks::forms::Revised>("Revised");
    kept.holds::<Vec<forms::Role>, Vec<pack_tasks::tree::Role>>("Role, every case");
    kept.holds::<Vec<forms::Settled>, Vec<pack_tasks::ask_rule::Settled>>("Settled, every case");
    kept.holds::<forms::SettlementRow, pack_tasks::forms::SettlementRow>("SettlementRow");
    kept.holds::<forms::TableCut, pack_tasks::table::TableCut>("TableCut");
    kept.holds::<forms::TaskRef, pack_tasks::forms::TaskRef>("TaskRef");
    kept.holds::<forms::TaskReview, pack_tasks::forms::TaskReview>("TaskReview");
    kept.holds::<forms::TaskReview, pack_tasks::forms::TaskReview>(
        "TaskReview, before `short_name`",
    );
    kept.holds::<forms::TaskSeen, pack_tasks::forms::TaskSeen>("TaskSeen");
    kept.holds::<Vec<forms::TaskState>, Vec<pack_tasks::state::TaskState>>("TaskState, every case");
    kept.holds::<forms::TrackerChanged, pack_tasks::forms::TrackerChanged>("TrackerChanged");
    kept.holds::<Vec<forms::TrackerHow>, Vec<pack_tasks::forms::TrackerHow>>(
        "TrackerHow, every case",
    );
    kept.holds::<forms::TrackerTold, pack_tasks::forms::TrackerTold>("TrackerTold");
    kept.holds::<Vec<forms::TryDisposition>, Vec<pack_tasks::facts::TryDisposition>>(
        "TryDisposition, every case",
    );
    kept.holds::<forms::WordSeen, pack_tasks::forms::WordSeen>("WordSeen");
    kept.still_reads::<forms::AskSpec>("AskSpec, before `about`");
    kept.still_reads::<forms::CreateArgs>("CreateArgs, before `written_from`");
    kept.still_reads::<forms::CreateArgs>("CreateArgs, before `caller_key`");
    kept.still_reads::<forms::Created>("Created, before `already_stood`");
    kept.still_reads::<forms::KeyedAsked>("KeyedAsked, before `already_stood`");
    kept.still_reads::<forms::AskArgs>("AskArgs, before `about`");
    kept.still_reads::<forms::KeyedAskArgs>("AskArgsFirst");
    kept.still_reads::<forms::ReviseArgs>("ReviseArgs, before `expected`");
    kept.still_reads::<forms::ReviseArgs>("ReviseArgs, before `waits_on`");
    kept.still_reads::<forms::ListQuery>("ListQuery, before `after`");
    kept.still_reads::<forms::ListQuery>("ListQuery, before `ready_only`");
    kept.still_reads::<forms::ListSeen>("ListSeen, before `cut`");
    kept.begins_with::<forms::Asked>("KeyedAsked", "Asked");
    kept.begins_with::<forms::AskArgsFirst>("AskArgs", "AskArgsFirst");
    kept.begins_with::<forms::AskArgsFirst>("KeyedAskArgs", "AskArgsFirst");
    kept.all_were_read();
}

#[test]
fn tail_rejects_truncated_present_field_while_keeping_legacy_eof() {
    use forms::CreateArgs;

    let mut args = CreateArgs::line("a task");
    let mut legacy = postcard::to_allocvec(&args).unwrap();
    assert_eq!(postcard::from_bytes::<CreateArgs>(&legacy).unwrap(), args);

    args.caller_key = Some(vec![7, 8]);
    let full = postcard::to_allocvec(&args).unwrap();
    for end in legacy.len() + 1..full.len() {
        assert!(postcard::from_bytes::<CreateArgs>(&full[..end]).is_err());
    }
    legacy.push(2); // Neither None nor Some.
    assert!(postcard::from_bytes::<CreateArgs>(&legacy).is_err());
}

#[test]
fn result_row_postcard_round_trips_all_sparse_option_combinations() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::form;
    use forms::{Judged, Outcome, ResultRow};

    let purpose = Purpose::new("tasks.tests.result");
    let by = Id::of(purpose, &[b"author"]);
    let judgment = Judged {
        brief_revision: 3,
        by: Id::of(purpose, &[b"reviewer"]),
    };
    for behind in [None, Some(Id::of(purpose, &[b"ask"]))] {
        for judged in [None, Some(judgment)] {
            let row = ResultRow {
                task: Id::of(purpose, &[b"task"]),
                attempt: None,
                outcome: Outcome::Done,
                text: "finished".into(),
                by,
                behind,
                judged,
            };
            let bytes = postcard::to_allocvec(&row).unwrap();
            let (read, rest) = postcard::take_from_bytes::<ResultRow>(&bytes).unwrap();
            assert!(rest.is_empty());
            assert_eq!(read, row);

            let json = serde_json::to_value(&row).unwrap();
            let stored = form::encode(&row).unwrap();
            for (key, present) in [("behind", behind.is_some()), ("judged", judged.is_some())] {
                assert_eq!(json.get(key).is_some(), present);
                let field = form::field::<serde::de::IgnoredAny>(&stored, key);
                assert_eq!(field.is_ok(), present);
            }
            assert_eq!(serde_json::from_value::<ResultRow>(json).unwrap(), row);
            assert_eq!(form::decode::<ResultRow>(&stored).unwrap(), row);
        }
    }
}

type ToBytes = fn(serde_json::Value) -> Result<Vec<u8>, String>;
type ToText = fn(&[u8]) -> Result<serde_json::Value, String>;

/// What the door does with each form `pack-tasks` walks, by the type the walk names: a call's JSON to bytes, an
/// answer's bytes to JSON.
#[derive(Default)]
struct Door(std::collections::BTreeMap<core_pack_api::base::register::Name, (ToBytes, ToText)>);

impl core_pack_api::FormWalker for Door {
    fn form<T: serde::Serialize + serde::de::DeserializeOwned + 'static>(
        &mut self,
        name: core_pack_api::base::register::Name,
    ) {
        self.0.insert(name, (json_to_bytes::<T>, bytes_to_json::<T>));
    }
    fn bytes(&mut self, _: core_pack_api::base::register::Name) {}
}

fn json_to_bytes<T: serde::Serialize + serde::de::DeserializeOwned>(
    text: serde_json::Value,
) -> Result<Vec<u8>, String> {
    let typed: T = serde_json::from_value(text).map_err(|e| e.to_string())?;
    postcard::to_allocvec(&typed).map_err(|e| e.to_string())
}

fn bytes_to_json<T: serde::Serialize + serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<serde_json::Value, String> {
    let typed: T = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
    serde_json::to_value(&typed).map_err(|e| e.to_string())
}

impl Door {
    fn of_tasks() -> Door {
        let mut door = Door::default();
        pack_tasks::forms(&mut door);
        door
    }

    #[track_caller]
    fn bytes(&self, form: &core_pack_api::base::register::Name, text: serde_json::Value) -> Vec<u8> {
        (self.0[form].0)(text).unwrap_or_else(|e| panic!("{form}: {e}"))
    }

    #[track_caller]
    fn text(&self, form: &core_pack_api::base::register::Name, bytes: &[u8]) -> serde_json::Value {
        (self.0[form].1)(bytes).unwrap_or_else(|e| panic!("{form}: {e}"))
    }
}

/// The bytes of a kept line.
fn kept(mark: &str) -> Vec<u8> {
    include_str!("../kept_bytes.tsv")
        .lines()
        .find_map(|line| {
            let mut parts = line.splitn(3, '\t');
            (parts.next() == Some(mark)).then(|| parts.next().expect("the bytes"))
        })
        .and_then(core_pack_api::base::hex::decode_vec)
        .unwrap_or_else(|| panic!("no line {mark}"))
}

fn id(what: &str) -> core_pack_api::base::fingerprint::Id {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    Id::of(Purpose::new("tasks.tests.short_name"), &[what.as_bytes()])
}

/// A create through the door that names no short name is written as `CreateArgs`, as before; one that names one is
/// written with the caller's key, the reviewer and the time in their places, then the name as the caller wrote it
/// (the body trims it). With a reviewer and no short name the bytes are those of before.
#[test]
fn the_door_writes_a_create_with_no_short_name_as_before_and_one_with_it_after_the_fields_of_the_review() {
    use pack_tasks::forms::{CreateArgs, ReviewedCreateArgs, names};
    let door = Door::of_tasks();
    let plain = CreateArgs::line("Search the index for the head version");
    let mut text = serde_json::to_value(&plain).unwrap();
    assert!(text.get("caller_key").is_none() && text.get("short_name").is_none());
    let before = postcard::to_allocvec(&plain).unwrap();
    assert_eq!(door.bytes(&names::CREATE_ARGS, text.clone()), before);

    let name = " Iroh P2P transport ";
    text["short_name"] = serde_json::json!(name);
    let after = door.bytes(&names::CREATE_ARGS, text);
    let named = ReviewedCreateArgs {
        short_name: Some(name.into()),
        ..plain.clone().into()
    };
    assert_eq!(after, postcard::to_allocvec(&named).unwrap());
    assert_eq!(after, [&before[..], &[0, 0, 0, 1, 20], name.as_bytes()].concat());

    let reviewer = id("reviewer");
    let reviewed = ReviewedCreateArgs {
        reviewer: Some(reviewer),
        ..named.clone()
    };
    let text = serde_json::to_value(&reviewed).unwrap();
    assert_eq!(text["short_name"], name);
    assert_eq!(door.bytes(&names::CREATE_ARGS, text), postcard::to_allocvec(&reviewed).unwrap());
    let review = [&[0, 1][..], &postcard::to_allocvec(&reviewer).unwrap(), &[0]].concat();
    let unnamed = ReviewedCreateArgs {
        short_name: None,
        ..reviewed.clone()
    };
    let text = serde_json::to_value(&unnamed).unwrap();
    assert!(text.get("short_name").is_none());
    assert_eq!(door.bytes(&names::CREATE_ARGS, text), [&before[..], &review].concat());
    assert_eq!(
        postcard::to_allocvec(&reviewed).unwrap(),
        [&before[..], &review, &[1, 20], name.as_bytes()].concat()
    );
}

/// A steering change through the door that names no short name is the form before, byte for byte; one that names one,
/// or a blank one, writes it after that form.
#[test]
fn the_door_writes_a_steer_change_with_no_short_name_as_before() {
    use pack_tasks::forms::{SteerArgs, SteerChange, names};
    let door = Door::of_tasks();
    let task = id("task");
    let change = SteerChange {
        task,
        line: None,
        objective: Some("dig deeper".into()),
        done_means: None,
        waits_on: None,
        open_to_take: None,
        short_name: None,
    };
    let mut text = serde_json::to_value(SteerArgs::Change(change.clone())).unwrap();
    assert!(text["Change"].get("short_name").is_none());
    let before = [
        &[1][..],
        &postcard::to_allocvec(&(task, None::<String>, Some("dig deeper"), None::<Vec<String>>, None::<Vec<core_pack_api::base::fingerprint::Id>>, None::<bool>)).unwrap(),
    ]
    .concat();
    assert_eq!(door.bytes(&names::STEER_ARGS, text.clone()), before);
    for name in ["Iroh P2P transport", ""] {
        text["Change"]["short_name"] = serde_json::json!(name);
        let written = door.bytes(&names::STEER_ARGS, text.clone());
        assert_eq!(written, [&before[..], &[1, name.len() as u8], name.as_bytes()].concat());
        let named = SteerChange {
            short_name: Some(name.into()),
            ..change.clone()
        };
        assert_eq!(postcard::from_bytes::<SteerArgs>(&written).unwrap(), SteerArgs::Change(named));
    }
}

/// The text of `tasks.get` names a short name only for a task that has one, and a task with no reviewer then says no
/// reviewer in it; its bytes put the three fields of the review in their places as none. The text goes back to the
/// same bytes.
#[test]
fn the_text_of_a_get_names_a_short_name_only_when_the_task_has_one() {
    use pack_tasks::forms::names;
    let door = Door::of_tasks();
    let seen_bytes = kept("TaskSeen");
    let seen: forms::TaskSeen = postcard::from_bytes(&seen_bytes).unwrap();
    let plain = serde_json::to_value(&seen).unwrap();
    assert_eq!(door.text(&names::TASK_SEEN, &seen_bytes), plain);

    let name = "Iroh P2P transport";
    let review = forms::TaskReview {
        short_name: Some(name.into()),
        ..forms::TaskReview::default()
    };
    let got = [seen_bytes.clone(), postcard::to_allocvec(&review).unwrap()].concat();
    assert_eq!(got, [&seen_bytes[..], &[0, 0, 0, 1, 18], name.as_bytes()].concat());
    let mut named = plain;
    named["short_name"] = serde_json::json!(name);
    assert_eq!(door.text(&names::TASK_SEEN, &got), named);
    assert_eq!(door.bytes(&names::TASK_SEEN, named), got);
}

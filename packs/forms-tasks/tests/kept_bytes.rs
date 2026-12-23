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

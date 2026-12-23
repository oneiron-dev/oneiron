//! What this pack asks of the pack `tasks`: the input and the answer of `tasks.ask` with a caller's key, and what
//! `tasks.get` answers of an ask (its spec, its words, its settlement). The forms are the types of `forms-tasks`, the
//! crate the pack `tasks` publishes them in; here stand the two verbs this pack calls, and the key and the text of
//! its one ask.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use forms_tasks::{
    AskArgs, AskOption, AskSpec, Decide, DefaultBranch, KeyedAskArgs, KeyedAsked, Settled, TaskRef,
    TaskSeen, TaskState,
};

/// The verb: an ask of the caller's own, with no parent task.
pub const ASK: Name = Name::new("tasks.ask");
/// The read of one task or ask by its id: input [`TaskRef`], answer [`TaskSeen`].
pub const GET: Name = Name::new("tasks.get");

/// The two options of the ask of a trade-off, by their ids.
pub const OPTION_CANDIDATE: &str = "candidate";
pub const OPTION_INCUMBENT: &str = "incumbent";

/// The key of the ONE ask of a verdict "trade-off": made from the campaign's id and the verdict's id and from
/// nothing a caller chooses. The pack `tasks` makes one ask for one key (by one asker at one place, for this
/// pack): an ask said again answers the ask that stands, whoever is asked today.
pub fn tradeoff_ask_key(campaign: Id, verdict: Id) -> Vec<u8> {
    [b"experiment.tradeoff.ask/".as_slice(), campaign.as_bytes(), verdict.as_bytes()].concat()
}

/// The ask of a verdict "trade-off", as the pack puts it. Its text names the verdict by its id and no candidate
/// and no word of a case: its reader opens the verdict under their own Grant. No ask is known by this text: the
/// pack's ask is the one `tasks.ask` answered under [`tradeoff_ask_key`], kept by its id on the verdict's row.
pub fn tradeoff_ask(verdict: Id, who: Vec<Id>) -> AskSpec {
    let option = |id: &str, then: &str| AskOption { id: id.into(), then: then.into() };
    AskSpec {
        what: format!("A verdict of an experiment campaign at this place is a trade-off: a gain on one axis of the goal against a loss on another. Read it with experiment.verdict.get and answer for the candidate or for the incumbent: your answer is the pick. Verdict {verdict}."),
        options: vec![option(OPTION_CANDIDATE, "the candidate is the pick"), option(OPTION_INCUMBENT, "the incumbent is the pick")],
        rec: None,
        who,
        need: 0,
        decide: Some(Decide::First),
        until: None,
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    }
}

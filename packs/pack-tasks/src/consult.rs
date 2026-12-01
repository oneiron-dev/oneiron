//! The consult's answer: an answer with evidence, or "I cannot tell"; and what a lapsed consult offers its asker.
//! A consult is an ask between agents; its outcome is short references and no result body. Pure.
// PORTED FROM crates/oneiron/src/task_verb/consult_result.rs, consult_payload.rs and setting_keys.rs @ fc850abbb26

use crate::ask_rule::AskSpec;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The two options every consult has, by id.
pub const OPTION_ANSWER: &str = "answer";
pub const OPTION_CANNOT_TELL: &str = "cannot_tell";

/// The most references an answer or a question of a consult carries.
pub const MAX_REFS: usize = 16;

/// The form of the consult `asker` puts to `who`: an ask with the two options, settled by the first word.
pub fn spec_of(_what: String, _who: Id, _until: Option<Moment>) -> AskSpec {
    todo!("pure module B: the consult's answer")
}

/// Why a consult's answer does not hold together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsultFault {
    pub why: String,
}

/// Checks a consult's answer: the option is one of the two; an answer names at least one reference as evidence and
/// at most [`MAX_REFS`]; "I cannot tell" may name none.
pub fn check_answer(_option: &str, _evidence: &[Id]) -> Result<(), ConsultFault> {
    todo!("pure module B: the consult's answer")
}

/// What a lapsed consult offers its asker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Recovery {
    RetryAssignee,
    NudgeAssignee,
    TryPeer,
}

impl Recovery {
    /// The choice's word, as the key `tasks.consult.expiry_recovery` lists it (`retry_assignee`, `nudge_assignee`,
    /// `try_peer`).
    pub fn word(self) -> &'static str {
        todo!("pure module B: the consult's answer")
    }
}

/// Today's menu: the default of the key.
pub fn default_menu() -> Value {
    Value::List(vec![Value::Text("retry_assignee".into()), Value::Text("nudge_assignee".into()), Value::Text("try_peer".into())])
}

/// The menu a value of the key gives: each known word once, in the value's order; an unknown word is skipped.
pub fn menu(_value: &Value) -> Vec<Recovery> {
    todo!("pure module B: the consult's answer")
}

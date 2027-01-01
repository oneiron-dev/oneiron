// PORTED FROM crates/oneiron/src/task_verb/consult_result.rs, consult_payload.rs and setting_keys.rs @ fc850abbb26
//! The consult's answer: an answer with evidence, or "I cannot tell"; and what a lapsed consult offers its asker.
//! A consult is an ask between agents; its outcome is short references and no result body. Pure.
//! Also stands for crates/oneiron/src/context_board/consult_result.rs (a board shows refs, never a body).

use crate::ask_rule::{AskOption, AskSpec, Decide, DefaultBranch};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The two options every consult has, by id.
pub const OPTION_ANSWER: &str = "answer";
pub const OPTION_CANNOT_TELL: &str = "cannot_tell";

/// The most references an answer or a question of a consult carries.
pub const MAX_REFS: usize = 16;

/// The form of the consult `asker` puts to `who`: an ask with the two options, settled by the first word.
pub fn spec_of(what: String, who: Id, until: Option<Moment>) -> AskSpec {
    let option = |id: &str, then: &str| AskOption { id: id.into(), then: then.into() };
    AskSpec {
        what,
        options: vec![option(OPTION_ANSWER, "the one asked answers and names its evidence"), option(OPTION_CANNOT_TELL, "the one asked cannot tell")],
        rec: None,
        who: vec![who],
        need: 0,
        decide: Some(Decide::First),
        until,
        // Never read for a consult: its cutoff settles as "no answer came" and offers the asker the recovery menu.
        default: DefaultBranch::AskMe,
        consult: true,
        about: None,
    }
}

/// Why a consult's answer does not hold together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsultFault {
    pub why: String,
}

/// Checks a consult's answer: the option is one of the two; an answer names at least one reference as evidence and
/// at most [`MAX_REFS`]; "I cannot tell" may name none.
///
/// Every reference is named once, under either option: a repeated reference is a caller's mistake the old schema
/// refused, never one to drop in silence.
pub fn check_answer(option: &str, evidence: &[Id]) -> Result<(), ConsultFault> {
    let fault = |why: &str| Err(ConsultFault { why: why.into() });
    if option != OPTION_ANSWER && option != OPTION_CANNOT_TELL {
        return fault("a consult is answered with `answer` or `cannot_tell`");
    }
    if option == OPTION_ANSWER && evidence.is_empty() {
        return fault("an answer without evidence is not an answer: name at least one reference, or say `cannot_tell`");
    }
    if evidence.len() > MAX_REFS {
        return fault("a consult's answer names at most 16 references");
    }
    if !each_named_once(evidence) {
        return fault("a reference is named twice in one answer");
    }
    Ok(())
}

fn each_named_once(references: &[Id]) -> bool {
    let mut seen = BTreeSet::new();
    references.iter().all(|reference| seen.insert(reference))
}

/// Checks what a consult's QUESTION hands the one asked to read: every reference is named once. The old payload
/// refused a repeated one (`tasks.consult.duplicate_ref`): a caller's mistake, never one to drop in silence.
pub fn check_context(context: &[Id]) -> Result<(), ConsultFault> {
    if each_named_once(context) { Ok(()) } else { Err(ConsultFault { why: "a reference is named twice in the context of one consult".into() }) }
}

/// What a lapsed consult offers its asker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Recovery {
    RetryAssignee,
    NudgeAssignee,
    TryPeer,
}

/// Every choice, in the order of today's menu.
const RECOVERIES: [Recovery; 3] = [Recovery::RetryAssignee, Recovery::NudgeAssignee, Recovery::TryPeer];

impl Recovery {
    /// The choice's word, as the key `tasks.consult.expiry_recovery` lists it (`retry_assignee`, `nudge_assignee`,
    /// `try_peer`).
    pub fn word(self) -> &'static str {
        match self {
            Recovery::RetryAssignee => "retry_assignee",
            Recovery::NudgeAssignee => "nudge_assignee",
            Recovery::TryPeer => "try_peer",
        }
    }
}

/// Today's menu: the default of the key.
pub fn default_menu() -> Value {
    Value::List(vec![Value::Text("retry_assignee".into()), Value::Text("nudge_assignee".into()), Value::Text("try_peer".into())])
}

/// The menu a value of the key gives: each known word once, in the value's order; an unknown word is skipped.
///
/// A menu offers at least one choice (the old key refused an empty one): a value that is no list, or that names no
/// known word, reads as today's menu, so a lapsed consult always offers its asker a way on.
pub fn menu(value: &Value) -> Vec<Recovery> {
    let mut offered = Vec::with_capacity(RECOVERIES.len());
    if let Value::List(items) = value {
        for item in items {
            let Value::Text(word) = item else { continue };
            if let Some(choice) = RECOVERIES.into_iter().find(|choice| choice.word() == word)
                && !offered.contains(&choice)
            {
                offered.push(choice);
            }
        }
    }
    if offered.is_empty() { RECOVERIES.to_vec() } else { offered }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proofs_host::models::id;

    fn texts(words: &[&str]) -> Value {
        Value::List(words.iter().map(|word| Value::Text((*word).into())).collect())
    }

    #[test]
    fn consult_answer_needs_evidence_and_cannot_tell_needs_none() {
        let refs: Vec<_> = (0..=MAX_REFS).map(|n| id(&format!("ref-{n}"))).collect();
        assert!(check_answer(OPTION_ANSWER, &[]).is_err());
        assert_eq!(check_answer(OPTION_CANNOT_TELL, &[]), Ok(()));
        for option in [OPTION_ANSWER, OPTION_CANNOT_TELL] {
            assert_eq!(check_answer(option, &refs[..1]), Ok(()));
            assert_eq!(check_answer(option, &refs[..MAX_REFS]), Ok(()));
            assert!(check_answer(option, &refs).is_err());
            assert!(check_answer(option, &[refs[0], refs[0]]).is_err());
        }
        for option in ["", "Answer", "abstain", "yes"] {
            assert!(check_answer(option, &refs[..1]).is_err(), "{option:?}");
        }
    }

    /// A lapsed consult always offers a way on: an empty list, a list of unknown words or a value that is no list
    /// reads as today's menu.
    #[test]
    fn consult_menu_with_no_known_word_reads_as_the_default() {
        for value in [texts(&[]), texts(&["later", "Try_Peer"]), Value::Text("try_peer".into()), Value::Absent] {
            assert_eq!(menu(&value), RECOVERIES.to_vec(), "{value:?}");
        }
    }
}

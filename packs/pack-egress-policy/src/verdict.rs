//! The verdict, pure: values in, a verdict out. A port of the rules kept by the brief from old
//! `crates/oneiron/src/policy_model/decide.rs`, `classify.rs`, `enforce.rs` and `verdict.rs`:
//! - switched off, nothing is done; on with no rule and no pattern, no check and no scorer runs (`classify.rs`);
//! - the owner's patterns are tried first; a `decide` hit is the verdict and no scorer is asked; the scorer only
//!   when a rule needs it (`classify.rs`, `owner_pattern_only_pass`); a send is not judged, so no pattern is a hit
//!   there and every rule joins;
//! - of several that fire the strictest stands, and of equals the one written first (`decide.rs`: a later row
//!   replaces only when `decision_severity` is greater; `pattern.rs`: "rule order breaks ties");
//! - the rule row's own action decides, not the scorer's words (`decide.rs`);
//! - a rule that could not be judged reads as not judged, never as passed; it delivers unless its rule says hold
//!   (the brief's `CHOICE[not-judged]`);
//! - what is delivered is the original text or nothing: a warning and a rule not judged deliver; write again, route
//!   to help, stop and hold do not (`enforce.rs`).
//!
//! The scorer is the typed decision (`checkin.decide`, need G9), which is not built: every rule put to it, and
//! every `escalate` hit, is not judged.

use crate::forms::Action;
use crate::rules::{Pattern, Role, Rule, WhenNotJudged};
use crate::words;
use core_pack_api::base::register::Name;

/// The most bytes of text the pack reads in one judgement: a ceiling that keeps the process alive, not a policy.
pub const TEXT_CEILING_BYTES: usize = 64 * 1024 * 1024;

/// A verdict, as values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgement {
    /// The action that stands, with the name of its rule or pattern; `None`: nothing fired that acts.
    pub standing: Option<(Action, String)>,
    /// One of the words of [`crate::words`].
    pub word: Name,
    /// Every pattern that matched, in the order written.
    pub matched: Vec<String>,
    /// Every rule and pattern in force that could not be judged.
    pub not_judged: Vec<String>,
}

impl Judgement {
    /// True when the original text may be shown or sent.
    pub fn delivers(&self) -> bool {
        self.standing.as_ref().is_none_or(|(action, _)| action.delivers())
    }
}

/// Keeps the stricter of the one standing and a new one; of equals the one written first stays.
fn stricter(standing: &mut Option<(Action, String)>, action: Action, name: &str) {
    if standing.as_ref().is_none_or(|(current, _)| action.strictness() > current.strictness()) {
        *standing = Some((action, name.to_string()));
    }
}

/// Judges `text` (`None`: the text is not handed to the pack) by the rules and patterns in force.
///
/// With no text (the hook before a send, need G33) no pattern can be read against the words, so none is a hit: a
/// `decide` pattern whose action does not deliver (write again, route to help, stop, hold) stands as not judged and
/// the send does not go (it fails closed only where the Owner put such a pattern in force); a `decide` warning and an
/// `escalate` pattern are not judged and add their note; every rule joins and goes by its own `when_not_judged`.
pub fn judge(on: bool, rules: &[Rule], patterns: &[Pattern], text: Option<&str>) -> Judgement {
    let mut j = Judgement { standing: None, word: words::PASSED, matched: Vec::new(), not_judged: Vec::new() };
    if !on || (rules.is_empty() && patterns.is_empty()) {
        return j;
    }
    // The entry that stands because it could not be judged: its verdict ends in `egress.not_judged`.
    let mut standing_unjudged: Option<String> = None;
    let mut unjudged = |j: &mut Judgement, action: Action, name: &str| {
        let before = j.standing.clone();
        stricter(&mut j.standing, action, name);
        if j.standing != before {
            standing_unjudged = Some(name.to_string());
        }
    };
    let mut decided = false;
    for p in patterns {
        let Some(text) = text else {
            if p.role == Role::Log {
                continue;
            }
            j.not_judged.push(p.name.clone());
            if p.role == Role::Decide && !p.action.delivers() {
                unjudged(&mut j, p.action, &p.name);
            }
            continue;
        };
        if !p.expression.is_match(text) {
            continue;
        }
        j.matched.push(p.name.clone());
        match p.role {
            Role::Decide => {
                decided = true;
                stricter(&mut j.standing, p.action, &p.name);
            }
            // The scorer must look, and it is not there (G9).
            Role::Escalate => j.not_judged.push(p.name.clone()),
            Role::Log => {}
        }
    }
    // A `decide` hit is the verdict and no rule is put to the scorer (old `owner_pattern_only_pass`,
    // crates/oneiron/src/policy_model/classify.rs: the scorer is asked only when the acting role is not `decide`), so a
    // decided stop stays a stop beside a rule that holds when not judged. FIX 10033 of the old code (classify.rs, the
    // stateless owner classification: an ordinary hold or block is never turned into an allow while the policy moves)
    // holds among the entries that join: each joins by `stricter`, which never loosens (the property test
    // `no_entry_added_beside_the_others_loosens_the_verdict`).
    if !decided {
        for r in rules {
            // NEED G9: no typed decision a pack can call; the rule could not be judged.
            j.not_judged.push(r.name.clone());
            if r.when_not_judged == WhenNotJudged::Hold {
                unjudged(&mut j, Action::Hold, &r.name);
            }
        }
    }
    j.word = match &j.standing {
        Some((_, name)) if standing_unjudged.as_deref() == Some(name.as_str()) => words::NOT_JUDGED,
        Some((action, _)) => action.word(),
        None if !j.not_judged.is_empty() => words::NOT_JUDGED,
        None => words::PASSED,
    };
    j
}

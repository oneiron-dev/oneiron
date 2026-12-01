// PORTED FROM crates/oneiron/src/runtime_hooks/ @ fc850abbb26 (the outcome set and the step each outcome takes effect at; the runner is the Gate's)
//! The hooks at one point of an act, as values (ARCH-0080 "Outcomes"; draft.md chapter 2, "What a pack declares").
//!
//! The Gate runs the hooks of [`crate::Tables::hooks_on`] in their order and hands each one's end to [`AtPoint::take`];
//! the point answers whether the input changed (judge it again), or the act stops here. Nothing here runs a body.
//! - A decision applies only at the step its hook is declared for, and only with an outcome its declaration names
//!   (PK20): a before-hook's rewrite or skip takes effect before the verb's body starts; after a stop, no later hook's
//!   end changes anything.
//! - An after-point never changes the body's result: notes, annotations, redactions, a failure and a hook that could
//!   not start are notices kept apart from it (PK21); a notice of a failure carries the hook's name only.
//! - Proposals and enqueued calls are owed work the Gate composes into its own batch, never applied as they are.
//! - The result a hook reads and the result after it are the body's whole bytes, of any size (PK22).
use crate::build::HookEntry;
use crate::declaration::Phase;
use core_base::register::Name;
use core_pack_api::{HookEnd, HookOutcome, check_outcomes};
use core_rows::store::Batch;

/// A blocking hook: it declares an outcome that stops the act (`Skip` or `Ask`). The ONE rule of what a failed hook
/// does, for this point and for the Gate's own loop before a verb: only a blocking hook stops an act by failing or by
/// returning what it may not; any other fails open (draft.md, the rule of PQ7). A blocking hook on a verb of another
/// pack must ask for that verb's power, or its install is refused (`check_install`).
pub fn blocks(decl: &core_pack_api::HookDecl) -> bool {
    decl.outcomes.iter().any(|kind| matches!(kind, core_pack_api::OutcomeKind::Skip | core_pack_api::OutcomeKind::Ask))
}

/// The start of the name of every power to run before a verb ([`run_before`]): under the core's own `pack`, so no
/// pack declares a verb, and so a power, of that name.
const RUN_BEFORE: &str = "pack.run_before.";

/// The power "run before the verb `verb`" (the packs' need of a hook pack that judges another pack's verb): a pack
/// that declares a hook BEFORE a verb of another pack asks for it (`grant_asked.powers`), and its hook is then run
/// for that verb's acts. It is the power of no verb: holding it does NOT let the pack call the verb, read what
/// the verb reads, or run a hook AFTER the verb (which is handed the verb's result and needs the verb's own power).
/// The verb may be one of a pack that is not installed: the name needs no declaration.
pub fn run_before(verb: &Name) -> Name {
    Name::parse(&format!("{RUN_BEFORE}{verb}")).expect("a name under a name is a name")
}

/// The verb a power to run before a verb names; `None` for every other power.
pub fn verb_run_before(power: &Name) -> Option<Name> {
    power.as_str().strip_prefix(RUN_BEFORE).and_then(|verb| Name::parse(verb).ok())
}

/// What a hook said beside the act. It never changes the result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Note { hook: Name, text: String },
    Annotation { hook: Name, text: String },
    /// Fields removed from this caller's view of the result; the vault keeps the result as it is.
    Redaction { hook: Name, fields: Vec<String> },
    /// The hook's body ran and failed, or returned an outcome it may not return here. Content-free.
    Failed { hook: Name },
    /// The hook's body is not here, or its runner is empty: it did not fail (step 2, D5).
    CouldNotStart { hook: Name },
}

/// Work a hook asks for that the Gate composes into the act's own batch, judged like any other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owed {
    Propose { hook: Name, rows: Batch },
    Enqueue { hook: Name, verb: Name, input: Vec<u8> },
}

/// Why the act stops at a before-point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Skip { hook: Name, reason: String },
    Ask { hook: Name, question: String },
    /// A BLOCKING before-hook ([`blocks`]) failed or returned what it may not: the act does not go on unguarded.
    Failed { hook: Name },
}

/// What one hook's end did to the point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    Same,
    /// The input was rewritten: the Gate judges it again as if the caller had sent it.
    Rewritten,
    Stopped,
}

/// The hooks' account at one point: the input (before) or the body's result (after), and what the hooks said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtPoint {
    pub phase: Phase,
    /// Before: the arguments the verb's body is called with. After: the body's result, as the body gave it.
    pub bytes: Vec<u8>,
    pub stop: Option<Stop>,
    pub notices: Vec<Notice>,
    pub owed: Vec<Owed>,
}

impl AtPoint {
    pub fn before(input: Vec<u8>) -> AtPoint {
        AtPoint { phase: Phase::Before, bytes: input, stop: None, notices: Vec::new(), owed: Vec::new() }
    }

    pub fn after(result: Vec<u8>) -> AtPoint {
        AtPoint { phase: Phase::After, bytes: result, stop: None, notices: Vec::new(), owed: Vec::new() }
    }

    /// Takes one hook's end, in running order. A hook declared for another step, or an outcome its declaration does
    /// not name for this step, is a failure of that hook and nothing it returned applies.
    pub fn take(&mut self, hook: &HookEntry, end: HookEnd) -> Taken {
        if self.stop.is_some() {
            return Taken::Stopped;
        }
        let name = hook.decl.name.clone();
        let outcomes = match end {
            HookEnd::CouldNotStart { .. } => {
                self.notices.push(Notice::CouldNotStart { hook: name });
                return Taken::Same;
            }
            HookEnd::Returned(outcomes) if hook.decl.at.phase() == self.phase && check_outcomes(&hook.decl, &outcomes).is_ok() => outcomes,
            HookEnd::Returned(_) | HookEnd::Failed { .. } => return self.failed(hook),
        };
        let mut taken = Taken::Same;
        for outcome in outcomes {
            match outcome {
                HookOutcome::Continue => {}
                HookOutcome::Rewrite(input) => {
                    self.bytes = input;
                    taken = Taken::Rewritten;
                }
                HookOutcome::Skip { reason } => return self.stopped(Stop::Skip { hook: name, reason }),
                HookOutcome::Ask { question } => return self.stopped(Stop::Ask { hook: name, question }),
                HookOutcome::AddNote(text) => self.notices.push(Notice::Note { hook: name.clone(), text }),
                HookOutcome::Annotate(text) => self.notices.push(Notice::Annotation { hook: name.clone(), text }),
                HookOutcome::Redact { fields } => self.notices.push(Notice::Redaction { hook: name.clone(), fields }),
                HookOutcome::Propose(rows) => self.owed.push(Owed::Propose { hook: name.clone(), rows }),
                HookOutcome::Enqueue { verb, input } => self.owed.push(Owed::Enqueue { hook: name.clone(), verb, input }),
            }
        }
        taken
    }

    /// A hook that failed stops the act only at a before-point and only when it is a blocking hook ([`blocks`]);
    /// any other fails open: a notice by its name, and the act goes on.
    fn failed(&mut self, hook: &HookEntry) -> Taken {
        let name = hook.decl.name.clone();
        if self.phase == Phase::Before && blocks(&hook.decl) {
            return self.stopped(Stop::Failed { hook: name });
        }
        self.notices.push(Notice::Failed { hook: name });
        Taken::Same
    }

    fn stopped(&mut self, stop: Stop) -> Taken {
        self.stop = Some(stop);
        Taken::Stopped
    }
}

#[cfg(test)]
mod tests;

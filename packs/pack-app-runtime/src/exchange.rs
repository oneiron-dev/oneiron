//! One exchange with a guest, PURE on values (REWRITE of old `crates/oneiron-server/src/api/artifacts/
//! backend_runtime.rs`; the round shape of the trial `sandbox-runner` pack's `fence.rs`): a step of the runner in,
//! the next call of the runner (a resume with the import's answer) or the end out. One request is one exchange;
//! the guest has no way out but its imports, and each import is answered here, inside the act of `app.handle`,
//! never by the runner. The state it writes is held in [`AppState`] and leaves only in the act's batch.

use crate::forms::{self, AppResponse, StateKeyed, StateRow, StateSeen, StateSwap, StateWrite, StateWritten, VerbCalled};
use crate::{imports, request, words};
use core_pack_api::base::register::Name;
use core_pack_api::runner::{self, IMPORT_NOT_NAMED, ImportAnswer, RunnerResume, RunnerStep};
use std::collections::{BTreeMap, BTreeSet};

/// What follows one step of the guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Answer the guest's import and go on: the runner's RESUME.
    Resume(RunnerResume),
    /// The guest answered: the response the caller gets.
    Answer(AppResponse),
    /// The guest trapped, ran past a budget, answered no response, or the step did not read: `app.handler_failed`,
    /// with the runner's word.
    Failed(String),
    /// A re-run's guest asked otherwise than the first run's (`runner::REPLAY_DIVERGED`): the act ends.
    Diverged,
}

/// One app's state as the act sees it: each key read from the vault when the guest first names it (never the whole
/// app at the start), and the keys this act wrote. Every key looked at is guarded at the commit by the version it
/// was read at ([`AppState::looked`]), so a handler that reads A and writes B commits on no stale A.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppState {
    /// Each key looked at: its row as read (`None`: no row) or as this act wrote it.
    rows: BTreeMap<String, Option<StateRow>>,
    written: BTreeSet<String>,
}

/// Reads one key's row of the app's state from the vault (`None`: no row shown).
pub type Load<'a> = dyn FnMut(&str) -> Option<StateRow> + 'a;

impl AppState {
    /// The key's row, read once through `load` and kept for the rest of the act.
    pub fn look(&mut self, key: &str, load: &mut Load<'_>) -> Option<&StateRow> {
        if !self.rows.contains_key(key) {
            self.rows.insert(key.to_owned(), load(key));
        }
        self.rows.get(key).and_then(Option::as_ref)
    }
    /// The key's revision: 0 when it has no row.
    pub fn revision(&mut self, key: &str, load: &mut Load<'_>) -> u64 {
        self.look(key, load).map_or(0, |row| row.revision)
    }
    pub fn read(&mut self, key: &str, load: &mut Load<'_>) -> Option<StateSeen> {
        self.look(key, load).map(|row| StateSeen { key: key.to_owned(), revision: row.revision, value: row.value.clone() })
    }
    /// Write the key whatever its revision; its new revision.
    pub fn write(&mut self, key: &str, value: Vec<u8>, load: &mut Load<'_>) -> Option<u64> {
        let expected = self.revision(key, load);
        self.swap(&StateSwap { key: key.to_owned(), expected, value }, load)
    }
    /// Compare-and-set: write only when the key's revision is `expected`; the new revision, or `None` (the swap
    /// lost: `app.state_changed`). A revision at its end writes nothing.
    pub fn swap(&mut self, swap: &StateSwap, load: &mut Load<'_>) -> Option<u64> {
        let current = self.revision(&swap.key, load);
        let revision = (current == swap.expected).then(|| current.checked_add(1)).flatten()?;
        self.rows.insert(swap.key.clone(), Some(StateRow { revision, value: swap.value.clone() }));
        self.written.insert(swap.key.clone());
        Some(revision)
    }
    /// Every key this act looked at (read or written), in key order: each is guarded at the commit.
    pub fn looked(&self) -> impl Iterator<Item = &String> {
        self.rows.keys()
    }
    /// The keys this act wrote, with their rows, in key order.
    pub fn written(&self) -> impl Iterator<Item = (&String, &StateRow)> {
        self.written.iter().filter_map(|key| self.rows.get(key).and_then(Option::as_ref).map(|row| (key, row)))
    }
}

/// The next move after `step`. `load` reads a key of the app's state the first time the guest names it. `named`
/// are the imports the start named; an import outside them is refused
/// [`IMPORT_NOT_NAMED`]. `app.import.call_verb` is refused `app.no_app_grant`: the app holds no Grant of its own
/// until G39, and no nested call is made for it.
// G39: when the app holds a Grant of its own, only `call_verb` changes: it calls the verb under that Grant with
// `ImportAnswer::from_inner_call`, and a held inner act ends the exchange in a wait.
pub fn next(step: RunnerStep, named: &[Name], state: &mut AppState, load: &mut Load<'_>) -> Next {
    match step {
        RunnerStep::Done { output } => match forms::read::<AppResponse>(&output) {
            Some(response) => Next::Answer(request::caller_response(response)),
            None => Next::Failed("the handler's output does not read as a response".to_owned()),
        },
        RunnerStep::Trapped { word } if word == runner::REPLAY_DIVERGED => Next::Diverged,
        RunnerStep::Trapped { word } => Next::Failed(format!("the handler stopped: {word}")),
        RunnerStep::OutOfBudget { setting } => Next::Failed(format!("the handler ran past a budget: {setting}")),
        RunnerStep::Import { ref import, ref args, .. } => {
            let answer = if named.contains(import) { answer_import(import, args, state, load) } else { refused(IMPORT_NOT_NAMED) };
            match step.resume_with(answer) {
                Some(resume) => Next::Resume(resume),
                None => Next::Failed("an import step that waits on nothing".to_owned()),
            }
        }
    }
}

fn answer_import(import: &Name, args: &[u8], state: &mut AppState, load: &mut Load<'_>) -> ImportAnswer {
    let answered = |output: Vec<u8>| ImportAnswer::Answered { output };
    if import == &imports::STATE_READ {
        forms::read::<StateKeyed>(args).map_or_else(unreadable, |asked| answered(forms::encode(&state.read(&asked.key, load))))
    } else if import == &imports::STATE_WRITE {
        match forms::read::<StateWrite>(args) {
            Some(write) => state.write(&write.key, write.value, load).map_or_else(|| refused(words::STATE_CHANGED), |revision| answered(forms::encode(&StateWritten { revision }))),
            None => unreadable(),
        }
    } else if import == &imports::STATE_COMPARE_AND_SET {
        match forms::read::<StateSwap>(args) {
            Some(swap) => state.swap(&swap, load).map_or_else(|| refused(words::STATE_CHANGED), |revision| answered(forms::encode(&StateWritten { revision }))),
            None => unreadable(),
        }
    } else if import == &imports::CALL_VERB {
        // CHOICE[APP-4]; G39: no nested call while the app's Grant is not a row.
        forms::read::<VerbCalled>(args).map_or_else(unreadable, |_| refused(words::NO_APP_GRANT))
    } else {
        refused(IMPORT_NOT_NAMED)
    }
}

fn refused(word: Name) -> ImportAnswer {
    ImportAnswer::Refused { word }
}

fn unreadable() -> ImportAnswer {
    refused(words::INPUT_UNREADABLE)
}

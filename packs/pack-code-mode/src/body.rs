//! The compiled body of the code mode pack: the bridge. A body does not write: every entry answers a batch the Gate
//! applies. A run is a Record of Memory's at the call's place; its calls and its end are rows written FROM it, so
//! they are shown to its readers and go with its erase. Every read is cut to the call's place.

pub(crate) mod model_view;
mod view;

use crate::call_journal::{CallAnswer, JournalCursor, JournalEntry, ReplayStop, check_journal};
use crate::caller_surface::{HELP_DTS, HELP_JS};
use crate::forms::TypeDiagnostics;
use crate::forms::{
    self, CallsRead, CallsSlice, CodeSource, ExecuteInput, GuestInput, ResultRead, ResultSlice,
    RunAnswer, RunEnd, RunNamed, RunState, RunStatus,
};
use crate::reach_evidence::{GuestTier, Lane, SourceTrust, lane_for};
use crate::typed_prepare::{self, ProgramLanguage};
use crate::{PACK, caller_surface, checker, declaration, keys, kinds, purposes, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, hex};
use core_pack_api::declaration::ContentHash;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
    record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, CORE_PREFIXES, Draft, Expected, KindDecl, RowKey, View,
};
use core_pack_api::rows::time::GuestPhase;
use core_pack_api::runner::{
    self, HelpFacts, ImportAnswer, RunValues, RunnerDrop, RunnerStart, RunnerStep, TrapText,
};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InnerCall, Pin, PortCall, ServedLink, read_input,
};
use model_view::IdView;
use std::collections::{BTreeMap, BTreeSet};

/// The record fields of a run (its text is the program).
mod field {
    pub const SOURCE: &str = "source";
    pub const ORIGIN: &str = "origin";
    pub const IMPORTS: &str = "imports";
    pub const FRAMED: &str = "framed";
    pub const INPUT: &str = "input";
    pub const LANGUAGE: &str = "language";
    pub const MODEL_IDS: &str = "model_ids";
    pub const CLOCK: &str = "frozen_unix_ms";
    pub const SEED: &str = "seed";
}

/// The key of a run's call `number`: the run's record key, `/c/`, the number big-endian (a18: the run and the
/// call's number).
pub fn call_key(run: Id, number: u64) -> RowKey {
    RowKey::new(
        kinds::CALL,
        [call_prefix(run), number.to_be_bytes().to_vec()].concat(),
    )
}

fn call_prefix(run: Id) -> Vec<u8> {
    [record_key(RecordId(run)).key, b"/c/".to_vec()].concat()
}

/// The key of a run's end.
pub fn end_key(run: Id) -> RowKey {
    RowKey::new(
        kinds::RESULT,
        [record_key(RecordId(run)).key, b"/end".to_vec()].concat(),
    )
}

/// A run as its record holds it.
struct StoredRun {
    run: Id,
    key: RowKey,
    /// The place the run was opened and its record put at: where its resume reads the review key.
    place: Place,
    starter: Id,
    code: String,
    language: ProgramLanguage,
    ids: IdView,
    /// The run's program was a record of the Owner's own hand that the body read itself (the old free lane's tier).
    /// It buys nothing while the free lane is closed (CMODE-BODY-WROTE); the record and the status say it.
    vault_own: bool,
    imports: Vec<Name>,
    /// The imports the program calls with a whole input frame of its own (`Execute::framed`).
    framed: Vec<Name>,
    guest_input: GuestInput,
}

/// A resume can have an empty journal. It still never requests a fresh type check.
#[derive(Clone, Copy)]
enum Attempt<'a> {
    Execute,
    /// The run's journal, and the end this resume found.
    Resume(&'a [JournalEntry], Option<&'a RunEnd>),
    /// A block of a view: how each of its calls is read. It has no journal and is kept nowhere.
    View(&'a dyn Fn(&Name, &[u8]) -> Result<Vec<u8>, Refusal>),
}

impl<'a> Attempt<'a> {
    /// One call of the program: an act of its caller's or, in a view, a read.
    fn call(self, core: &dyn CoreCalls, verb: &Name, frame: &[u8]) -> InnerCall {
        match self {
            Self::View(read) => read(verb, frame).map_or_else(InnerCall::Refused, InnerCall::Done),
            Self::Execute | Self::Resume(..) => core.call_as_caller(verb, frame),
        }
    }

    /// The verbs the guest is handed functions of, when they are not all its caller's. A block of a view is made ready
    /// anew at each look, and its imports are all it can call.
    fn only(self, imports: &[Name]) -> Option<&[Name]> {
        (matches!(self, Self::View(_)) && !imports.is_empty()).then_some(imports)
    }

    fn journal(self) -> &'a [JournalEntry] {
        match self {
            Self::Execute | Self::View(_) => &[],
            Self::Resume(journal, _) => journal,
        }
    }

    fn list_verbs(self, core: &dyn CoreCalls) -> InnerCall {
        let _span = core.guest_span(GuestPhase::ListVerbs);
        self.call(
            core,
            &Name::new("pack.list_verbs"),
            &ActInput::default().encode(),
        )
    }

    /// The program's own error that ended the run before this resume, where the end row has its text.
    fn first_failure(self) -> Option<&'a RunEnd> {
        let Self::Resume(_, Some(end)) = self else {
            return None;
        };
        (matches!(end.state, RunState::Failed { .. }) && !end.output.is_empty()).then_some(end)
    }

    fn diagnostics(
        self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        stored: &StoredRun,
        declarations_dts: Option<String>,
    ) -> TypeDiagnostics {
        match self {
            Self::Execute => {
                checker::feedback(cx, core, stored.language, &stored.code, declarations_dts)
            }
            Self::Resume(..) => TypeDiagnostics::not_checked_on_resume(),
            Self::View(_) => TypeDiagnostics::not_checked(),
        }
    }
}

/// Only new calls go into the journal. Write answers, indexed by the same absolute numbers,
/// travel separately across failed attempts. A read contributes no bytes to either store.
#[derive(Default)]
struct Settled {
    entries: Vec<JournalEntry>,
    writes: BTreeMap<u64, Vec<u8>>,
}

impl Settled {
    /// A failed run's blob is for recovery, not a finished result. Only resume, after the
    /// starter check, opens it. Finishing or cancelling replaces the end without this blob.
    fn resume(
        attempt: Attempt<'_>,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Self, Refusal> {
        let mut calls = Self::default();
        if let Attempt::Resume(
            _,
            Some(RunEnd {
                state: RunState::Failed { .. },
                kept: Some((hash, len)),
                ..
            }),
        ) = attempt
        {
            let bytes =
                core.read_blob(view, &end_key(run), hash, ByteRange { from: 0, len: *len })?;
            calls.writes =
                forms::read(&bytes).ok_or_else(|| unreadable("the run's write answers"))?;
        }
        Ok(calls)
    }

    /// Only a known read of the live catalogue can turn a marker into a live call (None).
    fn replayed(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
        number: u64,
        answer: &CallAnswer,
        writes: Option<bool>,
    ) -> Result<Option<ImportAnswer>, Refusal> {
        Ok(Some(match answer {
            CallAnswer::Held => ImportAnswer::held(),
            CallAnswer::Inline(output) => ImportAnswer::Answered {
                output: output.clone(),
            },
            CallAnswer::Kept { handle, len } => {
                let hash = hex::decode::<32>(handle).map(BlobHash).ok_or_else(|| {
                    Refusal::new(
                        words::PROGRAM_FAILED,
                        "a kept answer's handle does not read",
                    )
                })?;
                ImportAnswer::Answered {
                    output: core.read_blob(
                        view,
                        &call_key(run, number),
                        &hash,
                        ByteRange { from: 0, len: *len },
                    )?,
                }
            }
            CallAnswer::VerbRefused { word }
            | CallAnswer::GateRefused { word }
            | CallAnswer::Failed { word } => ImportAnswer::Refused {
                word: name_of(word),
            },
            CallAnswer::NotAtHand { word } => ImportAnswer::DoneNotAtHand {
                word: name_of(word),
            },
            CallAnswer::AnswerWithheld => match self.writes.get(&number) {
                Some(output) => ImportAnswer::Answered {
                    output: output.clone(),
                },
                None if writes == Some(false) => return Ok(None),
                // A legacy write or an unavailable verb: no safe way to recover its answer.
                None => ImportAnswer::DoneNotAtHand {
                    word: runner::ANSWER_WITHHELD,
                },
            },
            CallAnswer::Erased => {
                return Err(Refusal::new(
                    words::PROGRAM_FAILED,
                    "a journalled answer was erased",
                ));
            }
        }))
    }

    fn record(
        &mut self,
        number: u64,
        at: u64,
        import: &Name,
        writes: bool,
        answer: &ImportAnswer,
        held: bool,
    ) -> Result<(), Refusal> {
        let marker = if held {
            CallAnswer::Held
        } else {
            journal_marker(import, answer)
        };
        let entry =
            JournalEntry::record(number, import.as_str(), at, at, marker).map_err(|fault| {
                Refusal::new(words::PROGRAM_FAILED, format!("cannot journal: {fault:?}"))
            })?;
        self.entries.push(entry);
        if writes && let ImportAnswer::Answered { output } = answer {
            self.writes.insert(number, output.clone());
        }
        Ok(())
    }
}

/// A short program always settles. A hold belongs to the inner act alone. The output is a finished
/// program's own, or what a failed one's uncaught error said.
struct Ran {
    state: RunState,
    output: Vec<u8>,
    calls: Settled,
}

impl Ran {
    fn stopped(state: RunState, calls: Settled) -> Self {
        Self {
            state,
            output: Vec::new(),
            calls,
        }
    }
}

impl RunState {
    // Recheck the reader on every projection. Knowing the held id gives
    // no authority to settle it.
    fn visible_to(self, core: &dyn CoreCalls) -> Self {
        match self {
            Self::EndedOnHeld { held } => Self::EndedOnHeld {
                held: held.filter(|_| !core.called_by_a_body() && core.grant_basis().is_granted()),
            },
            state => state,
        }
    }

    fn terminal(&self) -> bool {
        matches!(
            self,
            Self::Finished | Self::Cancelled | Self::EndedOnHeld { .. } | Self::Expired
        )
    }
}

pub struct CodeModeBody {
    declaration: Declaration,
    pin: Pin,
}

impl CodeModeBody {
    pub fn new() -> CodeModeBody {
        let declaration = declaration();
        CodeModeBody {
            pin: declaration.pin(),
            declaration,
        }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("the pack declares its three kinds")
    }

    fn args_of<T: serde::de::DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        forms::read(&frame.args).ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its input form"),
            )
        })
    }

    /// Only a record read through the act's own view can establish vault ownership.
    /// A label beside caller-supplied bytes cannot.
    fn execute(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        mut args: ExecuteInput,
    ) -> Result<Answer, Refusal> {
        let prep_span = core.guest_span(GuestPhase::Prepare);
        let Program {
            code,
            lane,
            origin,
            record,
        } = program_of(cx, view, core, &args.source, &args.code)?;
        // A program read from a record is written FROM that record: an erase of the record reaches the run's copy.
        let written_from = record.into_iter().map(|record| record.row).collect();
        if let Some(stray) = args.framed.iter().find(|name| !args.imports.contains(name)) {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "{stray} is marked as called with a whole frame but is not among the imports"
                ),
            ));
        }
        // A program a body asked for hands its imports args only: a guest never writes the framed list of a run.
        if core.called_by_a_body() {
            args.framed.clear();
        }
        // Before anything is written: a script that would be refused is not kept for a review either.
        let screened = prepare(
            core,
            Attempt::Execute,
            args.language,
            &code,
            &args.imports,
            &args.input,
        )?;
        drop(prep_span);
        let seed = seed_of(cx.act, None);
        let guest_input = GuestInput {
            input: args.input,
            frozen_unix_ms: cx.at.0,
            seed,
        };
        let vault_own = lane == Lane::Free;
        let mut fields = BTreeMap::new();
        fields.insert(
            field::SOURCE.to_owned(),
            if vault_own { "vault" } else { "outside" }.to_owned(),
        );
        fields.insert(field::ORIGIN.to_owned(), origin);
        let names = |names: &[Name]| names.iter().map(Name::as_str).collect::<Vec<_>>().join(",");
        fields.insert(field::IMPORTS.to_owned(), names(&args.imports));
        if !args.framed.is_empty() {
            fields.insert(field::FRAMED.to_owned(), names(&args.framed));
        }
        match args.language {
            ProgramLanguage::Python => {}
            ProgramLanguage::JavaScript => {
                fields.insert(field::LANGUAGE.to_owned(), "javascript".to_owned());
            }
            ProgramLanguage::TypeScript => {
                fields.insert(field::LANGUAGE.to_owned(), "typescript".to_owned());
            }
        }
        let ids = IdView::asked(args.model_ids);
        if let Some(kept) = ids.kept() {
            fields.insert(field::MODEL_IDS.to_owned(), kept.to_owned());
        }
        fields.insert(field::INPUT.to_owned(), hex::encode(&guest_input.input));
        fields.insert(field::CLOCK.to_owned(), cx.at.0.to_string());
        fields.insert(field::SEED.to_owned(), hex::encode(&seed));
        let wcx = write_context(cx, core);
        let new = NewRecord {
            place: cx.place,
            text: code.clone(),
            fields,
            source: source_of(&wcx.writer),
            level: level::PRIVATE,
            written_from,
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let (RecordId(run), batch) =
            core.memory()
                .put_record(view, self.kind(&kinds::RUN), &wcx, new)?;
        let stored = StoredRun {
            run,
            key: record_key(RecordId(run)),
            place: cx.place,
            starter: cx.actor.id,
            code,
            language: args.language,
            ids,
            vault_own,
            imports: args.imports,
            framed: args.framed,
            guest_input,
        };
        // The Owner is sovereign in his own vault: a program of his own hand runs with no review (PAGE point 7).
        if !stored.vault_own && review_waits(cx) {
            return self.park_for_review(cx, view, core, &stored, Attempt::Execute, batch);
        }
        self.run_and_record(
            cx,
            view,
            core,
            &stored,
            Attempt::Execute,
            batch,
            Some(screened),
        )
    }

    /// CHOICE[CMODE-4] Only the reviewer's answer on this run can release it.
    fn park_for_review(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        stored: &StoredRun,
        attempt: Attempt<'_>,
        batch: Batch,
    ) -> Result<Answer, Refusal> {
        let end = RunEnd {
            state: RunState::AwaitingReview,
            output: Vec::new(),
            kept: None,
        };
        let batch = self.end_rows(view, core, cx, stored, &[], &end, batch)?;
        let calls = attempt.journal().len() as u64;
        let diagnostics = attempt.diagnostics(cx, core, stored, None);
        Ok(run_answer(
            stored.run,
            end.state,
            calls,
            end.output,
            diagnostics,
            batch,
        ))
    }

    /// CHOICE[CMODE-3] Check the current review setting before replay.
    /// A replay may repeat reads but must recover writes without repeating
    /// their effects. A stopped replay preserves the prior failure.
    fn resume(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RunNamed,
    ) -> Result<Answer, Refusal> {
        let stored = shown_run(cx, view, core, args.run)?;
        let end = end_of(cx, view, args.run)?;
        match end.as_ref().map(|end| &end.state) {
            Some(state) if state.terminal() => return Err(run_ended()),
            _ if stored.starter != cx.actor.id => {
                return Err(Refusal::new(
                    words::NOT_YOUR_RUN,
                    "only the run's starter resumes it",
                ));
            }
            // A change of the key bears on runs opened after it: it releases no parked run. Only a reviewer's yes
            // stored on this run does, and today's core gives none (G171): the run's starter may cancel it.
            Some(RunState::AwaitingReview) => {
                return Err(Refusal::new(
                    words::REVIEW_NEEDED,
                    format!(
                        "a program parked for review while {} was on, at its opening or a resume, waits on a reviewer's yes stored on this run (none can be given yet: G171); codemode.cancel ends it",
                        keys::OUTSIDE_CODE_REVIEW
                    ),
                ));
            }
            _ => {}
        }
        let journal = journal_of(cx, view, args.run)?;
        let attempt = Attempt::Resume(&journal, end.as_ref());
        // No reviewer's yes can be stored on a run yet (G171), so while the key is on every resume parks the run:
        // the key in force at the call's place, or at the run's own place, which may be a narrower project.
        if !stored.vault_own && (review_waits(cx) || review_waits_at(core, &stored.place)) {
            return self.park_for_review(cx, view, core, &stored, attempt, Batch::new());
        }
        self.run_and_record(cx, view, core, &stored, attempt, Batch::new(), None)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_and_record(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        stored: &StoredRun,
        attempt: Attempt<'_>,
        batch: Batch,
        prepared: Option<Screened>,
    ) -> Result<Answer, Refusal> {
        let journal = attempt.journal();
        let (ran, declarations_dts) =
            self.run_program(cx, view, core, stored, attempt, prepared)?;
        let Ran {
            state,
            output,
            calls,
        } = ran;
        // What a failed program said stays whole on the end row itself: a resume says it again from there.
        let long = state == RunState::Finished && output.len() as u64 > inline_bytes(cx);
        let kept = if long {
            Some((core.stage_blob(&output)?, output.len() as u64))
        } else if matches!(state, RunState::Failed { .. }) && !calls.writes.is_empty() {
            let bytes = forms::encode(&calls.writes);
            Some((core.stage_blob(&bytes)?, bytes.len() as u64))
        } else {
            None
        };
        let end = RunEnd {
            state: state.clone(),
            output: if long { Vec::new() } else { output.clone() },
            kept,
        };
        let total = journal.len() as u64 + calls.entries.len() as u64;
        let batch = self.end_rows(view, core, cx, stored, &calls.entries, &end, batch)?;
        let state = state.visible_to(core);
        let diagnostics = attempt.diagnostics(cx, core, stored, declarations_dts);
        Ok(run_answer(
            stored.run,
            state,
            total,
            output,
            diagnostics,
            batch,
        ))
    }

    /// The stored program staged and run to its end, within the budget of one run where one is set; with the
    /// declarations of the surface it was handed.
    fn run_program(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        stored: &StoredRun,
        attempt: Attempt<'_>,
        prepared: Option<Screened>,
    ) -> Result<(Ran, Option<String>), Refusal> {
        let run = || match stage_guest(cx, core, stored, attempt, prepared)? {
            StagedGuest::Ready(guest, declarations_dts) => {
                let ran = self.run_guest(cx, view, core, stored, attempt, guest)?;
                Ok((ran, declarations_dts))
            }
            StagedGuest::Held(id) => {
                let state = RunState::EndedOnHeld { held: Some(id) };
                Ok((Ran::stopped(state, Settled::default()), None))
            }
        };
        match deadline_ms(cx) {
            Some(ms) => runner::with_run_deadline(ms, run),
            None => run(),
        }
    }

    /// The new call rows and the end row, each written from the run's record (which `batch` may put).
    #[allow(clippy::too_many_arguments)]
    fn end_rows(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        cx: &ActContext,
        stored: &StoredRun,
        calls: &[JournalEntry],
        end: &RunEnd,
        mut batch: Batch,
    ) -> Result<Batch, Refusal> {
        let wcx = write_context(cx, core);
        let source = std::slice::from_ref(&stored.key);
        for entry in calls {
            let key = call_key(stored.run, entry.number);
            let draft =
                Draft::in_form(key.clone(), kinds::CALL, cx.place, entry).map_err(unwritable)?;
            let rows = core.memory().put_table_row_in_batch(
                view,
                self.kind(&kinds::CALL),
                &wcx,
                draft,
                source,
                &batch,
            )?;
            // What holds: a second act that commits the same call row is refused whole, so the journal never holds
            // two answers for one number. What does NOT hold: the live nested call ran before this row (its write
            // commits in its own act), so two overlapping resumes can each make the call past the journal; only
            // the first journals it (G34, CMODE-NESTED-ANSWER).
            batch = batch.and(rows).expect(key, Expected::Absent);
        }
        let key = end_key(stored.run);
        let end_was = view
            .get(&key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let draft =
            Draft::in_form(key.clone(), kinds::RESULT, cx.place, end).map_err(unwritable)?;
        let mut rows = core.memory().put_table_row_in_batch(
            view,
            self.kind(&kinds::RESULT),
            &wcx,
            draft,
            source,
            &batch,
        )?;
        if let Some((hash, _)) = end.kept {
            rows = rows.use_blob(key.clone(), hash);
        }
        Ok(batch.and(rows).expect(key, end_was))
    }

    /// The guest started on the stored program and run to its end. Match each old import before deciding
    /// whether to re-read it. Only new calls extend the journal. A live call of a
    /// verb that reads its place from its input is made at the run's place, as the node's door makes it at the call's.
    /// The program's `help(...)` is no call: it is answered at once, on a replay too, and neither journalled nor counted.
    fn run_guest(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        stored: &StoredRun,
        attempt: Attempt<'_>,
        guest: ReadyGuest,
    ) -> Result<Ran, Refusal> {
        let journal = attempt.journal();
        let mut cursor = JournalCursor::new(journal).answering_failed_calls();
        let mut calls = Settled::resume(attempt, view, core, stored.run)?;
        if runner::run_expired() {
            return Ok(Ran::stopped(RunState::Expired, calls));
        }
        // A resume is a later act of the same run: it goes on by the clock and the seed the run began with.
        let values = RunValues {
            unix_ms: stored.guest_input.frozen_unix_ms,
            seed: stored.guest_input.seed,
        };
        let mut step = runner::with_run_values(values, || {
            runner_step(core, runner::START, guest.start.encode())
        });
        let mut held = None;
        loop {
            if runner::run_expired() {
                if let Ok((RunnerStep::Import { instance, .. }, _)) = step {
                    drop_guest(core, instance);
                }
                return Ok(Ran::stopped(RunState::Expired, calls));
            }
            let (waiting, said) = step?;
            let RunnerStep::Import {
                instance,
                ref import,
                ref args,
                ..
            } = waiting
            else {
                let mut ran = finish(waiting, said, held, calls)?;
                if guest.preamble_lines != 0 && matches!(ran.state, RunState::Failed { .. }) {
                    original_location(&mut ran.output, guest.preamble_lines, stored);
                }
                if let Some(first) = attempt.first_failure()
                    && ran.state == first.state
                    && ran.calls.entries.is_empty()
                {
                    ran.output.clone_from(&first.output);
                }
                return Ok(ran);
            };
            let answer = if *import == runner::HELP
                && let Some(help) = &guest.help
            {
                help.clone()
            } else {
                let number = cursor.consumed() + calls.entries.len() as u64;
                let new = cursor.is_complete();
                let writes = guest.writes.get(import).copied();
                let saved = if new {
                    None
                } else {
                    match cursor.replay_next(import.as_str()) {
                        Ok(saved) => {
                            calls.replayed(view, core, stored.run, number, saved, writes)?
                        }
                        Err(stop) => {
                            drop_guest(core, instance);
                            if matches!(stop, ReplayStop::GateRefused { .. })
                                && let Some(first) = attempt.first_failure()
                            {
                                return Ok(Ran {
                                    state: first.state.clone(),
                                    output: first.output.clone(),
                                    calls,
                                });
                            }
                            return Err(replay_error(stop));
                        }
                    }
                };
                if let Some(answer) = saved {
                    answer
                } else {
                    let place = guest.placed_by_input.contains(import).then_some(cx.place);
                    let frame =
                        frame_at(place, import, args, &stored.framed, core.called_by_a_body());
                    if runner::run_expired() {
                        drop_guest(core, instance);
                        return Ok(Ran::stopped(RunState::Expired, calls));
                    }
                    let (answer, act) = live_import(core, attempt, import, &frame);
                    held = act;
                    if new && !matches!(attempt, Attempt::View(_)) {
                        calls.record(
                            number,
                            cx.at.0,
                            import,
                            writes == Some(true),
                            &answer,
                            act.is_some(),
                        )?;
                    }
                    answer
                }
            };
            // Keep the call's actual outcome, even when it used the last of the budget.
            if runner::run_expired() {
                drop_guest(core, instance);
                return Ok(Ran::stopped(RunState::Expired, calls));
            }
            let resume = waiting
                .resume_with(answer)
                .expect("the step waits on an import");
            step = runner_step(core, runner::RESUME, resume.encode());
        }
    }

    /// `codemode.cancel`: a run that has not finished or been cancelled ends cancelled, by its starter.
    fn cancel(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RunNamed,
    ) -> Result<Answer, Refusal> {
        let stored = shown_run(cx, view, core, args.run)?;
        if stored.starter != cx.actor.id {
            return Err(Refusal::new(
                words::NOT_YOUR_RUN,
                "only the run's starter cancels it",
            ));
        }
        if end_of(cx, view, args.run)?.is_some_and(|end| end.state.terminal()) {
            return Err(run_ended());
        }
        let end = RunEnd {
            state: RunState::Cancelled,
            output: Vec::new(),
            kept: None,
        };
        let batch = self.end_rows(view, core, cx, &stored, &[], &end, Batch::new())?;
        let status = status_of(cx, view, &stored, Some(end))?;
        Ok(Answer {
            output: forms::encode(&status),
            batch,
            ..Answer::default()
        })
    }

    /// `codemode.status`: where a run the caller is shown is (CHOICE[CMODE-7]).
    fn status(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: RunNamed,
    ) -> Result<Answer, Refusal> {
        let stored = shown_run(cx, view, core, args.run)?;
        let mut status = status_of(cx, view, &stored, end_of(cx, view, args.run)?)?;
        status.state = status.state.visible_to(core);
        Ok(Answer {
            output: forms::encode(&status),
            ..Answer::default()
        })
    }

    /// `codemode.result.read`: a stretch of a finished run's output, through the reader's view.
    fn result_read(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ResultRead,
    ) -> Result<Answer, Refusal> {
        shown_run(cx, view, core, args.run)?;
        let end = end_of(cx, view, args.run)?
            .filter(|end| end.state == RunState::Finished)
            .ok_or_else(|| Refusal::new(words::NO_RESULT, "the run has not finished"))?;
        let total = end.kept.map_or(end.output.len() as u64, |(_, len)| len);
        let from = args.from.min(total);
        let len = args.len.min(total - from);
        let bytes = match end.kept {
            Some((hash, _)) if len > 0 => {
                core.read_blob(view, &end_key(args.run), &hash, ByteRange { from, len })?
            }
            Some(_) => Vec::new(),
            None => end.output[from as usize..(from + len) as usize].to_vec(),
        };
        Ok(Answer {
            output: forms::encode(&ResultSlice { total, bytes }),
            ..Answer::default()
        })
    }

    /// Never open a kept answer to show a journal entry.
    fn calls_read(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: CallsRead,
    ) -> Result<Answer, Refusal> {
        shown_run(cx, view, core, args.run)?;
        let mut entries = journal_of(cx, view, args.run)?;
        let total = entries.len() as u64;
        let from = args.from.min(total);
        let end = args.from.saturating_add(args.count).min(total);
        let entries = entries
            .drain(from as usize..end as usize)
            .map(|entry| JournalEntry {
                answer: entry.answer.shown(),
                ..entry
            })
            .collect();
        Ok(Answer {
            output: forms::encode(&CallsSlice { total, entries }),
            ..Answer::default()
        })
    }
}

/// While `codemode.outside_code.review` is on, a program not of the Owner's own hand waits on a review, at its
/// opening and at each resume. The Owner's yes runs it (G171).
fn review_waits(cx: &ActContext) -> bool {
    !matches!(
        cx.settings.get(&keys::OUTSIDE_CODE_REVIEW),
        Some(Value::Bool(false))
    )
}

/// The key as [`review_waits`] reads it, in force at `place` (inside the act's place). A read the core refuses
/// is read as on: a guard that cannot read its key keeps the run unrun.
fn review_waits_at(core: &dyn CoreCalls, place: &Place) -> bool {
    !matches!(
        core.setting_at(&keys::OUTSIDE_CODE_REVIEW, place),
        Ok(Value::Bool(false))
    )
}

/// Check before keeping even a parked program, and again on every start from storage.
enum Screened {
    // An empty Python allowlist must be resolved before the screen. Reuse its listing at START.
    Python(Option<InnerCall>),
    JavaScript(String),
}

fn prepare(
    core: &dyn CoreCalls,
    attempt: Attempt<'_>,
    language: ProgramLanguage,
    code: &str,
    imports: &[Name],
    input: &[u8],
) -> Result<Screened, Refusal> {
    match language {
        ProgramLanguage::Python => {
            let listed = imports.is_empty().then(|| attempt.list_verbs(core));
            match &listed {
                Some(InnerCall::Done(bytes)) => screen(code, &granted(&catalogue(bytes)))?,
                _ => screen(code, imports)?,
            }
            Ok(Screened::Python(listed))
        }
        ProgramLanguage::JavaScript | ProgramLanguage::TypeScript => {
            std::str::from_utf8(input).map_err(|_| unreadable("the JavaScript input"))?;
            let source = typed_prepare::prepare_js_source_cached(language, code)
                .map_err(|why| Refusal::new(words::SCRIPT_REFUSED, why.to_string()))?;
            Ok(Screened::JavaScript(source))
        }
    }
}

fn catalogue(bytes: &[u8]) -> Vec<caller_surface::CatalogVerb> {
    caller_surface::decode_list_verbs(bytes).unwrap_or_default()
}

fn granted(verbs: &[caller_surface::CatalogVerb]) -> Vec<Name> {
    verbs
        .iter()
        .filter(|v| v.granted && v.not_here.is_none())
        .map(|v| v.name.clone())
        .collect()
}

/// A guest ready to start with the caller's live catalogue.
struct ReadyGuest {
    start: RunnerStart,
    /// Generated bindings and the async wrapper before the prepared program.
    preamble_lines: u32,
    placed_by_input: BTreeSet<Name>,
    writes: BTreeMap<Name, bool>,
    /// Python has no built-in `help(...)`: `help` there is an ordinary import.
    help: Option<ImportAnswer>,
}

enum StagedGuest {
    Ready(ReadyGuest, Option<String>),
    Held(Id),
}

/// What a program's `help(...)` is worded from: the listing its surface is made of, and how much of each verb the seat
/// is shown. Where the Gate showed no listing, its refusal of it.
fn help_answer(cx: &ActContext, core: &dyn CoreCalls, listed: &ImportAnswer) -> ImportAnswer {
    let ImportAnswer::Answered { output: verbs } = listed else {
        return listed.clone();
    };
    let for_themself = cx.actor.person_id().is_some() && cx.for_whom == cx.actor;
    let facts = HelpFacts {
        verbs: verbs.clone(),
        direct: for_themself && !core.called_by_a_body(),
        detail: cx.settings.get(&keys::SETUP_DETAIL).cloned(),
    };
    ImportAnswer::Answered {
        output: facts.encode(),
    }
}

/// The guest source of a prepared program behind its caller surface, and the lines before the program. The program is
/// charged against its own limit alone: how many verbs its caller may use takes nothing from it.
fn runnable_js(prelude: &str, source: &str) -> Result<(String, u32), Refusal> {
    if source.len() > typed_prepare::MAX_PREPARED_BYTES {
        return Err(Refusal::new(
            words::SCRIPT_REFUSED,
            "the prepared program exceeds the 1 MiB source limit; shorten the program or fetch large data at run time and pass a store() handle",
        ));
    }
    // `var` makes the count visible in the fence's catch block. The last
    // preamble line opens the program's own scope, where it can shadow any binding.
    let mut runnable = format!("{HELP_JS}{prelude}\n");
    let preamble_lines = runnable.lines().count() as u32 + 1;
    runnable.push_str(&format!(
        "var __codeModePreamble = {preamble_lines}; await (async () => {{\n"
    ));
    runnable.push_str(source);
    runnable.push_str("\n})();\n");
    if runnable.len() > typed_prepare::MAX_RUNNABLE_BYTES {
        return Err(Refusal::new(
            words::SCRIPT_REFUSED,
            "the program with its generated caller surface exceeds the 4 MiB guest source limit",
        ));
    }
    Ok((runnable, preamble_lines))
}

fn stage_guest(
    cx: &ActContext,
    core: &dyn CoreCalls,
    stored: &StoredRun,
    attempt: Attempt<'_>,
    prepared: Option<Screened>,
) -> Result<StagedGuest, Refusal> {
    let input = &stored.guest_input.input;
    let mut screened = match prepared {
        Some(screened) => screened,
        None => {
            let _span = core.guest_span(GuestPhase::Prepare);
            prepare(
                core,
                attempt,
                stored.language,
                &stored.code,
                &stored.imports,
                input,
            )?
        }
    };
    // Even a whole-frame verb needs a read/write classification for replay. A framed Python
    // `help` is not a catalogue verb and needs neither that classification nor a place.
    let listing = match &mut screened {
        Screened::Python(listed @ Some(_)) => listed.take(),
        Screened::Python(..)
            if stored.imports.iter().all(|name| {
                *name == runner::HELP
                    && is_whole_frame(name, &stored.framed, core.called_by_a_body())
            }) =>
        {
            None
        }
        _ => Some(attempt.list_verbs(core)),
    };
    let listed = match listing.map(ImportAnswer::from_inner_call).transpose() {
        Ok(listed) => listed,
        Err(held) => return Ok(StagedGuest::Held(held.0)),
    };
    let _surface_span = core.guest_span(GuestPhase::Surface);
    let listing = match &listed {
        Some(ImportAnswer::Answered { output }) => Some(output.as_slice()),
        _ => None,
    };
    let mut imports = stored.imports.clone();
    let mut writes = BTreeMap::new();
    let journalled = !matches!(attempt, Attempt::View(_));
    if imports.is_empty() || journalled {
        let verbs = listing.map(catalogue).unwrap_or_default();
        if imports.is_empty() {
            imports = granted(&verbs);
        }
        if journalled {
            writes.extend(verbs.into_iter().map(|v| (v.name, v.writes)));
        }
    }
    let mut preamble_lines = 0;
    let (program, input, declarations_dts, placed_by_input, help) = match screened {
        Screened::Python(_) => (
            std::borrow::Cow::Borrowed(stored.code.as_bytes()),
            forms::encode(&stored.guest_input),
            None,
            listing
                .map(caller_surface::placed_by_input)
                .unwrap_or_default(),
            None,
        ),
        Screened::JavaScript(source) => {
            let only = attempt.only(&stored.imports);
            let want_dts = matches!(attempt, Attempt::Execute);
            let (prelude, declarations_dts, placed_by_input) = listing
                .map(|bytes| {
                    caller_surface::guest_surface_and_placed(
                        bytes,
                        stored.ids,
                        only,
                        &stored.imports,
                        want_dts,
                    )
                })
                .unwrap_or_default();
            let declarations_dts = declarations_dts.map(|verbs| HELP_DTS.to_owned() + &verbs);
            imports.push(runner::HELP);
            let help = listed.as_ref().map(|listed| help_answer(cx, core, listed));
            let (runnable, lines) = runnable_js(&prelude, &source)?;
            preamble_lines = lines;
            (
                std::borrow::Cow::Owned(runnable.into_bytes()),
                input.clone(),
                declarations_dts,
                placed_by_input,
                help,
            )
        }
    };
    let guest = ContentHash(core.stage_blob(&program)?.0);
    let start = RunnerStart::new(guest, input, stored.language.fence(), imports);
    let ready = ReadyGuest {
        start,
        preamble_lines,
        placed_by_input,
        writes,
        help,
    };
    Ok(StagedGuest::Ready(ready, declarations_dts))
}

const GUEST_SCRIPT: &str = "program.py";

/// Every Python program is screened, whoever wrote it and whatever the review key (old
/// `script_policy.rs`; the lead's rulings 1 and 2 of the third mend): a coding declaration, a first line naming
/// another interpreter, eval, exec, a dynamic flow, and a call the closed profile does not resolve are refused. The
/// calls it may resolve are the run's imports.
fn screen(code: &str, imports: &[Name]) -> Result<(), Refusal> {
    let allowed = imports
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect();
    match crate::python_screen::screen_program(GUEST_SCRIPT, code, &allowed) {
        Ok(()) => Ok(()),
        Err(why) => Err(Refusal::new(
            words::SCRIPT_REFUSED,
            format!("the program does not clear the screen: {why}"),
        )),
    }
}

/// Never infer a whole frame from guest bytes. Only a direct caller can
/// opt into one by naming the import in `Execute::framed`.
pub(crate) fn frame_of(
    import: &Name,
    args: &[u8],
    framed: &[Name],
    called_by_a_body: bool,
) -> Vec<u8> {
    if is_whole_frame(import, framed, called_by_a_body) {
        args.to_vec()
    } else {
        ActInput {
            args: args.to_vec(),
            ..ActInput::default()
        }
        .encode()
    }
}

/// Whether the bytes of an import's call are the whole frame ([`frame_of`]).
fn is_whole_frame(import: &Name, framed: &[Name], called_by_a_body: bool) -> bool {
    !called_by_a_body && framed.contains(import)
}

/// [`frame_of`], at a place. `place` is the run's for a verb declared `PlaceFrom::Input`, which the Gate judges at
/// the place its frame names, and `None` for every other, whose frame may name none. A whole frame of the program's
/// own stays as the program wrote it, its place included.
pub(crate) fn frame_at(
    place: Option<Place>,
    import: &Name,
    args: &[u8],
    framed: &[Name],
    called_by_a_body: bool,
) -> Vec<u8> {
    if place.is_none() || is_whole_frame(import, framed, called_by_a_body) {
        return frame_of(import, args, framed, called_by_a_body);
    }
    ActInput {
        place,
        args: args.to_vec(),
        ..ActInput::default()
    }
    .encode()
}

/// A program, by what its source makes of it.
struct Program {
    code: String,
    lane: Lane,
    /// Where it came from, as the record of a run of it says.
    origin: String,
    /// The record that holds it, when it was read from one.
    record: Option<ServedLink>,
}

/// The program a call names: the text of a record the body reads itself, or bytes handed in with the call, which are
/// outside code whatever label stands beside them.
fn program_of(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    source: &CodeSource,
    handed: &str,
) -> Result<Program, Refusal> {
    let origin = match source {
        CodeSource::Record { record } if handed.is_empty() => {
            return program_of_record(cx, view, core, *record);
        }
        CodeSource::Record { .. } => {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "a program named by its record carries no handed bytes",
            ));
        }
        CodeSource::Skill { skill } if handed.is_empty() => {
            return program_of_skill(cx, view, core, *skill);
        }
        CodeSource::Skill { .. } => {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "a program named by its skill carries no handed bytes",
            ));
        }
        CodeSource::Vault => String::new(),
        CodeSource::Outside { origin } => origin.clone(),
    };
    Ok(Program {
        code: handed.to_owned(),
        lane: Lane::Review,
        origin,
        record: None,
    })
}

/// Only an Owner's original statement can bypass review. A run may carry
/// bytes supplied by someone else, even when an Owner wrote its row.
fn program_of_record(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    record: Id,
) -> Result<Program, Refusal> {
    let key = record_key(RecordId(record));
    let row = core
        .memory()
        .read_row(view, &key)
        .filter(|row| row.place.is_inside(&cx.place))
        .ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                "no record by that id is shown here",
            )
        })?;
    let body = row
        .read::<RecordBody>()
        .ok_or_else(|| unreadable("the named record"))?;
    let owners = core.owners().unwrap_or_default();
    let owners_hand = body.writer.class == WriterClass::Human
        && owners.contains(&body.writer.id)
        && row.kind != kinds::RUN
        && !core.called_by_a_body();
    let tier = if owners_hand {
        GuestTier::VaultOwn
    } else {
        GuestTier::Foreign
    };
    // The row was read through this act's view, so `None` here is a record that names no source.
    let from_no_row = core
        .memory()
        .sources_of(view, &key)
        .is_none_or(|sources| sources.shown.is_empty() && sources.not_shown == 0);
    let trust = if body.source == Source::UserStated && from_no_row {
        SourceTrust::Trusted
    } else {
        SourceTrust::Untrusted
    };
    Ok(Program {
        code: body.text,
        lane: lane_for(tier, trust),
        origin: format!("record {}", hex::encode(&record.to_stored())),
        record: Some(ServedLink {
            row: key,
            version: row.version(),
            writer: body.writer.class,
            source: Some(body.source),
        }),
    })
}

/// The program file of a callable skill in use, read through `skills.get` as the caller so the
/// caller's own Grants and view judge the read at the moment it runs.
fn program_of_skill(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    skill: Id,
) -> Result<Program, Refusal> {
    let get_args = forms_skills::GetArgs { skill, text: true };
    let frame = ActInput {
        args: forms::encode(&get_args),
        ..ActInput::default()
    }
    .encode();
    let skills_get = Name::new("skills.get");
    let read = core.read_as_viewer(&skills_get, &frame)?;
    let got: forms_skills::Got =
        forms::read(&read.output).ok_or_else(|| unreadable("the answer of skills.get"))?;
    if got.seen.state != forms_skills::SkillState::InUse {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            format!(
                "skill {} is {:?}, not in use",
                got.seen.name, got.seen.state
            ),
        ));
    }
    if got.seen.role != forms_skills::Role::Callable {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            format!("skill {} is not a callable skill", got.seen.name),
        ));
    }
    let text = got.text.as_deref().ok_or_else(|| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "the skill carries no SKILL.md document",
        )
    })?;
    let reference = skill_call_reference(text).ok_or_else(|| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "the callable skill's SKILL.md names no call.reference file",
        )
    })?;
    let part = got
        .files
        .iter()
        .find(|part| part.path == reference)
        .ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the skill has no file at {reference}"),
            )
        })?;
    let code = String::from_utf8(part.bytes.clone()).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "the skill's program file is not UTF-8",
        )
    })?;
    let key = RowKey::by_id(TABLE_ENTITY, skill);
    let record = read
        .links
        .into_iter()
        .find(|link| link.row == key)
        .or_else(|| {
            core.memory()
                .read_row(view, &key)
                .filter(|row| row.place.is_inside(&cx.place))
                .map(|row| ServedLink {
                    row: key,
                    version: row.version(),
                    writer: WriterClass::Outside,
                    source: None,
                })
        });
    Ok(Program {
        code,
        lane: Lane::Review,
        origin: format!("skill {}", hex::encode(&skill.to_stored())),
        record,
    })
}

/// Extracts `call.reference` from a `SKILL.md` frontmatter (either nested YAML under `call:` or
/// an inline JSON map `call: {"reference": ...}`).
fn skill_call_reference(skill_md: &str) -> Option<String> {
    let mut lines = skill_md.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut in_call = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if in_call
                && let Some((k, v)) = trimmed.split_once(':')
                && k.trim() == "reference"
            {
                let raw = v.trim();
                if raw.starts_with('"') {
                    return serde_json::from_str::<String>(raw).ok();
                }
                if let Some(inner) = raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                    return Some(inner.replace("''", "'"));
                }
                return (!raw.is_empty()).then(|| raw.to_owned());
            }
            continue;
        }
        in_call = false;
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() == "call" {
            let value = value.trim();
            if value.is_empty() {
                in_call = true;
            } else if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(value) {
                return map
                    .get("reference")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
            }
        }
    }
    None
}

/// The source of the run's record follows the proved writer, in the classes Memory names: a human's own statement,
/// an agent's generated work, and a tool's output for every other writer.
pub(crate) fn source_of(writer: &Writer) -> Source {
    match writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::ToolOutput,
    }
}

/// A replay returns a verb's own refusal to the program. Core words stop
/// replay even when the verb and word have the same prefix.
pub(crate) fn journalled_refusal(import: &Name, word: &Name) -> CallAnswer {
    let word_text = word.as_str().to_owned();
    let core_word = CORE_PREFIXES.iter().any(|prefix| word.is_under(prefix));
    if !core_word && import.first_segment() == word.first_segment() {
        CallAnswer::VerbRefused { word: word_text }
    } else {
        CallAnswer::GateRefused { word: word_text }
    }
}

/// The time a whole run has, where one is set: with none the run ends by itself.
fn deadline_ms(cx: &ActContext) -> Option<u64> {
    let set = cx.settings.get(&keys::RUN_DEADLINE_MS)?.as_int()?;
    Some(set.max(0) as u64)
}

/// One step, with what the program said if it ended in a trap.
fn runner_step(
    core: &dyn CoreCalls,
    op: Name,
    bytes: Vec<u8>,
) -> Result<(RunnerStep, Option<TrapText>), Refusal> {
    let _span = core.guest_span(GuestPhase::Runner);
    let call = PortCall::new(runner::PORT, op);
    let (answer, said) = runner::with_trap_text(|| core.call_port(&call, &bytes, None));
    Ok((read_step(&answer.answered()?)?, said))
}

fn drop_guest(core: &dyn CoreCalls, instance: runner::RunnerInstance) {
    let _span = core.guest_span(GuestPhase::Runner);
    let call = PortCall::new(runner::PORT, runner::DROP);
    let _ = core.call_port(&call, &RunnerDrop { instance }.encode(), None);
}

// The fence reports a position in the program we handed it. Only build
// the source map on failure: even plain JS can be reflowed by preparation.
fn original_location(output: &mut Vec<u8>, preamble: u32, stored: &StoredRun) {
    let Some((message, at)) = std::str::from_utf8(output)
        .ok()
        .and_then(|s| s.strip_suffix(')')?.rsplit_once(" (at line "))
    else {
        return;
    };
    let Some((line, column)) = at
        .split_once(':')
        .and_then(|(l, c)| Some((l.parse::<u32>().ok()?, c.parse::<u32>().ok()?)))
    else {
        return;
    };
    output.truncate(message.len());
    if let Some(line) = line.checked_sub(preamble)
        && let Ok(program) =
            typed_prepare::prepare_program(stored.language, &stored.code, &BTreeSet::new())
        && let Some(pos) = program.map_generated_position(line, column)
    {
        output.extend_from_slice(format!(" (at line {}:{})", pos.line, pos.column).as_bytes());
    }
}

fn finish(
    step: RunnerStep,
    said: Option<TrapText>,
    held: Option<Id>,
    calls: Settled,
) -> Result<Ran, Refusal> {
    let state = match step {
        RunnerStep::Done { output } => {
            return Ok(Ran {
                state: RunState::Finished,
                output,
                calls,
            });
        }
        RunnerStep::Trapped { word } if word == runner::REPLAY_DIVERGED => {
            return Err(diverged("the Gate saw the re-run's guest ask otherwise"));
        }
        RunnerStep::Trapped { word } if word == runner::IMPORT_HELD => {
            RunState::EndedOnHeld { held }
        }
        RunnerStep::Trapped { word } => {
            let output = said.map(TrapText::into_bytes).unwrap_or_default();
            return Ok(Ran {
                state: RunState::Failed { word },
                output,
                calls,
            });
        }
        RunnerStep::OutOfBudget { setting: word } => RunState::Failed { word },
        RunnerStep::Import { .. } => unreachable!("an import is answered before finishing"),
    };
    Ok(Ran::stopped(state, calls))
}

fn replay_error(stop: ReplayStop) -> Refusal {
    match stop {
        ReplayStop::Diverged { number, .. } => {
            diverged(&format!("call {number} differs from the journal"))
        }
        _ => Refusal::new(
            words::PROGRAM_FAILED,
            format!("the journal stops the replay: {stop:?}"),
        ),
    }
}

// Only the most recent hold can escape the guest. Its id never goes into the
// runner protocol or the call row; approval is the Gate's business alone.
fn live_import(
    core: &dyn CoreCalls,
    attempt: Attempt<'_>,
    import: &Name,
    frame: &[u8],
) -> (ImportAnswer, Option<Id>) {
    match ImportAnswer::from_inner_call(attempt.call(core, import, frame)) {
        Ok(answer) => (answer, None),
        Err(act) => (ImportAnswer::held(), Some(act.0)),
    }
}

// Neither the answer nor a digest of it or the arguments is visible in the journal:
// a reader who cannot read the bytes could test a guess against a plain digest.
fn journal_marker(import: &Name, answer: &ImportAnswer) -> CallAnswer {
    match answer {
        ImportAnswer::Answered { .. } => CallAnswer::AnswerWithheld,
        ImportAnswer::DoneNotAtHand { word } => CallAnswer::NotAtHand {
            word: word.as_str().to_owned(),
        },
        ImportAnswer::Refused { word } => journalled_refusal(import, word),
    }
}

fn inline_bytes(cx: &ActContext) -> u64 {
    match cx.settings.get(&keys::RESULT_INLINE_BYTES) {
        Some(Value::Int(bytes)) if *bytes >= 0 => *bytes as u64,
        _ => crate::declaration::defaults::RESULT_INLINE_BYTES as u64,
    }
}

/// The run's record when the act is shown it inside the call's place; else `codemode.unknown_run` (#8194: a run
/// the caller may not see is missing, the same word as one that is not there).
fn shown_run(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    run: Id,
) -> Result<StoredRun, Refusal> {
    let key = record_key(RecordId(run));
    let row = core
        .memory()
        .read_row(view, &key)
        .filter(|row| row.place.is_inside(&cx.place) && row.kind == kinds::RUN)
        .ok_or_else(unknown_run)?;
    let body = row
        .read::<RecordBody>()
        .ok_or_else(|| unreadable("the run's record"))?;
    let get = |name: &str| body.fields.get(name).map_or("", String::as_str);
    let vault_own = get(field::SOURCE) == "vault";
    let names = |field: &str, what: &str| {
        get(field)
            .split(',')
            .filter(|s| !s.is_empty())
            .map(Name::parse)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| unreadable(what))
    };
    let imports = names(field::IMPORTS, "the run's imports")?;
    let framed = names(field::FRAMED, "the run's framed imports")?;
    let input = hex::decode_vec(get(field::INPUT)).ok_or_else(|| unreadable("the run's input"))?;
    let frozen_unix_ms = get(field::CLOCK)
        .parse()
        .map_err(|_| unreadable("the run's clock"))?;
    let seed = hex::decode::<32>(get(field::SEED)).ok_or_else(|| unreadable("the run's seed"))?;
    // Runs written before language selection were always Python.
    let language = match get(field::LANGUAGE) {
        "" => ProgramLanguage::Python,
        name => {
            typed_prepare::parse_language(name).map_err(|_| unreadable("the run's language"))?
        }
    };
    let ids =
        IdView::read(get(field::MODEL_IDS)).ok_or_else(|| unreadable("the run's view of ids"))?;
    Ok(StoredRun {
        run,
        key,
        place: row.place,
        starter: body.writer.id,
        code: body.text,
        language,
        ids,
        vault_own,
        imports,
        framed,
        guest_input: GuestInput {
            input,
            frozen_unix_ms,
            seed,
        },
    })
}

fn end_of(cx: &ActContext, view: &dyn View, run: Id) -> Result<Option<RunEnd>, Refusal> {
    match view
        .get(&end_key(run))
        .filter(|row| row.place.is_inside(&cx.place))
    {
        Some(row) => row.read_in_form::<RunEnd>().map(Some).map_err(unwritable),
        None => Ok(None),
    }
}

/// The run's journal: its call rows in order of number, checked as one fact.
fn journal_of(cx: &ActContext, view: &dyn View, run: Id) -> Result<Vec<JournalEntry>, Refusal> {
    let mut entries = Vec::new();
    for (_, row) in view.scan(&kinds::CALL, &call_prefix(run)) {
        if row.kind == kinds::CALL && row.place.is_inside(&cx.place) {
            entries.push(row.read_in_form::<JournalEntry>().map_err(unwritable)?);
        }
    }
    check_journal(&entries).map_err(|fault| {
        Refusal::new(
            words::PROGRAM_FAILED,
            format!("the run's journal is not one fact: {fault:?}"),
        )
    })?;
    Ok(entries)
}

fn status_of(
    cx: &ActContext,
    view: &dyn View,
    stored: &StoredRun,
    end: Option<RunEnd>,
) -> Result<RunStatus, Refusal> {
    let calls = view
        .scan(&kinds::CALL, &call_prefix(stored.run))
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CALL && row.place.is_inside(&cx.place))
        .count() as u64;
    Ok(RunStatus {
        run: stored.run,
        state: end.map_or(RunState::Running, |end| end.state),
        calls,
        outside: !stored.vault_own,
    })
}

fn run_answer(
    run: Id,
    state: RunState,
    calls: u64,
    output: Vec<u8>,
    type_diagnostics: TypeDiagnostics,
    batch: Batch,
) -> Answer {
    let answer = RunAnswer {
        run,
        state,
        calls,
        output,
        type_diagnostics,
    };
    Answer {
        output: forms::encode(&answer),
        batch,
        ..Answer::default()
    }
}

/// A program's seed: from the act that runs it, so a re-run of that act sees the same (CMODE-I4), and, where one call
/// may run several, from the program's place in that call (`nth`), so that no two of them draw the same bytes.
fn seed_of(act: Id, nth: Option<u64>) -> [u8; 32] {
    let act = act.to_stored();
    let seed = match nth.map(u64::to_be_bytes) {
        None => Id::of(purposes::RUN_SEED, &[&act]),
        Some(nth) => Id::of(purposes::RUN_SEED, &[&act, &nth]),
    };
    *seed.as_bytes()
}

fn read_step(bytes: &[u8]) -> Result<RunnerStep, Refusal> {
    RunnerStep::read(bytes).ok_or_else(|| {
        Refusal::new(
            words::PROGRAM_FAILED,
            "the runner's answer does not read as a step",
        )
    })
}

fn name_of(word: &str) -> Name {
    Name::parse(word).unwrap_or(words::PROGRAM_FAILED)
}

/// The writer is the Gate's, from the proved caller.
fn write_context(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext {
        writer: core.memory().writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Outside,
        }),
        at: cx.at,
    }
}

fn diverged(detail: &str) -> Refusal {
    Refusal::new(words::DIVERGED, format!("the replay diverged: {detail}"))
}

fn unknown_run() -> Refusal {
    Refusal::new(words::UNKNOWN_RUN, "no run by that id is shown here")
}

fn run_ended() -> Refusal {
    Refusal::new(words::RUN_ENDED, "the run has ended")
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read"))
}

fn unwritable(error: impl std::fmt::Debug) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("a row of the run does not read or write in its form: {error:?}"),
    )
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the {PACK} pack has no verb, job or hook {name}"),
    )
}

impl Default for CodeModeBody {
    fn default() -> CodeModeBody {
        CodeModeBody::new()
    }
}

impl CompiledBody for CodeModeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name == &verbs::STATUS || name == &verbs::EXECUTE || name == &verbs::RESUME {
            return Ok(PowerRequirement::optional_act_power());
        }
        Ok(PowerRequirement::ordinary())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::EXECUTE {
            self.execute(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::RESUME {
            self.resume(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::CANCEL {
            self.cancel(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::STATUS {
            self.status(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::RESULT_READ {
            self.result_read(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::CALLS_READ {
            self.calls_read(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::VIEW {
            self.view(cx, view, core, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The pack declares no hook.
    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Axis, Moment, ScopeValue};
    use core_pack_api::rows::store::BlobHash;
    use core_pack_api::{PlaceFrom, PortAnswer, SettingsInForce};
    use proptest::prelude::*;
    use std::cell::RefCell;

    fn id(n: u64) -> Id {
        Id::of(Purpose::new("codemode.frame_at"), &[&n.to_le_bytes()])
    }

    fn axis() -> impl Strategy<Value = Axis> {
        prop::option::of(any::<u64>()).prop_map(|n| n.map_or(Axis::Whole, |n| Axis::One(id(n))))
    }

    proptest! {
        /// LAW: what the Gate is handed for a program's call, in exact bytes. A whole frame of the program's own is
        /// handed on as it is. Every other call is a frame whose args are the program's bytes; it names the run's
        /// place when the verb reads its place from its input, and no place when it does not.
        #[test]
        fn a_call_names_the_runs_place_exactly_when_its_verb_reads_it_from_its_input(
            (world, relationship, project) in (any::<u64>(), axis(), axis()),
            bytes in prop::collection::vec(any::<u8>(), 0..64),
            (by_input, framed, by_a_body) in any::<(bool, bool, bool)>(),
        ) {
            let run = Place { world: id(world), facet: Axis::Whole, relationship, project };
            let verb = Name::new("talk.turn.post");
            let mut whole = vec![Name::new("notes.create")];
            whole.extend(framed.then(|| verb.clone()));
            let handed = frame_at(by_input.then_some(run), &verb, &bytes, &whole, by_a_body);
            let expected = if framed && !by_a_body {
                bytes
            } else {
                let place = by_input.then_some(run);
                ActInput { place, args: bytes, ..ActInput::default() }.encode()
            };
            prop_assert_eq!(handed, expected);
        }
    }

    /// A core that answers the caller's catalogue and keeps the guest source it is handed.
    struct Staging {
        listing: Vec<u8>,
        staged: RefCell<Vec<u8>>,
    }

    impl CoreCalls for Staging {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            unreachable!("a program's calls are its caller's: {verb}")
        }
        fn call_as_caller(&self, verb: &Name, _: &[u8]) -> InnerCall {
            assert_eq!(verb.as_str(), "pack.list_verbs");
            InnerCall::Done(self.listing.clone())
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(
            &self,
            call: &PortCall,
            _: &[u8],
            _: Option<&core_pack_api::BoundEnvelope>,
        ) -> PortAnswer {
            unreachable!("staging calls no port: {}", call.port)
        }
        fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
            *self.staged.borrow_mut() = bytes.to_vec();
            Ok(BlobHash::of(bytes))
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!("staging reads no bytes")
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("staging reads no memory")
        }
    }

    /// `pack.list_verbs` of `count` granted verbs, each below namespaces of its own.
    fn listing(count: usize) -> Vec<u8> {
        let verbs: Vec<_> = (0..count)
            .map(|n| {
                let name = format!(
                    "pack{:02}.verb{n:04}.history.attachments.by_reader.in_place.with_notes.read_page",
                    n % 40
                );
                let name = Name::parse(&name).unwrap();
                let form = Name::new("pack.form");
                (
                    (name.clone(), Name::new("pack"), form.clone(), form),
                    (false, name, Vec::<Name>::new(), false, true),
                    (None::<()>, None::<()>, None::<Name>, false),
                    PlaceFrom::Call,
                )
            })
            .collect();
        forms::encode(&verbs)
    }

    /// What `code` is staged as for a caller of `verbs` verbs.
    fn staged(verbs: usize, code: &str) -> Result<Vec<u8>, Refusal> {
        let core = Staging {
            listing: listing(verbs),
            staged: RefCell::default(),
        };
        let actor = Holder::person(id(1));
        let place = Place::whole_world(id(2));
        let cx = ActContext {
            actor,
            for_whom: actor,
            place,
            settings: SettingsInForce::new(),
            at: Moment(1),
            act: id(3),
            scope: ScopeValue::nothing(actor.id, Moment(1)),
        };
        let run = id(4);
        let stored = StoredRun {
            run,
            key: record_key(RecordId(run)),
            place,
            starter: actor.id,
            code: code.to_owned(),
            language: ProgramLanguage::JavaScript,
            ids: IdView::Whole,
            vault_own: false,
            imports: Vec::new(),
            framed: Vec::new(),
            guest_input: GuestInput {
                input: Vec::new(),
                frozen_unix_ms: 0,
                seed: [0; 32],
            },
        };
        match stage_guest(&cx, &core, &stored, Attempt::Execute, None)? {
            StagedGuest::Ready(..) => Ok(core.staged.into_inner()),
            StagedGuest::Held(_) => unreachable!("the catalogue is not held"),
        }
    }

    /// A program of `len` bytes or some more, written as the preparation writes it.
    fn program(len: usize) -> String {
        let mut code = String::with_capacity(len + 128);
        while code.len() < len {
            let n = code.len();
            code.push_str(&format!("const row{n} = \"{}\";\n", "text ".repeat(20)));
        }
        code + "finish(\"ok\");\n"
    }

    #[test]
    fn a_large_catalogue_takes_nothing_from_the_programs_allowance() {
        const VERBS: usize = 880;
        let surface = staged(VERBS, "").unwrap().len();
        assert!((450 << 10..600 << 10).contains(&surface), "{surface}");
        for len in [600 << 10, 750 << 10] {
            let code = program(len);
            assert!(code.len() <= typed_prepare::MAX_PREPARED_BYTES);
            let guest = staged(VERBS, &code).unwrap();
            assert!(guest.len() > typed_prepare::MAX_PREPARED_BYTES);
            let guest = String::from_utf8(guest).unwrap();
            assert!(guest.contains(&code), "the whole program is staged");
            assert!(guest.contains("pack39.verb0879.history.attachments"));
        }
    }

    #[test]
    fn a_program_past_its_own_limit_is_refused_however_few_verbs_there_are() {
        let limit = typed_prepare::MAX_PREPARED_BYTES;
        for verbs in [0, 880] {
            let why = staged(verbs, &" ".repeat(limit + 1)).expect_err("refused");
            assert_eq!(why.word, words::SCRIPT_REFUSED);
            assert!(why.why.contains("1 MiB"), "{}", why.why);
        }
        let prelude = "x".repeat(typed_prepare::MAX_SURFACE_OVERHEAD_BYTES - 1024);
        assert!(runnable_js(&prelude, &" ".repeat(limit)).is_ok());
        let why = runnable_js("", &" ".repeat(limit + 1)).expect_err("refused");
        assert_eq!(why.word, words::SCRIPT_REFUSED);
        assert!(why.why.contains("1 MiB"), "{}", why.why);
    }

    #[test]
    fn a_guest_past_the_combined_limit_is_refused_however_short_its_program_is() {
        let why = staged(8_000, "finish(\"ok\");").expect_err("refused");
        assert_eq!(why.word, words::SCRIPT_REFUSED);
        assert!(why.why.contains("4 MiB"), "{}", why.why);

        let limit = typed_prepare::MAX_RUNNABLE_BYTES;
        let around = runnable_js("", "").unwrap().0.len();
        let whole = runnable_js(&"x".repeat(limit - around), "").unwrap().0;
        assert_eq!(whole.len(), limit);
        assert!(runnable_js(&"x".repeat(limit - around + 1), "").is_err());
    }
}

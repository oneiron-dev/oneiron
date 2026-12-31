//! The body of the experiment loop: one entry per verb. It reads through the view the Gate narrowed and answers
//! with a batch; it judges no permission and starts nothing.

mod advance;
mod archive;
mod campaign;
mod cases;
mod preview_merge;
pub(crate) mod rows;
pub(crate) mod scoring;

use crate::{PACK, declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    PortAnswer, PortCall, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct ExperimentBody(Declaration);

impl ExperimentBody {
    pub fn new() -> ExperimentBody {
        ExperimentBody(declaration())
    }
}

impl Default for ExperimentBody {
    fn default() -> ExperimentBody {
        ExperimentBody::new()
    }
}

/// What every entry is handed.
pub(crate) struct Call<'a> {
    pub decl: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

/// A step that leans on a filler or on a nested act: its value, or the answer that waits on a held act.
pub(crate) enum Step<T> {
    Got(T),
    Wait(Answer),
}

impl Call<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.decl
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }
    /// True for an act the core started for this pack under its own Grant (the job's firing and the acts inside it).
    pub fn is_own(&self) -> bool {
        self.cx.is_own_act_of(&PACK)
    }
    /// A person's call is cut to the call's place; the pack's own job walks every campaign its Grant reaches.
    fn reaches(&self, row: &Row) -> bool {
        self.is_own() || row.place.is_inside(&self.cx.place)
    }
    /// A row of this pack's own tables: one out of reach reads as one that is not there.
    pub fn own_row(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key).filter(|row| self.reaches(row))
    }
    /// The rows of one of this pack's own tables under a key prefix, within reach, in key order.
    pub fn own_rows(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.view
            .scan(table, prefix)
            .into_iter()
            .filter(|(_, row)| self.reaches(row))
            .collect()
    }
    /// A whole number of one of the pack's keys: the value in force, else the declared default.
    pub fn int(&self, key: &Name) -> u64 {
        let default = || {
            self.decl
                .keys
                .iter()
                .find(|declared| &declared.name == key)
                .map(|declared| &declared.default)
        };
        match self.cx.settings.get(key).or_else(default) {
            Some(Value::Int(n)) => u64::try_from(*n).unwrap_or(0),
            _ => 0,
        }
    }
    /// A cap of one of the pack's keys: the number somebody set, and no cap while nobody set one.
    pub fn cap(&self, key: &Name) -> u64 {
        let set = self.cx.settings.get(key).and_then(Value::as_int);
        set.map_or(u64::MAX, |n| u64::try_from(n).unwrap_or(0))
    }
    /// Who writes, as Memory's moves ask it: the act's proved writer, as the core tells it. Where it tells none, the
    /// proved actor's id with the class that claims no person.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Agent,
        });
        WriteContext {
            writer,
            at: self.cx.at,
        }
    }
    /// One call of a filler's entry. The pack's own act names the place of the row it works on. An entry that may be
    /// held (a write of the filler's: make, run) is BOUND to the row of the pack's own that its request is made
    /// from, at the version this act reads: when that row changed or went while the fill was held, the yes sends
    /// nothing. The caller of the verb names the same row in `ActInput::binds`.
    pub fn fill<Q: Serialize, T: DeserializeOwned>(
        &self,
        port: Name,
        operation: Name,
        filler: &Name,
        place: Place,
        request: &Q,
        made_from: Option<&RowKey>,
    ) -> Result<Step<T>, Refusal> {
        let to = PortCall::new(port, operation.clone()).filled_by(filler.clone());
        let to = if self.is_own() { to.at(place) } else { to };
        let unreadable = || {
            Refusal::new(
                words::FILLER_ANSWER_UNREADABLE,
                format!(
                    "the answer of {filler} to {operation} does not read as the operation's answer form"
                ),
            )
        };
        let bound = made_from.and_then(|key| {
            self.own_row(key).map(|row| {
                core_pack_api::BoundEnvelope::of_row(key.clone(), row.version(), self.cx.actor.id)
            })
        });
        match self.core.call_port(&to, &encode(request), bound.as_ref()) {
            PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes)
                .map(Step::Got)
                .map_err(|_| unreadable()),
            PortAnswer::Held(held) => Ok(Step::Wait(Answer::waiting_on(held))),
            other => Err(other.answered().err().unwrap_or_else(unreadable)),
        }
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn args<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    })
}

/// A stored row of the pack's, read in its form by name.
pub(crate) fn stored<T: Serialize + DeserializeOwned>(row: &Row, what: &str) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| unreadable(what))
}

/// A row of the pack's in the stored form by name.
pub(crate) fn draft<T: Serialize>(
    key: RowKey,
    kind: Name,
    place: Place,
    row: &T,
) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, place, row).map_err(|_| unreadable("a row of the pack's own"))
}

/// The arguments of one verb, read in its declared input form.
enum Args {
    Open(crate::forms::OpenArgs),
    Campaign(crate::forms::CampaignRef),
    BudgetSet(crate::forms::BudgetSetArgs),
    ArchiveConfigure(crate::forms::ArchiveConfigureArgs),
    ArchiveRecord(crate::forms::ArchiveRecordArgs),
    PreviewPut(crate::forms::PreviewPutArgs),
    MergePropose(crate::forms::MergeProposeArgs),
    MergeDecide(crate::forms::MergeDecideArgs),
    MergeRead(crate::forms::MergeProposalRef),
    Fork(crate::forms::ForkArgs),
    Weave(crate::forms::WeaveArgs),
    Candidate(crate::forms::CandidateRef),
    Mark(crate::forms::CandidateMark),
    Author(crate::forms::AuthorArgs),
    Cohort(crate::forms::CohortRef),
    Score(crate::forms::ScoreArgs),
    Verdict(crate::forms::VerdictRef),
    VerdictAsk(crate::forms::VerdictAsk),
    Output(RowKey),
    RunKeep(rows::RunKeepArgs),
    Pick(crate::forms::PickArgs),
}

/// The ONE reader of every verb's input form: the Gate's question before it holds an act
/// ([`CompiledBody::reads_input`]) and the body's own entry both go through it, so no frame the body cannot read
/// is ever held. Pure: bytes in, a value out.
fn decode(name: &Name, bytes: &[u8]) -> Result<Args, Refusal> {
    use verbs::*;
    Ok(if name == &OPEN {
        Args::Open(args(bytes, "the campaign to open")?)
    } else if name == &CLOSE || name == &SELECT || name == &BUDGET_GET || name == &ARCHIVE_READ {
        Args::Campaign(args(bytes, "the campaign")?)
    } else if name == &BUDGET_SET {
        Args::BudgetSet(args(bytes, "the campaign's budget")?)
    } else if name == &ARCHIVE_CONFIGURE {
        Args::ArchiveConfigure(args(bytes, "the campaign's archive descriptor")?)
    } else if name == &ARCHIVE_RECORD {
        Args::ArchiveRecord(args(bytes, "the output's placement and score")?)
    } else if name == &PREVIEW_PUT {
        Args::PreviewPut(args(bytes, "the preview pair")?)
    } else if name == &MERGE_PROPOSE {
        Args::MergePropose(args(bytes, "the merge proposal")?)
    } else if name == &MERGE_DECIDE {
        Args::MergeDecide(args(bytes, "the merge decision")?)
    } else if name == &MERGE_READ {
        Args::MergeRead(args(bytes, "the proposal")?)
    } else if name == &FORK {
        Args::Fork(args(bytes, "the fork")?)
    } else if name == &WEAVE {
        Args::Weave(args(bytes, "the weave")?)
    } else if name == &READY || name == &PREVIEW_READ {
        Args::Candidate(args(bytes, "the candidate")?)
    } else if name == &PRUNE || name == &MARK_INVALID {
        Args::Mark(args(bytes, "the candidate to mark")?)
    } else if name == &CASES_AUTHOR {
        Args::Author(args(bytes, "the cases to cut")?)
    } else if name == &CASES_SEAL
        || name == &CASES_RETIRE
        || name == &CASES_GET
        || name == &CASES_AUDIT
    {
        Args::Cohort(args(bytes, "the cohort")?)
    } else if name == &MEASURE || name == &EXPOSE || name == &CONFIRM {
        Args::Score(args(bytes, "the candidate and the cohort")?)
    } else if name == &VERDICT_VOID || name == &TRADEOFF {
        Args::Verdict(args(bytes, "the verdict")?)
    } else if name == &VERDICT_GET {
        Args::VerdictAsk(args(bytes, "the verdicts asked for")?)
    } else if name == &OUTPUT_DIGEST {
        Args::Output(args(bytes, "the output's row")?)
    } else if name == &RUN_KEEP {
        Args::RunKeep(args(bytes, "the run to keep")?)
    } else if name == &PICK_RECORD {
        Args::Pick(args(bytes, "the pick")?)
    } else {
        return Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            format!("the experiment loop has no body for {name}"),
        ));
    })
}

impl CompiledBody for ExperimentBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        if name != &verbs::CASES_AUDIT {
            return Ok(core_pack_api::PowerRequirement::ordinary());
        }
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("unknown verb {name}")))?;
        let frame = read_input(verb, &cx.place, input)?;
        let args: crate::forms::CohortRef = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "unreadable audit arguments"))?;
        cases::select_audit_power(cx, view, pick, args)
    }

    /// A frame is held only when its arguments read as the verb's input form. The job's firing and the entry that
    /// hears carry the core's own frames; `experiment.advance` called by hand takes no argument.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        if verb == &verbs::HEARD {
            return core_pack_api::HeardChanges::read(input).is_ok();
        }
        if verb == &verbs::ADVANCE {
            return true;
        }
        postcard::from_bytes::<core_pack_api::ActInput>(input)
            .is_ok_and(|frame| decode(verb, &frame.args).is_ok())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_ENTRY,
                    format!("the experiment loop has no verb {name}"),
                )
            })?;
        let call = Call {
            decl: &self.0,
            cx,
            view,
            core,
        };
        // The job's firing carries the core's own frame, with no arguments of the pack's; a person's call by hand
        // takes none either (the declared form is empty) and is refused with any.
        if name == &verbs::ADVANCE {
            if !call.is_own()
                && postcard::from_bytes::<core_pack_api::ActInput>(input)
                    .is_ok_and(|frame| !frame.args.is_empty())
            {
                return Err(unreadable(
                    "the input of experiment.advance, which takes no argument,",
                ));
            }
            return advance::advance(&call);
        }
        if name == &verbs::HEARD {
            return advance::heard(&call, input);
        }
        let bytes = read_input(verb, &cx.place, input)?.args;
        let is = |verb: &Name| name == verb;
        match decode(name, &bytes)? {
            Args::Open(open) => campaign::open(&call, open),
            Args::Campaign(of) if is(&verbs::CLOSE) => campaign::close(&call, of),
            Args::Campaign(of) if is(&verbs::BUDGET_GET) => campaign::budget_get(&call, of),
            Args::Campaign(of) if is(&verbs::ARCHIVE_READ) => archive::read(&call, of),
            Args::BudgetSet(lease) => campaign::budget_set(&call, lease),
            Args::ArchiveConfigure(spec) => archive::configure(&call, spec),
            Args::ArchiveRecord(entry) => archive::record(&call, entry),
            Args::PreviewPut(pair) => preview_merge::put(&call, pair),
            Args::Candidate(of) if is(&verbs::PREVIEW_READ) => {
                done(&preview_merge::preview(&call, of)?, Batch::new())
            }
            Args::MergePropose(terms) => preview_merge::propose(&call, terms),
            Args::MergeDecide(choice) => preview_merge::decide(&call, choice),
            Args::MergeRead(of) => done(&preview_merge::read(&call, of)?, Batch::new()),
            Args::Campaign(of) => done(&campaign::select(&call, of)?, Batch::new()),
            Args::Fork(fork) => {
                campaign::make(&call, fork.campaign, vec![fork.parent], fork.change)
            }
            Args::Weave(weave) => {
                campaign::make(&call, weave.campaign, weave.parents.to_vec(), weave.change)
            }
            Args::Candidate(of) => campaign::ready(&call, of),
            Args::Mark(mark) => campaign::mark(
                &call,
                mark,
                if is(&verbs::PRUNE) {
                    crate::forms::CandidateStateWord::Pruned
                } else {
                    crate::forms::CandidateStateWord::Invalid
                },
            ),
            Args::Author(cut) => cases::author(&call, cut),
            Args::Cohort(of) if is(&verbs::CASES_SEAL) => cases::seal(&call, of),
            Args::Cohort(of) if is(&verbs::CASES_RETIRE) => cases::retire(&call, of),
            Args::Cohort(of) if is(&verbs::CASES_GET) => {
                done(&cases::get(&call, of)?, Batch::new())
            }
            Args::Cohort(of) => done(&cases::audit(&call, of)?, Batch::new()),
            Args::Score(score) if is(&verbs::MEASURE) => scoring::measure(&call, score),
            Args::Score(score) if is(&verbs::EXPOSE) => scoring::expose(&call, score),
            Args::Score(score) => scoring::confirm(&call, score),
            Args::Verdict(of) if is(&verbs::VERDICT_VOID) => scoring::void(&call, of),
            Args::Verdict(of) => scoring::tradeoff(&call, of),
            Args::VerdictAsk(ask) => done(&scoring::verdicts(&call, ask)?, Batch::new()),
            Args::Output(output) => scoring::output_digest(&call, output),
            Args::RunKeep(run) => scoring::run_keep(&call, run),
            Args::Pick(pick) => scoring::pick(&call, pick),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

//! The body of the experiment loop: one entry per verb. It reads through the view the Gate narrowed and answers
//! with a batch; it judges no permission and starts nothing.

mod advance;
mod campaign;
mod cases;
pub(crate) mod rows;
pub(crate) mod scoring;

use crate::{PACK, declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, read_input};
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
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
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
        self.view.scan(table, prefix).into_iter().filter(|(_, row)| self.reaches(row)).collect()
    }
    /// A whole number of one of the pack's keys: the value in force, else the declared default.
    pub fn int(&self, key: &Name) -> u64 {
        let default = || self.decl.keys.iter().find(|declared| &declared.name == key).map(|declared| &declared.default);
        match self.cx.settings.get(key).or_else(default) {
            Some(Value::Int(n)) => u64::try_from(*n).unwrap_or(0),
            _ => 0,
        }
    }
    /// Who writes, as Memory's moves ask it: the act's proved writer, as the core tells it. Where it tells none, the
    /// proved actor's id with the class that claims no person.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Agent });
        WriteContext { writer, at: self.cx.at }
    }
    /// One call of a filler's entry. The pack's own act names the place of the row it works on. An entry that may be
    /// held (a write of the filler's: make, run) is BOUND to the row of the pack's own that its request is made
    /// from, at the version this act reads: when that row changed or went while the fill was held, the yes sends
    /// nothing. The caller of the verb names the same row in `ActInput::binds`.
    pub fn fill<Q: Serialize, T: DeserializeOwned>(&self, port: Name, operation: Name, filler: &Name, place: Place, request: &Q, made_from: Option<&RowKey>) -> Result<Step<T>, Refusal> {
        let to = PortCall::new(port, operation.clone()).filled_by(filler.clone());
        let to = if self.is_own() { to.at(place) } else { to };
        let unreadable = || Refusal::new(words::FILLER_ANSWER_UNREADABLE, format!("the answer of {filler} to {operation} does not read as the operation's answer form"));
        let bound = made_from.and_then(|key| self.own_row(key).map(|row| core_pack_api::BoundEnvelope::of_row(key.clone(), row.version(), self.cx.actor.id)));
        match self.core.call_port(&to, &encode(request), bound.as_ref()) {
            PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes).map(Step::Got).map_err(|_| unreadable()),
            PortAnswer::Held(held) => Ok(Step::Wait(Answer::waiting_on(held))),
            other => Err(other.answered().err().unwrap_or_else(unreadable)),
        }
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read as its form"))
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn args<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

/// A stored row of the pack's, read in its form by name.
pub(crate) fn stored<T: Serialize + DeserializeOwned>(row: &Row, what: &str) -> Result<T, Refusal> {
    row.read_in_form().map_err(|_| unreadable(what))
}

/// A row of the pack's in the stored form by name.
pub(crate) fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, row: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, place, row).map_err(|_| unreadable("a row of the pack's own"))
}

impl CompiledBody for ExperimentBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the experiment loop has no verb {name}")))?;
        let call = Call { decl: &self.0, cx, view, core };
        // The job's firing carries the core's own frame, with no arguments of the pack's.
        if name == &verbs::ADVANCE {
            return advance::advance(&call);
        }
        if name == &verbs::HEARD {
            return advance::heard(&call, input);
        }
        let bytes = read_input(verb, &cx.place, input)?.args;
        if name == &verbs::OPEN {
            campaign::open(&call, args(&bytes, "the campaign to open")?)
        } else if name == &verbs::CLOSE {
            campaign::close(&call, args(&bytes, "the campaign to close")?)
        } else if name == &verbs::FORK {
            let fork: crate::forms::ForkArgs = args(&bytes, "the fork")?;
            campaign::make(&call, fork.campaign, vec![fork.parent], fork.change)
        } else if name == &verbs::WEAVE {
            let weave: crate::forms::WeaveArgs = args(&bytes, "the weave")?;
            campaign::make(&call, weave.campaign, weave.parents.to_vec(), weave.change)
        } else if name == &verbs::READY {
            campaign::ready(&call, args(&bytes, "the candidate")?)
        } else if name == &verbs::PRUNE {
            campaign::mark(&call, args(&bytes, "the candidate to prune")?, crate::forms::CandidateStateWord::Pruned)
        } else if name == &verbs::MARK_INVALID {
            campaign::mark(&call, args(&bytes, "the candidate to mark")?, crate::forms::CandidateStateWord::Invalid)
        } else if name == &verbs::SELECT {
            done(&campaign::select(&call, args(&bytes, "the campaign")?)?, Batch::new())
        } else if name == &verbs::CASES_AUTHOR {
            cases::author(&call, args(&bytes, "the cases to cut")?)
        } else if name == &verbs::CASES_SEAL {
            cases::seal(&call, args(&bytes, "the cohort to seal")?)
        } else if name == &verbs::CASES_RETIRE {
            cases::retire(&call, args(&bytes, "the cohort to retire")?)
        } else if name == &verbs::CASES_GET {
            done(&cases::get(&call, args(&bytes, "the cohort")?)?, Batch::new())
        } else if name == &verbs::CASES_AUDIT {
            done(&cases::audit(&call, args(&bytes, "the cohort")?)?, Batch::new())
        } else if name == &verbs::MEASURE {
            scoring::measure(&call, args(&bytes, "the measure")?)
        } else if name == &verbs::EXPOSE {
            scoring::expose(&call, args(&bytes, "the exposure")?)
        } else if name == &verbs::CONFIRM {
            scoring::confirm(&call, args(&bytes, "the confirm")?)
        } else if name == &verbs::VERDICT_VOID {
            scoring::void(&call, args(&bytes, "the verdict to void")?)
        } else if name == &verbs::VERDICT_GET {
            done(&scoring::verdicts(&call, args(&bytes, "the verdicts asked for")?)?, Batch::new())
        } else if name == &verbs::OUTPUT_DIGEST {
            scoring::output_digest(&call, args(&bytes, "the output's row")?)
        } else if name == &verbs::TRADEOFF {
            scoring::tradeoff(&call, args(&bytes, "the verdict of the trade-off")?)
        } else if name == &verbs::PICK_RECORD {
            scoring::pick(&call, args(&bytes, "the pick")?)
        } else {
            Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the experiment loop has no body for {name}")))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

//! The body of the merge queue: one entry per verb. It answers with a batch and writes nothing itself; the power
//! was judged before it ran. Every row is read and written at the place the Gate judged for the act (`cx.place`).

mod intake;
pub(crate) mod leaned;
pub(crate) mod order;
pub(crate) mod rows;
pub(crate) mod step;
mod verdicts;

use crate::{declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct QueueBody {
    pub(crate) declaration: Declaration,
}

impl QueueBody {
    pub fn new() -> QueueBody {
        QueueBody { declaration: declaration() }
    }
}

impl Default for QueueBody {
    fn default() -> QueueBody {
        QueueBody::new()
    }
}

/// What every entry is handed.
pub(crate) struct Act<'a> {
    pub body: &'a QueueBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Act<'_> {
    pub fn int(&self, key: &Name, default: i64) -> i64 {
        self.cx.settings.get(key).and_then(Value::as_int).unwrap_or(default)
    }

    pub fn text(&self, key: &Name) -> Option<&str> {
        self.cx.settings.get(key).and_then(Value::as_text)
    }

    /// A list of texts; an item that is no text is left out.
    pub fn texts(&self, key: &Name) -> Vec<String> {
        self.cx.settings.get(key).and_then(Value::as_list).map(|items| items.iter().filter_map(Value::as_text).map(str::to_owned).collect()).unwrap_or_default()
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read as its form"))
}

/// The strict reader of a form: every byte is the form's.
pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, rest)) if rest.is_empty() => Ok(value),
        _ => Err(unreadable(what)),
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: encode(output), batch, ..Answer::default() }
}

impl CompiledBody for QueueBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the merge queue has no entry {name}")))?;
        let act = Act { body: self, cx, view, core };
        if name == &verbs::STEP {
            return step::work_try(&act, input);
        }
        if name == &crate::jobs::HOLD_ENDS {
            return intake::hold_ends(&act, input);
        }
        if name == &verbs::MOVE {
            return step::move_try(&act, input);
        }
        if name == &crate::jobs::STEP_DUE {
            return step::step_due(&act, input);
        }
        if name == &crate::jobs::TRY_ENDS {
            return intake::try_ends(&act, input);
        }
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::ENTER => intake::enter(&act, &args),
            n if n == &verbs::WITHDRAW => intake::withdraw(&act, &args),
            n if n == &verbs::HOLD_DECLARE => intake::hold_declare(&act, &args),
            n if n == &verbs::HOLD_RELEASE => intake::hold_release(&act, &args, false),
            n if n == &verbs::HOLD_CLEAR => intake::hold_release(&act, &args, true),
            n if n == &verbs::STATUS => intake::status(&act, &args),
            n if n == &verbs::DRIVE => step::drive(&act, &args),
            n if n == &verbs::LAND_REVIEWED => step::land_reviewed(&act, &args),
            n if n == &verbs::RECHECK => verdicts::recheck(&act, &args),
            n if n == &verbs::CHECK_RECORD => verdicts::record(&act, &args),
            n if n == &verbs::CHECK_REUSE => verdicts::reuse(&act, &args),
            n if n == &verbs::CONTRACT_OUTPUT => verdicts::contract_output(&act, &args),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the merge queue has no entry {name}"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

//! The body of the crm pack: one module per group of verbs. Every verb acts at the place its act was judged at
//! (`cx.place`): it reads the rows the act's view gives inside that place and writes nowhere else. The entries
//! only the core calls (the hearing, the firing of a due entry, the wake of a pause) run at the vault's level
//! under the pack's own Grant and write at the place of the campaign's row they read in the same act.

mod campaign;
mod hear;
mod member;
mod rows;
mod send;
mod stage;

#[cfg(test)]
pub(crate) mod for_tests {
    pub(crate) use super::member::{seen, value_of};
    pub(crate) use super::send::{Look, after_look, look_again_after};
}

use crate::declaration::declaration;
use crate::{PACK, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds the declaration it was built with and nothing else.
pub struct CrmBody(pub(crate) Declaration);

impl CrmBody {
    pub fn new() -> CrmBody {
        CrmBody(declaration())
    }
}

impl Default for CrmBody {
    fn default() -> Self {
        Self::new()
    }
}

/// What one call is handed.
pub(crate) struct Call<'a> {
    pub declaration: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Call<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The act's proved writer; a Memory that proves none (a stand-in) writes as the actor.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Human });
        WriteContext { writer, at: self.cx.at }
    }

    /// The source label a claim of this act carries, by the class of its proved writer (Memory refuses a label
    /// that is not the writer's): a person's own statement where a human made the act; an inference where an
    /// agent did. The pack's own job writes as a writer outside the vault's people, from whom Memory takes only
    /// "a tool's output" or "an import": its claims are labelled a tool's output, which no admission approves at
    /// birth, so that what the job derives always waits for a person (`crm.proposal.accept`). Nothing is
    /// labelled an import.
    pub fn source(&self) -> Source {
        match self.writer().writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Inferred,
            _ => Source::ToolOutput,
        }
    }

    /// The act's moment in UNIX seconds.
    pub fn now_secs(&self) -> u64 {
        self.cx.at.0 / 1000
    }

    /// True for an act the core started for this pack under its own Grant (a firing, the hearing).
    pub fn own_act(&self) -> bool {
        self.cx.is_own_act_of(&PACK)
    }

    /// A key's value in force as a count; the default of the declaration where the value does not read as one.
    pub fn count(&self, key: &Name) -> u64 {
        let read = |value: &core_pack_api::decls::setting::Value| value.as_int().and_then(|n| u64::try_from(n).ok());
        self.cx.settings.get(key).and_then(read).or_else(|| self.declaration.keys.iter().find(|decl| &decl.name == key).and_then(|decl| read(&decl.default))).unwrap_or(0)
    }

    /// A cap in force; `None` while none is set. A value that is no count lets nothing through.
    pub fn cap(&self, key: &Name) -> Option<u64> {
        match self.cx.settings.get(key) {
            None | Some(core_pack_api::decls::setting::Value::Absent) => None,
            Some(value) => Some(
                value
                    .as_int()
                    .and_then(|n| u64::try_from(n).ok())
                    .unwrap_or(0),
            ),
        }
    }

    /// A switch's value in force; `strictest` where it does not read.
    pub fn switch(&self, key: &Name, strictest: bool) -> bool {
        self.cx.settings.get(key).and_then(|value| value.as_bool()).unwrap_or(strictest)
    }
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why.into())
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

pub(crate) fn args<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| refuse(words::INPUT_UNREADABLE, "the arguments do not read as the verb's input form"))
}

impl CompiledBody for CrmBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("the crm pack has no entry {name}")))?;
        let call = Call { declaration: &self.0, cx, view, core };
        // The entries only the core calls read the core's own frame. A firing's verb answers the pack's own act
        // alone: a person who names it is told there is no such entry.
        if (name == &verbs::STEP_DUE || name == &verbs::MEMBER_WAKE || name == &verbs::ENROL_SCAN) && !call.own_act() {
            return Err(refuse(words::NO_SUCH_ENTRY, format!("{name} is the pack's own firing")));
        }
        if name == &verbs::ENROL {
            return hear::enrol(&call, input);
        } else if name == &verbs::ENROL_SCAN {
            return hear::scan(&call);
        } else if name == &verbs::STEP_DUE {
            return send::due(&call, input);
        } else if name == &verbs::MEMBER_WAKE {
            return hear::wake(&call, input);
        }
        let frame = read_input(verb, &cx.place, input)?;
        let a = &frame.args;
        if name == &verbs::CAMPAIGN_READ {
            campaign::read(&call, args(a)?)
        } else if name == &verbs::CAMPAIGN_PUT {
            campaign::put(&call, args(a)?)
        } else if name == &verbs::CAMPAIGN_PAUSE || name == &verbs::CAMPAIGN_RESUME || name == &verbs::CAMPAIGN_ARCHIVE || name == &verbs::CAMPAIGN_LAUNCH {
            campaign::set_state(&call, name, args(a)?)
        } else if name == &verbs::PROGRAM_PUT {
            campaign::program_put(&call, args(a)?)
        } else if name == &verbs::PROGRAM_REVIEW {
            campaign::program_review(&call, args(a)?)
        } else if name == &verbs::LADDER_PUT {
            campaign::ladder_put(&call, args(a)?)
        } else if name == &verbs::MEMBERS {
            member::members(&call, args(a)?)
        } else if name == &verbs::PIPELINE {
            member::pipeline(&call, args(a)?)
        } else if name == &verbs::DOSSIER {
            member::dossier(&call, args(a)?)
        } else if name == &verbs::MEMBER_ENROLL {
            member::enroll(&call, args(a)?)
        } else if name == &verbs::MEMBER_PAUSE {
            member::pause(&call, args(a)?)
        } else if name == &verbs::MEMBER_EXIT {
            member::exit(&call, args(a)?)
        } else if name == &verbs::MEMBER_SUPPRESS {
            member::suppress(&call, args(a)?)
        } else if name == &verbs::STAGE_ADVANCE {
            stage::advance(&call, args(a)?)
        } else if name == &verbs::STAGE_ATTEST {
            stage::attest(&call, args(a)?)
        } else if name == &verbs::REPLY_ROUTE {
            stage::reply(&call, args(a)?)
        } else if name == &verbs::FIT_SET {
            stage::fit_set(&call, args(a)?)
        } else if name == &verbs::CADENCE_SET {
            stage::cadence_set(&call, args(a)?)
        } else if name == &verbs::PROPOSAL_ACCEPT {
            stage::accept(&call, args(a)?)
        } else if name == &verbs::STEP_SEND {
            send::by_hand(&call, args(a)?, &frame.recipients)
        } else {
            Err(refuse(words::NO_SUCH_ENTRY, format!("the crm pack has no entry {name}")))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

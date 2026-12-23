//! The real agent-definitions, with a desk beside it that keeps what `agentdef.resolve` was asked and what it answered.
//! The desk reads the published wire of that read, written here from its text and not from the pack's own types.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, MadeOn, Pin,
};
use pack_agent_definitions::AgentDefinitionsBody;
use pack_agent_definitions::forms::{Definition, VersionRef};
use pack_agent_definitions::rules::tree::{Edit, Entry};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub const RESOLVE: Name = Name::new("agentdef.resolve");

/// The question, its variants in the order of the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Asked {
    Select {
        own: VersionRef,
        kind: String,
        template: Option<String>,
        one_shot: Option<Patch>,
    },
    Run {
        child: Id,
    },
    Inspect {
        version: VersionRef,
    },
}

/// One change of a launch, its fields in the order of the wire.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    pub base: Option<VersionRef>,
    pub pin: bool,
    pub edits: Vec<Edit>,
    pub models: Option<Vec<String>>,
    pub connectors: Option<Vec<String>>,
    pub verbs: Option<Vec<Name>>,
    pub places: Option<Vec<Place>>,
}

/// The answer, its fields in the order of the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resolved {
    pub kind: String,
    pub chain: Vec<VersionRef>,
    pub fields: Definition,
    pub entries: Vec<Entry>,
    pub delta: Option<Patch>,
    pub from_child: Option<Id>,
}

pub fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

pub fn read<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("the published form reads")
}

/// Every question the read answered, with its answer, in order. A test keeps one and hands the pack another.
#[derive(Clone, Default)]
pub struct Desk {
    answers: Arc<Mutex<Vec<(Asked, Option<Resolved>)>>>,
}

impl Desk {
    fn answers(&self) -> Vec<(Asked, Option<Resolved>)> {
        self.answers.lock().expect("one thread").clone()
    }

    /// What each choice of a new launch was asked by, in order: the template and the change.
    pub fn choices(&self) -> Vec<(Option<String>, Option<Patch>)> {
        let choice = |(asked, _)| match asked {
            Asked::Select {
                template, one_shot, ..
            } => Some((template, one_shot)),
            _ => None,
        };
        self.answers().into_iter().filter_map(choice).collect()
    }

    /// What each choice of a new launch was answered, in order.
    pub fn chosen(&self) -> Vec<Resolved> {
        let chosen = |(asked, answer)| match asked {
            Asked::Select { .. } => answer,
            _ => None,
        };
        self.answers().into_iter().filter_map(chosen).collect()
    }

    /// Every answer given of the recorded launch of `child`, in order.
    pub fn traces(&self, child: Id) -> Vec<Resolved> {
        let of_child = |(asked, answer)| (asked == Asked::Run { child }).then_some(answer);
        let answers = self.answers().into_iter().filter_map(of_child);
        answers.flatten().collect()
    }
}

pub struct Definitions {
    real: AgentDefinitionsBody,
    desk: Desk,
}

impl Definitions {
    pub fn new(desk: Desk) -> Definitions {
        Definitions {
            real: pack_agent_definitions::body(),
            desk,
        }
    }
}

impl CompiledBody for Definitions {
    fn pin(&self) -> Pin {
        self.real.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let answer = self.real.call(name, cx, view, input, core)?;
        if name == &RESOLVE {
            let frame: ActInput = read(input);
            let answered = (read(&frame.args), read(&answer.output));
            self.desk.answers.lock().expect("one thread").push(answered);
        }
        Ok(answer)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.real.hook(hook, cx, view, point)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.real.reads_input(verb, input)
    }

    fn made_on(&self, verb: &Name, args: &[u8]) -> Option<MadeOn> {
        self.real.made_on(verb, args)
    }

    fn words_of(&self, view: &dyn View, kept: Id) -> Vec<RowKey> {
        self.real.words_of(view, kept)
    }
}

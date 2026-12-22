//! The REAL agent-definitions beside the one read it does not have yet, `agentdef.resolve`, at its published wire and
//! under its published power. A version is read by the real body through the act's own view, the text is edited by the
//! pack's own `Definition::fork_tree`, and a launch that was recorded is read back from `CoreCalls::fork_context` and
//! held to the digest recorded with it. It stands here until agent-definitions has the read.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, ContentHash, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, VerbDecl,
};
use pack_agent_definitions::forms::{Definition, DefinitionSeen, GetArgs, VersionRef};
use pack_agent_definitions::rules::tree::{Edit, Entry};
use pack_agent_definitions::{AgentDefinitionsBody, powers, verbs, words};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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

/// What the Gate recorded of a launch, as `CoreCalls::fork_context` gives it: child, asker, parent, anchor, kind,
/// chain, change, digest.
type Recorded = (
    Id,
    Id,
    Option<Id>,
    VersionRef,
    String,
    Vec<VersionRef>,
    Option<Patch>,
    ContentHash,
);

pub fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

pub fn read<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("the published form reads")
}

/// Every question the read answered, with its answer, in order.
type Answers = Arc<Mutex<Vec<(Asked, Option<Resolved>)>>>;

/// The definitions a template can name, and what the read was asked. A test keeps one and hands the pack another.
#[derive(Clone, Default)]
pub struct Desk {
    names: Arc<Mutex<BTreeMap<String, Id>>>,
    answers: Answers,
}

impl Desk {
    /// `name` is now the name of the saved definition `definition`.
    pub fn name(&self, name: &str, definition: Id) {
        let mut names = self.names.lock().expect("one thread");
        names.insert(name.to_owned(), definition);
    }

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

pub fn declaration() -> Declaration {
    let mut d = pack_agent_definitions::declaration();
    let asked = Name::new("agentdef.form.resolve_asked");
    let mut resolve = VerbDecl::read(RESOLVE, asked, Name::new("agentdef.form.resolved"));
    resolve.power = powers::READ;
    d.verbs.push(resolve);
    d
}

pub struct Definitions {
    pin: Pin,
    real: AgentDefinitionsBody,
    desk: Desk,
}

impl Definitions {
    pub fn new(desk: Desk) -> Definitions {
        Definitions {
            pin: declaration().pin(),
            real: pack_agent_definitions::body(),
            desk,
        }
    }
}

struct At<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

fn no_such(what: &str) -> Refusal {
    Refusal::new(words::NO_SUCH_DEFINITION, what.to_owned())
}

impl Definitions {
    /// One version by the real `agentdef.get`, through this act's view; `None`: the newest.
    fn version(&self, at: &At<'_>, definition: Id, version: Option<u32>) -> Answered {
        let args = bytes(&GetArgs {
            definition,
            version,
        });
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let seen = (self.real).call(&verbs::GET, at.cx, at.view, &frame.encode(), at.core)?;
        Ok(read(&seen.output))
    }

    /// The version `chain` ends in, changed by `delta`: what a run of it is told and may ask for.
    fn made(
        &self,
        at: &At<'_>,
        kind: String,
        chain: Vec<VersionRef>,
        delta: Option<Patch>,
    ) -> Result<Resolved, Refusal> {
        let leaf = chain.last().ok_or_else(|| no_such("an empty chain"))?;
        let mut fields = self
            .version(at, leaf.definition, Some(leaf.version))?
            .fields;
        let change = delta.clone().unwrap_or_default();
        let tree = fields.fork_tree(None, change.edits)?;
        let entries = tree.entries.iter().map(|entry| Entry {
            id: entry.id.clone(),
            parent: entry.parent.clone(),
            key: entry.key.clone(),
            labels: entry.labels.clone(),
            text: entry.text.map(|text| tree.texts[&text].clone()),
        });
        let entries = entries.collect();
        fields.instructions = tree.rendered.clone();
        fields.models = change.models.unwrap_or(fields.models);
        fields.connectors = change.connectors.unwrap_or(fields.connectors);
        fields.bound.verbs = change.verbs.unwrap_or(fields.bound.verbs);
        fields.bound.places = change.places.unwrap_or(fields.bound.places);
        Ok(Resolved {
            kind,
            chain,
            fields,
            entries,
            delta,
            from_child: None,
        })
    }

    fn resolve(&self, at: &At<'_>, asked: Asked) -> Result<Option<Resolved>, Refusal> {
        let (kind, base, delta) = match asked {
            Asked::Inspect { version } => ("solo".to_owned(), version, None),
            Asked::Select {
                own,
                kind,
                template,
                one_shot,
            } => {
                // A named template and a base that is not pinned are followed to their newest version.
                let (base, pinned) = match (&one_shot, &template) {
                    (Some(change), _) => (change.base.unwrap_or(own), change.pin),
                    (None, None) => (own, true),
                    (None, Some(name)) => {
                        let names = self.desk.names.lock().expect("one thread");
                        let named = names.get(name).copied();
                        let definition = named.ok_or_else(|| no_such("no such template"))?;
                        let first = VersionRef {
                            definition,
                            version: 1,
                        };
                        (first, false)
                    }
                };
                let version = pinned.then_some(base.version);
                let made = self.version(at, base.definition, version)?.made;
                (kind, made, one_shot)
            }
            Asked::Run { child } => {
                let Some(recorded) = at.core.fork_context(child)? else {
                    return Ok(None);
                };
                let (of, _, _, _, kind, chain, change, digest): Recorded = read(&recorded);
                assert_eq!(of, child, "the record is the one that was asked for");
                let made = self.made(at, kind, chain, change)?;
                let again = ContentHash::of(&bytes(&(&made.fields, &made.entries)));
                assert_eq!(again, digest, "what is read back is what was launched");
                return Ok(Some(made));
            }
        };
        self.made(at, kind, vec![base], delta).map(Some)
    }
}

type Answered = Result<DefinitionSeen, Refusal>;

impl CompiledBody for Definitions {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name != &RESOLVE {
            return self.real.call(name, cx, view, input, core);
        }
        let frame: ActInput = read(input);
        let asked: Asked = read(&frame.args);
        let answer = self.resolve(&At { cx, view, core }, asked.clone())?;
        let output = bytes(&answer);
        let mut answers = self.desk.answers.lock().expect("one thread");
        answers.push((asked, answer));
        Ok(Answer {
            output,
            ..Answer::default()
        })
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
}

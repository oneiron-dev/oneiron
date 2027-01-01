//! The calls these tests make of the pack, each by the Owner (`None`) or by somebody he let in.

use core_grant::{Holder, Reach};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::definition_forms::{
    Patch, ResolveAnswer, ResolveInput, Resolved, SaveInput,
};
use pack_agent_definitions::forms::{
    AdmitArgs, BindArgs, Bound, Definition, DefinitionSeen, DefinitionWithEntries, EntryLabel,
    GetArgs, MadeFromArgs, MadeSeen, SaveArgs, Saved, SkillRef, VersionRef,
};
use pack_agent_definitions::rules::tree::Entry;
use pack_agent_definitions::{body, declaration, verbs};
pub use proofs_host::models::id;
use proofs_host::{Build, LetIn, Steered, Steps, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const WORDS: &str = "count the herons at the north shore and say how many";

pub type Who<'w> = Option<&'w LetIn>;

pub fn world() -> Id {
    id("home")
}

pub fn home() -> Place {
    Place::whole_world(world())
}

pub fn vault() -> Vault {
    installed(Build::default().with_pack(declaration(), body()))
}

#[path = "../../../test_agent_pack.rs"]
pub mod harness;
pub use harness::installed;

pub fn steered() -> (Steps, Vault) {
    let steps = Steps::default();
    let seat = Steered::new(body(), steps.clone());
    let vault = installed(Build::default().with_pack(declaration(), seat));
    (steps, vault)
}

pub fn restrict_model_changes(v: &mut Vault) {
    v.set_role_power(&verbs::SAVE, roles::MEMBER, Reach::Vault, false);
}

pub fn bind(agent: Id, made: VersionRef) -> BindArgs {
    BindArgs {
        agent,
        definition: made.definition,
        version: made.version,
    }
}

pub fn admit(made: VersionRef) -> AdmitArgs {
    AdmitArgs {
        definition: made.definition,
        version: made.version,
    }
}

pub fn residents(v: &mut Vault, made: VersionRef, place: Place) -> Vec<MadeSeen> {
    let args = MadeFromArgs {
        definition: made.definition,
    };
    v.owner(verbs::MADE_FROM, &args, place)
}

pub fn member(v: &mut Vault, label: &str) -> LetIn {
    let agent = v.agent(label);
    let holder = Holder::person(agent.person);
    v.grant(holder, Some(roles::MEMBER), &[], Reach::At(home()));
    agent
}

pub fn heron_counter() -> Definition {
    Definition {
        name: "Heron counter".into(),
        description: "Counts birds at the lake".into(),
        instructions: WORDS.into(),
        skills: vec![SkillRef {
            name: "birds.count".into(),
            min_version: Some("1.0".into()),
        }],
        connectors: vec!["camera".into()],
        models: vec!["model-a".into(), "model-b".into()],
        persona_hole: Some("naturalist".into()),
        bound: Bound {
            verbs: vec![Name::new("notes.note.put"), Name::new("notes.note.list")],
            ..Bound::default()
        },
        ..Definition::default()
    }
}

pub fn calling(fields: Definition, names: &[&str]) -> DefinitionWithEntries {
    let label = |name: &&str| EntryLabel {
        name: name.to_string(),
        when: format!("Whenever they {name}"),
    };
    let labels = names.iter().map(label).collect();
    DefinitionWithEntries::labelled(fields, labels).expect("a name for each model")
}

pub fn entry(id: &str, text: &str) -> Entry {
    Entry {
        id: id.into(),
        parent: None,
        key: id.into(),
        labels: Vec::new(),
        text: Some(text.into()),
    }
}

pub fn request<F>(before: Option<VersionRef>, fields: F) -> SaveArgs<F> {
    SaveArgs {
        definition: before.map(|made| made.definition),
        after: before.map(|made| made.version),
        fields,
    }
}

pub fn fields(before: Option<VersionRef>, fields: impl Into<DefinitionWithEntries>) -> SaveInput {
    SaveInput::Fields(request(before, fields.into()))
}

pub fn entries(
    before: Option<VersionRef>,
    fields: impl Into<DefinitionWithEntries>,
    entries: &[Entry],
) -> SaveInput {
    SaveInput::Entries {
        definition: before.map(|made| made.definition),
        after: before.map(|made| made.version),
        fields: fields.into(),
        entries: entries.to_vec(),
    }
}

pub fn partial(before: Option<VersionRef>, name: &str, template: Patch) -> SaveInput {
    SaveInput::Partial {
        definition: before.map(|made| made.definition),
        after: before.map(|made| made.version),
        name: name.into(),
        template,
    }
}

pub fn call<T: Serialize, O: DeserializeOwned>(
    v: &mut Vault,
    who: Who<'_>,
    verb: Name,
    args: &T,
) -> O {
    v.done_by(who.map(|who| who.key), verb, args, home())
}

pub fn save(v: &mut Vault, who: Who<'_>, input: &SaveInput) -> Saved {
    call(v, who, verbs::SAVE, input)
}

pub fn get(v: &mut Vault, who: Who<'_>, definition: Id, version: Option<u32>) -> DefinitionSeen {
    let args = GetArgs {
        definition,
        version,
    };
    call(v, who, verbs::GET, &args)
}

pub fn get_named(
    v: &mut Vault,
    who: Who<'_>,
    definition: Id,
    version: Option<u32>,
) -> DefinitionSeen<DefinitionWithEntries> {
    let args = GetArgs {
        definition,
        version,
    };
    call(v, who, verbs::GET, &args)
}

pub fn ask(v: &mut Vault, who: Who<'_>, question: &ResolveInput) -> ResolveAnswer {
    call(v, who, verbs::RESOLVE, question)
}

pub fn resolved(v: &mut Vault, who: Who<'_>, question: &ResolveInput) -> Resolved {
    match ask(v, who, question) {
        ResolveAnswer::Resolved(Some(resolved)) => resolved,
        other => panic!("{question:?} resolves: {other:?}"),
    }
}

pub fn inspect(v: &mut Vault, who: Who<'_>, version: VersionRef) -> Resolved {
    resolved(v, who, &ResolveInput::Inspect { version })
}

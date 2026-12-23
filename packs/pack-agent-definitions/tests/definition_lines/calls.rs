//! The calls these tests make of the pack, each by the Owner (`None`) or by somebody he let in.

use core_grant::{Holder, Reach};
use core_pack_api::Declaration;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::definition_forms::{
    Patch, ResolveAnswer, ResolveInput, Resolved, SaveInput,
};
use pack_agent_definitions::forms::{
    Bound, Definition, DefinitionSeen, DefinitionWithEntries, EntryLabel, GetArgs, SaveArgs, Saved,
    SkillRef, VersionRef,
};
use pack_agent_definitions::rules::tree::Entry;
use pack_agent_definitions::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Words that nothing else in these vaults holds.
pub const WORDS: &str = "count the herons at the north shore and say how many";

pub type Who<'w> = Option<&'w LetIn>;

/// An id of these tests', by a name.
pub fn id(name: &str) -> Id {
    Id::of(
        Purpose::new("agentdef.definition_lines"),
        &[name.as_bytes()],
    )
}

pub fn world() -> Id {
    id("home")
}

pub fn home() -> Place {
    Place::whole_world(world())
}

/// A vault with this pack and nothing beside it.
pub fn vault() -> Vault {
    installed(
        Build::default().with_pack(declaration(), body()),
        &[declaration()],
    )
}

pub fn installed(build: Build, packs: &[Declaration]) -> Vault {
    let mut v = Vault::open(build);
    for pack in packs {
        v.install(pack);
    }
    v
}

/// An agent of the vault, named on this machine, with what a member may do at home.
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

/// `fields`, whose models are called by `names`, in their order.
pub fn calling(fields: Definition, names: &[&str]) -> DefinitionWithEntries {
    let label = |name: &&str| EntryLabel {
        name: name.to_string(),
        when: format!("Whenever they {name}"),
    };
    let labels = names.iter().map(label).collect();
    DefinitionWithEntries::labelled(fields, labels).expect("a name for each model")
}

/// An entry at the top.
pub fn entry(id: &str, text: &str) -> Entry {
    Entry {
        id: id.into(),
        parent: None,
        key: id.into(),
        labels: Vec::new(),
        text: Some(text.into()),
    }
}

// ---- the saves: of a new definition (`None`) or of the version after the one given ----

fn on(before: Option<VersionRef>) -> (Option<Id>, Option<u32>) {
    (
        before.map(|made| made.definition),
        before.map(|made| made.version),
    )
}

pub fn fields(before: Option<VersionRef>, fields: impl Into<DefinitionWithEntries>) -> SaveInput {
    let (definition, after) = on(before);
    SaveInput::Fields(SaveArgs {
        definition,
        after,
        fields: fields.into(),
    })
}

pub fn entries(
    before: Option<VersionRef>,
    fields: impl Into<DefinitionWithEntries>,
    entries: &[Entry],
) -> SaveInput {
    let (definition, after) = on(before);
    SaveInput::Entries {
        definition,
        after,
        fields: fields.into(),
        entries: entries.to_vec(),
    }
}

pub fn partial(before: Option<VersionRef>, name: &str, template: Patch) -> SaveInput {
    let (definition, after) = on(before);
    SaveInput::Partial {
        definition,
        after,
        name: name.into(),
        template,
    }
}

// ---- the calls ----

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

/// A version as whoever knows the ids of its models alone reads it.
pub fn get(v: &mut Vault, who: Who<'_>, definition: Id, version: Option<u32>) -> DefinitionSeen {
    let args = GetArgs {
        definition,
        version,
    };
    call(v, who, verbs::GET, &args)
}

/// A version with what its models are called.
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

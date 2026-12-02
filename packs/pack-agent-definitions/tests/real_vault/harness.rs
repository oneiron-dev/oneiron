//! The set-up: `proofs-host`'s vault with this pack and nothing else, its places, and the pack's calls.

use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::forms::{
    Bound, Definition, DefinitionSeen, GetArgs, SaveArgs, Saved, SkillRef,
};
use pack_agent_definitions::{PACK, body, declaration, verbs};
use proofs_host::{Build, done};
use std::ops::{Deref, DerefMut};

const TEST: Purpose = Purpose::new("agentdef.real_vault_test");

/// Words found nowhere else: the instructions of the definition most tests save.
pub const INSTRUCTIONS: &str = "count the herons at the north shore and say how many";

/// A world of the vault for definitions, and another one beside it.
pub fn home() -> Place {
    Place::whole_world(home_world())
}

/// The id of the home world (a project started in it keeps its rows there).
pub fn home_world() -> Id {
    Id::of(TEST, &[b"home world"])
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The definition most tests save.
pub fn heron_counter() -> Definition {
    Definition {
        name: "Heron counter".into(),
        description: "Counts birds at the lake".into(),
        instructions: INSTRUCTIONS.into(),
        skills: vec![SkillRef {
            name: "birds.count".into(),
            min_version: Some("1.0".into()),
        }],
        connectors: vec!["camera".into()],
        models: vec!["model-a".into(), "model-b".into()],
        voice: None,
        persona_hole: Some("naturalist".into()),
        seat: None,
        bound: Bound {
            verbs: vec![Name::new("notes.note.put"), Name::new("notes.note.list")],
            places: Vec::new(),
            propose_only: false,
        },
        dials: Vec::new(),
    }
}

pub struct Vault(pub proofs_host::Vault);

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &proofs_host::Vault {
        &self.0
    }
}

impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.0
    }
}

impl Vault {
    /// A rooted vault with this pack installed by the core's verb and one tick: no step by hand.
    pub fn installed() -> Vault {
        let mut vault = proofs_host::Vault::open(Build::default().with_pack(declaration(), body()));
        vault.install(&declaration());
        Vault(vault)
    }

    pub fn save_new(&mut self, fields: Definition) -> Saved {
        self.owner(
            verbs::SAVE,
            &SaveArgs {
                definition: None,
                after: None,
                fields,
            },
            home(),
        )
    }

    pub fn get(&mut self, definition: Id) -> DefinitionSeen {
        self.owner(
            verbs::GET,
            &GetArgs {
                definition,
                version: None,
            },
            home(),
        )
    }

    pub fn switch_the_pack_off(&mut self) {
        done(
            self.owner_answer(
                core_pack::verbs::SWITCH_OFF,
                &PACK,
                core_vault::log::log_place(),
            ),
            &core_pack::verbs::SWITCH_OFF,
        );
    }

    /// The core's own plain search over Memory's entities, as the Owner, at the home world.
    pub fn core_search(&mut self, words: &str) -> Vec<memory_verbs::SearchHit> {
        let query = memory_verbs::SearchQuery {
            words: Some(words.into()),
            vector: None,
            tables: vec![core_pack_api::rows::memory::TABLE_ENTITY],
            limit: 0,
        };
        self.owner(memory_verbs::SEARCH, &query, home())
    }
}

/// The word a call was refused with.
pub fn word_of(answer: CallAnswer) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        other => panic!("the act was not refused: {other:?}"),
    }
}

/// The refusal a call ended in.
pub fn refusal_of(answer: CallAnswer) -> core_pack_api::base::register::Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the act was not refused: {other:?}"),
    }
}

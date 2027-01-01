//! Pack contracts exercised by installing them in a rooted vault and calling or ticking the host.

mod act_facts_from_the_gate;
mod delete_of_another_notions_row;
mod grove;
mod heard_change;
mod heard_table_read_by_sources;
mod held_cover_limits;
mod held_firing_and_refused_work;
mod import_admission;
mod job_armed_again_by_its_own_firing;
mod labels;
mod library;
mod memory_from_a_body;
mod memory_read_back;
mod model_hub;
mod owners_and_the_cores_verbs_from_a_body;
mod pack_tap_narrowed;
mod repeated_notes_in_one_partition;
mod scouts;
mod setting_at_a_row;
mod setting_at_the_open_on_two_machines;
mod shelf_watch;
mod sources_door_and_own_sealed_row;
mod usher;

use crate::vault_place;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};
use proofs_host::{Build, Vault};
use serde::{Serialize, de::DeserializeOwned};

pub(super) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.example_packs"), &[b"home"]))
}

// Keep the full declarations for the grants and pins. Each body implements only
// the verbs its scenarios drive. An unexpected call must fail the test.
pub(super) struct Example(pub(super) Declaration, pub(super) fn(Act<'_>) -> Result<Answer, Refusal>);

pub(super) struct Act<'a> {
    declaration: &'a Declaration,
    pub(super) name: &'a Name,
    cx: &'a ActContext,
    view: &'a dyn View,
    pub(super) input: &'a [u8],
    pub(super) core: &'a dyn CoreCalls,
}

impl CompiledBody for Example {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.1)(Act { declaration: &self.0, name, cx, view, input, core })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

impl Act<'_> {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    fn writer(&self) -> WriteContext {
        WriteContext {
            writer: Writer { id: self.cx.actor.id, class: WriterClass::Human },
            at: self.cx.at,
        }
    }

    fn args<T: DeserializeOwned>(&self, word: Name) -> Result<T, Refusal> {
        let unreadable = |_| Refusal::new(word.clone(), "the arguments do not read as the verb's form");
        let frame: ActInput = postcard::from_bytes(self.input).map_err(unreadable)?;
        postcard::from_bytes(&frame.args).map_err(unreadable)
    }
}

pub(super) fn answer<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("plain data"),
        batch,
        ..Answer::default()
    }
}

fn installed<const N: usize>(packs: [Example; N]) -> Vault {
    let declarations = packs.each_ref().map(|pack| pack.0.clone());
    let build = packs
        .into_iter()
        .fold(Build::default(), |build, pack| build.with_pack(pack.0.clone(), pack));
    let mut vault = Vault::open(build);
    for declaration in declarations {
        vault.install(&declaration);
    }
    vault
}

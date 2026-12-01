//! The pack in a real, rooted vault through the base host and the Gate (the set-up of `proofs-host`): one test per
//! sentence of its gate, named as the sentence. `lens` has not landed: a test pack in its place
//! (`lens_stand_in.rs`) offers `lens.live` and answers in lens' published forms; the generator is a test filler.

mod generator;
mod lens_stand_in;
mod sentences;

use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use lens_stand_in::{Drawn, RenderArgs, RenderWhat};
use pack_lens_adoption::forms::{IntentArgs, Live, Proposed, RegenArgs, Regenerated, Slot, SlotArgs};
use pack_lens_adoption::{keys, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("lensadopt.tests"), &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("lensadopt.tests"), &[b"elsewhere"]))
}

pub fn slot() -> Slot {
    Slot { pack: Name::new("notes"), view: "inbox".into() }
}

pub fn build() -> Build {
    Build::default()
        .with_pack(lens_stand_in::declaration(), lens_stand_in::body())
        .with_pack(pack_lens_adoption::declaration(), pack_lens_adoption::body())
        .with_pack(generator::declaration(), generator::body())
}

/// A rooted vault with the three packs installed by the core's verb and a tick, and the generator named.
pub fn vault() -> Vault {
    let mut vault = Vault::open(build());
    for declaration in [lens_stand_in::declaration(), pack_lens_adoption::declaration(), generator::declaration()] {
        vault.install(&declaration);
    }
    set(&mut vault, keys::GENERATOR_FILLER, Value::Text("lensgen".into()));
    vault
}

pub fn set(vault: &mut Vault, key: Name, value: Value) {
    done(vault.set(None, key, value), &Name::new("setting.set"));
}

/// The frame of a call whose place is read from the input: the slot's place.
pub fn at<T: Serialize>(args: &T) -> ActInput {
    ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// An Owner's write at the slot's place, done.
pub fn owner_at<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), at(args), home()), &verb).0)
}

pub fn render(vault: &mut Vault) -> Drawn {
    vault.owner(lens_stand_in::RENDER, &RenderArgs { what: RenderWhat::Slot(slot()), surface: String::new() }, home())
}

pub fn live(vault: &mut Vault) -> Live {
    vault.owner(verbs::LIVE, &SlotArgs { slot: slot() }, home())
}

/// A version proposed to `lens` by the Owner directly (no regeneration, so no offer of this pack's).
pub fn proposed(vault: &mut Vault, tree: &str) -> Proposed {
    let file = pack_lens_adoption::forms::LensFile { slot: slot(), tree: tree.into(), reads: vec![generator::notes("a")], actions: Vec::new(), intent: String::new() };
    owner_at(vault, lens_stand_in::PROPOSE, &file)
}

/// A line of the Owner's in the unit a regeneration is quoted in, issued by this machine.
pub fn line(vault: &mut Vault) -> LineId {
    let payer = vault.owner_person().0;
    let issuer = Some(core_machine::MachineId(vault.host().gate().machine()));
    let spec = LineSpec { payer, unit: Unit::new(UnitClass::Credit, pack_lens_adoption::UNIT_MODEL_CREDIT), place: home(), issuer };
    vault.owner(Name::new("line.open"), &spec, core_vault::log::log_place())
}

/// The frame of a regeneration that holds `amount` on `line`.
pub fn paid(line: Option<LineId>, amount: Option<u64>) -> ActInput {
    ActInput { payer: line.map(|line| line.0), amount, ..at(&RegenArgs { slot: slot() }) }
}

/// The Owner saves an intent and regenerates, paying from `line`.
pub fn regen(vault: &mut Vault, line: LineId, intent: &str) -> Regenerated {
    let _: pack_lens_adoption::forms::IntentSaved = owner_at(vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: intent.into() });
    decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()), &verbs::REGEN).0)
}

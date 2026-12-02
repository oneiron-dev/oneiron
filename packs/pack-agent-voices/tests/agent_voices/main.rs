//! The pack in a real, rooted vault through the base host and the Gate: one binary. Each test of `gate` is named as
//! the sentence of the brief's section 6 it proves.

mod gate;
mod owed;
mod stand_in_cloner;
mod told;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_agent_voices::forms::{Clip, Origin, ProviderLogin, ProviderRoute, RefAdd, TargetMake, VoiceFor};
use proofs_host::{Build, Vault};
use stand_in_cloner::{Answers, stand_in};

/// The project the tests act in.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("agentvoice.tests"), &[b"home"]))
}

/// A rooted vault with this pack and the stand-in filler, each installed with the core's verb and one tick, and the
/// Owner's line at the project in the unit a voice's price is quoted in.
pub fn vault_with(answers: Answers) -> Vault {
    let mut vault = vault_with_no_line(answers);
    let payer = vault.owner_person().id();
    let spec = core_line::LineSpec { payer, unit: core_line::Unit::new(core_line::UnitClass::Credit, pack_agent_voices::UNIT_PRICE), place: home(), issuer: None };
    proofs_host::done(vault.owner_answer(Name::new("line.open"), &spec, core_vault::log::log_place()), &Name::new("line.open"));
    vault
}

/// The same vault with no line to pay from.
pub fn vault_with_no_line(answers: Answers) -> Vault {
    let (filler, filler_body) = stand_in(answers);
    let mut vault = Vault::open(Build::default().with_pack(pack_agent_voices::declaration(), pack_agent_voices::body()).with_pack(filler.clone(), filler_body));
    vault.install(&pack_agent_voices::declaration());
    vault.install(&filler);
    vault
}

/// A WAV clip whose audio and words are distinctive bytes a scan of every stored row can find (`<marker>-audio`).
pub fn clip(marker: &str) -> Clip {
    let audio = [b"RIFF\0\0\0\0WAVE".as_slice(), format!("{marker}-audio").as_bytes()].concat();
    Clip { media_type: "audio/wav".into(), audio, words: format!("words of {marker}") }
}

/// The route to the example provider, with a made-up login, as a `model.provider` row would give it.
pub fn route() -> ProviderRoute {
    let login = Some(ProviderLogin { login: Id::of(Purpose::new("agentvoice.tests"), &[b"stand-in-login-0001"]), account: Id::of(Purpose::new("agentvoice.tests"), &[b"stand-in-account-0001"]) });
    ProviderRoute { provider: "example-provider".into(), codec: "stand-in.clone".into(), host: Some("voices.example.com".into()), base_path: "/v1".into(), login }
}

/// A make of `voice` at the example provider through the stand-in filler.
pub fn make(voice: &str) -> TargetMake {
    TargetMake { voice: voice.into(), provider: name("example-provider"), filler: stand_in_cloner::STAND_IN, route: route(), name: "Narrator".into(), language: "en".into(), include_generated: false }
}

pub fn voice_for(voice: &str, clip_each_call: bool) -> VoiceFor {
    VoiceFor { voice: voice.into(), provider: name("example-provider"), clip_each_call, register: None, include_generated: false }
}

/// The holds on every line, after a close.
pub fn holds(vault: &mut Vault) -> Vec<core_line::HoldRow> {
    rows_in_form(vault, &core_line::TABLE_HOLD)
}

pub fn designed(voice: &str, register: &str, marker: &str) -> RefAdd {
    RefAdd { voice: voice.into(), register: register.into(), origin: Origin::Designed { vendor: "example-design-tool".into() }, clips: vec![clip(marker)] }
}

pub fn captured(voice: &str, register: &str, person: Id, marker: &str) -> RefAdd {
    RefAdd { voice: voice.into(), register: register.into(), origin: Origin::Captured { person }, clips: vec![clip(marker)] }
}

/// The frame of a call that carries a price, as a verb that quotes it from the input reads it.
pub fn priced<T: serde::Serialize>(args: &T, amount: u64) -> ActInput {
    ActInput { amount: Some(amount), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

pub fn name(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

/// The rows of one table written in the stored form by name, after a close.
pub fn rows_in_form<T: serde::Serialize + serde::de::DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
}

//! The doors of `agentvoice.cloner` through the base host: the REAL offering pack `agent-voices` calls this crate's
//! entries, and only the outside provider behind the wire is a stand-in on loopback. It answers as ElevenLabs does:
//! the make's answer `{voice_id, requires_verification}` and the voice's `voice_verification` are the shapes old
//! `crates/oneiron-speech/src/design/elevenlabs.rs` reads; the list `{voices: [...]}` with each voice's `description`
//! and the delete's `{status}` are the provider's own API reference (Voices: list, add, delete).

use crate::caller::home;
use pack_agent_voices::forms::{
    Clip, Origin, ProviderLogin, ProviderRoute, RefAdd, RefAdded, TargetDrop, TargetDropped, TargetLook, TargetLooked, TargetMake, TargetRow, TargetState, TargetStateSeen,
};
use pack_agent_voices::{kinds, verbs, words};
use pack_model_wire::{Wire, body, declaration};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use proofs_host::{Answer, Build, Route as ServiceRoute, Seen, Service, Unit, UnitClass, Vault, decode, done, refused};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_secret::broker::{Binding, Destination, Placement};
use std::sync::{Arc, Mutex};

const ELEVENLABS: &str = "api.elevenlabs.io";
const VOICE_ID: &str = "stand-in-voice-0001";

/// The text of the multipart field `name` of a request body, as the provider reads it.
fn field(body: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let head = format!("name=\"{name}\"\r\n\r\n");
    let start = text.find(&head)? + head.len();
    Some(text[start..].split("\r\n").next()?.to_string())
}

/// ElevenLabs on loopback: `POST /v1/voices/add` makes the voice (its description kept), `GET /v1/voices` lists it
/// once made, `DELETE /v1/voices/<id>` deletes it.
fn elevenlabs() -> Service {
    let made: Arc<Mutex<Option<String>>> = Arc::default();
    let (on_add, on_list, on_delete) = (made.clone(), made.clone(), made);
    Service::start(vec![
        ServiceRoute::new("POST", "/v1/voices/add", move |seen: &Seen| {
            *on_add.lock().unwrap() = field(&seen.body, "description");
            Answer::new(200, format!(r#"{{"voice_id":"{VOICE_ID}","requires_verification":false}}"#))
        }),
        ServiceRoute::new("GET", "/v1/voices", move |_: &Seen| {
            let voices = match on_list.lock().unwrap().as_deref() {
                Some(description) => format!(
                    r#"[{{"voice_id":"{VOICE_ID}","name":"Narrator","description":"{description}","voice_verification":{{"requires_verification":false,"is_verified":false}}}}]"#
                ),
                None => "[]".to_string(),
            };
            Answer::new(200, format!(r#"{{"voices":{voices}}}"#))
        }),
        ServiceRoute::new("DELETE", &format!("/v1/voices/{VOICE_ID}"), move |_: &Seen| {
            *on_delete.lock().unwrap() = None;
            Answer::new(200, r#"{"status":"ok"}"#)
        }),
    ])
}

fn account() -> Id {
    Id::of(Purpose::new("model-wire.tests"), &[b"stand-in-account-0001"])
}

/// The Owner keeps a made-up login for the provider's host with the core's verb `secret.put`, bound to every verb
/// whose act sends with it, sent as ElevenLabs takes it (`xi-api-key`).
fn keep_login(vault: &mut Vault) -> Id {
    let wire = Wire::SpeechHosted;
    let purposes = [verbs::TARGET_MAKE, verbs::TARGET_LOOK, verbs::TARGET_DROP, wire.clone_entry("clone_make"), wire.clone_entry("clone_look"), wire.clone_entry("clone_delete")];
    let bindings = purposes.map(|purpose| Binding { account: account(), destination: Destination { host: ELEVENLABS.into(), subdomains: false }, purpose }).to_vec();
    let args = PutArgs { bindings, placement: Placement::Header("xi-api-key".into()), paid: false, value: b"stand-in-token-0001".to_vec() };
    let kept: PutDone = vault.owner(Name::new("secret.put"), &args, core_vault::log::log_place());
    kept.secret.0
}

fn route(host: &str, login: Id) -> ProviderRoute {
    let login = Some(ProviderLogin { login, account: account() });
    ProviderRoute { provider: "elevenlabs".into(), codec: "elevenlabs.speech".into(), host: Some(host.into()), base_path: String::new(), login }
}

fn make(host: &str, login: Id) -> ActInput {
    let make = TargetMake {
        voice: "narrator".into(),
        provider: Name::new("elevenlabs"),
        filler: Wire::SpeechHosted.pack(),
        route: route(host, login),
        name: "Narrator".into(),
        language: "en".into(),
        include_generated: false,
    };
    ActInput { amount: Some(500), args: postcard::to_allocvec(&make).expect("plain data"), ..ActInput::default() }
}

/// A rooted vault with the real `agent-voices` pack and the hosted speech wire, its ElevenLabs host leading to
/// `service`, the Owner's line at the project in the unit of a voice's price, and one designed voice.
fn vault_reaching(service: &Service, hosts: &[&str]) -> (Vault, Id) {
    let wire = Wire::SpeechHosted;
    let mut build = Build::default().with_pack(pack_agent_voices::declaration(), pack_agent_voices::body()).with_pack(declaration(wire), body(wire));
    for host in hosts {
        build = build.reaching(host, service);
    }
    let mut vault = Vault::open(build);
    vault.install(&pack_agent_voices::declaration());
    vault.install(&declaration(wire));
    let payer = vault.owner_person();
    vault.open_line_with_cap(payer, Unit::new(UnitClass::Credit, pack_agent_voices::UNIT_PRICE), home(), 10_000);
    let clip = Clip { media_type: "audio/wav".into(), audio: b"RIFF\0\0\0\0WAVEstand-in-audio".to_vec(), words: "the words spoken".into() };
    let designed = RefAdd { voice: "narrator".into(), register: "calm".into(), origin: Origin::Designed { vendor: "example-design-tool".into() }, clips: vec![clip] };
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed, home());
    let login = keep_login(&mut vault);
    (vault, login)
}

fn seen(service: &Service, method: &str, path: &str) -> usize {
    service.seen().iter().filter(|seen| seen.method == method && seen.path == path).count()
}

/// The pointers made from designed packs, as stored (in form by name), after a close.
fn pointers(vault: &mut Vault) -> Vec<TargetRow> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DESIGNED_TARGET).map(|(_, row)| row.read_in_form::<TargetRow>().expect("a pointer reads")).collect()
}

fn look() -> TargetLook {
    TargetLook { voice: "narrator".into(), provider: Name::new("elevenlabs") }
}

#[test]
fn the_offering_packs_make_reaches_the_make_entry_with_one_request_and_the_look_settles_the_voice_still_making() {
    let service = elevenlabs();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS]);
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, make(ELEVENLABS, login), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Making, "the make's request leaves at the commit: no id yet");
    vault.ticks(4);
    assert_eq!(seen(&service, "POST", "/v1/voices/add"), 1, "ONE request made the voice: {:?}", service.seen());
    // The login is named by its handle in the route; the broker placed its value, as ElevenLabs takes it.
    assert!(service.seen().iter().all(|seen| seen.header("xi-api-key") == Some("stand-in-token-0001")), "every request carries the kept login");
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(), home());
    assert_eq!(looked, TargetLooked::Stands { state: TargetState::Verified, crossed: Vec::new() }, "the look finds the voice by the make's act");
    let pointer = pointers(&mut vault);
    assert_eq!(pointer.iter().map(|row| row.provider_voice_id.as_deref()).collect::<Vec<_>>(), vec![Some(VOICE_ID)]);
    assert_eq!((seen(&service, "POST", "/v1/voices/add"), seen(&service, "GET", "/v1/voices")), (1, 1), "no second make; one look");
}

#[test]
fn the_offering_packs_drop_deletes_the_voice_at_the_provider_once() {
    let service = elevenlabs();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS]);
    let _ = done(vault.owner_frame(verbs::TARGET_MAKE, make(ELEVENLABS, login), home()), &verbs::TARGET_MAKE);
    vault.ticks(4);
    let _: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(), home());
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: Name::new("elevenlabs") }, home());
    assert!(dropped.asked_provider, "{dropped:?}");
    vault.ticks(4);
    assert_eq!(seen(&service, "DELETE", &format!("/v1/voices/{VOICE_ID}")), 1, "ONE delete at the provider: {:?}", service.seen());
    assert!(pointers(&mut vault).is_empty(), "the pointer is gone");
}

#[test]
fn a_route_whose_host_no_declared_request_row_covers_leaves_nothing_and_writes_no_pointer() {
    let service = elevenlabs();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS, "voices.example.com"]);
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, make("voices.example.com", login), home()));
    assert_eq!(refusal.word, words::MAKE_FAILED, "{refusal}");
    vault.ticks(4);
    assert!(service.seen().is_empty(), "nothing left for any host: {:?}", service.seen());
    assert!(pointers(&mut vault).is_empty(), "no pointer");
}

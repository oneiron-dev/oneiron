//! The doors of `agentvoice.cloner` through the base host: the REAL offering pack `agent-voices` calls this crate's
//! entries, and only the outside provider behind the wire is a stand-in on loopback. It answers as ElevenLabs does:
//! the make's answer `{voice_id, requires_verification}` and the voice's `voice_verification` are the shapes old
//! `crates/oneiron-speech/src/design/elevenlabs.rs` reads; the list `{voices: [...]}` with each voice's `description`
//! and the delete's `{status}` are the provider's own API reference (Voices: list, add, delete). The Cartesia
//! stand-in's shapes, each with where it was read, are in `NOTES.md` ("The Cartesia stand-in").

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
const CARTESIA: &str = "api.cartesia.ai";
const VOICE_ID: &str = "stand-in-voice-0001";
const CARTESIA_VOICE_ID: &str = "stand-in-voice-0002";

/// A provider the doors reach: its name, its codec, its host, and the header its login goes in.
struct Provider {
    name: &'static str,
    codec: &'static str,
    host: &'static str,
    login_header: &'static str,
}

const ELEVENLABS_PROVIDER: Provider = Provider { name: "elevenlabs", codec: "elevenlabs.speech", host: ELEVENLABS, login_header: "xi-api-key" };
const CARTESIA_PROVIDER: Provider = Provider { name: "cartesia", codec: "cartesia.speech", host: CARTESIA, login_header: "x-api-key" };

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
    elevenlabs_answering_the_delete(200, r#"{"status":"ok"}"#)
}

/// ElevenLabs on loopback as `elevenlabs`, its DELETE answered `status` with `body` (the voice it lists goes all the same).
fn elevenlabs_answering_the_delete(status: u16, body: &'static str) -> Service {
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
            Answer::new(status, body)
        }),
    ])
}

/// Cartesia on loopback, refusing every call that names no `cartesia-version` (status 400): `POST /voices/clone`
/// makes the voice (its description kept) and answers its `id`; `GET /voices` lists the caller's own voices when
/// asked `is_owner=true`, else a first page of ten voices of others with `has_more`; `DELETE /voices/<id>` deletes
/// it and answers 204 with no body.
fn cartesia() -> Service {
    let made: Arc<Mutex<Option<String>>> = Arc::default();
    let (on_clone, on_list, on_delete) = (made.clone(), made.clone(), made);
    let versioned = |seen: &Seen| seen.header("cartesia-version").is_some();
    let unversioned = || Answer::new(400, r#"{"error":"the cartesia-version header is required"}"#);
    Service::start(vec![
        ServiceRoute::new("POST", "/voices/clone", move |seen: &Seen| {
            if !versioned(seen) {
                return unversioned();
            }
            *on_clone.lock().unwrap() = field(&seen.body, "description");
            Answer::new(200, format!(r#"{{"id":"{CARTESIA_VOICE_ID}","name":"Narrator","language":"en"}}"#))
        }),
        ServiceRoute::new("GET", "/voices", move |seen: &Seen| {
            if !versioned(seen) {
                return unversioned();
            }
            if !seen.path.contains("is_owner=true") {
                let others: Vec<String> = (0..10).map(|n| format!(r#"{{"id":"public-voice-{n}","name":"Public {n}","description":"a voice of others","is_owner":false}}"#)).collect();
                return Answer::new(200, format!(r#"{{"data":[{}],"has_more":true}}"#, others.join(",")));
            }
            let own = match on_list.lock().unwrap().as_deref() {
                Some(description) => format!(r#"[{{"id":"{CARTESIA_VOICE_ID}","name":"Narrator","description":"{description}","is_owner":true}}]"#),
                None => "[]".to_string(),
            };
            Answer::new(200, format!(r#"{{"data":{own},"has_more":false}}"#))
        }),
        ServiceRoute::new("DELETE", &format!("/voices/{CARTESIA_VOICE_ID}"), move |seen: &Seen| {
            if !versioned(seen) {
                return unversioned();
            }
            *on_delete.lock().unwrap() = None;
            Answer::new(204, "")
        }),
    ])
}

fn account() -> Id {
    Id::of(Purpose::new("model-wire.tests"), &[b"stand-in-account-0001"])
}

/// The Owner keeps a made-up login for the provider's host with the core's verb `secret.put`, bound to every verb
/// whose act sends with it, sent in the header the provider takes it in.
fn keep_login(vault: &mut Vault, provider: &Provider) -> Id {
    let wire = Wire::SpeechHosted;
    let purposes = [verbs::TARGET_MAKE, verbs::TARGET_LOOK, verbs::TARGET_DROP, wire.clone_entry("clone_make"), wire.clone_entry("clone_look"), wire.clone_entry("clone_delete")];
    let bindings = purposes.map(|purpose| Binding { account: account(), destination: Destination { host: provider.host.into(), subdomains: false }, purpose }).to_vec();
    let args = PutArgs { bindings, placement: Placement::Header(provider.login_header.into()), paid: false, value: b"stand-in-token-0001".to_vec() };
    let kept: PutDone = vault.owner(Name::new("secret.put"), &args, core_vault::log::log_place());
    kept.secret.0
}

fn route(provider: &Provider, host: &str, login: Id) -> ProviderRoute {
    let login = Some(ProviderLogin { login, account: account() });
    ProviderRoute { provider: provider.name.into(), codec: provider.codec.into(), host: Some(host.into()), base_path: String::new(), login }
}

fn make(provider: &Provider, host: &str, login: Id) -> ActInput {
    let make = TargetMake {
        voice: "narrator".into(),
        provider: Name::new(provider.name),
        filler: Wire::SpeechHosted.pack(),
        route: route(provider, host, login),
        name: "Narrator".into(),
        language: "en".into(),
        include_generated: false,
    };
    ActInput { amount: Some(500), args: postcard::to_allocvec(&make).expect("plain data"), ..ActInput::default() }
}

/// A rooted vault with the real `agent-voices` pack and the hosted speech wire, its ElevenLabs host leading to
/// `service`, the Owner's line at the project in the unit of a voice's price, and one designed voice.
fn vault_reaching(service: &Service, hosts: &[&str], provider: &Provider) -> (Vault, Id) {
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
    let login = keep_login(&mut vault, provider);
    (vault, login)
}

fn seen(service: &Service, method: &str, path: &str) -> usize {
    service.seen().iter().filter(|seen| seen.method == method && seen.path == path).count()
}

/// The pointers made from designed packs, as stored (in form by name), after a close.
fn pointers(vault: &mut Vault) -> Vec<TargetRow> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DESIGNED_TARGET).map(|(_, row)| row.read_in_form::<TargetRow>().expect("a pointer reads")).collect()
}

fn look(provider: &Provider) -> TargetLook {
    TargetLook { voice: "narrator".into(), provider: Name::new(provider.name) }
}

/// The make's end, told: the core tells this wire's outcome entry how the make's request ended, and the entry tells
/// the offerer by `agentvoice.cloner.told` under the make's act id; the look then settles the voice with no request.
#[test]
fn the_offering_packs_make_reaches_the_make_entry_with_one_request_and_its_told_end_settles_the_voice_with_no_look() {
    let service = elevenlabs();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS], &ELEVENLABS_PROVIDER);
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, make(&ELEVENLABS_PROVIDER, ELEVENLABS, login), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Making, "the make's request leaves at the commit: no id yet");
    vault.ticks(4);
    assert_eq!(seen(&service, "POST", "/v1/voices/add"), 1, "ONE request made the voice: {:?}", service.seen());
    // The login is named by its handle in the route; the broker placed its value, as ElevenLabs takes it.
    assert!(service.seen().iter().all(|seen| seen.header("xi-api-key") == Some("stand-in-token-0001")), "every request carries the kept login");
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(&ELEVENLABS_PROVIDER), home());
    assert_eq!(looked, TargetLooked::Stands { state: TargetState::Verified, crossed: Vec::new() }, "the told end settles the voice");
    let pointer = pointers(&mut vault);
    assert_eq!(pointer.iter().map(|row| row.provider_voice_id.as_deref()).collect::<Vec<_>>(), vec![Some(VOICE_ID)]);
    assert_eq!((seen(&service, "POST", "/v1/voices/add"), seen(&service, "GET", "/v1/voices")), (1, 0), "no second make; no look request");
    assert!(sent_rows(&mut vault).is_empty(), "the row that kept the make's act id went with the told end");
}

/// The rows of this wire that keep an offerer's act id until the end of its request is told.
fn sent_rows(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_model_wire::kinds::CLONE_SENT).collect()
}

/// ElevenLabs on loopback refusing the FIRST make (400, as it answers a voice it will not make) and taking the next.
fn elevenlabs_refusing_the_first_make() -> Service {
    let tries: Arc<Mutex<u32>> = Arc::default();
    Service::start(vec![ServiceRoute::new("POST", "/v1/voices/add", move |_: &Seen| {
        let mut tries = tries.lock().unwrap();
        *tries += 1;
        match *tries {
            1 => Answer::new(400, r#"{"detail":{"status":"voice_not_made","message":"the stand-in refuses the first make"}}"#),
            _ => Answer::new(200, format!(r#"{{"voice_id":"{VOICE_ID}","requires_verification":false}}"#)),
        }
    })])
}

/// A make the provider refuses after the commit: this wire tells the offerer "not done" with its word, the pointer
/// is cleared at the offerer's next act (a look, with no request), and the voice can be made again.
#[test]
fn a_make_the_provider_refuses_after_the_commit_is_told_not_done_and_the_voice_can_be_made_again() {
    let service = elevenlabs_refusing_the_first_make();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS], &ELEVENLABS_PROVIDER);
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, make(&ELEVENLABS_PROVIDER, ELEVENLABS, login), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Making);
    vault.ticks(6);
    assert_eq!(seen(&service, "POST", "/v1/voices/add"), 1);
    assert_eq!(pointers(&mut vault).len(), 1, "until the offerer's next act, the pointer stands");
    vault.reopen();
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(&ELEVENLABS_PROVIDER), home());
    assert_eq!(looked, TargetLooked::Failed, "the told end clears the pointer");
    assert!(pointers(&mut vault).is_empty() && seen(&service, "GET", "/v1/voices") == 0, "cleared with no request");
    vault.reopen();
    let again: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, make(&ELEVENLABS_PROVIDER, ELEVENLABS, login), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(again.state, TargetState::Making, "the voice can be made again");
    vault.ticks(6);
    assert_eq!(seen(&service, "POST", "/v1/voices/add"), 2);
    assert!(sent_rows(&mut vault).is_empty(), "every kept act id went with its told end");
}

/// Gate 8, the act half (the class half is read from the declaration only: NOT PASSED, NOTES.md): the drop's DELETE
/// leaves under the delete entry, once, and only after a yes:
/// a Deputy, whom the core asks on `checkin.class.delete_items` (the Owner it never asks), drops the voice; the
/// ONE open ask is of that class; nothing reaches the provider before the yes, and ONE delete after it. The
/// pointer is the ONE row of the vault that goes; the designed clips and every other row stand as they were.
#[test]
fn a_deputys_drop_is_asked_as_a_delete_and_after_the_yes_deletes_the_voice_once_and_removes_no_other_row() {
    use core_grant::{Holder, Reach};
    let service = elevenlabs();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS], &ELEVENLABS_PROVIDER);
    let _ = done(vault.owner_frame(verbs::TARGET_MAKE, make(&ELEVENLABS_PROVIDER, ELEVENLABS, login), home()), &verbs::TARGET_MAKE);
    vault.ticks(4);
    let _: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(&ELEVENLABS_PROVIDER), home());
    let deputy = vault.let_in("deputy-1", None);
    vault.give(Holder::person(deputy.person), Some(core_pack_api::decls::grant::roles::DEPUTY), &[verbs::TARGET_DROP], Reach::At(home()));
    vault.ticks(2);
    let before = vault.stored_rows();
    vault.reopen();
    let drop = TargetDrop { voice: "narrator".into(), provider: Name::new("elevenlabs") };
    let frame = ActInput { args: postcard::to_allocvec(&drop).expect("plain data"), ..ActInput::default() };
    let held = vault.call(Some(deputy.key.clone()), verbs::TARGET_DROP, frame, home());
    let core_gate::host::CallAnswer::Held { receipt, .. } = held else { panic!("the Deputy's drop waits for a yes: {held:?}") };
    assert_eq!(receipt.verb, verbs::TARGET_DROP);
    let asks = vault.open_asks();
    assert_eq!(asks.iter().map(|ask| ask.class.as_str()).collect::<Vec<_>>(), ["checkin.class.delete_items"], "ONE ask, of the destructive class");
    vault.ticks(2);
    assert_eq!(seen(&service, "DELETE", &format!("/v1/voices/{VOICE_ID}")), 0, "nothing leaves before the yes");
    vault.reopen();
    let ticked = vault.confirm_the_one_open_ask();
    vault.ticks(4);
    assert_eq!(seen(&service, "DELETE", &format!("/v1/voices/{VOICE_ID}")), 1, "ONE delete at the provider: {:?}", service.seen());
    // Under which verb: the entry the DELETE left by is the wire's delete entry. Its class is read from its
    // declaration (`checkin.class.delete_items`), not seen in an ask: the ask above is the drop verb's.
    let delete_entry = Wire::SpeechHosted.clone_entry("clone_delete");
    let declared = declaration(Wire::SpeechHosted);
    let entry = declared.verbs.iter().find(|verb| verb.name == delete_entry).expect("the delete entry");
    assert_eq!(entry.access, core_pack_api::Access::Write { class: Name::new("checkin.class.delete_items"), undo: core_pack_api::Undo::OneWay });
    let verbs_seen: Vec<String> = ticked.iter().map(|receipt| receipt.verb.as_str().to_string()).collect();
    let of_delete: Vec<_> = ticked.iter().filter(|receipt| receipt.verb == delete_entry).collect();
    assert!(!of_delete.is_empty(), "a receipt after the yes names the delete entry: {verbs_seen:?}");
    // Under the delete entry the core keeps its own record of the request (`gate.*`, `run.*`) and this wire keeps
    // the drop's act id until the end is told (`clone_sent`, no content): no other row of a pack's table changes.
    let packs = [pack_agent_voices::PACK, Wire::SpeechHosted.pack()];
    let of_packs: Vec<_> = of_delete.iter().flat_map(|receipt| &receipt.changed).filter(|key| packs.iter().any(|pack| key.table.is_under(pack)) && key.table != pack_model_wire::kinds::CLONE_SENT).collect();
    assert!(of_packs.is_empty(), "the delete entry changed no row of a pack: {of_packs:?}");
    // The rows: the pointer is the one that went; every row stored before the drop but the pointer stands, unchanged.
    let after = vault.stored_rows();
    let gone: Vec<_> = before.iter().filter(|(key, _)| !after.iter().any(|(kept, _)| kept == key)).map(|(key, _)| key.clone()).collect();
    assert_eq!(gone.iter().map(|key| key.table.clone()).collect::<Vec<_>>(), vec![kinds::DESIGNED_TARGET], "only the pointer went ({verbs_seen:?})");
    for (key, row) in before.iter().filter(|(key, _)| key.table != kinds::DESIGNED_TARGET) {
        assert_eq!(after.iter().find(|(kept, _)| kept == key).map(|(_, kept)| kept), Some(row), "the row {key:?} stands unchanged");
    }
    assert!(before.iter().any(|(key, _)| key.table == kinds::DESIGNED_REF), "the designed clips were there before and stand");
    // The delete's end, told by this wire's outcome entry: the drop now reads deleted.
    vault.reopen();
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(&ELEVENLABS_PROVIDER), home());
    assert_eq!(looked, TargetLooked::Dropped { dropped: TargetDropped { asked_provider: true, deleted: Some(true), word: String::new() } });
    assert!(sent_rows(&mut vault).is_empty(), "the row that kept the drop's act id went with the told end");
}

/// The lead's ruling on a delete's answer, told after the commit: a 404 (ElevenLabs' error shape, `detail.status`)
/// proves no absence, so the drop's end is told as nothing: the drop reads NOT CONFIRMED (`deleted: None`), never
/// "not deleted" and never "deleted"; the row that kept the drop's act id goes with the told end.
#[test]
fn a_delete_the_provider_answers_404_after_the_commit_is_told_neither_deleted_nor_not_deleted() {
    let service = elevenlabs_answering_the_delete(404, r#"{"detail":{"status":"voice_not_found","message":"stand-in: no voice at this id"}}"#);
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS], &ELEVENLABS_PROVIDER);
    let _ = done(vault.owner_frame(verbs::TARGET_MAKE, make(&ELEVENLABS_PROVIDER, ELEVENLABS, login), home()), &verbs::TARGET_MAKE);
    vault.ticks(4);
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: Name::new("elevenlabs") }, home());
    assert!(dropped.asked_provider, "{dropped:?}");
    vault.ticks(4);
    assert_eq!(seen(&service, "DELETE", &format!("/v1/voices/{VOICE_ID}")), 1, "ONE delete at the provider: {:?}", service.seen());
    vault.reopen();
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(&ELEVENLABS_PROVIDER), home());
    assert_eq!(looked, TargetLooked::Dropped { dropped: TargetDropped { asked_provider: true, deleted: None, word: String::new() } }, "not confirmed: {:?}", service.seen());
    assert!(sent_rows(&mut vault).is_empty(), "the row that kept the drop's act id went with the told end");
}

/// Cartesia through the base host: every call names `cartesia-version` (old `design/cartesia.rs` lines 3-4); the
/// look asks for the caller's own voices and settles the voice still making; the drop's DELETE reaches it.
#[test]
fn cartesias_make_look_and_drop_name_its_version_and_the_look_settles_the_voice_still_making() {
    let service = cartesia();
    let (mut vault, login) = vault_reaching(&service, &[CARTESIA], &CARTESIA_PROVIDER);
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, make(&CARTESIA_PROVIDER, CARTESIA, login), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Making, "the make's request leaves at the commit: no id yet");
    vault.ticks(4);
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look(&CARTESIA_PROVIDER), home());
    assert_eq!(looked, TargetLooked::Stands { state: TargetState::Verified, crossed: Vec::new() }, "the look settles it: {:?}", service.seen());
    assert_eq!(pointers(&mut vault).iter().map(|row| row.provider_voice_id.as_deref()).collect::<Vec<_>>(), vec![Some(CARTESIA_VOICE_ID)]);
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: Name::new("cartesia") }, home());
    assert!(dropped.asked_provider, "{dropped:?}");
    vault.ticks(4);
    assert_eq!(seen(&service, "DELETE", &format!("/voices/{CARTESIA_VOICE_ID}")), 1, "ONE delete reached Cartesia: {:?}", service.seen());
    let all = service.seen();
    assert!(all.iter().all(|seen| seen.header("cartesia-version").is_some() && seen.header("x-api-key") == Some("stand-in-token-0001")), "every call names the version and carries the login: {all:?}");
    assert!(all.iter().filter(|seen| seen.method == "GET").all(|seen| seen.path.contains("is_owner=true") && seen.path.contains("limit=100")), "the look asks for the caller's own voices: {all:?}");
    assert!(pointers(&mut vault).is_empty(), "the pointer is gone");
}

#[test]
fn a_route_whose_host_no_declared_request_row_covers_leaves_nothing_and_writes_no_pointer() {
    let service = elevenlabs();
    let (mut vault, login) = vault_reaching(&service, &[ELEVENLABS, "voices.example.com"], &ELEVENLABS_PROVIDER);
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, make(&ELEVENLABS_PROVIDER, "voices.example.com", login), home()));
    assert_eq!(refusal.word, words::MAKE_FAILED, "{refusal}");
    vault.ticks(4);
    assert!(service.seen().is_empty(), "nothing left for any host: {:?}", service.seen());
    assert!(pointers(&mut vault).is_empty(), "no pointer");
}

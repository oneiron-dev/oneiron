//! The port `agentvoice.cloner` is spelled twice: by the offering pack and, again, in this crate's `forms.rs` (no crate
//! of published forms holds it yet, and a pack's crate names no other pack). The two spellings must be one form:
//! postcard writes a struct by the order of its fields and an enum by the number of its variant, so a field added in
//! one of them, or two swapped, would be read as other values and never refused.

use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_agent_voices::forms as cloner;
use pack_model_wire::forms::{
    Clip, CloneDelete, CloneDeleted, CloneLook, CloneMade, CloneMake, CloneSeen, CloneTold,
    LoginHandle, Route, TargetState, ToldOf,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt::Debug;

/// What this crate writes reads as the offering pack's form, and that form writes the same bytes and prints the
/// same fields under the same names, in the same order; the offerer's value is handed back. Only the type names of
/// one form spelled under two names are set aside: the offerer's `ProviderRoute` and `ProviderLogin` are this
/// crate's `Route` and `LoginHandle`.
fn one_form<Mine: Serialize + Debug, Theirs: Serialize + DeserializeOwned + Debug>(mine: &Mine) -> Theirs {
    let bytes = postcard::to_allocvec(mine).expect("plain data");
    let theirs: Theirs = postcard::from_bytes(&bytes).unwrap_or_else(|error| panic!("the offering pack does not read {mine:?}: {error}"));
    assert_eq!(postcard::to_allocvec(&theirs).expect("plain data"), bytes, "{mine:?}");
    let named = format!("{theirs:?}").replace("ProviderRoute {", "Route {").replace("ProviderLogin {", "LoginHandle {");
    assert_eq!(named, format!("{mine:?}"), "the names and the order of the fields");
    theirs
}

/// The port `agentvoice.cloner` as `shared/names/agent-voices.md` publishes it since its change MW-4: each of the
/// three requests carries the route, and one request and one answer of each operation are the real pack's bytes.
#[test]
fn the_cloners_three_requests_carry_the_route_and_each_request_and_answer_is_byte_for_byte_the_offering_packs() {
    let id = |word: &[u8]| Id::of(Purpose::new("model-wire.tests"), &[word]);
    let route = Route {
        provider: "stand-in-voices".into(),
        codec: "elevenlabs.speech".into(),
        host: Some("api.elevenlabs.io".into()),
        base_path: "".into(),
        login: Some(LoginHandle { login: id(b"login"), account: id(b"account") }),
    };
    let provider = core_pack_api::base::register::Name::new("stand-in-voices");
    let clip = Clip { media_type: "audio/wav".into(), audio: vec![1, 2, 3], words: "the words spoken".into() };
    let make = CloneMake { act: id(b"act"), provider: provider.clone(), route: route.clone(), name: "narrator".into(), language: "en".into(), clips: vec![clip] };
    let theirs: cloner::CloneMake = one_form(&make);
    assert_eq!((theirs.route.host.as_deref(), theirs.route.login.map(|login| login.account)), (Some("api.elevenlabs.io"), Some(id(b"account"))));
    one_form::<CloneMade, cloner::CloneMade>(&CloneMade { provider_voice_id: Some("voice-1".into()), state: TargetState::Awaiting });
    let look = CloneLook { act: id(b"act"), provider: provider.clone(), route: route.clone() };
    let theirs: cloner::CloneLook = one_form(&look);
    assert_eq!(theirs.route.codec, "elevenlabs.speech");
    for seen in [CloneSeen::Made { provider_voice_id: "voice-1".into(), state: TargetState::Verified }, CloneSeen::NotThere, CloneSeen::CannotTell] {
        one_form::<CloneSeen, cloner::CloneSeen>(&seen);
    }
    let delete = CloneDelete { provider, route, provider_voice_id: "voice-1".into(), act: id(b"drop") };
    let theirs: cloner::CloneDelete = one_form(&delete);
    assert_eq!((theirs.provider_voice_id.as_str(), theirs.act), ("voice-1", id(b"drop")));
    one_form::<CloneDeleted, cloner::CloneDeleted>(&CloneDeleted { deleted: true });
    // The told end, of a make and of a delete, done and not done: 0 Made, 1 Deleted.
    let made = CloneTold { act: id(b"act"), what: ToldOf::Made, done: true, provider_voice_id: Some("voice-1".into()), word: String::new() };
    let refused = CloneTold { act: id(b"drop"), what: ToldOf::Deleted, done: false, provider_voice_id: None, word: "model-wire.provider_refused".into() };
    for told in [made, refused] {
        one_form::<CloneTold, cloner::CloneTold>(&told);
    }
    // The state's variants in the published order: 0 Making, 1 Awaiting, 2 Verified.
    for (number, state) in [TargetState::Making, TargetState::Awaiting, TargetState::Verified].into_iter().enumerate() {
        assert_eq!(postcard::to_allocvec(&state).expect("plain data"), vec![number as u8]);
        one_form::<TargetState, cloner::TargetState>(&state);
    }
}

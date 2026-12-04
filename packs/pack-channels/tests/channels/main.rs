//! The channels pack in a real, rooted vault through the base host: install, call and tick only. ONE test binary.
//!
//! The platform is [`platform`], a pack of the tests' own that fills `channels.platform` and writes to rows: its
//! table of sends is the far side, where "one send" is counted. A turn is a note of the notes pack: a record of
//! Memory's with words, written through that pack's own verb (the pack that owns turns of talk is not built).

mod audience;
mod gate;
mod identity;
mod owed;
mod platform;
mod wire;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_channels::forms::{BindArgs, Binding, Bound, Delivery, SendArgs};
use pack_channels::{kinds, verbs};
use platform::{Service, platform};
use proofs_host::{Build, Vault};
use serde::Serialize;

/// The words of the turn every test sends: distinctive bytes, so that a scan of every stored row finds them.
pub const WORDS: &str = "the heron stands in the reeds at dawn";

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("channels.test"), &[b"home"]))
}

/// A room: one narrower place inside the world [`home`]. Two rooms are siblings under it.
pub fn room(label: &[u8]) -> Place {
    Place { relationship: core_pack_api::rows::scope::Axis::One(Id::of(Purpose::new("channels.test"), &[label])), ..home() }
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("channels.test"), &[b"elsewhere"]))
}

pub fn name(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

/// A rooted vault with the channels pack, the notes pack and these platforms, each installed with the core's verb
/// and one tick.
pub fn vault_with(platforms: &[(&'static str, Service)]) -> Vault {
    let speaks: Vec<&str> = platforms.iter().map(|(pack, _)| *pack).chain(["platform-gone"]).collect();
    vault_with_speakers(platforms, &speaks)
}

/// The same, with the stand-in of `identity.select` speaking on `speaks` and on no other platform.
pub fn vault_with_speakers(platforms: &[(&'static str, Service)], speaks: &[&str]) -> Vault {
    let (selector, selecting) = identity::selector(speaks, identity());
    let mut build = Build::default().with_pack(pack_channels::declaration(), pack_channels::body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(selector.clone(), selecting);
    let mut declarations = vec![selector, pack_channels::declaration(), proofs_test_client::declaration()];
    for (pack, service) in platforms {
        let (declaration, body) = platform(pack, *service);
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    vault
}

/// A turn: a note with [`WORDS`], written by the Owner at `place`. Its key.
pub fn a_turn(vault: &mut Vault, place: Place) -> RowKey {
    let put: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: WORDS.to_string() }, place);
    record_key(RecordId(put.note))
}

/// The identity the stand-in of `identity.select` answers: who speaks in every test thread it speaks on.
pub fn identity() -> Id {
    Id::of(Purpose::new("channels.test"), &[b"identity"])
}

/// A thread bound by the Owner at `place` to the conversation `outside` of `pack`.
pub fn a_thread(vault: &mut Vault, pack: &str, outside: &str, place: Place) -> RowKey {
    let bound: Bound = vault.owner(verbs::THREAD_BIND, &BindArgs { thread: None, to: Some(Binding { platform: name(pack), outside: outside.to_string() }), contacts: vec![CONTACT.to_string()] }, place);
    bound.thread
}

/// The one contact of every test thread: an address at an example domain.
pub const CONTACT: &str = "contact@platform.example";

/// The frame of a send at `place` that names the test thread's one contact: the true audience.
pub fn frame_at<T: Serialize>(args: &T, place: Place) -> ActInput {
    frame_naming(args, place, &[CONTACT])
}

/// The frame of a send at `place` that names these addresses as its recipients.
pub fn frame_naming<T: Serialize>(args: &T, place: Place, to: &[&str]) -> ActInput {
    let recipients = to.iter().map(|address| core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: address.to_string() }).collect();
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), recipients, ..ActInput::default() }
}

pub fn send_args(word: &str, thread: &RowKey, turn: &RowKey) -> SendArgs {
    SendArgs { word: word.to_string(), thread: thread.clone(), turn: turn.clone(), about: None, mark: None, take_back: false }
}

/// Every delivery row as it is stored, after a close.
pub fn deliveries(vault: &mut Vault) -> Vec<Delivery> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_DELIVERY).filter_map(|(_, row)| row.read_in_form::<Delivery>().ok()).collect()
}

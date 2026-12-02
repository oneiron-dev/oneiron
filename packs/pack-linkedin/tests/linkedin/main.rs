//! The linkedin pack in a real, rooted vault through the base host: install, call and tick only. ONE test binary.
//!
//! Beside it: the channels pack (landed; its port is filled here), the notes pack (a turn is a note: the pack that owns
//! turns of talk is not built), a stand-in of `identity.select` (which address speaks: `selector`) and a stand-in of
//! the box (`the_box`, as the browser-automation pack's published names say; that pack has not landed).

mod gate;
mod the_box;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PlaceFrom, VerbDecl, Version};
use pack_channels::forms::{BindArgs, Binding, Bound, Delivery, SelectArgs, Selected, SendArgs};
use pack_linkedin::forms::{SeatArgs, SeatSeen, SeatSet};
use proofs_host::{Build, Vault};
use the_box::{Site, the_box};

/// The words of the turn every test sends: distinctive bytes, so that a scan of every stored row finds them.
pub const WORDS: &str = "the kestrel hovers above the stubble field";

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("linkedin.test"), &[b"home"]))
}

/// The LinkedIn address the stand-in selector answers: the member's own account, a delegated address.
pub fn identity() -> Id {
    Id::of(Purpose::new("linkedin.test"), &[b"identity"])
}

/// A rooted vault with the linkedin pack, the channels and notes packs, the stand-in selector and the stand-in box
/// whose site behaves as `site`; each installed with the core's verb and one tick.
pub fn vault_with(site: Site) -> Vault {
    let (selector, selecting) = selector();
    let (boxed, body) = the_box(site);
    let build = Build::default()
        .with_pack(pack_channels::declaration(), pack_channels::body())
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(selector.clone(), selecting)
        .with_pack(boxed.clone(), body)
        .with_pack(pack_linkedin::declaration(), pack_linkedin::body());
    let mut vault = Vault::open(build);
    for declaration in [selector, boxed, pack_channels::declaration(), pack_notes::declaration(), pack_linkedin::declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// The member's seat, opened in the box and named for the LinkedIn address, by the Owner (the member is him here).
pub fn a_seat(vault: &mut Vault) -> Id {
    let seen: SeatSeen = vault.owner(the_box::OPEN, &None::<Name>, home());
    let set: SeatSet = vault.owner(pack_linkedin::verbs::SEAT_SET, &SeatArgs { identity: identity(), seat: seen.seat }, home());
    assert_eq!(set.seat, seen.seat);
    seen.seat
}

/// A turn: a note with [`WORDS`], written by the Owner. Its key.
pub fn a_turn(vault: &mut Vault, words: &str) -> RowKey {
    let put: pack_notes::forms::PutOutput = vault.owner(pack_notes::verbs::PUT, &pack_notes::forms::PutArgs { text: words.to_string() }, home());
    record_key(RecordId(put.note))
}

/// The one contact of the test conversation.
pub const CONTACT: &str = "ada-example";

/// A thread bound to the test conversation (or, for a request to connect, to the counterparty's profile key).
pub fn a_thread(vault: &mut Vault, outside: &str) -> RowKey {
    let bound: Bound = vault.owner(pack_channels::verbs::THREAD_BIND, &BindArgs { thread: None, to: Some(Binding { platform: pack_linkedin::PACK, outside: outside.to_string() }), contacts: vec![CONTACT.to_string()] }, home());
    bound.thread
}

pub fn send_frame(word: &str, thread: &RowKey, turn: &RowKey) -> ActInput {
    let args = SendArgs { word: word.to_string(), thread: thread.clone(), turn: turn.clone(), about: None, mark: None, take_back: false };
    let recipients = vec![core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: CONTACT.to_string() }];
    ActInput { place: Some(home()), args: postcard::to_allocvec(&args).expect("plain data"), recipients, ..ActInput::default() }
}

/// Every delivery row of the channels pack as it is stored.
pub fn deliveries(vault: &mut Vault) -> Vec<Delivery> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_channels::kinds::TABLE_DELIVERY).filter_map(|(_, row)| row.read_in_form::<Delivery>().ok()).collect()
}

/// A stand-in of `identity.select` (the pack `identity` has landed; its select needs a passport or a relationship
/// that `channels.send` does not name yet): it answers [`identity`] on LinkedIn and none elsewhere.
pub struct Selector(Declaration);

pub fn selector() -> (Declaration, Selector) {
    let mut d = Declaration::new(Name::new("identity"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut select = VerbDecl::read(pack_channels::identity::SELECT, Name::new("identity.form.select_args"), Name::new("identity.form.selected"));
    select.place = PlaceFrom::Input;
    d.verbs = vec![select];
    d.words.error_words = vec![Name::new("identity.none_fits")];
    (d.clone(), Selector(d))
}

impl CompiledBody for Selector {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let none = || Refusal::new(Name::new("identity.none_fits"), "no address fits");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| none())?;
        let args: SelectArgs = postcard::from_bytes(&frame.args).map_err(|_| none())?;
        if args.platform != pack_linkedin::PACK {
            return Err(none());
        }
        Ok(Answer { output: postcard::to_allocvec(&Selected { identity: identity(), address: the_box::MEMBER.1.to_string() }).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

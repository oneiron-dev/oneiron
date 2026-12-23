//! The linkedin pack in a real, rooted vault through the base host: install, call and tick only. ONE test binary.
//!
//! Beside it: the channels pack (landed; its port is filled here), the notes pack (a turn is a note: the pack that owns
//! turns of talk is not built), a stand-in of `identity.select` (which address speaks: `selector`) and a stand-in of
//! the box (`the_box`, as the browser-automation pack's published names say). The box itself landed at landing 70:
//! `vault_with_the_real_box` puts it in place of the stand-in (`gate.rs` pins what it answers today).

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
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(selector.clone(), selecting)
        .with_pack(boxed.clone(), body)
        .with_pack(pack_linkedin::declaration(), pack_linkedin::body());
    let mut vault = Vault::open(build);
    for declaration in [selector, boxed, pack_channels::declaration(), proofs_test_client::declaration(), pack_linkedin::declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// A rooted vault as [`vault_with`], with the browser-automation pack ITSELF in place of the stand-in box (and the
/// views pack its asks are shown through); no driver is reached: nothing here gets past the look.
pub fn vault_with_the_real_box() -> Vault {
    let (selector, selecting) = selector();
    let build = Build::default()
        .with_pack(pack_channels::declaration(), pack_channels::body())
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(selector.clone(), selecting)
        .with_pack(pack_web_access::declaration(), pack_web_access::body())
        .with_pack(pack_vault_views::declaration(), pack_vault_views::body())
        .with_pack(pack_browser_automation::declaration(), pack_browser_automation::body())
        .with_pack(pack_linkedin::declaration(), pack_linkedin::body());
    let mut vault = Vault::open(build);
    for declaration in [selector, pack_vault_views::declaration(), pack_browser_automation::declaration(), pack_channels::declaration(), proofs_test_client::declaration(), pack_linkedin::declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// The member's seat, opened in the box and named for the LinkedIn address, by the Owner (the member is him here):
/// the address is bound to him first, as his own delegated account.
pub fn a_seat(vault: &mut Vault) -> Id {
    let _: Id = vault.owner(BIND, &(), home());
    let seen: SeatSeen = vault.owner(the_box::OPEN, &None::<Name>, home());
    let set: SeatSet = vault.owner(pack_linkedin::verbs::SEAT_SET, &SeatArgs { identity: identity(), seat: seen.seat }, home());
    assert_eq!(set.seat, seen.seat);
    seen.seat
}

/// A turn: a note with [`WORDS`], written by the Owner. Its key.
pub fn a_turn(vault: &mut Vault, words: &str) -> RowKey {
    let put: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: words.to_string() }, home());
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

/// A stand-in of the pack `identity` (it has landed; its select needs a passport or a relationship that
/// `channels.send` does not name yet, and its bind a provider): `identity.select` answers [`identity`] on LinkedIn
/// and none elsewhere; the stand-in's `identity.bind` (no input) makes [`identity`] the CALLER's own delegated
/// address; `identity.read.own` answers it, in the published forms, only to the person it was bound for.
pub struct Selector(Declaration);

/// The stand-in's bind, and the row that says whom the address speaks for.
pub const BIND: Name = Name::new("identity.bind");
const SPEAKS_FOR: Name = Name::new("identity.address");

pub fn selector() -> (Declaration, Selector) {
    let mut d = Declaration::new(Name::new("identity"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut select = VerbDecl::read(pack_channels::identity::SELECT, Name::new("identity.form.select_args"), Name::new("identity.form.selected"));
    select.place = PlaceFrom::Input;
    let rows = Name::new("identity.rows");
    d.kinds = vec![core_pack_api::rows::store::KindDecl::new(SPEAKS_FOR, SPEAKS_FOR, core_pack_api::rows::store::Shape::Table)];
    d.effects = vec![core_pack_api::EffectDecl { name: rows.clone(), guarded: false }];
    d.verbs = vec![
        select,
        VerbDecl::write(BIND, Name::new("identity.form.bind_args"), Name::new("identity.form.bound"), core_pack_api::decls::checkin::classes::REVERSIBLE_WORK, core_pack_api::Undo::Unstated, &[rows]),
        VerbDecl::read(pack_linkedin::forms::identity::READ_OWN, Name::new("identity.form.read_args"), Name::new("identity.form.read_answer")),
    ];
    d.words.error_words = vec![Name::new("identity.none_fits")];
    // As the real pack's: a member reads their own addresses and selects.
    d.words.role_presets = vec![core_pack_api::RolePreset { role: Name::new("member"), powers: vec![pack_linkedin::forms::identity::READ_OWN, pack_channels::identity::SELECT] }];
    (d.clone(), Selector(d))
}

impl CompiledBody for Selector {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        use pack_linkedin::forms::{AddressSeen, AddressShape, Face, ReadAnswer, Standing, StateSeen};
        let none = || Refusal::new(Name::new("identity.none_fits"), "no address fits");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| none())?;
        let key = RowKey::by_id(SPEAKS_FOR, identity());
        if name == &BIND {
            let batch = core_pack_api::rows::store::Batch::new().put(core_pack_api::rows::store::Draft::of(key, SPEAKS_FOR, cx.place, &cx.for_whom.id));
            return Ok(Answer { output: postcard::to_allocvec(&identity()).expect("plain data"), batch, ..Answer::default() });
        }
        if name == &pack_linkedin::forms::identity::READ_OWN {
            let bound_for = view.get(&key).and_then(|row| row.read::<Id>());
            let seen = AddressSeen {
                identity: identity(),
                platform: pack_linkedin::PACK,
                address: the_box::MEMBER.1.to_string(),
                shape: AddressShape::Delegated,
                face: Face::OwnerAccount,
                speaks_for: cx.for_whom.id,
                facet: None,
                provider: None,
                state: StateSeen::Bound,
                held_back_until: None,
                standing: Standing::Good,
                start_mode: None,
            };
            let own = if bound_for == Some(cx.for_whom.id) { vec![seen] } else { Vec::new() };
            return Ok(Answer { output: postcard::to_allocvec(&ReadAnswer::Addresses(own)).expect("plain data"), ..Answer::default() });
        }
        let args: SelectArgs = postcard::from_bytes(&frame.args).map_err(|_| none())?;
        if args.platform != pack_linkedin::PACK {
            return Err(none());
        }
        let chosen = Selected {
            identity: identity(),
            address: the_box::MEMBER.1.to_string(),
            face: Face::OwnerAccount,
            facet: None,
            pinned: false,
        };
        Ok(Answer { output: postcard::to_allocvec(&chosen).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

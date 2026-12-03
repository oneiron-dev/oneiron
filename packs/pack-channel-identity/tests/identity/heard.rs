//! Sentence 6 by the hearing way. A delivery of `channels` (a plain table read by the readers of its sources) is
//! told to this pack's entry that hears, which writes one signal for the address that spoke.
//!
//! Two vaults. In the first the REAL channels pack stands beside this one with its own test platform: its send is
//! refused today, before any delivery lands (the pin at the end says why). In the second the channels pack's REAL
//! declaration (the kind, its reader rule) carries a body of the tests' own whose `channels.send` writes the
//! delivery row the real send writes, in the publisher's own form and from the same two sources.

#[path = "../../../pack-channels/tests/channels/platform.rs"]
#[allow(dead_code)]
mod platform;

use super::harness::{address, home, login_handle};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordId, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::store::{Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};
use pack_channel_identity::forms::{BindArgs, Changed, ReadAnswer, ReadArgs, SignalSort, Standing};
use pack_channel_identity::verbs;
use pack_channels::forms::{BindArgs as ThreadArgs, Binding, Bound, Delivery, DeliveryState, Route, SendArgs};
use pack_channels::kinds;
use platform::{Service, platform};
use proofs_host::{Build, Vault, done, refused};
use serde::Serialize;

/// The test platform's pack, and the platform's name of the account that speaks there.
const PLATFORM: &str = "chatline";
const ACCOUNT: &str = "agent@platform.example";
const CONTACT: &str = "contact@platform.example";

/// What the tests' own body is told to write: the delivery's number, its turn and thread, who spoke, the state.
type Told = (u8, RowKey, RowKey, Id, DeliveryState, Option<String>);

/// A body of the tests' own under the channels pack's real declaration: every call writes one delivery row.
struct Deliverer(Declaration);

impl CompiledBody for Deliverer {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("channels.unreadable"), "the tests' frame does not read");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        let (n, turn, thread, identity, state, reason): Told = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
        let route = Route { binding: identity, outside: "conversation-1".into(), from: ACCOUNT.into() };
        let delivery = Delivery { turn: turn.clone(), thread: thread.clone(), identity, platform: Name::new(PLATFORM), word: "send".into(), state, service_id: None, reason, route, made_at: cx.at, changed_at: cx.at, about: None, created_a_message: true };
        let kind = self.0.kinds.iter().find(|kind| kind.name == kinds::DELIVERY).expect("the channels pack declares its delivery");
        let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at };
        let draft = Draft::in_form(RowKey::new(kinds::TABLE_DELIVERY, vec![n]), kinds::DELIVERY, frame.place.ok_or_else(unreadable)?, &delivery).map_err(|_| unreadable())?;
        Ok(Answer { batch: core.memory().put_table_row(view, kind, &writer, draft, &[turn, thread])?, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with the identity pack, the notes pack and these packs beside them.
fn vault(beside: Build, declarations: Vec<Declaration>) -> Vault {
    let build = beside.with_pack(pack_channel_identity::declaration(), pack_channel_identity::body()).with_pack(pack_notes::declaration(), pack_notes::body());
    let mut vault = Vault::open(build);
    for declaration in [pack_channel_identity::declaration(), pack_notes::declaration()].iter().chain(&declarations) {
        vault.install(declaration);
    }
    vault
}

/// The Owner binds the account he has at the platform: the address's id.
fn account(vault: &mut Vault) -> Id {
    let bound: Changed = vault.owner(verbs::BIND, &BindArgs { platform: Name::new(PLATFORM), address: ACCOUNT.into(), login: login_handle(ACCOUNT), facet: None }, home());
    bound.identity
}

/// A note of the Owner's at home: a turn, or a row that stands for a thread.
fn note(vault: &mut Vault, words: &str) -> RowKey {
    let put: pack_notes::forms::PutOutput = vault.owner(pack_notes::verbs::PUT, &pack_notes::forms::PutArgs { text: words.into() }, home());
    record_key(RecordId(put.note))
}

/// The frame of a send at home that names the thread's one contact.
fn send_frame<T: Serialize>(args: &T) -> ActInput {
    let recipients = vec![core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: CONTACT.into() }];
    ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), recipients, ..ActInput::default() }
}

fn signals(vault: &mut Vault, identity: Id) -> (usize, usize) {
    match vault.owner(verbs::READ, &ReadArgs::Signals { identity }, home()) {
        ReadAnswer::Signals(seen) => (seen.iter().filter(|signal| signal.sort == SignalSort::Delivery).count(), seen.iter().filter(|signal| signal.sort == SignalSort::Bounce).count()),
        other => panic!("signals are answered as signals: {other:?}"),
    }
}

#[test]
fn deliveries_heard_from_channels_are_written_as_signals_once_each_and_with_the_default_marks_an_address_whose_bounces_pass_20_per_mille_is_constrained() {
    let channels = pack_channels::declaration();
    let mut vault = vault(Build::default().with_pack(channels.clone(), Deliverer(channels.clone())), vec![channels]);
    let identity = account(&mut vault);
    let (turn, thread) = (note(&mut vault, "the heron stands in the reeds at dawn"), note(&mut vault, "a row that stands for the thread"));
    let deliver = |vault: &mut Vault, n: u8, state: DeliveryState, reason: Option<&str>| {
        let told: Told = (n, turn.clone(), thread.clone(), identity, state, reason.map(str::to_owned));
        done(vault.owner_frame(pack_channels::verbs::SEND, send_frame(&told), home()), &pack_channels::verbs::SEND);
    };
    let standing = |vault: &mut Vault| address(vault, None, identity).expect("the address").standing;
    for n in 0..23 {
        deliver(&mut vault, n, DeliveryState::Delivered, None);
    }
    deliver(&mut vault, 23, DeliveryState::Sending, None);
    assert_eq!(signals(&mut vault, identity), (0, 0), "nothing is written before the entry that hears ran");
    vault.ticks(8);
    assert_eq!((signals(&mut vault, identity), standing(&mut vault)), ((23, 0), Standing::New), "each delivery the platform took is one signal; one that is leaving proves nothing yet");
    // The same row, written again in the state its platform's answer proves: heard as a change.
    deliver(&mut vault, 23, DeliveryState::Delivered, None);
    // Nothing was sent (the service holds nothing under the send's key): no evidence about the address.
    deliver(&mut vault, 24, DeliveryState::Failed, Some("not_there"));
    vault.ticks(8);
    assert_eq!((signals(&mut vault, identity), standing(&mut vault)), ((24, 0), Standing::New), "deliveries alone constrain nothing");
    deliver(&mut vault, 25, DeliveryState::Failed, Some("user_gone"));
    vault.ticks(8);
    assert_eq!((signals(&mut vault, identity), standing(&mut vault)), ((24, 1), Standing::Constrained), "1 bounce in 25 sends is 40 per mille: over 20, under 50");
    vault.ticks(8);
    assert_eq!(signals(&mut vault, identity), (24, 1), "told once");
    // The entry that hears is the core's to call: the Owner's own call of it is refused and writes nothing.
    refused(vault.owner_answer(verbs::HEARD, &(), home()));
    assert_eq!(signals(&mut vault, identity), (24, 1), "no call by hand reaches the entry that hears");
}

/// TODAY'S TRUTH, a pin that turns round when the two packs spell one frame: the real channels pack asks
/// `identity.select` with a frame that names the thread's own place and with arguments of two fields; this pack's
/// verb acts at the call's place and reads three. The send is refused before its platform is asked, so no
/// delivery of the real send lands beside this pack.
#[test]
fn today_a_send_of_the_real_channels_pack_beside_this_pack_is_refused_no_identity_and_no_delivery_lands() {
    let (platform_declaration, platform_body) = platform(PLATFORM, Service::Answers);
    let beside = Build::default().with_pack(pack_channels::declaration(), pack_channels::body()).with_pack(platform_declaration.clone(), platform_body);
    let mut vault = vault(beside, vec![pack_channels::declaration(), platform_declaration]);
    let identity = account(&mut vault);
    let thread: Bound = vault.owner(pack_channels::verbs::THREAD_BIND, &ThreadArgs { thread: None, to: Some(Binding { platform: Name::new(PLATFORM), outside: "conversation-1".into() }), contacts: vec![CONTACT.into()] }, home());
    let turn = note(&mut vault, "the heron stands in the reeds at dawn");
    let args = SendArgs { word: "send".into(), thread: thread.thread, turn, about: None, mark: None, take_back: false };
    let refusal = refused(vault.owner_frame(pack_channels::verbs::SEND, send_frame(&args), home()));
    assert_eq!(refusal.word.as_str(), "channels.no_identity", "{refusal:?}");
    assert!(refusal.why.contains("pack.input_frame"), "the frame of identity.select is what is refused: {refusal:?}");
    vault.ticks(8);
    assert_eq!(signals(&mut vault, identity), (0, 0));
    assert!(vault.stored_rows().into_iter().all(|(key, _)| key.table != kinds::TABLE_DELIVERY), "no delivery landed");
}

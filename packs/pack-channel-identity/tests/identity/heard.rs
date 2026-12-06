//! Sentence 6 by the hearing way. A delivery of `channels` (a plain table read by the readers of its sources) is
//! told to this pack's entry that hears, which writes one signal for the address that spoke.
//!
//! Two vaults. In the first the REAL channels pack stands beside this one with its own test platform: its send
//! goes out under the address this pack selects and its delivery is heard. In the second the channels pack's REAL
//! declaration (the kind, its reader rule) carries a body of the tests' own whose `channels.send` writes the
//! delivery row the real send writes, in the publisher's own form and from the same two sources.

#[path = "../../../pack-channels/tests/channels/platform.rs"]
#[allow(dead_code)]
mod platform;

use super::harness::{address, elsewhere, home, login_handle};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordId, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::store::{Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::setting::Value;
use pack_channel_identity::forms::{BindArgs, Changed, PinArgs, Pinned, ReadAnswer, ReadArgs, Relationship, SelectArgs, Selected, SignalSort, Standing};
use pack_channel_identity::{keys, verbs};
use std::collections::BTreeMap;
use pack_channels::forms::{BindArgs as ThreadArgs, Binding, Bound, Delivery, DeliveryState, Route, SendArgs};
use pack_channels::kinds;
use platform::{Service, platform};
use proofs_host::{Build, Vault, done, refused};
use serde::Serialize;

/// The test platform's pack, and the platform's name of the account that speaks there.
const PLATFORM: &str = "chatline";
const ACCOUNT: &str = "agent@platform.example";
const OTHER_ACCOUNT: &str = "second@platform.example";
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
    let build = beside.with_pack(pack_channel_identity::declaration(), pack_channel_identity::body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body());
    let mut vault = Vault::open(build);
    for declaration in [pack_channel_identity::declaration(), proofs_test_client::declaration()].iter().chain(&declarations) {
        vault.install(declaration);
    }
    vault
}

/// The Owner binds an account he has at the platform: the address's id.
fn account(vault: &mut Vault, address: &str) -> Id {
    let bound: Changed = vault.owner(verbs::BIND, &BindArgs { platform: Name::new(PLATFORM), address: address.into(), login: login_handle(address), facet: None }, home());
    bound.identity
}

/// The REAL channels pack and its test platform beside this pack, the Owner's account at the platform, and a
/// thread bound there with its passport on that account: channels names no relationship, so the passport says
/// who speaks.
fn real_channels_with_a_pinned_thread() -> (Vault, Id, RowKey) {
    let (platform_declaration, platform_body) = platform(PLATFORM, Service::Answers);
    let beside = Build::default().with_pack(pack_channels::declaration(), pack_channels::body()).with_pack(platform_declaration.clone(), platform_body);
    let mut vault = vault(beside, vec![pack_channels::declaration(), platform_declaration]);
    let identity = account(&mut vault, ACCOUNT);
    let thread: Bound = vault.owner(pack_channels::verbs::THREAD_BIND, &ThreadArgs { thread: None, to: Some(Binding { platform: Name::new(PLATFORM), outside: "conversation-1".into() }), contacts: vec![CONTACT.into()] }, home());
    let pinned: Pinned = vault.owner(verbs::PIN, &PinArgs { thread: thread.thread.clone(), identity }, home());
    assert_eq!(pinned.identity, identity);
    (vault, identity, thread.thread)
}

/// One send of the real channels body on the thread, of a new turn of the Owner's: done.
fn send(vault: &mut Vault, thread: &RowKey, words: &str) {
    let turn = note(vault, words);
    let args = SendArgs { word: "send".into(), thread: thread.clone(), turn, about: None, mark: None, take_back: false };
    done(vault.owner_frame(pack_channels::verbs::SEND, send_frame(&args), home()), &pack_channels::verbs::SEND);
}

/// The frame of a select that names `place`.
fn select_frame<T: Serialize>(args: &T, place: core_pack_api::rows::scope::Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// A note of the Owner's at home: a turn, or a row that stands for a thread.
fn note(vault: &mut Vault, words: &str) -> RowKey {
    let put: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: words.into() }, home());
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
    let identity = account(&mut vault, ACCOUNT);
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

/// Sentence 6 through the base host, with the REAL channels pack beside this one: its send asks
/// `identity.select` with a frame that names the thread's own place and with arguments of two fields (no
/// relationship), and the thread's passport answers who speaks. One delivery lands, this pack hears it and writes
/// one signal. A frame that names another place than the thread's own is refused: a caller chooses no place.
#[test]
fn a_send_of_the_real_channels_pack_goes_out_under_the_address_this_pack_selects_one_delivery_lands_and_is_heard_as_one_signal_and_a_frame_naming_another_place_is_refused() {
    let (mut vault, identity, thread) = real_channels_with_a_pinned_thread();
    // The bytes channels writes, two fields, in a frame that names the thread's own place: read as no relationship.
    let two_fields = (thread.clone(), Name::new(PLATFORM));
    let chosen: Selected = postcard::from_bytes(&done(vault.owner_frame(verbs::SELECT, select_frame(&two_fields, home()), home()), &verbs::SELECT).0).expect("the selection's answer");
    assert_eq!((chosen.identity, chosen.address.as_str(), chosen.pinned), (identity, ACCOUNT, true));
    // Another place than the thread's own, in the frame: refused, at whichever place the call is made.
    for at in [home(), elsewhere()] {
        let other = refused(vault.owner_frame(verbs::SELECT, select_frame(&two_fields, elsewhere()), at));
        assert_eq!(other.word.as_str(), "pack.input_frame", "{other:?}");
    }
    // Two fields and a byte more are not the arguments: nothing past the last field is read over.
    let longer = (thread.clone(), Name::new(PLATFORM), None::<Relationship>, 0u8);
    assert_eq!(refused(vault.owner_frame(verbs::SELECT, select_frame(&longer, home()), home())).word, pack_channel_identity::words::UNREADABLE);
    send(&mut vault, &thread, "the heron stands in the reeds at dawn");
    vault.ticks(8);
    assert_eq!(signals(&mut vault, identity), (1, 0), "the delivery its platform took is heard as one signal");
    vault.ticks(8);
    assert_eq!(signals(&mut vault, identity), (1, 0), "told once");
    assert_eq!(vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_DELIVERY).count(), 1, "one delivery landed");
}

/// Sentence 2's send, through the base host with the real channels pack: after the rule row is changed to name
/// the Owner's other account, a send on the same thread still goes under the passport's address.
#[test]
fn after_the_rule_row_is_changed_a_send_of_the_real_channels_pack_on_the_same_thread_goes_under_the_passports_address() {
    let (mut vault, identity, thread) = real_channels_with_a_pinned_thread();
    send(&mut vault, &thread, "the heron stands in the reeds at dawn");
    let other = account(&mut vault, OTHER_ACCOUNT);
    let named = [("id", "builtin.work_deal"), ("relationship", "work_deal"), ("face", "owner_account"), ("platform", PLATFORM), ("address", OTHER_ACCOUNT)];
    let rule = Value::List(vec![Value::Map(named.into_iter().map(|(name, word)| (name.to_owned(), Value::Text(word.to_owned()))).collect::<BTreeMap<_, _>>())]);
    done(vault.set(None, keys::SELECT_RULES, rule), &setting_verbs::SET);
    // The changed row is in force: on a thread with no passport it names the other account.
    let fresh = note(&mut vault, "a row that stands for another thread");
    let asked = SelectArgs { thread: fresh, platform: Name::new(PLATFORM), relationship: Some(Relationship::WorkDeal) };
    let by_the_row: Selected = postcard::from_bytes(&done(vault.owner_frame(verbs::SELECT, select_frame(&asked, home()), home()), &verbs::SELECT).0).expect("the selection's answer");
    assert_eq!((by_the_row.identity, by_the_row.pinned), (other, false));
    send(&mut vault, &thread, "the heron lifts at the first light");
    vault.ticks(8);
    assert_eq!((signals(&mut vault, identity), signals(&mut vault, other)), ((2, 0), (0, 0)), "both sends went under the passport's address");
}

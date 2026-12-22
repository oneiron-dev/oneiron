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

use super::harness::{home, login_handle};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::{RowKey};
use core_pack_api::{ActInput, Declaration};
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::setting::Value;
use pack_channel_identity::forms::{BindArgs, Changed, PinArgs, Pinned, ReadAnswer, ReadArgs, Relationship, SelectArgs, Selected, SignalSort};
use pack_channel_identity::{keys, verbs};
use std::collections::BTreeMap;
use pack_channels::forms::{BindArgs as ThreadArgs, Binding, Bound, SendArgs};
use platform::{Service, platform};
use proofs_host::{Build, Vault, done};
use serde::Serialize;

/// The test platform's pack, and the platform's name of the account that speaks there.
const PLATFORM: &str = "chatline";
const ACCOUNT: &str = "agent@platform.example";
const OTHER_ACCOUNT: &str = "second@platform.example";
const CONTACT: &str = "contact@platform.example";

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

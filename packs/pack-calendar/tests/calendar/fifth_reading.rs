//! The doors of the fifth reading's lines: a pulled revision is settled only on Memory's own verdict, one tick
//! after its pull; the pack's Grant and mail's verbs; the invitation's retire and its marks; an account's id.

use crate::set_up::*;
use crate::wire_filler::{Far, SET};
use core_pack_api::base::fingerprint::Id;
use pack_calendar::forms::{ReviewList, ReviewRef};
use pack_calendar::verbs;
use proofs_host::Vault;

const UID: &str = "delegated-0001@example.com";

/// What the far calendar holds of the one event from now on: its words, and the service's revision of it.
fn far_says(vault: &mut Vault, summary: &str, mark: &str) {
    let resources = vec![(format!("/calendars/team-0001/{UID}.ics"), format!("\"etag-{mark}\""), resource(UID, summary, "20260312T090000Z", "20260312T100000Z"))];
    let _: Far = owner(vault, SET, &Far { login_refused: false, resources });
}

fn review(vault: &mut Vault) -> ReviewList {
    owner(vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() })
}

/// A member sets the import Setting at the account's row under a Grant of the Owner's that names the key. The
/// Setting then reads as set; Memory counts only the Owner's own set.
fn a_member_sets_the_import_setting(vault: &mut Vault, account: Id) {
    use core_gate::CallAnswer;
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET as SET_A_KEY, SET_AT_ROW};
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_calendar::{keys, kinds};
    let member = vault.let_in("a member with the key", Some(home()));
    vault.give(Holder::person(member.person), None, &[SET_A_KEY, proofs_host::setting_key_power(&keys::IMPORT_SETTLES).expect("the power of a key")], Reach::At(home()));
    let admission = RowSlotValue { at: RowSlot { key: keys::IMPORT_SETTLES, kind: kinds::ACCOUNT, row: core_pack_api::rows::store::RowKey::by_id(kinds::ACCOUNT, account), person: None }, value: core_pack_api::decls::setting::Value::Bool(true) };
    match vault.call_as(&member.key, SET_AT_ROW, &admission, home()) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks(8);
        }
        other => panic!("the member's set under a Grant that names the key: {other:?}"),
    }
}

/// The fifth reading's HIGH (the open half of the need CAL-N6). The import Setting reads as set also where a
/// member set it under a Grant that names the key, and Memory counts only the Owner's own set. A pull settles
/// nothing on the Setting's value: the revision LANDS WAITING, the event keeps its words and its believed facts,
/// and the pack's own work at the next tick settles only what Memory approved. Here Memory holds the claims as
/// proposed: the revision stays waiting, the review names it, and a decline leaves no word and no byte of it.
#[test]
fn under_an_import_setting_that_a_member_set_a_pulled_revision_waits_the_event_keeps_its_believed_facts_the_review_names_it_and_a_decline_leaves_nothing_of_it() {
    let (mut vault, account) = opened_with_an_account();
    // The event stands admitted: pulled with no admission and settled by the Owner.
    far_says(&mut vault, "the first words", "a");
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let event = event_of(UID);
    let before = read(&mut vault, event);
    assert!(before.summary == "the first words" && !before.proposed && before.passports.len() == 1 && before.passports[0].admitted, "{before:?}");
    a_member_sets_the_import_setting(&mut vault, account);
    far_says(&mut vault, "words nobody admitted", "b");
    pull(&mut vault, account);
    vault.ticks(8);
    let waits = read(&mut vault, event);
    assert_eq!((waits.summary.as_str(), waits.proposed, waits.status), ("the first words", true, before.status), "the event keeps its words while the revision waits: {waits:?}");
    let believed: Vec<_> = waits.passports.iter().filter(|passport| passport.admitted).collect();
    assert!(believed.len() == 1 && believed[0].present && believed[0].content_hash == before.passports[0].content_hash, "the believed passport stands: {waits:?}");
    assert_eq!(review(&mut vault).events, vec![event], "the review names the revision that waits");
    assert_eq!(settle_as(&mut vault, TEAM, false).events, 1);
    let after = read(&mut vault, event);
    assert_eq!((after.summary.as_str(), after.proposed, after.passports.len()), ("the first words", false, 1), "{after:?}");
    assert!(after.passports[0].admitted && after.passports[0].content_hash == before.passports[0].content_hash, "{after:?}");
    let rows: Vec<String> = vault.tables_holding(b"words nobody admitted").into_iter().filter(|table| table.starts_with("calendar.") || table.starts_with("memory.")).collect();
    vault.reopen();
    let bytes = vault.large_bytes_holding(b"words nobody admitted");
    vault.reopen();
    assert!(rows.is_empty() && bytes.is_empty(), "the declined revision left a word or a byte: rows {rows:?}, large bytes {bytes:?}");
}

/// Sentence 4 under the Owner's ruling (a connected and admitted calendar's events come in with no OK for each):
/// from an account the Owner admitted HIMSELF, a pulled revision waits inside the pull's act (the verdict is not
/// known there) and is settled by the pack's own work at the next tick, on Memory's verdict: no ask, and no
/// settle by a person. A newer revision takes the same route, and the facts of the one before are closed then.
#[test]
fn from_an_account_the_owner_admitted_himself_a_pulled_revision_is_settled_at_the_next_tick_with_no_ask_and_no_settle_by_a_person() {
    let (mut vault, account) = opened_with_an_account();
    admit(&mut vault, account);
    far_says(&mut vault, "the first words", "a");
    let pulled = pull(&mut vault, account);
    assert_eq!((pulled.import.landed, pulled.import.proposed), (1, 1), "the revision lands waiting: {pulled:?}");
    let event = event_of(UID);
    let waits = read(&mut vault, event);
    assert!(waits.proposed && waits.summary.is_empty(), "inside the pull's act nothing of the revision is published: {waits:?}");
    vault.ticks(8);
    let seen = read(&mut vault, event);
    assert_eq!((seen.summary.as_str(), seen.proposed), ("the first words", false), "the tick settled it: {seen:?}");
    assert!(seen.passports.len() == 1 && seen.passports[0].admitted, "{seen:?}");
    assert!(review(&mut vault).events.is_empty(), "nothing waits for a person");
    far_says(&mut vault, "the second words", "b");
    pull(&mut vault, account);
    assert_eq!(read(&mut vault, event).summary, "the first words", "until the tick the event stands as the admitted revision set it");
    vault.ticks(8);
    let moved = read(&mut vault, event);
    assert_eq!((moved.summary.as_str(), moved.proposed, moved.passports.len()), ("the second words", false, 1), "{moved:?}");
    assert!(review(&mut vault).events.is_empty());
}

/// A body of the pack under a declaration that differs from the pack's own in its Grant only.
struct Reduced<B>(B, core_pack_api::Declaration);

impl<B: core_pack_api::CompiledBody> core_pack_api::CompiledBody for Reduced<B> {
    fn pin(&self) -> core_pack_api::Pin {
        self.1.pin()
    }
    fn call(&self, name: &core_pack_api::base::register::Name, cx: &core_pack_api::ActContext, view: &dyn core_pack_api::rows::store::View, input: &[u8], core: &dyn core_pack_api::CoreCalls) -> Result<core_pack_api::Answer, core_pack_api::base::register::Refusal> {
        self.0.call(name, cx, view, input, core)
    }
    fn hook(&self, hook: &core_pack_api::base::register::Name, cx: &core_pack_api::ActContext, view: &dyn core_pack_api::rows::store::View, point: &core_pack_api::HookPoint) -> Result<Vec<core_pack_api::HookOutcome>, core_pack_api::base::register::Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

/// What the Gate asks of the pack's own Grant for the invitation's nested send (the fifth run's piece B). The
/// pack is installed with `mail.message.send` taken OUT of the Grant it asks for, and nothing else changed. The
/// Owner's OWN invitation, approved by him, then does not reach mail's send: the Gate asks every holder on the way
/// of a nested call for the verb's power, the pack among them, and answers `grant.missing_power`. So the brief's
/// invitation ("calls mail's send verb") cannot run unless the pack's Grant names mail's send.
#[test]
fn with_mails_send_taken_out_of_the_packs_own_grant_the_owners_own_invitation_is_refused_for_the_missing_power_and_no_send_is_asked() {
    use core_gate::CallAnswer;
    use core_pack_api::{ActInput, Recipient, RecipientRole};
    use pack_calendar::forms::{InviteArgs, mail};
    use pack_calendar::{body, declaration, keys, words};
    use proofs_host::{Build, refused};
    let mut reduced = declaration();
    assert!(reduced.grant_asked.powers.remove(&mail::MESSAGE_SEND), "the pack's own Grant names mail's send");
    let mut vault = Vault::open(Build::default().with_pack(reduced.clone(), Reduced(body(), reduced.clone())).with_pack(pack_mail::declaration(), pack_mail::body()));
    vault.install(&reduced);
    vault.install(&pack_mail::declaration());
    let login = Id::of(core_pack_api::base::fingerprint::Purpose::new("calendar.door_test"), &[b"stand-in-login-handle-0001"]);
    let connected: pack_mail::forms::AccountSeen = owner(&mut vault, pack_mail::verbs::ACCOUNT_CONNECT, &pack_mail::forms::ConnectArgs { address: "organiser@example.com".to_owned(), service: pack_mail::SERVICE_GMAIL, login });
    let made = put(&mut vault, &timed("planning-0005@example.com", "planning of the quarter", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    let version = read(&mut vault, made.event).version;
    let off = vault.set(None, keys::INVITE_REQUIRES_AGREEMENT, core_pack_api::decls::setting::Value::Bool(false));
    vault.done_or_confirmed(off, &core_pack_api::base::register::Name::new("setting.set"));
    vault.never_ask_for_reversible_work();
    let args = InviteArgs { event: made.event, version, mail_account: connected.account, cancel: false };
    let asked = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), recipients: vec![Recipient { role: RecipientRole::To, address: "guest@example.org".to_owned() }], ..ActInput::default() };
    let refusals = match vault.owner_frame(verbs::INVITE_SEND, asked, home()) {
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks_and_refusals(8).1
        }
        other => vec![refused(other)],
    };
    assert!(refusals.len() == 1 && refusals[0].word == words::MAIL_REFUSED && refusals[0].why.contains("mail.message.send was refused with grant.missing_power"), "the Gate's word for the nested send: {refusals:?}");
    assert!(vault.open_asks().is_empty(), "no send of mail's is asked: {:?}", vault.open_asks());
}

/// The fifth reading's line on an account's id: a location WITHOUT a scheme is refused also on a host with no dot
/// (told by its port) and with a user part before the host, and no stored row holds it. A connector's own id with
/// a colon or a slash in it, and no port and no user part, is taken.
#[test]
fn a_location_without_a_scheme_on_a_host_with_no_dot_or_with_a_user_part_is_refused_as_an_accounts_id() {
    use pack_calendar::forms::{AccountArgs, AccountSeen};
    use pack_calendar::words;
    let (mut vault, _account) = opened_with_an_account();
    let named = |system: &str, calendar: &str| AccountArgs { connector: crate::wire_filler::FILLER, system: system.to_owned(), calendar: calendar.to_owned(), read_only: true, own_address: None };
    for (system, calendar) in [("caldav:other-0001", "localhost:8080/feeds/stand-in-token-0006"), ("caldav:other-0001", "reader@cal.example.com/stand-in-token-0007"), ("feeds:8443/stand-in-token-0008", "/calendars/other-0001/")] {
        assert_eq!(proofs_host::refused(vault.owner_answer(verbs::ACCOUNT_ATTACH, &named(system, calendar), home())).word, words::BAD_VALUE, "{system} {calendar}");
    }
    for secret_shaped in [&b"stand-in-token-0006"[..], b"stand-in-token-0007", b"stand-in-token-0008"] {
        let holding = vault.tables_holding(secret_shaped);
        vault.reopen();
        assert!(holding.is_empty(), "{:?} of a refused attach is stored in {holding:?}", String::from_utf8_lossy(secret_shaped));
    }
    let taken: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &named("caldav:minted-0002", "team:shared/2026"));
    assert!(taken.attached, "an id with a colon and a slash, no port and no user part, is a connector's opaque id");
}

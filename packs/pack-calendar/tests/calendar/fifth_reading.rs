//! The doors of the fifth reading's lines: a pulled revision is settled only on Memory's own verdict, one tick
//! after its pull; the pack's Grant and mail's verbs; the invitation's retire and its marks; an account's id.

use crate::set_up::*;
use core_pack_api::base::fingerprint::Id;
use pack_calendar::forms::{ReviewList, ReviewRef};
use pack_calendar::verbs;
use proofs_host::Vault;

const UID: &str = "delegated-0001@example.com";

fn review(vault: &mut Vault) -> ReviewList {
    owner(vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() })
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

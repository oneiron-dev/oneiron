//! Gate sentence 8 through the real send verb of the landed mail pack, `mail.message.send`, and the hook's waits.
//! What left is counted at the mail pack's stand-in service; what the hook noted is counted in every stored row.

use crate::mail_harness::{self as mail, KEPT, Mailbox};
use crate::{all_day_members, set_window_at};
use core_gate::core_body::part_a::pack::CatalogueAnswer;
use core_pack_api::base::fingerprint::Id;
use core_grant::words::MISSING_POWER;
use core_pack_api::base::register::Name;
use core_pack_api::{ActInput, NameTable};
use core_secret::KeyHandle;
use core_secret::broker::Placement;
use pack_delivery_policy::{HOOK_BEFORE_SEND, PACK, body, declaration, keys, sends};
use proofs_host::{Build, decode, done, refused};

/// Mail installed, its account connected, and this pack installed beside it, each with the core's own verbs.
fn with_mail_and_delivery() -> mail::Vault {
    let mut vault = mail::Vault::open_beside(Mailbox::with(&[]), Build::default().with_pack(declaration(), body()));
    vault.install();
    vault.vault_mut().install(&declaration());
    vault.connect(Placement::BearerHeader, KEPT);
    vault
}

/// The rows that hold the sentence the hook wrote before this mend on a send it judged held (not the word: the stored
/// declaration lists the word), counted
/// over every stored row (a close, then the vault opened again).
fn rows_holding_the_note(vault: &mut mail::Vault) -> usize {
    let note = format!("{} holds this send", keys::WINDOW);
    let rows = vault.tables_holding(note.as_bytes()).len();
    vault.reopen();
    rows
}

/// The Owner drafts one message and asks for its send (his own send goes with no ask), then the ticks that take it
/// to the service.
fn owner_sends(vault: &mut mail::Vault, subject: &str) {
    let draft = vault.draft(None, None, "bob@example.org", subject, "See you at the lake.");
    done(vault.send(None, &draft), &pack_mail::verbs::MESSAGE_SEND);
    vault.ticks(6);
}

/// The stranger, who holds no power of `mail.message.send`, asks for the Owner's draft to be sent: the Gate's word.
fn stranger_is_refused(vault: &mut mail::Vault, stranger: KeyHandle, subject: &str) -> Name {
    let draft = vault.draft(None, None, "bob@example.org", subject, "A stranger asks for this send.");
    refused(vault.send(Some(stranger), &draft)).word
}

/// Gate sentence 8, the half that can be proved today: the hook grants nothing (a send the Gate refuses stays refused,
/// pack on and pack off), and with the pack off a send goes as the Gate allows. That the hook was asked with the pack
/// on has no witness yet: the hook writes nothing today (G182) and no receipt names the hooks an act ran (NOTES.md).
#[test]
fn the_hook_grants_nothing_a_refused_send_stays_refused_and_with_the_pack_off_a_send_goes_as_the_gate_allows() {
    let mut vault = with_mail_and_delivery();
    let stranger = vault.let_in("stranger", None);
    assert_eq!(stranger_is_refused(&mut vault, stranger, "Not yours"), MISSING_POWER, "the Gate's own word, pack on");
    owner_sends(&mut vault, "Pack on");
    assert_eq!(vault.sends_seen(), 1, "the Owner's send went as the Gate allowed; nothing left for the stranger");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    owner_sends(&mut vault, "Pack switched off");
    assert_eq!(vault.sends_seen(), 2, "with the pack off the send goes as the Gate allows");
    assert_eq!(stranger_is_refused(&mut vault, stranger, "Still not yours"), MISSING_POWER, "the Gate's own word, pack off");
    assert_eq!(vault.sends_seen(), 2, "a refused send stays refused with the pack off");
}

/// Old `outbound/window_door.rs`, the frozen ambient set (`"email" => verb == "send"`): an email send is ambient. Inside
/// the Owner's window that holds every minute it goes, and no stored row notes a hold.
#[test]
fn an_email_send_is_ambient_inside_a_window_it_goes_with_no_note_of_a_hold() {
    let mut vault = with_mail_and_delivery();
    let owner: Id = vault.owner_person().into();
    set_window_at(&mut vault, owner, all_day_members());
    owner_sends(&mut vault, "Inside the window");
    assert_eq!((vault.sends_seen(), rows_holding_the_note(&mut vault)), (1, 0), "the email went, and no row notes a hold");
}

/// The hook on `channels.send` waits for the channels pack, which is not built: the install is taken without it and
/// its answer names what waits (and nothing of mail, which is installed).
#[test]
fn the_install_is_taken_without_the_channels_pack_and_names_the_send_verb_that_waits() {
    let mut vault = mail::Vault::open_beside(Mailbox::with(&[]), Build::default().with_pack(declaration(), body()));
    vault.install();
    let frame = ActInput { args: declaration().encode(), ..ActInput::default() };
    let answer: CatalogueAnswer = decode(&done(vault.owner_frame(core_pack::verbs::INSTALL, frame, core_vault::log::log_place()), &core_pack::verbs::INSTALL).0);
    let waits: Vec<_> = answer.waits.iter().map(|w| (matches!(w.table, NameTable::Verb), w.name.clone(), w.by.clone())).collect();
    assert_eq!(waits, vec![(true, sends::CHANNELS_SEND, HOOK_BEFORE_SEND)]);
}

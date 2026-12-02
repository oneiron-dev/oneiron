//! Gate sentence 8 through the real send verb of the landed mail pack, `mail.message.send`, and the hook's waits.
//! What left is counted at the mail pack's stand-in service; what the hook noted is counted in every stored row.

use crate::mail_harness::{self as mail, KEPT, Mailbox};
use crate::{all_day_members, set_window_at};
use core_gate::core_body::part_a::pack::CatalogueAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::{ActInput, NameTable};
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

/// The rows that hold the hook's note (its sentence, not its word: the stored declaration lists the word), counted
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

#[test]
fn the_hook_grants_nothing_a_refused_send_stays_refused_and_with_the_pack_off_a_send_goes_as_the_gate_allows() {
    let mut vault = with_mail_and_delivery();
    let stranger = vault.let_in("stranger", None);
    let draft = vault.draft(None, None, "bob@example.org", "Not yours", "A stranger asks for this send.");
    let refusal = refused(vault.send(Some(stranger), &draft));
    assert!(!refusal.word.as_str().starts_with("delivery."), "refused by the Gate on mail.message.send, not by this pack: {refusal:?}");
    assert_eq!(vault.sends_seen(), 0, "nothing left for the stranger");

    // With the pack on and no window, the hook lets the Owner's send go and notes nothing.
    owner_sends(&mut vault, "No window");
    assert_eq!((vault.sends_seen(), rows_holding_the_note(&mut vault)), (1, 0), "one send, no note");

    // With his window holding every minute, the hook notes the hold on that send; it cannot hold it (G181).
    let owner: Id = vault.owner_person().into();
    set_window_at(&mut vault, owner, all_day_members());
    owner_sends(&mut vault, "Inside the window");
    let noted = rows_holding_the_note(&mut vault);
    assert_eq!(vault.sends_seen(), 2, "the send went as the Gate allowed");
    assert!(noted > 0, "a send the window holds is noted, unlike one it lets go");

    // Switched off, the pack judges nothing: the send goes as the Gate allows and no new row holds the note.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    owner_sends(&mut vault, "Pack switched off");
    assert_eq!((vault.sends_seen(), rows_holding_the_note(&mut vault)), (3, noted), "one more send, the same count of notes");
    let draft = vault.draft(None, None, "bob@example.org", "Still not yours", "A stranger asks again.");
    let refusal = refused(vault.send(Some(stranger), &draft));
    assert!(!refusal.word.as_str().starts_with("delivery."), "{refusal:?}");
    assert_eq!(vault.sends_seen(), 3, "a refused send stays refused with the pack off");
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

//! One test per sentence of the gate (the brief's section 6) that passes on the core as it stands, named as the
//! sentence. Sentences 4 (the launcher's power taken back: need G12) and the second half of 6 (the outsider's
//! signed link: need G24) are NOT PASSED and have no test.

use crate::mail::home;
use crate::set_up::*;
use core_pack_api::decls::checkin::classes;
use pack_crm::forms::*;
use pack_crm::{verbs, words};

/// Sentence 3. A launched campaign's due step sends exactly one message through the send verb of `mail`, with the
/// copy that was reviewed; after a close, a reopen and a tick still one.
#[test]
fn a_launched_campaigns_due_step_sends_exactly_one_message_through_mails_send_verb_with_the_reviewed_copy_and_after_a_close_a_reopen_and_a_tick_still_one() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 0, true);
    assert_eq!(crm.launch(campaign).state, CampaignState::Launched);
    let enrolled = crm.enroll(campaign, person);
    assert_eq!((enrolled.state, enrolled.armed), (MemberStateSeen::Enrolled, 1), "a new member of a launched campaign is due its first step");
    // The entry's firing hands the step to mail. Under the default asking policy the pack's own job is asked of
    // the Owner twice, by mail's own verbs: once for the draft (reversible work of a pack with no person), once
    // for the send. Nothing leaves before the send's yes.
    let receipts = crm.vault.ticks(6);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::STEP_DUE), "the due entry fired: {receipts:?}");
    let asked = crm.answer_every_ask();
    assert_eq!(asked, vec![classes::REVERSIBLE_WORK, classes::OUTBOUND_SEND], "mail's draft, then mail's send, each asked once");
    assert_eq!(crm.sent(), 1, "exactly one message left, counted at the far side");
    let message = crm.vault.sent(0);
    // The message is read as mail (its body left encoded): the reviewed copy between the marking and the way out.
    let expected = format!("{MARKING}\n\n{STEP_WORDS}\n\nIf you would rather not hear from me again, reply STOP to {OWN_ADDRESS} and I will not write to you again.\n{POSTAL}");
    assert_eq!(message.text.replace("\r\n", "\n").trim_end(), expected, "the reviewed copy, the way out and the postal line left");
    assert_eq!(message.to, vec![CONTACT.to_string()], "to the member's own address");
    assert_eq!(message.subject, SUBJECT);
    // A close, a reopen and more ticks: still one.
    crm.vault.reopen();
    crm.vault.ticks(6);
    assert_eq!((crm.sent(), crm.vault.sends_seen()), (1, 1), "after a close, a reopen and a tick still one");
    // The entry is settled from mail's own row, by the person's own call for the same entry: it sends nothing.
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&StepSendArgs { campaign, person, step }).expect("plain data"), recipients: to(CONTACT), ..Default::default() };
    let settled: StepSent = done_as(crm.vault.owner_frame(verbs::STEP_SEND, frame, home()));
    assert_eq!(settled.state, EntryState::Sent, "sent, as mail's own row proves it");
    crm.vault.ticks(4);
    assert_eq!(crm.sent(), 1, "a spent entry sends nothing");
    let entries = crm.entries();
    assert!(entries.len() == 1 && entries[0].state == EntryState::Sent, "{entries:?}");
    let _ = words::SENT;
}

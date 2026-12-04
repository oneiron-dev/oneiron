//! This crate's copies of other packs' forms, compared byte for byte with the landed packs' own (the guide's
//! mistake 15): one request and one answer of each verb the pack calls, and the row it reads of `saved-query`.
//! What every pack owes beside its gate is in `gate.rs`: installed and used with no step by hand (every test's
//! set-up), a close and a reopen with the same result once (sentence 3), the second reader (sentence 7), the
//! erase with the body switched off (sentence 8).

use crate::set_up::id;
use core_pack_api::rows::store::{Draft, RowKey};
use core_pack_api::{Recipient, RecipientRole};
use pack_crm::forms::leans as copied;

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

#[test]
fn the_copies_of_saved_querys_mails_and_compliances_forms_write_the_bytes_those_packs_write() {
    use pack_compliance::forms as compliance;
    use pack_mail::forms as mail;
    use pack_saved_query::forms as saved_query;
    // saved-query: the change record as stored by name, and the arguments of its read.
    let place = crate::mail::home();
    let decided = vec![(RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id("a row")), 1u8, place)];
    let theirs = saved_query::Change { id: id("change"), query: id("query"), entity: id("entity"), epoch: id("epoch"), transition: saved_query::Transition::Left, cause: saved_query::Cause::Scope, version: 3, detected_at: 99, decided_by: decided.clone() };
    let ours = copied::Change { id: id("change"), query: id("query"), entity: id("entity"), epoch: id("epoch"), transition: copied::Transition::Left, cause: copied::Cause::Scope, version: 3, detected_at: 99, decided_by: decided };
    assert_eq!(bytes(&ours), bytes(&theirs), "Change");
    let key = RowKey::new(pack_saved_query::kinds::CHANGE, b"k".to_vec());
    let stored = |draft: Result<Draft, _>| draft.ok().map(|draft: Draft| draft.body);
    assert_eq!(stored(Draft::in_form(key.clone(), pack_saved_query::kinds::CHANGE, place, &ours)), stored(Draft::in_form(key, pack_saved_query::kinds::CHANGE, place, &theirs)), "Change, in its stored form by name");
    assert_eq!(bytes(&copied::ChangesArgs { query: id("query"), entity: None, after: Some((id("a"), id("b"), id("c"))), limit: 0 }), bytes(&saved_query::ChangesArgs { query: id("query"), entity: None, after: Some((id("a"), id("b"), id("c"))), limit: 0 }), "ChangesArgs");
    assert_eq!(pack_crm::declaration().hears, vec![pack_saved_query::kinds::CHANGE, pack_mail::kinds::OUTGOING], "the kinds heard: saved-query's change record and mail's outgoing row");
    // mail: its stored outgoing row, read by its first fields as the hearing reads it.
    let row = pack_mail::forms::OutgoingRow { account: id("account"), login: id("login"), revision: 2, draft: id("draft"), answers: None, state: pack_mail::forms::OutgoingState::Failed, sent_under: Some((id("act"), 1)), message_id: Some("<m-0001@example.org>".into()), provider_id: None, provider_thread: None, failed_with: Some(core_pack_api::base::register::Name::new("mail.stand_in_failure")), settled_at: None };
    let head: copied::OutgoingRowHead = postcard::from_bytes(&bytes(&row)).expect("the first fields read");
    assert_eq!(head, copied::OutgoingRowHead { account: id("account"), login: id("login"), revision: 2, draft: id("draft"), answers: None, state: copied::OutgoingState::Failed }, "OutgoingRow");

    // compliance: the judge's request and answer, and the JSON values of its claims on a person.
    let facts = compliance::BasisFacts { recorded: true, explicit_opt_in: true, no_objection: true, ..Default::default() };
    let our_facts = copied::BasisFacts { recorded: true, explicit_opt_in: true, no_objection: true, ..Default::default() };
    let publication = compliance::PublicationFacts { published_by_receiver: true, in_course_of_business: false, no_marketing_statement_attached: true };
    let our_publication = copied::PublicationFacts { published_by_receiver: true, in_course_of_business: false, no_marketing_statement_attached: true };
    let asked = compliance::JudgeArgs { channel: "email".into(), sender: compliance::SenderFacts { sender_identity_present: true, physical_address_present: false, optout_mechanism_present: true, commercial_marking_present: false }, receivers: vec![compliance::ReceiverFacts { places: vec![compliance::PlaceObservation { place: "UK".into(), observed_at: 7, per_mille: 900 }], legal_form: Some("corporate".into()), list_source: None, publication: Some(publication), basis: facts }] };
    let our_asked = copied::JudgeArgs { channel: "email".into(), sender: copied::SenderFacts { sender_identity_present: true, physical_address_present: false, optout_mechanism_present: true, commercial_marking_present: false }, receivers: vec![copied::ReceiverFacts { places: vec![copied::PlaceObservation { place: "UK".into(), observed_at: 7, per_mille: 900 }], legal_form: Some("corporate".into()), list_source: None, publication: Some(our_publication), basis: our_facts }] };
    assert_eq!(bytes(&our_asked), bytes(&asked), "JudgeArgs");
    let rule = compliance::RuleRef { place: "UK".into(), channel: "email".into(), kind: compliance::RuleKind::OptoutMechanism };
    let answered = compliance::Verdicts { verdicts: vec![compliance::Verdict { place_judged: "UK".into(), bound: vec![rule.clone()], asks: vec![compliance::Finding { reason: compliance::AskReason::NoRecordedOptIn, rule: Some(rule) }] }] };
    let read: copied::Verdicts = postcard::from_bytes(&bytes(&answered)).expect("compliance's verdicts read as the copy");
    assert_eq!(bytes(&read), bytes(&answered), "Verdicts");
    assert_eq!(read.verdicts[0].asks[0].reason, copied::AskReason::NoRecordedOptIn);
    let basis = compliance::BasisValue { channel: "email".into(), facts, legal_form: Some("corporate".into()), list_source: Some("double_opt_in".into()), publication: Some(publication) };
    let our_basis: copied::BasisValue = serde_json::from_str(&serde_json::to_string(&basis).expect("JSON")).expect("compliance's basis reads as the copy");
    assert_eq!(serde_json::to_string(&our_basis).expect("JSON"), serde_json::to_string(&basis).expect("JSON"), "BasisValue");
    let observed = compliance::PlaceValue { place: "UK".into(), per_mille: 1000 };
    let our_place: copied::PlaceValue = serde_json::from_str(&serde_json::to_string(&observed).expect("JSON")).expect("compliance's place reads as the copy");
    assert_eq!((our_place.place.as_str(), our_place.per_mille), ("UK", 1000), "PlaceValue");
    assert_eq!((pack_compliance::kinds::BASIS.as_str(), pack_compliance::kinds::PLACE.as_str(), pack_compliance::verbs::JUDGE.as_str()), ("compliance.basis", "compliance.place", "compliance.judge"));

    // mail: the draft, its head, the send, the account list.
    let recipients = vec![Recipient { role: RecipientRole::To, address: "lead-7f3a@example.org".into() }];
    assert_eq!(bytes(&copied::DraftArgs { outgoing: None, account: id("account"), recipients: recipients.clone(), subject: "s".into(), text: "t".into(), answers: None }), bytes(&mail::DraftArgs { outgoing: None, account: id("account"), recipients, subject: "s".into(), text: "t".into(), answers: None }), "DraftArgs");
    assert_eq!(bytes(&copied::DraftOutput { outgoing: id("o"), revision: 2 }), bytes(&mail::DraftOutput { outgoing: id("o"), revision: 2 }), "DraftOutput");
    assert_eq!(bytes(&copied::OutgoingRef { outgoing: id("o") }), bytes(&mail::OutgoingRef { outgoing: id("o") }), "OutgoingRef");
    assert_eq!(bytes(&copied::SendArgs { outgoing: id("o"), version: id("v"), draft_version: id("d") }), bytes(&mail::SendArgs { outgoing: id("o"), version: id("v"), draft_version: id("d") }), "SendArgs");
    for (ours, theirs) in [(copied::OutgoingState::Drafted, mail::OutgoingState::Drafted), (copied::OutgoingState::Sending, mail::OutgoingState::Sending), (copied::OutgoingState::Sent, mail::OutgoingState::Sent), (copied::OutgoingState::Failed, mail::OutgoingState::Failed), (copied::OutgoingState::NotConfirmed, mail::OutgoingState::NotConfirmed), (copied::OutgoingState::Discarded, mail::OutgoingState::Discarded)] {
        assert_eq!(bytes(&ours), bytes(&theirs), "OutgoingState");
    }
    let seen = mail::AccountSeen { account: id("account"), address: "ann@example.com".into(), service: pack_mail::SERVICE_GMAIL, connected: true, refused_with: None, landed: 4, copy_minutes_left: Some(2) };
    let ours: Vec<copied::AccountSeen> = postcard::from_bytes(&bytes(&vec![seen.clone()])).expect("mail's list of accounts reads as the copy");
    assert_eq!(bytes(&ours), bytes(&vec![seen]), "AccountSeen");
    let names = pack_crm::declaration().grant_asked.powers;
    for verb in [pack_mail::verbs::ACCOUNT_LIST, pack_mail::verbs::DRAFT_PUT, pack_mail::verbs::DRAFT_READ, pack_mail::verbs::MESSAGE_SEND, pack_compliance::verbs::JUDGE, pack_saved_query::verbs::CHANGES] {
        assert!(names.contains(&verb), "the pack's own Grant asks for {verb}, which a nested call of its body needs");
    }
}

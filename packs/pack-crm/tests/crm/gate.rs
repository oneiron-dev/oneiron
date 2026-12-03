//! One test per sentence of the gate (the brief's section 6) that passes on the core as it stands, named as the
//! sentence. Sentences 4 (the launcher's power taken back: need G12) and the second half of 6 (the outsider's
//! signed link: need G24) are NOT PASSED and have no test.

use crate::mail::{home, refused};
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

/// Sentence 1. A campaign, a member enrolled by hand, `crm.stage.advance` with an evidence row: the stage lands and
/// names its evidence; with no evidence row it is refused with `crm.no_evidence`. And the second clause of
/// sentence 8: erase an evidence row, and the stage that names it goes.
#[test]
fn a_member_enrolled_by_hand_and_crm_stage_advance_with_an_evidence_row_the_stage_lands_and_names_its_evidence_and_with_no_evidence_row_it_is_refused_with_crm_no_evidence() {
    use pack_crm::ladder::StageEvidenceClass::MeaningfulReply;
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, _) = crm.campaign(None, 3_600, true);
    // Only a launched campaign enrols, and only a contact, on at least one channel.
    let channels = vec![ChannelArg { channel: "email".into(), basis_evidence: id("basis"), sender: crm.account }];
    assert_eq!(refused(crm.answer(verbs::MEMBER_ENROLL, &EnrollArgs { campaign, person, channels: channels.clone() })).word, words::NOT_LAUNCHED);
    crm.launch(campaign);
    assert_eq!(refused(crm.answer(verbs::MEMBER_ENROLL, &EnrollArgs { campaign, person, channels: Vec::new() })).word, words::NO_EVIDENCE);
    let no_contact = pack_crm::forms::EnrollArgs { campaign, person: core_pack_api::rows::memory::EntityId(campaign), channels };
    assert_eq!(refused(crm.answer(verbs::MEMBER_ENROLL, &no_contact)).word, words::NO_SUCH_ROW, "a membership is about a contact, not about any entity");
    assert_eq!(crm.enroll(campaign, person).state, MemberStateSeen::Enrolled);
    let advance = |evidence| AdvanceArgs { campaign, person, to: "replied".into(), evidence_class: MeaningfulReply, evidence };
    // No evidence row, and a row that is not there: no evidence.
    assert_eq!(refused(crm.answer(verbs::STAGE_ADVANCE, &advance(Vec::new()))).word, words::NO_EVIDENCE);
    assert_eq!(refused(crm.answer(verbs::STAGE_ADVANCE, &advance(vec![entity_key(id("no such row"))]))).word, words::NO_EVIDENCE);
    assert_eq!(crm.stored_claims(&pack_crm::kinds::STAGE), 0, "a refused move wrote no stage");
    // A row that is shown and is no message does not stand in for a reply: the class names its source.
    let no_message = entity_key(crm.contact("some other row 51c9").0);
    assert_eq!(refused(crm.answer(verbs::STAGE_ADVANCE, &advance(vec![no_message]))).word, words::NO_EVIDENCE);
    // The reply itself, a message of mail's that the act is shown: the stage lands.
    let evidence = crm.reply.clone();
    let landed: StageAnswer = crm.owner(verbs::STAGE_ADVANCE, &advance(vec![evidence.clone()]));
    assert!(landed.landed && landed.stage == "replied", "{landed:?}");
    assert_eq!(crm.members(campaign)[0].stage.as_deref(), Some("replied"));
    // It names its evidence: Memory's lineage of the claim holds the evidence row's key.
    let naming = crm.vault.tables_holding(&evidence.key);
    crm.vault.reopen();
    assert!(naming.iter().any(|table| table.contains("lineage")), "the stage's lineage names the evidence row: {naming:?}");
    // A stage does not go back, and a class of evidence the ladder does not name for the move earns nothing.
    assert_eq!(refused(crm.answer(verbs::STAGE_ADVANCE, &advance(vec![evidence.clone()]))).word, words::MOVE_NOT_ALLOWED);
    let wrong_class = AdvanceArgs { to: "met".into(), ..advance(vec![evidence.clone()]) };
    assert_eq!(refused(crm.answer(verbs::STAGE_ADVANCE, &wrong_class)).word, words::MOVE_NOT_ALLOWED);
    // Erase the evidence row: the stage that names it goes.
    crm.vault.erase(&evidence);
    assert_eq!(crm.stored_claims(&pack_crm::kinds::STAGE), 0, "the stage went with its evidence");
    assert_eq!(crm.members(campaign)[0].stage, None);
}

/// Sentence 5. A reply "not interested" and a due step that cross: the member is exited and the step's batch is
/// refused as stale. Twice: the reply before the entry's moment (the firing is refused, nothing is drafted), and
/// the reply after the send was asked and before its yes (the yes runs nothing: the membership's head the send
/// named has changed).
#[test]
fn a_reply_not_interested_and_a_due_step_that_cross_the_member_is_exited_and_the_step_is_refused_as_stale() {
    use pack_crm::ladder::ReplyCode::NotInterested;
    let mut crm = Crm::opened();
    let reply = crm.reply.clone();
    // The reply comes before the entry's moment.
    let early = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, _) = crm.campaign(None, 3_600, true);
    crm.launch(campaign);
    assert_eq!(crm.enroll(campaign, early).armed, 1);
    let routed: Routed = crm.owner(verbs::REPLY_ROUTE, &ReplyArgs { campaign, person: early, code: NotInterested, reply: reply.clone(), occurred_at: 1 });
    assert_eq!(routed, Routed::Exited);
    assert_eq!(crm.members(campaign)[0].state, MemberStateSeen::Exited);
    crm.vault.machine.later(3_600_000);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert!(refusals.iter().any(|refusal| refusal.word == words::MEMBER_NOT_DUE), "the due step is refused as stale: {refusals:?}");
    assert!(crm.vault.open_asks().is_empty() && crm.sent() == 0, "nothing was drafted, asked or sent");

    // The reply comes after the send was asked, before its yes.
    let late = crm.reachable_contact("lead 9c1d", "lead-9c1d@example.org");
    let (second, _) = crm.campaign(None, 0, true);
    crm.launch(second);
    assert_eq!(crm.enroll(second, late).armed, 1);
    crm.vault.ticks(6);
    // The draft's ask is answered; the send's ask is open.
    for _ in 0..4 {
        let asks = crm.vault.open_asks();
        if asks.iter().any(|ask| ask.class == classes::OUTBOUND_SEND) {
            break;
        }
        crm.vault.confirm_every_open_ask();
        crm.vault.ticks(6);
    }
    let asks = crm.vault.open_asks();
    assert!(asks.len() == 1 && asks[0].class == classes::OUTBOUND_SEND, "mail's send waits for its yes: {asks:?}");
    let routed: Routed = crm.owner(verbs::REPLY_ROUTE, &ReplyArgs { campaign: second, person: late, code: NotInterested, reply, occurred_at: 2 });
    assert_eq!(routed, Routed::Exited);
    // The yes, where an ask is still open, runs nothing: the head the send named is no longer the one that stood.
    crm.vault.confirm_every_open_ask();
    crm.vault.ticks_and_refusals(8);
    assert_eq!((crm.sent(), crm.vault.sends_seen()), (0, 0), "a member who exited gets nothing, also from a step that was handed over before");
}

/// Sentence 7, its first clause. A second reader with no power at the campaign's place sees no member, stage or
/// step: a member of another world with the pack's own preset there, and a person at the campaign's place who
/// holds no power of the pack.
#[test]
fn a_second_reader_with_no_power_at_the_campaigns_place_sees_no_member_stage_or_step() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, _) = crm.campaign(None, 3_600, true);
    crm.launch(campaign);
    crm.enroll(campaign, person);
    let evidence = crm.reply.clone();
    let _: StageAnswer = crm.owner(verbs::STAGE_ADVANCE, &AdvanceArgs { campaign, person, to: "replied".into(), evidence_class: pack_crm::ladder::StageEvidenceClass::MeaningfulReply, evidence: vec![evidence] });
    assert_eq!(crm.members(campaign).len(), 1, "the Owner reads the member");
    // A member of another world, with the pack's preset there: in her own place nothing of this place is there.
    let other = crm.vault.vault_mut().let_in("a member of another world", Some(elsewhere()));
    crm.vault.never_ask_for_reversible_work();
    let there = |crm: &mut Crm, verb, args: &dyn erased::Args| refused(crm.vault.call(Some(other.key.clone()), verb, args.frame(), elsewhere())).word;
    assert_eq!(there(&mut crm, verbs::MEMBERS, &MembersArgs { campaign, after: None, limit: 0 }), words::NO_SUCH_CAMPAIGN);
    assert_eq!(there(&mut crm, verbs::CAMPAIGN_READ, &CampaignId { campaign }), words::NO_SUCH_CAMPAIGN);
    assert_eq!(there(&mut crm, verbs::PIPELINE, &CampaignId { campaign }), words::NO_SUCH_CAMPAIGN);
    assert_eq!(there(&mut crm, verbs::DOSSIER, &PersonRef { person }), words::NO_SUCH_ROW);
    assert_eq!(there(&mut crm, verbs::MEMBER_EXIT, &MemberRef { campaign, person }), words::NO_SUCH_ROW);
    // The same member at the campaign's own place, which her Grant does not reach: the Gate refuses her.
    let here = crm.vault.call(Some(other.key.clone()), verbs::MEMBERS, (&MembersArgs { campaign, after: None, limit: 0 } as &dyn erased::Args).frame(), home());
    assert!(refused(here).word.as_str().starts_with("grant."), "her Grant does not reach this place");
    // A person at the campaign's place who holds no power of the pack.
    let bare = crm.vault.vault_mut().let_in("a person with no power", None);
    let asked = crm.vault.call(Some(bare.key.clone()), verbs::MEMBERS, (&MembersArgs { campaign, after: None, limit: 0 } as &dyn erased::Args).frame(), home());
    assert!(refused(asked).word.as_str().starts_with("grant."), "no power, no member");
}

mod erased {
    /// The frame of a call's arguments.
    pub trait Args {
        fn frame(&self) -> core_pack_api::ActInput;
    }
    impl<T: serde::Serialize> Args for T {
        fn frame(&self) -> core_pack_api::ActInput {
            core_pack_api::ActInput { args: postcard::to_allocvec(self).expect("plain data"), ..Default::default() }
        }
    }
}

/// Sentence 8, its first clause, and what every pack owes of an erase. Erase a person: memberships, stages, fit,
/// cadence and last contact go in the erase's commit, and the entries with them, with the pack's body switched off.
#[test]
fn erase_a_person_memberships_stages_fit_cadence_last_contact_and_entries_go_with_the_packs_body_switched_off() {
    use pack_crm::kinds;
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, _) = crm.campaign(None, 3_600, true);
    crm.launch(campaign);
    assert_eq!(crm.enroll(campaign, person).armed, 1);
    let reply = crm.reply.clone();
    let _: StageAnswer = crm.owner(verbs::STAGE_ADVANCE, &AdvanceArgs { campaign, person, to: "replied".into(), evidence_class: pack_crm::ladder::StageEvidenceClass::MeaningfulReply, evidence: vec![reply.clone()] });
    let _: Claimed = crm.owner(verbs::FIT_SET, &FitArgs { person, profile: id("a profile"), fit: true });
    let _: Claimed = crm.owner(verbs::CADENCE_SET, &CadenceArgs { person, every_secs: 86_400 });
    let routed: Routed = crm.owner(verbs::REPLY_ROUTE, &ReplyArgs { campaign, person, code: pack_crm::ladder::ReplyCode::PositiveLater, reply, occurred_at: 5 });
    assert!(matches!(routed, Routed::Paused { until: Some(_) }), "{routed:?}");
    let dossier: Dossier = crm.owner(verbs::DOSSIER, &PersonRef { person });
    assert!(dossier.memberships.len() == 1 && dossier.fits == vec![(id("a profile"), true)] && dossier.cadence_every_secs == Some(86_400) && dossier.last_contact.is_some(), "{dossier:?}");
    // Where the person's rows sit before the erase: one claim of each kind at least, and one entry.
    let of_kind = |crm: &mut Crm| [kinds::MEMBER, kinds::STAGE, kinds::FIT, kinds::CADENCE, kinds::LAST_CONTACT].map(|kind| crm.stored_claims(&kind));
    assert!(of_kind(&mut crm).iter().all(|n| *n >= 1), "a claim of each kind stands before the erase");
    assert_eq!(crm.entries().len(), 1);
    let marker = person.0.to_stored();
    let before = crm.vault.tables_holding(&marker);
    crm.vault.reopen();
    assert!(before.iter().any(|table| table.starts_with("crm.entry")) && before.iter().any(|table| table.starts_with("memory.claim (crm.member)")), "{before:?}");
    // The body is switched off; the Owner erases the person.
    crate::mail::done(crm.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_crm::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    crm.vault.erase(&entity_key(person.0));
    assert_eq!(of_kind(&mut crm), [0, 0, 0, 0, 0], "every claim of the pack about the person went");
    assert!(crm.entries().is_empty(), "the entries went with the person");
    let after = crm.vault.tables_holding(&marker);
    crm.vault.reopen();
    // What still holds the id is the core's own: Memory's marks of the erase (which keep the closed keys shut),
    // the erase's entry, the erase's carry to other machines, and receipt lines (ids, no content).
    assert!(!after.iter().any(|table| table.starts_with("crm.") || (table.starts_with("memory.") && !table.contains("memory.erase_mark"))), "no row of the pack and no content row of Memory still holds the person's id: {after:?}");
}

/// Sentence 2 is NOT PASSED as written (CRM-N2: what the pack's own job states is held for a person; CHID-N4: the
/// change record is not heard). What stands, through the backstop job (`crm.enrol.scan`, every 30 seconds, reading
/// `savedquery.changes`): a change "entered" read at every run proposes ONE membership; accepted by a person it is
/// one membership and one due send; "left" proposes the exit of a membership the query made and of no other; a
/// second entry into the query is a new entry into the campaign.
#[test]
fn what_the_backstop_reads_of_saved_query_waits_for_a_person_and_accepted_an_entered_is_one_membership_and_one_due_send_and_a_left_exits_only_a_membership_the_query_made() {
    use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput};
    use pack_crm::kinds::MEMBER;
    use pack_saved_query::forms::{EvaluateAnswer, Matcher, PutAnswer, PutArgs, SweepArgs};
    let mut crm = Crm::opened();
    let query: PutAnswer = crm.owner(pack_saved_query::verbs::PUT, &PutArgs { query: None, seen_version: 0, label: "gold tier".into(), entity_kind: core_memory::contact::KIND_CONTACT, filter: r#"{"op":"claim","predicate":"tier","cmp":"eq","value":"gold"}"#.into(), matcher: Matcher::Hard { expression: r#"{"op":"field","name":"city","cmp":"exists"}"#.into() } });
    // One sweep of the query by its owner, then the backstop's next run.
    let sweep = |crm: &mut Crm| -> EvaluateAnswer {
        let swept = crm.owner(pack_saved_query::verbs::SWEEP, &SweepArgs { query: query.query, version: 0, after: None });
        crm.vault.machine.later(30_000);
        crm.vault.ticks(6);
        swept
    };
    let to_silver = |crm: &mut Crm, subject, old: &core_pack_api::rows::store::RowKey, origin: &str| {
        let (_, old) = core_pack_api::rows::memory::claim_of_key(old).expect("a claim's key");
        let claim = StateClaimInput { kind: core_memory::shapes::KIND_CLAIM, subject, predicate: core_pack_api::base::register::Name::new("tier"), value: "silver".into(), holds: core_pack_api::rows::scope::Window::ALWAYS, source: core_pack_api::rows::memory::Source::UserStated, stake: core_pack_api::rows::memory::Stake::Ordinary, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
        let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&SupersedeClaimInput { old, claim }).expect("plain data"), ..Default::default() };
        let key: core_pack_api::rows::store::RowKey = done_as(crm.vault.owner_frame(SUPERSEDE_CLAIM, frame, home()));
        key
    };
    // She entered the query and left it before any campaign drew from it; then a person enrols her by hand.
    let by_hand = crm.reachable_contact("lead 9c1d", "lead-9c1d@example.org");
    let her_tier = crm.core_claim(by_hand, "tier", "gold", "her tier");
    assert_eq!(sweep(&mut crm).entered, 1);
    to_silver(&mut crm, by_hand, &her_tier, "her tier, silver");
    assert_eq!(sweep(&mut crm).left, 1);
    let (campaign, _) = crm.campaign(Some(query.query), 3_600, true);
    crm.launch(campaign);
    crm.enroll(campaign, by_hand);
    assert_eq!(crm.entries().len(), 1, "her enrolment armed her first step");
    // He enters the query: the backstop proposes his membership, and reads the same change at every later run.
    let by_query = crm.reachable_contact("lead 7f3a", CONTACT);
    let his_tier = crm.core_claim(by_query, "tier", "gold", "his tier");
    assert_eq!(sweep(&mut crm).entered, 1);
    let his_second = crm.core_claim(by_query, "tier", "gold", "his tier, stated again");
    sweep(&mut crm);
    sweep(&mut crm);
    assert_eq!((crm.waiting(&MEMBER).len(), crm.stored_claims(&MEMBER)), (1, 2), "one head waits, however often the change is read");
    assert_eq!((crm.members(campaign).len(), crm.entries().len()), (1, 1), "nothing is built on a head that waits: no member, no due send");
    // A person accepts: one membership, one due send.
    crm.accept_the_one_waiting(&MEMBER, by_query);
    let his = |members: &[MemberSeen]| members.iter().find(|member| member.person == by_query).cloned();
    let members = crm.members(campaign);
    assert_eq!(members.len(), 2, "{members:?}");
    assert_eq!(his(&members).map(|member| (member.state, member.by_query, member.heads)), Some((MemberStateSeen::Enrolled, Some(query.query), 1)));
    assert_eq!(crm.entries().len(), 2, "one due send for the new member");
    sweep(&mut crm);
    assert_eq!((crm.entries().len(), crm.stored_claims(&MEMBER), crm.waiting(&MEMBER).len()), (2, 2, 0), "the same change read again after the accept writes nothing");
    // He leaves the query: the exit of the membership the query made is proposed, and accepted. Her membership,
    // which a person made, has no exit proposed, though the query holds a Left of hers (of an entry never taken).
    to_silver(&mut crm, by_query, &his_tier, "his tier, silver");
    to_silver(&mut crm, by_query, &his_second, "his tier, silver again");
    assert_eq!(sweep(&mut crm).left, 1);
    let waiting = crm.waiting(&MEMBER);
    assert!(waiting.len() == 1 && waiting[0].0 == by_query, "one exit waits, his: {waiting:?}");
    crm.accept_the_one_waiting(&MEMBER, by_query);
    let members = crm.members(campaign);
    assert_eq!(his(&members).map(|member| member.state), Some(MemberStateSeen::Exited), "left exits the membership the query made");
    assert_eq!(members.iter().find(|member| member.person == by_hand).map(|member| (member.state, member.by_query)), Some((MemberStateSeen::Enrolled, None)), "and only that one: a membership a person made stands");
    // His due step, at its moment: refused as stale, nothing sent.
    crm.vault.machine.later(3_600_000);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert!(refusals.iter().any(|refusal| refusal.word == words::MEMBER_NOT_DUE), "{refusals:?}");
    // He enters the query again: a new epoch is a new entry into the campaign, with a first step of its own.
    crm.core_claim(by_query, "tier", "gold", "his tier, gold once more");
    assert_eq!(sweep(&mut crm).entered, 1);
    sweep(&mut crm);
    crm.accept_the_one_waiting(&MEMBER, by_query);
    let members = crm.members(campaign);
    assert_eq!(his(&members).map(|member| (member.state, member.heads)), Some((MemberStateSeen::Enrolled, 1)), "a newer entered, accepted, enrols again");
    let his_entries = crm.entries().into_iter().filter(|entry| entry.person == by_query).count();
    assert_eq!(his_entries, 2, "one entry for each of his two entries into the campaign, and no more however often the backstop runs");
}

/// An enrolment the job proposed is accepted only while its entry into the query still stands: a person who
/// accepts after the query's "left" is refused, and nothing is enrolled.
#[test]
fn an_enrolment_proposed_from_an_entry_into_the_query_that_has_ended_since_is_not_accepted() {
    use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput};
    use pack_crm::kinds::MEMBER;
    use pack_saved_query::forms::{EvaluateAnswer, Matcher, PutAnswer, PutArgs, SweepArgs};
    let mut crm = Crm::opened();
    let query: PutAnswer = crm.owner(pack_saved_query::verbs::PUT, &PutArgs { query: None, seen_version: 0, label: "gold tier".into(), entity_kind: core_memory::contact::KIND_CONTACT, filter: r#"{"op":"claim","predicate":"tier","cmp":"eq","value":"gold"}"#.into(), matcher: Matcher::Hard { expression: r#"{"op":"field","name":"city","cmp":"exists"}"#.into() } });
    let (campaign, _) = crm.campaign(Some(query.query), 3_600, true);
    crm.launch(campaign);
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let tier = crm.core_claim(person, "tier", "gold", "his tier");
    let sweep = |crm: &mut Crm| -> EvaluateAnswer {
        let swept = crm.owner(pack_saved_query::verbs::SWEEP, &SweepArgs { query: query.query, version: 0, after: None });
        crm.vault.machine.later(30_000);
        crm.vault.ticks(6);
        swept
    };
    assert_eq!(sweep(&mut crm).entered, 1);
    let waiting = crm.waiting(&MEMBER);
    assert_eq!(waiting.len(), 1);
    // He leaves the query before anyone accepted.
    let (_, old) = core_pack_api::rows::memory::claim_of_key(&tier).expect("a claim's key");
    let claim = StateClaimInput { kind: core_memory::shapes::KIND_CLAIM, subject: person, predicate: core_pack_api::base::register::Name::new("tier"), value: "silver".into(), holds: core_pack_api::rows::scope::Window::ALWAYS, source: core_pack_api::rows::memory::Source::UserStated, stake: core_pack_api::rows::memory::Stake::Ordinary, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"his tier, silver".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&SupersedeClaimInput { old, claim }).expect("plain data"), ..Default::default() };
    let _: core_pack_api::rows::store::RowKey = done_as(crm.vault.owner_frame(SUPERSEDE_CLAIM, frame, home()));
    assert_eq!(sweep(&mut crm).left, 1);
    let late = crm.answer(verbs::PROPOSAL_ACCEPT, &ProposalRef { person, claim: waiting[0].1 });
    assert_eq!(refused(late).word, words::MEMBER_NOT_DUE, "the entry into the query has ended: the enrolment is not accepted");
    assert!(crm.members(campaign).is_empty() && crm.entries().is_empty(), "no member and no due send");
}

/// One entry is one send, also when a person and the pack's own job both reach for it: a person's own send of a
/// step whose entry is armed for later leaves one message, and the firing at the entry's moment sends nothing.
/// A frame that names another address than the member's own is refused before anything is drafted.
#[test]
fn a_persons_own_send_of_an_armed_entry_and_the_firing_at_its_moment_leave_one_message() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 3_600, true);
    crm.launch(campaign);
    assert_eq!(crm.enroll(campaign, person).armed, 1);
    let frame = |address: &str| core_pack_api::ActInput { args: postcard::to_allocvec(&StepSendArgs { campaign, person, step }).expect("plain data"), recipients: to(address), ..Default::default() };
    assert_eq!(refused(crm.vault.owner_frame(verbs::STEP_SEND, frame("someone-else@example.org"), home())).word, words::RECIPIENT_MISMATCH);
    assert_eq!(crm.sent(), 0);
    // The Owner's own send: his acts ask nobody, and mail's send under it leaves at the next ticks.
    let handed: StepSent = done_as(crm.vault.owner_frame(verbs::STEP_SEND, frame(CONTACT), home()));
    assert_eq!(handed.state, EntryState::Sending, "handed to mail; not yet proved sent");
    crm.vault.ticks(6);
    crm.answer_every_ask();
    assert_eq!(crm.sent(), 1);
    // The entry's own moment comes: the firing finds the entry in mail's hands, settles it, and sends nothing.
    crm.vault.machine.later(3_600_000);
    crm.vault.ticks(6);
    crm.answer_every_ask();
    assert_eq!((crm.sent(), crm.vault.sends_seen()), (1, 1), "one entry is one send");
    // The same call again by the person: nothing is sent, and the entry reads as mail's own row has it.
    let again: StepSent = done_as(crm.vault.owner_frame(verbs::STEP_SEND, frame(CONTACT), home()));
    crm.vault.ticks(6);
    assert_eq!((again.state, crm.sent()), (EntryState::Sent, 1));
}

/// A step whose copy no person marked as reviewed, and a receiver `compliance.judge` asks about, are refused at
/// the hand-over: nothing is drafted at mail, nothing is asked, nothing leaves.
#[test]
fn a_copy_that_is_not_reviewed_and_a_receiver_compliance_asks_about_are_refused_before_anything_is_drafted() {
    let mut crm = Crm::opened();
    // The copy is not reviewed, and `crm.copy_review` is on by default.
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (unreviewed, _) = crm.campaign(None, 0, false);
    crm.launch(unreviewed);
    assert_eq!(crm.enroll(unreviewed, person).armed, 1);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert!(refusals.iter().any(|refusal| refusal.word == words::COPY_NOT_REVIEWED), "{refusals:?}");
    // A contact with an address and no recorded basis for contact: the judge asks.
    let bare = crm.contact("lead 9c1d");
    crm.core_claim(bare, "memory.contact.address", "lead-9c1d@example.org", "address of lead 9c1d");
    let (reviewed, _) = crm.campaign(None, 0, true);
    crm.launch(reviewed);
    assert_eq!(crm.enroll(reviewed, bare).armed, 1);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert!(refusals.iter().any(|refusal| refusal.word == words::COMPLIANCE_ASKS), "{refusals:?}");
    assert!(crm.vault.open_asks().is_empty() && crm.sent() == 0, "nothing was asked and nothing left");
    let outgoing = crm.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("mail.outgoing")).count();
    assert_eq!(outgoing, 0, "no draft of mail's was written");
}

/// A stop holds for every later send (CRM-I4): a suppressed member gets nothing from a due step, nothing from a
/// person's own one-off send, and an intake by hand after the stop does not lift it.
#[test]
fn a_suppressed_member_gets_nothing_from_a_due_step_nor_from_a_persons_own_send_and_a_stop_forbids_every_later_enrolment() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 3_600, true);
    let (other, _) = crm.campaign(None, 3_600, true);
    crm.launch(campaign);
    crm.launch(other);
    assert_eq!((crm.enroll(campaign, person).armed, crm.enroll(other, person).armed), (1, 1));
    let stopped: Suppressed = crm.owner(verbs::MEMBER_SUPPRESS, &PersonRef { person });
    assert_eq!(stopped.memberships, 2, "the stop is written in every campaign of that person");
    let (third, _) = crm.campaign(None, 3_600, true);
    crm.launch(third);
    let channels = vec![ChannelArg { channel: "email".into(), basis_evidence: id("basis"), sender: crm.account }];
    assert_eq!(refused(crm.answer(verbs::MEMBER_ENROLL, &EnrollArgs { campaign: third, person, channels: channels.clone() })).word, words::MEMBER_NOT_DUE, "a stop forbids an enrolment into another campaign");
    assert_eq!(refused(crm.answer(verbs::MEMBER_ENROLL, &EnrollArgs { campaign, person, channels })).word, words::MEMBER_NOT_DUE, "and an intake by hand lifts no stop");
    assert_eq!(refused(crm.answer(verbs::MEMBER_EXIT, &MemberRef { campaign, person })).word, words::MEMBER_NOT_DUE, "nor does an exit");
    let dossier: Dossier = crm.owner(verbs::DOSSIER, &PersonRef { person });
    assert!(dossier.memberships.len() == 2 && dossier.memberships.iter().all(|member| member.state == MemberStateSeen::Suppressed), "{dossier:?}");
    // A person's own one-off send, and both due steps at their moment.
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&StepSendArgs { campaign, person, step }).expect("plain data"), recipients: to(CONTACT), ..Default::default() };
    assert_eq!(refused(crm.vault.owner_frame(verbs::STEP_SEND, frame, home())).word, words::MEMBER_NOT_DUE);
    crm.vault.machine.later(3_600_000);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert_eq!(refusals.iter().filter(|refusal| refusal.word == words::MEMBER_NOT_DUE).count(), 2, "{refusals:?}");
    assert!(crm.vault.open_asks().is_empty() && crm.sent() == 0 && crm.vault.sends_seen() == 0, "a suppressed member gets nothing");
}

/// A sequence of two steps: the second is armed only when mail's own row proves the first sent, and each leaves
/// once. A campaign that is paused sends nothing; resumed, its due entry is armed again. The last contact the
/// pack's own job states waits for a person.
#[test]
fn the_second_step_of_a_program_is_armed_when_mails_row_proves_the_first_sent_and_a_paused_campaign_sends_nothing() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let made: CampaignAnswer = crm.owner(verbs::CAMPAIGN_PUT, &CampaignPut { campaign: None, seen_version: 0, name: "herons, two notes".into(), ladder: Some(crm.ladder), guide: None, brief: None, postal_address: Some(POSTAL.into()), marking: Some(MARKING.into()) });
    let steps = vec![crm.step("step one", 0, true), StepPut { words: "A second note about the heron survey 9d0c.".into(), ..crm.step("step two", 60, true) }];
    let program: ProgramAnswer = crm.owner(verbs::PROGRAM_PUT, &ProgramPut { campaign: made.campaign, seen_version: 0, name: "two notes".into(), query: None, steps });
    assert_eq!(program.steps.len(), 2);
    let campaign = made.campaign;
    // The campaign is edited after its program was written: its steps, written from it, still read and send.
    let edited: CampaignAnswer = crm.owner(verbs::CAMPAIGN_PUT, &CampaignPut { campaign: Some(campaign), seen_version: made.version, name: "herons, two notes, renamed".into(), ladder: Some(crm.ladder), guide: None, brief: Some(id("the offer's brief")), postal_address: Some(POSTAL.into()), marking: Some(MARKING.into()) });
    assert_eq!((edited.version, edited.state), (made.version + 1, CampaignState::Draft));
    let read: CampaignView = crm.owner(verbs::CAMPAIGN_READ, &CampaignId { campaign });
    assert!(read.name == "herons, two notes, renamed" && read.brief == Some(id("the offer's brief")) && read.steps.len() == 2 && read.steps[0].words == STEP_WORDS && read.steps[0].reviewed, "{read:?}");
    let stale = crm.answer(verbs::CAMPAIGN_PUT, &CampaignPut { campaign: Some(campaign), seen_version: made.version, name: "a stale edit".into(), ladder: None, guide: None, brief: None, postal_address: None, marking: None });
    assert_eq!(refused(stale).word, words::STALE_VERSION, "a put names the version its caller read");
    let no_note = crm.answer(verbs::CAMPAIGN_PUT, &CampaignPut { campaign: Some(campaign), seen_version: edited.version, name: "a guide that is no note".into(), ladder: Some(crm.ladder), guide: Some(crm.ladder), brief: None, postal_address: None, marking: None });
    assert_eq!(refused(no_note).word, words::STEP_INVALID, "a campaign's guide names a note, not any row");
    let launched = crm.launch(campaign);
    // Paused before the member's step fires: the firing is refused and nothing is drafted; a paused campaign
    // enrols nobody.
    assert_eq!(crm.enroll(campaign, person).armed, 1);
    let paused: CampaignAnswer = crm.owner(verbs::CAMPAIGN_PAUSE, &CampaignRef { campaign, seen_version: launched.version });
    assert_eq!(paused.state, CampaignState::Paused);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert!(refusals.iter().any(|refusal| refusal.word == words::NOT_LAUNCHED), "{refusals:?}");
    assert!(crm.vault.open_asks().is_empty() && crm.sent() == 0, "a paused campaign sends nothing");
    let other = crm.reachable_contact("lead 9c1d", "lead-9c1d@example.org");
    let channels = vec![ChannelArg { channel: "email".into(), basis_evidence: id("basis"), sender: crm.account }];
    assert_eq!(refused(crm.answer(verbs::MEMBER_ENROLL, &EnrollArgs { campaign, person: other, channels })).word, words::NOT_LAUNCHED);
    let resumed: CampaignAnswer = crm.owner(verbs::CAMPAIGN_RESUME, &CampaignRef { campaign, seen_version: paused.version });
    assert_eq!(resumed.state, CampaignState::Launched);
    // Resumed: the member's first step is armed and leaves once.
    crm.vault.ticks(6);
    crm.answer_every_ask();
    assert_eq!(crm.sent(), 1, "the first step left");
    assert_eq!(crm.entries().len(), 1, "the second step is not armed before the first is proved sent");
    // The moment the second step is due: the first entry is settled from mail's row, the second armed and sent.
    crm.vault.machine.later(60_000);
    let receipts = crm.vault.ticks(8);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::STEP_DUE && receipt.word == Some(words::SENT)), "the settle's receipt ends in crm.sent: {:?}", receipts.iter().map(|receipt| (&receipt.verb, &receipt.word)).collect::<Vec<_>>());
    crm.answer_every_ask();
    crm.vault.ticks(6);
    assert_eq!((crm.sent(), crm.vault.sends_seen()), (2, 2), "each step left once");
    assert!(crm.vault.sent(1).text.contains("heron survey 9d0c"), "the second message carries the second step's words");
    let mut states: Vec<EntryState> = crm.entries().into_iter().map(|entry| entry.state).collect();
    states.sort_by_key(|state| *state as u8);
    assert_eq!(states, vec![EntryState::Sending, EntryState::Sent], "the first is proved sent; the second is in mail's hands");
    // The last contact of the proved send is the job's own word: it waits, and a person accepts it.
    let dossier: Dossier = crm.owner(verbs::DOSSIER, &PersonRef { person });
    assert!(dossier.last_contact.is_none(), "nothing is shown of a claim that waits");
    crm.accept_the_one_waiting(&pack_crm::kinds::LAST_CONTACT, person);
    let dossier: Dossier = crm.owner(verbs::DOSSIER, &PersonRef { person });
    assert!(dossier.last_contact.is_some_and(|contact| contact.medium == "email"), "the last contact is the proved send");
}

/// A pause with a date, set by a person: at that date the pack's own job states "enrolled" again, and Memory holds
/// that word for a person (a job's word never replaces what a person stated). The
/// member stays paused and gets nothing until a person accepts; a pause without a date is proposed nothing.
#[test]
fn at_the_date_of_a_persons_pause_the_job_proposes_the_wake_and_a_person_accepts_it() {
    use core_pack_api::rows::memory::{ApprovalState, ClaimBody, TABLE_CLAIM, claim_of_key};
    let mut crm = Crm::opened();
    let dated = crm.reachable_contact("lead 7f3a", CONTACT);
    let open_ended = crm.reachable_contact("lead 9c1d", "lead-9c1d@example.org");
    let (campaign, _) = crm.campaign(None, 600, true);
    crm.launch(campaign);
    assert_eq!((crm.enroll(campaign, dated).armed, crm.enroll(campaign, open_ended).armed), (1, 1));
    let until = crm.vault.now() / 1_000 + 3_600;
    let paused: MemberAnswer = crm.owner(verbs::MEMBER_PAUSE, &MemberPause { campaign, person: dated, until: Some(until), new_trigger: false });
    assert_eq!(paused.state, MemberStateSeen::Paused { until: Some(until), new_trigger: false });
    let _: MemberAnswer = crm.owner(verbs::MEMBER_PAUSE, &MemberPause { campaign, person: open_ended, until: None, new_trigger: true });
    // Their first steps come due while both are paused: refused, nothing drafted.
    crm.vault.machine.later(600_000);
    let (_, refusals) = crm.vault.ticks_and_refusals(6);
    assert_eq!(refusals.iter().filter(|refusal| refusal.word == words::MEMBER_NOT_DUE).count(), 2, "{refusals:?}");
    let state_of = |crm: &mut Crm, person| crm.members(campaign).into_iter().find(|member| member.person == person).map(|member| member.state);
    let waiting = |crm: &mut Crm| -> Vec<(core_pack_api::rows::memory::EntityId, core_pack_api::rows::memory::ClaimId)> { crm.stored().into_iter().filter(|(key, row)| key.table == TABLE_CLAIM && row.kind == pack_crm::kinds::MEMBER && row.read::<ClaimBody>().is_some_and(|claim| claim.approval == ApprovalState::Proposed)).filter_map(|(key, _)| claim_of_key(&key)).collect() };
    assert!(waiting(&mut crm).is_empty(), "before the date nothing is proposed");
    // The date comes: the job's "enrolled" waits beside the person's pause; the pause stands.
    crm.vault.machine.later(3_600_000);
    crm.vault.ticks_and_refusals(6);
    let proposed = waiting(&mut crm);
    assert!(proposed.len() == 1 && proposed[0].0 == dated, "one wake is proposed, the dated one: {proposed:?}");
    assert!(matches!(state_of(&mut crm, dated), Some(MemberStateSeen::Paused { .. })), "a job's word does not replace a person's");
    // A person accepts: enrolled again, and the step that was refused while paused is armed again and handed over.
    let _: Claimed = crm.owner(verbs::PROPOSAL_ACCEPT, &ProposalRef { person: dated, claim: proposed[0].1 });
    assert_eq!(state_of(&mut crm, dated), Some(MemberStateSeen::Enrolled));
    assert!(matches!(state_of(&mut crm, open_ended), Some(MemberStateSeen::Paused { until: None, new_trigger: true })));
    crm.vault.ticks(6);
    crm.answer_every_ask();
    assert_eq!(crm.sent(), 1, "the woken member's step left once; the member still paused got nothing");
    assert_eq!(crm.vault.sent(0).to, vec![CONTACT.to_string()]);
}

/// The owner's own word moves a stage only where the ladder's rule allows it and only past the ladder's proposal
/// stage (the earliest stage a document and its send receipt earn): a rule cannot grant it to an early stage. And
/// a held call is evidence only as a believed outcome that says "held", not as any row cited under that class.
#[test]
fn the_owners_word_moves_a_stage_only_past_the_ladders_proposal_stage_and_a_class_of_evidence_names_its_source() {
    use pack_crm::ladder::StageEvidenceClass::{CalendarEventOutcome, CounterpartyLedger, DocumentArtifactAndSendReceipt, MeaningfulReply};
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, _) = crm.campaign(None, 3_600, true);
    crm.launch(campaign);
    crm.enroll(campaign, person);
    let reply = crm.reply.clone();
    let named = |to: &str, class, evidence: &core_pack_api::rows::store::RowKey| AdvanceArgs { campaign, person, to: to.into(), evidence_class: class, evidence: vec![evidence.clone()] };
    let _: StageAnswer = crm.owner(verbs::STAGE_ADVANCE, &named("replied", MeaningfulReply, &reply));
    // "Met" is earned by a held outcome: a row cited under that class that carries none is no evidence, and the
    // owner's word is not admissible for it though its rule says so: the stage lies before the proposal stage.
    let other = entity_key(crm.contact("a document 4b2e").0);
    assert_eq!(refused(crm.answer(verbs::STAGE_ADVANCE, &named("met", CalendarEventOutcome, &other))).word, words::NO_EVIDENCE);
    assert_eq!(refused(crm.answer(verbs::STAGE_ATTEST, &named("met", CalendarEventOutcome, &other))).word, words::MOVE_NOT_ALLOWED);
    // The proposal stage itself: not by the owner's word; by its evidence, a reference another owner records.
    assert_eq!(refused(crm.answer(verbs::STAGE_ATTEST, &named("proposal", DocumentArtifactAndSendReceipt, &other))).word, words::MOVE_NOT_ALLOWED);
    let proposed: StageAnswer = crm.owner(verbs::STAGE_ADVANCE, &named("proposal", DocumentArtifactAndSendReceipt, &other));
    assert!(proposed.landed && proposed.stage == "proposal");
    // Past the proposal stage the owner's word is admissible where the rule allows it; it still names a row.
    let no_row = AdvanceArgs { evidence: Vec::new(), ..named("deposit", CounterpartyLedger, &other) };
    assert_eq!(refused(crm.answer(verbs::STAGE_ATTEST, &no_row)).word, words::NO_EVIDENCE);
    let attested: StageAnswer = crm.owner(verbs::STAGE_ATTEST, &named("deposit", CounterpartyLedger, &other));
    assert!(attested.landed && attested.stage == "deposit");
    assert_eq!(crm.members(campaign)[0].stage.as_deref(), Some("deposit"));
    assert_eq!(crm.stored_claims(&pack_crm::kinds::STAGE), 3, "each stage is a claim; the two before are closed and kept as history");
    let pipeline: Pipeline = crm.owner(verbs::PIPELINE, &CampaignId { campaign });
    assert_eq!(pipeline.stages.iter().map(|count| (count.stage.as_str(), count.members)).collect::<Vec<_>>(), vec![("contacted", 0), ("replied", 0), ("met", 0), ("proposal", 0), ("deposit", 1)]);
    assert_eq!((pipeline.enrolled, pipeline.no_stage), (1, 0));
}

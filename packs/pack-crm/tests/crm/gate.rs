//! One test per sentence of the gate (the brief's section 6) as far as it passes on the core as it stands, named
//! as what it proves. The pack's own job sends nothing: a due step waits for a person's own `crm.step.send` (the
//! automatic send for the launcher: need CRM-N6). The second half of sentence 6 (the outsider's signed link:
//! need G24) is NOT PASSED and has no test.

use crate::mail::{home, refused};
use crate::set_up::*;
use core_pack_api::decls::setting::Value;
use pack_crm::forms::*;
use pack_crm::{keys, verbs, words};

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

/// An enrolment the job proposed is accepted only while its entry into the query still stands: a person who
/// accepts after the query's "left" is refused, and nothing is enrolled.
#[test]
fn an_enrolment_proposed_from_an_entry_into_the_query_that_has_ended_since_is_not_accepted() {
    use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput};
    use pack_crm::kinds::MEMBER;
    use pack_saved_query::forms::{EvaluateAnswer, Matcher, PutAnswer, PutArgs, SweepArgs};
    let mut crm = Crm::opened();
    // Configure outside claim hold explicitly (starts off by default) so the job's enrolment lands proposed.
    let hold = crm.vault.set(
        None,
        core_pack_api::base::register::Name::new("memory.hold_outside_claims"),
        core_pack_api::decls::setting::Value::Bool(true),
    );
    crm.vault.done_or_confirmed(hold, &core_pack_api::base::register::Name::new("setting.set"));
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

/// CRM-N3 by route A: the pack HEARS mail's outgoing rows. An entry a person handed to mail is settled `Sent` from
/// mail's own row as soon as that row ends, in the ticks after the send, before the entry's first look is due (30
/// seconds): no look is spent, and the step after it is armed from that moment.
#[test]
fn an_entry_in_mails_hands_is_settled_sent_when_mails_outgoing_row_is_heard_ended_before_its_first_look() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 0, true);
    crm.launch(campaign);
    crm.enroll(campaign, person);
    crm.vault.ticks(6);
    let handed: StepSent = done_as(crm.send(campaign, person, step, CONTACT));
    assert_eq!(handed.state, EntryState::Sending);
    // Three ticks a second apart: mail's send leaves and its row ends; the hearing settles the entry.
    let ran: Vec<_> = crm.vault.ticks(3).into_iter().map(|receipt| receipt.verb).collect();
    assert_eq!(crm.sent(), 1, "the message left");
    let settled = crm.entries();
    assert!(ran.contains(&verbs::ENROL) && !ran.contains(&verbs::STEP_DUE), "the hearing, not a look: {ran:?}");
    assert_eq!(settled.iter().map(|entry| (entry.state, entry.looks)).collect::<Vec<_>>(), vec![(EntryState::Sent, 0)], "settled from mail's row with no look spent");
}

/// A send nobody heard the end of (its answer was lost, and the look-up finds nothing): with nothing set its entry stays
/// in mail's hands and is looked at again; a number of looks the Owner sets ends them, and the send fails.
#[test]
fn the_looks_at_a_send_nobody_heard_the_end_of_go_on_until_the_owner_sets_how_many() {
    let mut crm = Crm::opened();
    crm.vault.build.network.deadline = std::time::Duration::from_secs(1);
    crm.vault.reopen();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 0, true);
    crm.launch(campaign);
    crm.enroll(campaign, person);
    crm.vault.ticks(6);
    let handed: StepSent = done_as(crm.send(campaign, person, step, CONTACT));
    assert_eq!(handed.state, EntryState::Sending);
    crm.vault
        .service
        .set_for_next(proofs_host::Mode::NeverAnswer);
    crm.vault.ticks_and_refusals(1);
    let look_after = |crm: &mut Crm, secs: u64| {
        crm.vault.machine.later(secs * 1_000);
        crm.vault.ticks_and_refusals(3);
        crm.entries()
            .iter()
            .map(|entry| (entry.state, entry.looks))
            .collect::<Vec<_>>()
    };
    assert_eq!(look_after(&mut crm, 30), [(EntryState::Sending, 1)]);
    assert_eq!(look_after(&mut crm, 30), [(EntryState::Sending, 2)]);
    crm.vault
        .put_setting(keys::STEP_LOOK_AGAIN_MOST, Value::Int(2));
    assert_eq!(look_after(&mut crm, 60), [(EntryState::Failed, 2)]);
}

/// With nothing set a step keeps a subject and an arm as long as they were written; a bound the Owner sets refuses a
/// longer one.
#[test]
fn a_steps_subject_and_arm_are_as_long_as_they_were_written_until_the_owner_sets_a_bound() {
    let mut crm = Crm::opened();
    let (campaign, _) = crm.campaign(None, 0, false);
    let long = StepPut {
        subject: Some("s".repeat(601)),
        arm: Some("a".repeat(65)),
        ..crm.step("step two", 0)
    };
    let program = |seen_version| ProgramPut {
        campaign,
        seen_version,
        name: "longer notes".into(),
        query: None,
        steps: vec![long.clone()],
    };
    let put: ProgramAnswer = crm.owner(verbs::PROGRAM_PUT, &program(1));
    crm.vault
        .put_setting(keys::STEP_SUBJECT_MAX_BYTES, Value::Int(600));
    assert_eq!(
        refused(crm.answer(verbs::PROGRAM_PUT, &program(put.version))).word,
        words::STEP_INVALID
    );
    crm.vault
        .put_setting(keys::STEP_SUBJECT_MAX_BYTES, Value::Int(601));
    crm.vault
        .put_setting(keys::STEP_ARM_MAX_BYTES, Value::Int(64));
    assert_eq!(
        refused(crm.answer(verbs::PROGRAM_PUT, &program(put.version))).word,
        words::STEP_INVALID
    );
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

/// Permission to review program copy is decided by the `crm.program.review` Grant, not writer kind:
/// an agent holding `crm.program.review` reviews a step's copy so `crm.step.send` accepts it, while
/// an agent and a human lacking that power receive the exact same Gate refusal.
#[test]
fn a_granted_agent_reviews_program_copy_and_ungranted_callers_are_refused_identically() {
    use core_gate::core_body::part_b::machine::NAME_AGENT;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::decls::grant::{Holder, Reach};

    let mut crm = Crm::opened();
    // Three members at `home()`: none gets `crm.program.review` from the Member preset.
    let ungranted_agent = crm.vault.vault_mut().let_in_agent("ungranted agent", Some(home()));
    let ungranted_human = crm.vault.vault_mut().let_in("ungranted human", Some(home()));
    let granted_agent = crm.vault.vault_mut().let_in_agent("granted agent", Some(home()));
    let here = crm.vault.vault_mut().host().gate().machine();
    for agent in [&ungranted_agent, &granted_agent] {
        let named = crm.vault.owner_answer(
            NAME_AGENT,
            &(agent.person.0, here, None::<Id>),
            core_vault::log::log_place(),
        );
        crm.vault.vault_mut().done_or_confirmed(named, &NAME_AGENT);
    }
    crm.vault.vault_mut().give(
        Holder::person(granted_agent.person),
        None,
        &[verbs::PROGRAM_REVIEW],
        Reach::At(home()),
    );

    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 0, false);
    let read: CampaignView = crm.owner(verbs::CAMPAIGN_READ, &CampaignId { campaign });
    assert!(!read.steps[0].reviewed, "the step starts unreviewed");
    let review = ProgramReview {
        campaign,
        seen_version: read.program_version,
        steps: vec![step],
    };

    // An agent and a human lacking `crm.program.review` are refused identically by the Gate.
    let agent_refusal = refused(crm.vault.call_as(
        &ungranted_agent.key,
        verbs::PROGRAM_REVIEW,
        &review,
        home(),
    ));
    let human_refusal = refused(crm.vault.call_as(
        &ungranted_human.key,
        verbs::PROGRAM_REVIEW,
        &review,
        home(),
    ));
    assert_eq!(agent_refusal.word, human_refusal.word);
    assert_eq!(agent_refusal.word.as_str(), "grant.missing_power");

    // Before review, `crm.step.send` still refuses unreviewed copy with `COPY_NOT_REVIEWED`.
    crm.launch(campaign);
    crm.enroll(campaign, person);
    let unreviewed_send = refused(crm.send(campaign, person, step, CONTACT));
    assert_eq!(unreviewed_send.word, words::COPY_NOT_REVIEWED);
    assert_eq!(crm.sent(), 0);

    // The granted agent reviews the step's copy cleanly; `crm.step.send` then accepts it.
    let reviewed: ProgramAnswer = done_as(crm.vault.call_as(
        &granted_agent.key,
        verbs::PROGRAM_REVIEW,
        &review,
        home(),
    ));
    assert_eq!(reviewed.steps, vec![step]);
    let after: CampaignView = crm.owner(verbs::CAMPAIGN_READ, &CampaignId { campaign });
    assert!(after.steps[0].reviewed, "the granted agent's review stands");

    crm.vault.ticks(6);
    let handed: StepSent = done_as(crm.send(campaign, person, step, CONTACT));
    assert_eq!(handed.state, EntryState::Sending);
    crm.vault.ticks(3);
    assert_eq!(crm.sent(), 1, "the message sent after the granted agent's review");
}

// A step could be drafted and sent to a receiver compliance asked about, with no lawful basis.
#[test]
fn a_receiver_compliance_asks_about_is_refused_before_anything_is_drafted() {
    let mut crm = Crm::opened();
    let bare = crm.contact("lead 9c1d");
    crm.core_claim(bare, "memory.contact.address", "lead-9c1d@example.org", "address of lead 9c1d");
    let (campaign, step) = crm.campaign(None, 0, true);
    crm.launch(campaign);
    assert_eq!(crm.enroll(campaign, bare).armed, 1);
    crm.vault.ticks(6);
    assert_eq!(refused(crm.send(campaign, bare, step, "lead-9c1d@example.org")).word, words::COMPLIANCE_ASKS);
    assert_eq!(crm.sent(), 0, "nothing left");
    let outgoing = crm.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("mail.outgoing")).count();
    assert_eq!(outgoing, 0, "no draft of mail's was written");
}

// Reviewed copy could be delivered to an address the frame names instead of the member's own.
#[test]
fn a_send_naming_another_address_than_the_members_own_is_refused() {
    let mut crm = Crm::opened();
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    let (campaign, step) = crm.campaign(None, 0, true);
    crm.launch(campaign);
    assert_eq!(crm.enroll(campaign, person).armed, 1);
    crm.vault.ticks(6);
    assert_eq!(refused(crm.send(campaign, person, step, "someone-else@example.org")).word, words::RECIPIENT_MISMATCH);
    assert_eq!(crm.sent(), 0, "nothing left");
    let outgoing = crm.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("mail.outgoing")).count();
    assert_eq!(outgoing, 0, "no draft of mail's was written");
}

// Guards: a stop in one campaign forbids a send from another campaign the person is enrolled in.
#[test]
fn a_stop_in_one_campaign_forbids_a_send_from_another_campaign_the_person_is_enrolled_in() {
    use pack_crm::kinds::MEMBER;
    use pack_saved_query::forms::{Matcher, PutAnswer, PutArgs, SweepArgs};
    let mut crm = Crm::opened();
    let hold = crm.vault.set(None, core_pack_api::base::register::Name::new("memory.hold_outside_claims"), core_pack_api::decls::setting::Value::Bool(true));
    crm.vault.done_or_confirmed(hold, &core_pack_api::base::register::Name::new("setting.set"));
    let query: PutAnswer = crm.owner(pack_saved_query::verbs::PUT, &PutArgs { query: None, seen_version: 0, label: "gold tier".into(), entity_kind: core_memory::contact::KIND_CONTACT, filter: r#"{"op":"claim","predicate":"tier","cmp":"eq","value":"gold"}"#.into(), matcher: Matcher::Hard { expression: r#"{"op":"field","name":"city","cmp":"exists"}"#.into() } });
    let (campaign, step) = crm.campaign(Some(query.query), 3_600, true);
    crm.launch(campaign);
    let person = crm.reachable_contact("lead 7f3a", CONTACT);
    crm.core_claim(person, "tier", "gold", "his tier");
    let swept: pack_saved_query::forms::EvaluateAnswer = crm.owner(pack_saved_query::verbs::SWEEP, &SweepArgs { query: query.query, version: 0, after: None });
    crm.vault.machine.later(30_000);
    crm.vault.ticks(6);
    assert_eq!(swept.entered, 1);
    let waiting = crm.waiting(&MEMBER);
    assert_eq!(waiting.len(), 1, "the query proposed the enrolment into this campaign");
    let (other, _) = crm.campaign(None, 3_600, true);
    crm.launch(other);
    // The stop is taken in the other campaign while this enrolment still waits for a person.
    crm.enroll(other, person);
    let stopped: Suppressed = crm.owner(verbs::MEMBER_SUPPRESS, &PersonRef { person });
    assert_eq!(stopped.memberships, 1, "the stop stands in the other campaign");
    // Accepting the waiting enrolment enrols the person here, under a stop standing elsewhere.
    let _: Claimed = crm.owner(verbs::PROPOSAL_ACCEPT, &ProposalRef { person, claim: waiting[0].1 });
    assert_eq!(refused(crm.send(campaign, person, step, CONTACT)).word, words::MEMBER_NOT_DUE, "the stop forbids the send from this campaign too");
    assert_eq!(crm.sent(), 0, "nothing was sent");
}

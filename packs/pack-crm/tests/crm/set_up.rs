//! The calls every door makes: a vault with mail, compliance, saved-query and this pack installed by the core's
//! own verb, one mail account connected at the loopback service, a contact with an address and the facts
//! `compliance.judge` reads, a ladder, and a campaign with a program of one reviewed step.

use crate::mail::{self, ADDRESS, KEPT, Mailbox, home};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput};
use core_memory::contact::KIND_CONTACT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, Recipient, RecipientRole};
use core_secret::broker::Placement;
use pack_crm::forms::*;
use pack_crm::ladder::{Ladder, NoShowRecoveryRule, ReplyCode, ReplyDisposition, ReplyRouteRule, StageDefinition, StageEvidenceClass, StageKey, StageTransitionRule};
use pack_crm::{declaration, verbs};
use proofs_host::{Build, decode};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const TEST: Purpose = Purpose::new("crm.door_test");
/// The contact's address and the step's words: distinctive, and at an example domain.
pub const CONTACT: &str = "lead-7f3a@example.org";
pub const STEP_WORDS: &str = "A first note about the heron survey 4b2e.";
pub const SUBJECT: &str = "The heron survey";
pub const POSTAL: &str = "1 Example Street, Example Town";
pub const MARKING: &str = "Advertisement";

pub fn id(name: &str) -> Id {
    Id::of(TEST, &[name.as_bytes()])
}

/// A reply of the contact as it arrives in the mailbox.
const REPLY: &str = "From: lead-7f3a@example.org\nTo: ann@example.com\nSubject: Re: The heron survey\nMessage-ID: <reply-51c9@example.org>\nDate: Tue, 01 Dec 2026 10:00:00 +0000\n\nThank you, tell me more about the survey.\n";

pub struct Crm {
    pub vault: mail::Vault,
    pub account: Id,
    pub ladder: Id,
    /// The row of the reply mail copied from the mailbox: a message of mail's, the evidence of a reply.
    pub reply: RowKey,
}

pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

impl Crm {
    /// The four packs installed with the core's verb and one tick each; one mail account connected. No step by
    /// hand: no Grant given, no hold lifted.
    pub fn opened() -> Crm {
        let others = Build::default().with_pack(declaration(), pack_crm::body()).with_pack(pack_compliance::declaration(), pack_compliance::body()).with_pack(pack_saved_query::declaration(), pack_saved_query::body());
        let mut vault = mail::Vault::open_beside(Mailbox::with(&[("m1", "INBOX", REPLY)]), others);
        // The clock at a moment at which every shipped rule of compliance's is fresh (a rule verified after the
        // clock, or more than a year before it, makes the judge ask).
        let fresh_ms = (pack_compliance::seed::seed_rows().expect("the shipped seed reads").iter().map(|row| row.verified_at).max().expect("rows") + 1_000) * 1_000;
        let now = vault.now();
        vault.machine.later(fresh_ms.saturating_sub(now));
        vault.install();
        for other in [pack_compliance::declaration(), pack_saved_query::declaration(), declaration()] {
            vault.vault_mut().install(&other);
        }
        let account = vault.connect(Placement::BearerHeader, KEPT).account;
        // The reply in the mailbox is copied by mail's own job: its record is the evidence of a reply.
        vault.fetch();
        let reply = vault.stored_rows().into_iter().find(|(_, row)| row.kind == pack_mail::kinds::MESSAGE).map(|(key, _)| key).expect("mail copied the reply");
        vault.reopen();
        let ladder: LadderAnswer = vault.owner(verbs::LADDER_PUT, &LadderPut { ladder: ladder() }, home());
        Crm { vault, account, ladder: ladder.ladder, reply }
    }

    pub fn owner<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.vault.owner(verb, args, home())
    }

    pub fn answer<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        self.vault.owner_answer(verb, args, home())
    }

    /// A contact of the core's own kind at `home()`, with a field `city`, put by the Owner with the core's verb.
    pub fn contact(&mut self, origin: &str) -> EntityId {
        let new = PutEntityInput { kind: KIND_CONTACT, origin: origin.as_bytes().to_vec(), label: format!("contact {origin}"), fields: [("city".to_string(), "Berlin".to_string())].into_iter().collect(), level: level::PRIVATE, written_from: Vec::new() };
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&new).expect("plain data"), ..ActInput::default() };
        let key: RowKey = done_as(self.vault.owner_frame(PUT_ENTITY, frame, home()));
        EntityId(Id::from_stored(&key.key).expect("an entity's key is its id"))
    }

    /// The Owner states a claim about a contact with the core's own verb. The claim's key.
    pub fn core_claim(&mut self, subject: EntityId, predicate: &str, value: &str, origin: &str) -> RowKey {
        let claim = StateClaimInput { kind: core_memory::shapes::KIND_CLAIM, subject, predicate: Name::parse(predicate).expect("a name"), value: value.to_string(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&claim).expect("plain data"), ..ActInput::default() };
        done_as(self.vault.owner_frame(STATE_CLAIM, frame, home()))
    }

    /// A contact the mail can reach and `compliance.judge` passes: an address, a place and a recorded basis.
    pub fn reachable_contact(&mut self, origin: &str, address: &str) -> EntityId {
        self.reachable_contact_at(origin, address, "UK")
    }

    /// [`Crm::reachable_contact`], observed at `place` (a jurisdiction token of compliance's).
    pub fn reachable_contact_at(&mut self, origin: &str, address: &str, place: &str) -> EntityId {
        let person = self.contact(origin);
        self.core_claim(person, "memory.contact.address", address, &format!("address of {origin}"));
        let facts = pack_compliance::forms::BasisFacts { recorded: true, explicit_opt_in: true, ..Default::default() };
        let basis = pack_compliance::forms::BasisValue { channel: "email".into(), facts, legal_form: Some("corporate".into()), list_source: Some("double_opt_in".into()), publication: Some(pack_compliance::forms::PublicationFacts { published_by_receiver: true, in_course_of_business: true, no_marketing_statement_attached: true }) };
        let _: pack_compliance::forms::Claimed = self.owner(pack_compliance::verbs::BASIS_PUT, &pack_compliance::forms::BasisArgs { subject: person, basis, evidence: Vec::new() });
        let _: pack_compliance::forms::Claimed = self.owner(pack_compliance::verbs::PLACE_OBSERVE, &pack_compliance::forms::PlaceArgs { subject: person, observed: pack_compliance::forms::PlaceValue { place: place.into(), per_mille: 1000 } });
        person
    }

    /// A draft campaign with the ladder and a program of one step, `after_secs` after the enrolment.
    pub fn campaign(&mut self, query: Option<Id>, after_secs: u64, reviewed: bool) -> (Id, Id) {
        let made: CampaignAnswer = self.owner(verbs::CAMPAIGN_PUT, &CampaignPut { campaign: None, seen_version: 0, name: "herons 2026".into(), ladder: Some(self.ladder), guide: None, brief: None, postal_address: Some(POSTAL.into()), marking: Some(MARKING.into()) });
        let program: ProgramAnswer = self.owner(verbs::PROGRAM_PUT, &ProgramPut { campaign: made.campaign, seen_version: 0, name: "first notes".into(), query, steps: vec![self.step("step one", after_secs)] });
        if reviewed {
            self.review(made.campaign);
        }
        (made.campaign, program.steps[0])
    }

    pub fn step(&self, name: &str, after_secs: u64) -> StepPut {
        StepPut { step_ref: id(name), channel: "email".into(), sender: self.account, basis_evidence: id("basis"), subject: Some(SUBJECT.into()), after_secs, arm: None, words: STEP_WORDS.into() }
    }

    /// The Owner reads the campaign and reviews the copy of every step of the program's version he read: an act
    /// of its own, after the put.
    pub fn review(&mut self, campaign: Id) -> ProgramAnswer {
        let read: CampaignView = self.owner(verbs::CAMPAIGN_READ, &CampaignId { campaign });
        self.owner(verbs::PROGRAM_REVIEW, &ProgramReview { campaign, seen_version: read.program_version, steps: read.steps.iter().map(|step| step.step).collect() })
    }

    /// The Owner's own `crm.step.send` of one step to one member, naming `address`: the Gate's answer as it is.
    pub fn send(&mut self, campaign: Id, person: EntityId, step: Id, address: &str) -> CallAnswer {
        self.vault.owner_frame(verbs::STEP_SEND, send_frame(campaign, person, step, address), home())
    }

    pub fn launch(&mut self, campaign: Id) -> CampaignAnswer {
        let read: CampaignView = self.owner(verbs::CAMPAIGN_READ, &CampaignId { campaign });
        self.owner(verbs::CAMPAIGN_LAUNCH, &CampaignRef { campaign, seen_version: read.version })
    }

    pub fn enroll(&mut self, campaign: Id, person: EntityId) -> MemberAnswer {
        let channels = vec![ChannelArg { channel: "email".into(), basis_evidence: id("basis"), sender: self.account }];
        self.owner(verbs::MEMBER_ENROLL, &EnrollArgs { campaign, person, channels })
    }

    pub fn members(&mut self, campaign: Id) -> Vec<MemberSeen> {
        self.owner(verbs::MEMBERS, &MembersArgs { campaign, after: None, limit: 0 })
    }

    /// Every stored row, after a close; the vault is opened again.
    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows
    }

    pub fn entries(&mut self) -> Vec<EntryRow> {
        self.stored().into_iter().filter(|(key, _)| key.table == pack_crm::kinds::TABLE_ENTRY).filter_map(|(_, row)| row.read_in_form().ok()).collect()
    }

    /// The claims of one of the pack's kinds that wait for a person's approval: each with its subject and id.
    pub fn waiting(&mut self, kind: &Name) -> Vec<(EntityId, core_pack_api::rows::memory::ClaimId)> {
        use core_pack_api::rows::memory::{ApprovalState, ClaimBody, TABLE_CLAIM, claim_of_key};
        self.stored().into_iter().filter(|(key, row)| key.table == TABLE_CLAIM && &row.kind == kind && row.read::<ClaimBody>().is_some_and(|claim| claim.approval == ApprovalState::Proposed)).filter_map(|(key, _)| claim_of_key(&key)).collect()
    }

    /// The Owner accepts the one claim of `kind` that waits about `person`.
    pub fn accept_the_one_waiting(&mut self, kind: &Name, person: EntityId) {
        let waiting: Vec<_> = self.waiting(kind).into_iter().filter(|(subject, _)| *subject == person).collect();
        assert_eq!(waiting.len(), 1, "one claim of {kind} waits about that person: {waiting:?}");
        let _: Claimed = self.owner(verbs::PROPOSAL_ACCEPT, &ProposalRef { person, claim: waiting[0].1 });
    }

    /// The stored claims of one of the pack's kinds, after a close; the vault is opened again.
    pub fn stored_claims(&mut self, kind: &Name) -> usize {
        self.stored().into_iter().filter(|(key, row)| key.table == core_pack_api::rows::memory::TABLE_CLAIM && &row.kind == kind).count()
    }

    /// Answers every open ask with a yes, tick by tick, until none is open: the class of each ask, in order. Before
    /// each yes nothing new has left (the count at the far side is what it was).
    pub fn answer_every_ask(&mut self) -> Vec<Name> {
        let mut classes = Vec::new();
        for _ in 0..6 {
            let asks = self.vault.open_asks();
            if asks.is_empty() {
                break;
            }
            classes.extend(asks.iter().map(|ask| ask.class.clone()));
            let (_, refused) = self.vault.confirm_every_open_ask();
            assert!(refused.is_empty(), "{refused:?}");
            self.vault.ticks(6);
        }
        classes
    }

    /// The messages the far side took for sending.
    pub fn sent(&self) -> usize {
        self.vault.far.lock().expect("the mailbox").sent.len()
    }
}

pub fn ladder() -> Ladder {
    let stage = |key: &str| StageDefinition { key: StageKey(key.into()), label: format!("stage {key}") };
    let rule = |from: Option<&str>, to: &str, class, attested| StageTransitionRule { from: from.map(|key| StageKey(key.into())), to: StageKey(to.into()), evidence_class: class, owner_attested_allowed: attested };
    Ladder {
        key: "door ladder".into(),
        stages: vec![stage("contacted"), stage("replied"), stage("met"), stage("proposal"), stage("deposit")],
        // The stage a document and its send receipt earn is the ladder's proposal stage: the owner's word is
        // admissible only past it, whatever a rule's own flag says.
        transitions: vec![
            rule(None, "replied", StageEvidenceClass::MeaningfulReply, false),
            rule(Some("replied"), "met", StageEvidenceClass::CalendarEventOutcome, true),
            rule(Some("replied"), "proposal", StageEvidenceClass::DocumentArtifactAndSendReceipt, true),
            rule(Some("proposal"), "deposit", StageEvidenceClass::CounterpartyLedger, true),
        ],
        reply_routes: vec![ReplyRouteRule { code: ReplyCode::NotInterested, disposition: ReplyDisposition::Exit }, ReplyRouteRule { code: ReplyCode::PositiveLater, disposition: ReplyDisposition::Snooze }, ReplyRouteRule { code: ReplyCode::Complaint, disposition: ReplyDisposition::Suppress }],
        no_show_recovery: NoShowRecoveryRule { same_day_reschedule: true, bump_after_secs: 259_200, snooze_after_failed_bump: true },
    }
}

pub fn entity_key(id: Id) -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id)
}

pub fn send_frame(campaign: Id, person: EntityId, step: Id, address: &str) -> ActInput {
    ActInput { args: postcard::to_allocvec(&StepSendArgs { campaign, person, step }).expect("plain data"), recipients: to(address), ..ActInput::default() }
}

pub fn to(address: &str) -> Vec<Recipient> {
    vec![Recipient { role: RecipientRole::To, address: address.into() }]
}

pub fn elsewhere() -> Place {
    mail::elsewhere()
}

pub const OWN_ADDRESS: &str = ADDRESS;

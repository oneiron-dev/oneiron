//! The pack's input and output forms (postcard, inside the core's frame) and the stored values of its rows.
//! A claim's value is JSON text of the form named at its kind. The names of the forms are in [`names`].

use crate::ladder::{Ladder, ReplyCode, StageEvidenceClass};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{ClaimId, EntityId};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CAMPAIGN_PUT: Name = Name::new("crm.form.campaign_put");
    pub const CAMPAIGN_REF: Name = Name::new("crm.form.campaign_ref");
    pub const CAMPAIGN_ANSWER: Name = Name::new("crm.form.campaign_answer");
    pub const CAMPAIGN_ID: Name = Name::new("crm.form.campaign_id");
    pub const CAMPAIGN_VIEW: Name = Name::new("crm.form.campaign_view");
    pub const PROGRAM_PUT: Name = Name::new("crm.form.program_put");
    pub const PROGRAM_ANSWER: Name = Name::new("crm.form.program_answer");
    pub const PROGRAM_REVIEW: Name = Name::new("crm.form.program_review");
    pub const LADDER_PUT: Name = Name::new("crm.form.ladder_put");
    pub const LADDER_ANSWER: Name = Name::new("crm.form.ladder_answer");
    pub const ENROLL_ARGS: Name = Name::new("crm.form.enroll_args");
    pub const MEMBER_PAUSE: Name = Name::new("crm.form.member_pause");
    pub const MEMBER_REF: Name = Name::new("crm.form.member_ref");
    pub const PERSON_REF: Name = Name::new("crm.form.person_ref");
    pub const MEMBER_ANSWER: Name = Name::new("crm.form.member_answer");
    pub const SUPPRESSED: Name = Name::new("crm.form.suppressed");
    pub const MEMBERS_ARGS: Name = Name::new("crm.form.members_args");
    pub const MEMBERS: Name = Name::new("crm.form.members");
    pub const PIPELINE: Name = Name::new("crm.form.pipeline");
    pub const DOSSIER: Name = Name::new("crm.form.dossier");
    pub const ADVANCE_ARGS: Name = Name::new("crm.form.advance_args");
    pub const STAGE_ANSWER: Name = Name::new("crm.form.stage_answer");
    pub const REPLY_ARGS: Name = Name::new("crm.form.reply_args");
    pub const ROUTED: Name = Name::new("crm.form.routed");
    pub const FIT_ARGS: Name = Name::new("crm.form.fit_args");
    pub const CADENCE_ARGS: Name = Name::new("crm.form.cadence_args");
    pub const CLAIMED: Name = Name::new("crm.form.claimed");
    pub const PROPOSAL_REF: Name = Name::new("crm.form.proposal_ref");
    pub const STEP_SEND_ARGS: Name = Name::new("crm.form.step_send_args");
    pub const STEP_SENT: Name = Name::new("crm.form.step_sent");
    /// The frame of an armed firing (the core's `armed_about`), of a heard stretch (`HeardChanges`).
    pub const CORE_FRAME: Name = Name::new("crm.form.core_frame");
    pub const NOTHING: Name = Name::new("crm.form.nothing");
}

// ---------------------------------------------------------------------------------------------
// Campaigns, programs, ladders
// ---------------------------------------------------------------------------------------------

/// The life of a campaign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampaignState {
    Draft,
    Launched,
    Paused,
    Archived,
}

/// `crm.campaign.put`: a new campaign (`campaign: None`, `seen_version: 0`) at the call's place, or the next
/// version of one. `ladder` is the id `crm.ladder.put` answered; `guide` the house guide's note; `brief` the note
/// that is the offer's brief (read as words; no price is enforced from it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPut {
    pub campaign: Option<Id>,
    pub seen_version: u64,
    pub name: String,
    pub ladder: Option<Id>,
    pub guide: Option<Id>,
    pub brief: Option<Id>,
    /// The sender's postal address, one line: where it is given every step's mail ends with it, and
    /// `compliance.judge` is told a physical address is present.
    pub postal_address: Option<String>,
    /// The line that marks the mail as commercial (where a rule asks for one): where it is given every step's
    /// mail begins with it, and `compliance.judge` is told the marking is present.
    pub marking: Option<String>,
}

/// `crm.campaign.pause`, `.resume`, `.archive`, `.launch`: the campaign and the version the caller read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignRef {
    pub campaign: Id,
    pub seen_version: u64,
}

/// What a write of a campaign answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignAnswer {
    pub campaign: Id,
    pub version: u64,
    pub state: CampaignState,
}

/// `crm.campaign.read`, `crm.pipeline`: the campaign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignId {
    pub campaign: Id,
}

/// One step as `crm.campaign.read` gives it. `words` is the step's document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepView {
    pub step: Id,
    pub channel: String,
    pub sender: Id,
    pub subject: Option<String>,
    pub after_secs: u64,
    pub arm: Option<String>,
    pub words: String,
    pub reviewed: bool,
}

/// What `crm.campaign.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignView {
    pub campaign: Id,
    pub name: String,
    pub state: CampaignState,
    pub version: u64,
    pub launcher: Option<Id>,
    pub ladder: Option<Id>,
    pub guide: Option<Id>,
    pub brief: Option<Id>,
    pub postal_address: Option<String>,
    pub marking: Option<String>,
    pub query: Option<Id>,
    pub program_version: u64,
    pub steps: Vec<StepView>,
}

/// One step of `crm.program.put`. `step_ref` is the caller's own id of the step (stable across versions);
/// `sender` the sending account (mail's account id) that stays with the person; `basis_evidence` the row that is
/// the basis for contact on this channel; `after_secs` the wait after the step before (or after the enrolment);
/// `words` what the step sends. A put never says that a copy is reviewed: `crm.program.review` does, apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepPut {
    pub step_ref: Id,
    pub channel: String,
    pub sender: Id,
    pub basis_evidence: Id,
    pub subject: Option<String>,
    pub after_secs: u64,
    pub arm: Option<String>,
    pub words: String,
}

/// `crm.program.review`: a person read the copy of `steps` in the program's version `seen_version` and lets it
/// send. A program put since (another version) refuses the review: it names the words that person read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramReview {
    pub campaign: Id,
    pub seen_version: u64,
    pub steps: Vec<Id>,
}

/// `crm.program.put`: the one program of a campaign, whole (its steps in order), at the version the caller read
/// (0 for the first). `query` is the saved query it draws from (`savedquery.put` answered it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramPut {
    pub campaign: Id,
    pub seen_version: u64,
    pub name: String,
    pub query: Option<Id>,
    pub steps: Vec<StepPut>,
}

/// What `crm.program.put` answers: the program, its version, and each step's entity in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramAnswer {
    pub program: Id,
    pub version: u64,
    pub steps: Vec<Id>,
}

/// `crm.ladder.put`: a ladder, checked by `ladder::check_ladder`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderPut {
    pub ladder: Ladder,
}

/// What `crm.ladder.put` answers: the record's id, which a campaign names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LadderAnswer {
    pub ladder: Id,
}

// ---------------------------------------------------------------------------------------------
// Memberships
// ---------------------------------------------------------------------------------------------

/// A membership's state as a read and a write's answer give it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberStateSeen {
    Enrolled,
    Paused { until: Option<u64>, new_trigger: bool },
    Exited,
    Suppressed,
}

/// One channel of a member: its name (`email`), the row that is the basis for contact, the sending account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelArg {
    pub channel: String,
    pub basis_evidence: Id,
    pub sender: Id,
}

/// `crm.member.enroll`: a person enrolled by hand into a campaign at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollArgs {
    pub campaign: Id,
    pub person: EntityId,
    pub channels: Vec<ChannelArg>,
}

/// `crm.member.pause`: until a moment (UNIX seconds), until a new trigger, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberPause {
    pub campaign: Id,
    pub person: EntityId,
    pub until: Option<u64>,
    pub new_trigger: bool,
}

/// `crm.member.exit`: one person of one campaign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberRef {
    pub campaign: Id,
    pub person: EntityId,
}

/// `crm.member.suppress`, `crm.dossier`: one person, in every campaign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRef {
    pub person: EntityId,
}

/// What a write of a membership answers: the head it wrote and the state the fold reads now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberAnswer {
    pub head: ClaimId,
    pub state: MemberStateSeen,
    /// The entries armed by this write (a launched campaign's first step for a new member).
    pub armed: u32,
}

/// What `crm.member.suppress` answers: how many memberships it suppressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suppressed {
    pub memberships: u32,
}

/// `crm.members`: one page of a campaign's members, in the order of the persons' ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MembersArgs {
    pub campaign: Id,
    pub after: Option<EntityId>,
    /// 0 asks for `crm.members.page_size`.
    pub limit: u32,
}

/// One member as a read gives it: the fold of the heads the reader is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberSeen {
    pub person: EntityId,
    pub campaign: Id,
    pub state: MemberStateSeen,
    pub since: u64,
    pub heads: u32,
    pub channels: Vec<String>,
    pub by_query: Option<Id>,
    pub stage: Option<String>,
}

/// How many members stand at one stage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageCount {
    pub stage: String,
    pub members: u32,
}

/// What `crm.pipeline` answers: the ladder's stages in order with their members, and the members by state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pipeline {
    pub stages: Vec<StageCount>,
    pub no_stage: u32,
    pub enrolled: u32,
    pub paused: u32,
    pub exited: u32,
    pub suppressed: u32,
}

/// What `crm.dossier` answers of one person: the memberships, the fit, the cadence and the last contact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dossier {
    pub memberships: Vec<MemberSeen>,
    pub fits: Vec<(Id, bool)>,
    pub cadence_every_secs: Option<u64>,
    pub last_contact: Option<LastContact>,
    /// Seconds the next contact is overdue by the cadence; `None` with no cadence or none overdue.
    pub overdue_secs: Option<u64>,
}

// ---------------------------------------------------------------------------------------------
// Stages, replies, fit, cadence
// ---------------------------------------------------------------------------------------------

/// `crm.stage.advance` and `crm.stage.attest`: the stage to move to, the class of the evidence and the rows that
/// are the evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvanceArgs {
    pub campaign: Id,
    pub person: EntityId,
    pub to: String,
    pub evidence_class: StageEvidenceClass,
    pub evidence: Vec<RowKey>,
}

/// What a stage move answers: the claim, the stage, and whether it landed (false: proposed, a person accepts it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageAnswer {
    pub claim: ClaimId,
    pub stage: String,
    pub landed: bool,
}

/// `crm.reply.route`: a coded reply of a member. `reply` is the row of the message; `occurred_at` its moment
/// (UNIX seconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyArgs {
    pub campaign: Id,
    pub person: EntityId,
    pub code: ReplyCode,
    pub reply: RowKey,
    pub occurred_at: u64,
}

/// What the route did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Routed {
    Advanced { stage: String, landed: bool },
    Paused { until: Option<u64> },
    Referral,
    Recorded,
    Exited,
    Suppressed { memberships: u32 },
}

/// `crm.fit.set`: a human's verdict for one profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FitArgs {
    pub person: EntityId,
    pub profile: Id,
    pub fit: bool,
}

/// `crm.cadence.set`: how often the owner wants contact with this person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CadenceArgs {
    pub person: EntityId,
    pub every_secs: u64,
}

/// `crm.proposal.accept`: a claim of this pack about a person that waits for approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalRef {
    pub person: EntityId,
    pub claim: ClaimId,
}

/// What a write of one claim answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    pub claim: ClaimId,
}

// ---------------------------------------------------------------------------------------------
// The send of a step
// ---------------------------------------------------------------------------------------------

/// `crm.step.send` by hand: one step to one member. The frame's recipients name the member's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSendArgs {
    pub campaign: Id,
    pub person: EntityId,
    pub step: Id,
}

/// Where one entry stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryState {
    /// Armed for its moment; nothing was handed to the sending pack.
    Due,
    /// The sending pack took the send; its outcome is not proved yet.
    Sending,
    /// The sending pack's row proves the send.
    Sent,
    /// The sending pack's row says it failed.
    Failed,
    /// Nobody could confirm the send; it is not sent again.
    NotConfirmed,
    /// Its moment came and the pack's own job sent nothing (no send leaves on the pack's own Grant alone): it
    /// waits for a person's `crm.step.send`, under that person's own power.
    AwaitsSender,
}

/// What `crm.step.send` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSent {
    pub entry: Id,
    pub state: EntryState,
    /// The sending pack's id of the outgoing message, once it took the send.
    pub outgoing: Option<Id>,
}

// ---------------------------------------------------------------------------------------------
// Stored values
// ---------------------------------------------------------------------------------------------

/// The value of a `crm.member` claim (JSON): one head of a membership.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberStored {
    pub campaign: Id,
    /// The entry into the campaign this head belongs to: the epoch of the saved query's change, or the id of the
    /// act that enrolled by hand. An entry (one send of one step) is keyed by it.
    pub enrollment: Id,
    pub state: MemberStateSeen,
    pub channels: Vec<ChannelArg>,
    /// The saved query and the epoch this head came from; `None` for a head a person wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derivation: Option<(Id, Id)>,
    /// When this head took its state (UNIX seconds).
    pub since: u64,
}

/// The value of a `crm.stage` claim (JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageStored {
    pub campaign: Id,
    pub stage: String,
    pub evidence_class: StageEvidenceClass,
    /// True where the move rests on the owner's own word (`crm.stage.attest`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attested: bool,
}

/// The value of a `crm.fit` claim (JSON).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FitStored {
    pub profile: Id,
    pub fit: bool,
}

/// The value of a `crm.cadence` claim (JSON).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CadenceStored {
    pub every_secs: u64,
}

/// The value of a `crm.last_contact` claim (JSON), and what `crm.dossier` shows of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastContact {
    pub at: u64,
    pub medium: String,
    pub evidence_class: Option<StageEvidenceClass>,
}

/// `crm.entry`: one send of one step to one member, at the key of its id. Ids, a state and moments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryRow {
    pub campaign: Id,
    pub person: EntityId,
    pub step: Id,
    pub state: EntryState,
    pub due: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outgoing: Option<Id>,
    /// How often the job looked at the sending pack's row and found the send not ended.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub looks: u32,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// A campaign as the body reads it: the entity's own fields (JSON text in its field `crm`: `origin`, `ladder`,
/// `guide`, `brief`, `postal_address`, `marking`) and its life (the row `crm.campaign_life`: `state`,
/// `paused_from`, `version`, `launcher`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignStored {
    /// The origin the entity was made from: a put of the next version names it again.
    pub origin: Vec<u8>,
    pub state: CampaignState,
    /// The state a resume brings back.
    pub paused_from: Option<CampaignState>,
    pub version: u64,
    pub launcher: Option<Id>,
    pub ladder: Option<Id>,
    pub guide: Option<Id>,
    pub brief: Option<Id>,
    pub postal_address: Option<String>,
    pub marking: Option<String>,
}

/// The entity's own fields of a campaign: JSON text in its field `crm`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignFields {
    pub origin: Vec<u8>,
    pub ladder: Option<Id>,
    pub guide: Option<Id>,
    pub brief: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub postal_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marking: Option<String>,
}

/// `crm.campaign_life`: at the key of the campaign's stored id, then `/life`. Ids, a state and a count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignLife {
    pub state: CampaignState,
    pub paused_from: Option<CampaignState>,
    pub version: u64,
    pub launcher: Option<Id>,
}

/// The stored fields of a program and of a step: JSON text in the entity's field `crm`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramStored {
    pub campaign: Id,
    pub query: Option<Id>,
    pub version: u64,
    pub steps: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepStored {
    pub campaign: Id,
    pub step_ref: Id,
    pub channel: String,
    pub sender: Id,
    pub basis_evidence: Id,
    pub subject: Option<String>,
    pub after_secs: u64,
    pub arm: Option<String>,
    pub reviewed: bool,
    /// What the review was given with: the id of the campaign's own lines that leave round the step's words (its
    /// marking and its postal address) as they stood. A review counts only while they stand so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_with: Option<Id>,
}

/// The forms of the packs this pack calls or hears, copied from their published pages (`NOTES.md` says which);
/// a test compares each with the landed pack's own bytes.
pub mod leans {
    use core_pack_api::Recipient;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    // --- saved-query: the change record this pack hears ---
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Transition {
        Entered,
        Left,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Cause {
        Data,
        Scope,
        Definition,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Change {
        pub id: Id,
        pub query: Id,
        pub entity: Id,
        pub epoch: Id,
        pub transition: Transition,
        pub cause: Cause,
        pub version: u64,
        pub detected_at: u64,
        pub decided_by: Vec<(RowKey, u8, Place)>,
    }

    /// `savedquery.changes`: one page of a query's changes, after the entity, the epoch and the id of the last read.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ChangesArgs {
        pub query: Id,
        pub entity: Option<Id>,
        pub after: Option<(Id, Id, Id)>,
        pub limit: u32,
    }

    // --- compliance: the judge ---
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum RuleKind {
        LawfulBasis,
        SenderId,
        PhysicalAddress,
        OptoutMechanism,
        OptoutDeadline,
        ContentMarking,
        Records,
        SourceHygiene,
    }

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub struct RuleRef {
        pub place: String,
        pub channel: String,
        pub kind: RuleKind,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct BasisFacts {
        pub recorded: bool,
        pub explicit_opt_in: bool,
        pub obtained_in_sale: bool,
        pub obtained_in_sale_negotiation: bool,
        pub similar_offering: bool,
        pub no_objection: bool,
        pub optout_offered_at_collection: bool,
        pub charitable_purpose: bool,
        pub expressed_support: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PublicationFacts {
        pub published_by_receiver: bool,
        pub in_course_of_business: bool,
        pub no_marketing_statement_attached: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PlaceObservation {
        pub place: String,
        pub observed_at: u64,
        pub per_mille: u16,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct SenderFacts {
        pub sender_identity_present: bool,
        pub physical_address_present: bool,
        pub optout_mechanism_present: bool,
        pub commercial_marking_present: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct ReceiverFacts {
        pub places: Vec<PlaceObservation>,
        pub legal_form: Option<String>,
        pub list_source: Option<String>,
        pub publication: Option<PublicationFacts>,
        pub basis: BasisFacts,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct JudgeArgs {
        pub channel: String,
        pub sender: SenderFacts,
        pub receivers: Vec<ReceiverFacts>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    pub enum AskReason {
        UnknownLegalForm,
        UnknownListSource,
        MissingPublicationContext,
        MissingMessageElement,
        MissingLawfulBasis,
        BasisEvidenceMissing,
        StaleRule,
        RuleViolation,
        NoRecordedOptIn,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Finding {
        pub reason: AskReason,
        pub rule: Option<RuleRef>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Verdict {
        pub place_judged: String,
        pub bound: Vec<RuleRef>,
        pub asks: Vec<Finding>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Verdicts {
        pub verdicts: Vec<Verdict>,
    }

    // --- mail: the account list, a draft, its head and the send ---
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AccountSeen {
        pub account: Id,
        pub address: String,
        pub service: Name,
        pub connected: bool,
        pub refused_with: Option<Name>,
        pub landed: u64,
        pub copy_minutes_left: Option<u64>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftArgs {
        pub outgoing: Option<Id>,
        pub account: Id,
        pub recipients: Vec<Recipient>,
        pub subject: String,
        pub text: String,
        pub answers: Option<Id>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftOutput {
        pub outgoing: Id,
        pub revision: u32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OutgoingRef {
        pub outgoing: Id,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum OutgoingState {
        Drafted,
        Sending,
        Sent,
        Failed,
        NotConfirmed,
        Discarded,
    }

    /// The first fields of mail's stored `OutgoingRow`, in its order: what a hearer of `mail.outgoing` reads.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OutgoingRowHead {
        pub account: Id,
        pub login: Id,
        pub revision: u32,
        pub draft: Id,
        pub answers: Option<Id>,
        pub state: OutgoingState,
    }

    /// The first fields of mail's `DraftView`, in its order: what a send names and where the message stands.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftViewHead {
        pub outgoing: Id,
        pub version: Id,
        pub revision: u32,
        pub draft: Id,
        pub draft_version: Id,
        pub state: OutgoingState,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SendArgs {
        pub outgoing: Id,
        pub version: Id,
        pub draft_version: Id,
    }

    // --- compliance: the values of its claims on a person (JSON text), which the judge's facts are read from ---
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct BasisValue {
        pub channel: String,
        pub facts: BasisFacts,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub legal_form: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub list_source: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub publication: Option<PublicationFacts>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PlaceValue {
        pub place: String,
        pub per_mille: u16,
    }
}

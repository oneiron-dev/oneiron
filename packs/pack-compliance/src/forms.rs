//! The pack's forms: the stored row of a rule, the claims' values, and each verb's input and output (postcard
//! inside the core's frame). Every name another pack calls with is here; `NOTES.md` lists them.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{ClaimId, EntityId, RecordId};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const JUDGE_ARGS: Name = Name::new("compliance.form.judge_args");
    pub const VERDICTS: Name = Name::new("compliance.form.verdicts");
    pub const RULES_READ_ARGS: Name = Name::new("compliance.form.rules_read_args");
    pub const RULES: Name = Name::new("compliance.form.rules");
    pub const COVERAGE_ARGS: Name = Name::new("compliance.form.coverage_args");
    pub const COVERAGE: Name = Name::new("compliance.form.coverage");
    pub const RULES_CHANGE: Name = Name::new("compliance.form.rules_change");
    pub const CHANGED: Name = Name::new("compliance.form.changed");
    pub const VERIFY_ARGS: Name = Name::new("compliance.form.verify_args");
    pub const VERIFIED: Name = Name::new("compliance.form.verified");
    pub const MARK_ARGS: Name = Name::new("compliance.form.mark_args");
    pub const UNMARK_ARGS: Name = Name::new("compliance.form.unmark_args");
    pub const BASIS_ARGS: Name = Name::new("compliance.form.basis_args");
    pub const PLACE_ARGS: Name = Name::new("compliance.form.place_args");
    pub const CLAIMED: Name = Name::new("compliance.form.claimed");
}

/// The place of law that matches every receiver of unknown place: the explicit disposition row's place.
pub const PLACE_NONE: &str = "none";
/// The channel of a row that matches every channel.
pub const CHANNEL_ANY: &str = "*";

// ---------------------------------------------------------------------------------------------
// The rule row (held as JSON in the record of `compliance.rule`; also the input of tighten and loosen)
// ---------------------------------------------------------------------------------------------

/// What a row governs. Spelt as the seed spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// What lawful basis the send needs.
    LawfulBasis,
    /// The sender's identity must be present and not concealed.
    SenderId,
    /// A postal address must appear in the message.
    PhysicalAddress,
    /// A working way out must appear in the message.
    OptoutMechanism,
    /// How fast a way out must be honoured: after the send, so it never decides a send.
    OptoutDeadline,
    /// The commercial nature of the message must be identifiable.
    ContentMarking,
    /// What evidence must be kept: after the send, so it never decides a send.
    Records,
    /// How the address entered the list.
    SourceHygiene,
}

impl RuleKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LawfulBasis => "lawful_basis",
            Self::SenderId => "sender_id",
            Self::PhysicalAddress => "physical_address",
            Self::OptoutMechanism => "optout_mechanism",
            Self::OptoutDeadline => "optout_deadline",
            Self::ContentMarking => "content_marking",
            Self::Records => "records",
            Self::SourceHygiene => "source_hygiene",
        }
    }
}

/// Whether a row's requirement admits a business receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum B2bExemption {
    Yes,
    No,
    /// The exemption depends on the evidence the row names (`RuleRow::exemption_evidence`).
    Conditional,
}

/// The check a conditional exemption asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExemptionEvidence {
    /// The receiver's legal form must be known.
    LegalForm,
    /// A publication context must prove all three of its facts.
    PublicationContext,
}

/// The source a row was read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSource {
    pub citation: String,
    pub url: String,
}

/// A lawful-basis row's lawful basis as data: it holds when ANY branch holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasisRequirement {
    pub any_of: Vec<BasisBranch>,
}

/// One lawful basis: it holds when EVERY fact in it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasisBranch {
    pub all_of: Vec<BasisFact>,
}

/// One fact a lawful basis can need: its name, and the legal forms of the two facts that name them (empty for
/// every other fact). The seed's spelling: `{"fact": "legal_form_in", "tokens": ["company"]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasisFact {
    pub fact: FactName,
    #[serde(default)]
    pub tokens: Vec<String>,
}

/// The facts a lawful basis can name (old `BasisFact`'s variants, spelt as the seed spells them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactName {
    /// The receiver opted in explicitly, now, for this channel and sender.
    ExplicitOptIn,
    /// The receiver's recorded legal form is one of `tokens`.
    LegalFormIn,
    /// The receiver's legal form is recorded and none of `tokens`; an unknown form fails it.
    LegalFormNotIn,
    /// The receiver's legal form is recorded at all.
    LegalFormRecorded,
    /// The details were obtained in connection with a completed sale.
    ObtainedInSale,
    /// The details were obtained in a sale or in negotiations for one.
    ObtainedInSaleOrNegotiation,
    /// The message markets only the sender's own similar offerings.
    SimilarOffering,
    /// The receiver has not refused or objected.
    NoObjection,
    /// A free means of refusing was offered at collection.
    OptOutOfferedAtCollection,
    /// This message carries a working means of refusing (the sender's message facts).
    OptOutInMessage,
    /// A charity, furthering its charitable purposes only.
    CharitablePurpose,
    /// The details came while the receiver expressed interest in or support for those purposes.
    ExpressedSupport,
    /// A publication context proves all three of its facts.
    PublicationContext,
}

/// One row of outreach law, whole: the fields that decide a send (stored in `compliance.rule_in_force`) and its
/// words (stored in the record of `compliance.rule`); what
/// tighten and loosen take. A row is replaced whole, never edited; its identity is `(place, channel, kind)` at the
/// Scope place it was put at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRow {
    /// The place of law, a tree: `UK`, `EU`, `EU/DE`; `none` is the disposition row of an unknown place.
    #[serde(alias = "jurisdiction")]
    pub place: String,
    /// The channel (`email`, `linkedin`), or `*` for every channel.
    pub channel: String,
    #[serde(alias = "rule_kind")]
    pub kind: RuleKind,
    /// The requirement in the source's own terms. Read by people, compared byte for byte, never parsed.
    pub requirement: String,
    pub b2b_exemption: B2bExemption,
    /// A lawful-basis row's requirement as data; present, it is the row's whole check of the basis.
    #[serde(default)]
    pub basis_requirement: Option<BasisRequirement>,
    /// A conditional lawful-basis row with no `basis_requirement`: the evidence its exemption asks for (in the seed, the
    /// pack's binding of the row's place).
    #[serde(default)]
    pub exemption_evidence: Option<ExemptionEvidence>,
    /// A source-hygiene row: the list sources that are themselves a violation (in the seed, the pack's list).
    #[serde(default)]
    pub prohibited_list_sources: Vec<String>,
    pub source: RuleSource,
    /// When a person last checked the row against its source (Unix seconds).
    pub verified_at: u64,
    /// The row's revision, advanced when its requirement changes.
    pub version: u32,
    /// What getting it wrong costs.
    pub penalty_note: String,
}

/// The field of a rule's record that holds its words as JSON ([`RuleWords`]).
pub const FIELD_WORDS: &str = "words";

/// The words of a rule: read by people, deciding no send. They are the rule's record (its text, and this form in
/// its field [`FIELD_WORDS`]); no table of the pack's own holds them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleWords {
    pub requirement: String,
    pub penalty_note: String,
    pub source: RuleSource,
}

/// The stored form of `compliance.rule_in_force`, in the pack's own table, which only the pack's verbs write: the
/// row in force of one identity at the place the row sits at. It holds every field the judge reads (tokens,
/// states, numbers and moments; no free text) and the id of the record that holds the rule's words. The judge
/// reads this row alone: a record that does not show changes no verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleInForce {
    pub rule: RuleRef,
    pub version: u32,
    pub verified_at: u64,
    pub b2b_exemption: B2bExemption,
    pub basis_requirement: Option<BasisRequirement>,
    pub exemption_evidence: Option<ExemptionEvidence>,
    pub prohibited_list_sources: Vec<String>,
    pub record: RecordId,
}

impl RuleInForce {
    pub fn of(row: &RuleRow, record: RecordId) -> Self {
        RuleInForce {
            rule: row.rule_ref(),
            version: row.version,
            verified_at: row.verified_at,
            b2b_exemption: row.b2b_exemption,
            basis_requirement: row.basis_requirement.clone(),
            exemption_evidence: row.exemption_evidence,
            prohibited_list_sources: row.prohibited_list_sources.clone(),
            record,
        }
    }

    /// The whole row: these fields and the words; words that do not show read as empty.
    pub fn row(&self, words: Option<&RuleWords>) -> RuleRow {
        let empty = || RuleWords { requirement: String::new(), penalty_note: String::new(), source: RuleSource { citation: String::new(), url: String::new() } };
        let words = words.cloned().unwrap_or_else(empty);
        RuleRow {
            place: self.rule.place.clone(),
            channel: self.rule.channel.clone(),
            kind: self.rule.kind,
            requirement: words.requirement,
            b2b_exemption: self.b2b_exemption,
            basis_requirement: self.basis_requirement.clone(),
            exemption_evidence: self.exemption_evidence,
            prohibited_list_sources: self.prohibited_list_sources.clone(),
            source: words.source,
            verified_at: self.verified_at,
            version: self.version,
            penalty_note: words.penalty_note,
        }
    }
}

/// A row named by its identity.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RuleRef {
    pub place: String,
    pub channel: String,
    pub kind: RuleKind,
}

impl RuleRow {
    pub fn rule_ref(&self) -> RuleRef {
        RuleRef { place: self.place.clone(), channel: self.channel.clone(), kind: self.kind }
    }

    pub fn words(&self) -> RuleWords {
        RuleWords { requirement: self.requirement.clone(), penalty_note: self.penalty_note.clone(), source: self.source.clone() }
    }
}

// ---------------------------------------------------------------------------------------------
// The claims' values (the `value` text of a claim; JSON)
// ---------------------------------------------------------------------------------------------

/// `compliance.governed`: this person is worked by `worked_by` (a pack's name) since the claim's window opens.
/// `compliance.governed.unmark` withdraws the claim by Memory's own move. One standing mark per person and worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernedValue {
    pub worked_by: String,
}

/// `compliance.basis`: the lawful-basis facts of one person for one channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BasisValue {
    pub channel: String,
    pub facts: BasisFacts,
    #[serde(default)]
    pub legal_form: Option<String>,
    /// The list source's class, as its evidence row confirms it.
    #[serde(default)]
    pub list_source: Option<String>,
    #[serde(default)]
    pub publication: Option<PublicationFacts>,
}

/// `compliance.place`: the place of law observed, and how sure, per mille.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceValue {
    pub place: String,
    pub per_mille: u16,
}

// ---------------------------------------------------------------------------------------------
// The facts a verdict reads
// ---------------------------------------------------------------------------------------------

/// A person's basis record, as the evaluator may see it: all false with no record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BasisFacts {
    /// A basis record resolved for this person (its evidence row exists).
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

/// A publication context's three facts (old Art. 3(1)(iv) facts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationFacts {
    pub published_by_receiver: bool,
    pub in_course_of_business: bool,
    pub no_marketing_statement_attached: bool,
}

impl PublicationFacts {
    pub const fn exemption_holds(&self) -> bool {
        self.published_by_receiver && self.in_course_of_business && self.no_marketing_statement_attached
    }
}

/// One observation of a receiver's place (from a `compliance.place` claim).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceObservation {
    pub place: String,
    /// When it was observed (Unix seconds): the newest wins.
    pub observed_at: u64,
    /// How sure, per mille; over 1000 is no confidence at all.
    pub per_mille: u16,
}

/// The sender's facts of one message (the elements it carries).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SenderFacts {
    pub sender_identity_present: bool,
    pub physical_address_present: bool,
    pub optout_mechanism_present: bool,
    pub commercial_marking_present: bool,
}

/// What the evaluator knows of one receiver.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ReceiverFacts {
    pub places: Vec<PlaceObservation>,
    pub legal_form: Option<String>,
    pub list_source: Option<String>,
    pub publication: Option<PublicationFacts>,
    pub basis: BasisFacts,
}

// ---------------------------------------------------------------------------------------------
// The verbs' inputs and outputs
// ---------------------------------------------------------------------------------------------

/// `compliance.judge`: receivers, one channel, the sender's facts. At most `judge::MOST_RECEIVERS` receivers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    pub channel: String,
    pub sender: SenderFacts,
    pub receivers: Vec<ReceiverFacts>,
}

/// Why a send asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AskReason {
    UnknownLegalForm,
    UnknownListSource,
    MissingPublicationContext,
    MissingMessageElement,
    MissingLawfulBasis,
    BasisEvidenceMissing,
    StaleRule,
    /// A row is violated on its own terms, or no lawful-basis row covers the place and channel.
    RuleViolation,
    /// `compliance.contact_without_recorded_objection` is off and the person has no recorded opt-in.
    NoRecordedOptIn,
}

/// One reason, and the row it came from (none when no row covers the place and channel at all).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub reason: AskReason,
    pub rule: Option<RuleRef>,
}

/// The verdict for one receiver: it passes when `asks` is empty. `asks[0]` is the old evaluator's first block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// The place whose rows judged (the observed one, or `compliance.strict_place`).
    pub place_judged: String,
    /// Every row that binds the send, in one order.
    pub bound: Vec<RuleRef>,
    /// Every reason it asks, in the order the rows are judged.
    pub asks: Vec<Finding>,
}

impl Verdict {
    pub fn passes(&self) -> bool {
        self.asks.is_empty()
    }
}

/// What `compliance.judge` answers: one verdict per receiver, in the order handed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdicts {
    pub verdicts: Vec<Verdict>,
}

/// `compliance.rules.read`: the rows of one place of law (and its parents) and one channel; `None` for all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RulesReadArgs {
    pub place: Option<String>,
    pub channel: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub rows: Vec<RuleRow>,
    /// The rows whose words do not show to this reader (the record is archived, deleted, erased or withheld):
    /// each is in force and judged as before; its requirement, penalty note and source read as empty.
    pub words_not_shown: Vec<RuleRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CoverageArgs {}

/// What `compliance.coverage` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    /// The places of law the rows name (the disposition row's `none` apart).
    pub places: Vec<String>,
    /// The channels the rows name (`*` apart).
    pub channels: Vec<String>,
    /// The place that judges a receiver of unknown place.
    pub strict_place: String,
    /// The rows older than `compliance.verified_max_age_secs`, or verified after now.
    pub stale: Vec<RuleRef>,
    /// The pack's standing warning: not legal advice, not every place.
    pub warning: String,
}

/// `compliance.rules.tighten` and `compliance.rules.loosen`: rows to put; each replaces the row of its identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesChange {
    pub rows: Vec<RuleRow>,
}

/// How a change of the rows compares with the rows in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeClass {
    /// Proven stricter: rows added to covered places, a requirement that admits fewer sends.
    Tightening,
    /// Nothing that decides a verdict changed (a citation, a date, a penalty note).
    Refresh,
    /// Anything that lets a send through that was asked before, and anything that cannot be ordered.
    LooseningOrUnordered,
}

/// What tighten and loosen answer: counts and the class, never the rows' words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub class: ChangeClass,
    pub rows_put: u32,
}

/// `compliance.rules.verify`: the rows checked (at least one, each once).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyArgs {
    pub rows: Vec<RowVerification>,
}

/// One row checked against its source: the row's version the person read, the source as checked, and the day
/// (Unix seconds, not zero and not after the act's moment).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowVerification {
    pub rule: RuleRef,
    pub expected_version: u32,
    pub source: RuleSource,
    pub verified_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verified {
    pub rows_verified: u32,
}

/// `compliance.governed.mark`: the person's entity and the pack that works it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkArgs {
    pub subject: EntityId,
    pub worked_by: String,
}

/// `compliance.governed.unmark`: the person's entity and the claim `mark` answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmarkArgs {
    pub subject: EntityId,
    pub claim: ClaimId,
}

/// `compliance.basis.put`: the person's entity, the facts, and the evidence rows they rest on (the claim's
/// sources: an erase of one takes the claim).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasisArgs {
    pub subject: EntityId,
    pub basis: BasisValue,
    pub evidence: Vec<RowKey>,
}

/// `compliance.place.observe`: the person's entity and the place observed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceArgs {
    pub subject: EntityId,
    pub observed: PlaceValue,
}

/// What a claim verb answers: the claim's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    pub claim: ClaimId,
}

/// The id the row of `compliance.rule_in_force` is stored under: its Scope place, the rule's identity, then the
/// writer the Gate proved for the act that put it. One row per writer: no writer's change lands on another's row.
pub fn rule_row_id(place: &core_pack_api::rows::scope::Place, rule: &RuleRef, writer: &Id) -> Id {
    let place_bytes = postcard::to_allocvec(place).expect("a place is plain data");
    Id::of(RULE_ROW_PURPOSE, &[&place_bytes, rule.place.as_bytes(), rule.channel.as_bytes(), rule.kind.as_str().as_bytes(), &writer.to_stored()])
}

/// The purpose of a rule row's id.
pub const RULE_ROW_PURPOSE: core_pack_api::base::fingerprint::Purpose = core_pack_api::base::fingerprint::Purpose::new("compliance.rule_row");

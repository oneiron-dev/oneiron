//! The forms of `compliance`: a rule of outreach law by its name, the facts of a lawful basis and of a place, what is
//! judged and the verdicts; and the names of its kinds ([`kinds`]). Every other crate that sends or reads one names
//! this crate: `pack-compliance` is the publisher, and no other crate spells a type of it. Postcard, the fields and
//! the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use serde::{Deserialize, Serialize};

/// The names of the kinds `compliance` declares. A pack that hears or reads one names it here and spells it nowhere;
/// a name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// The WORDS of one row of outreach law, a Record of Memory's: its text is the requirement, the penalty note
    /// and the source's citation, found by the core's search and reached by an erase; its field `words` holds them
    /// as the publisher's `RuleWords` (JSON). A change or a verification is a new record that names the one it
    /// replaces as its source. A record decides no send.
    pub const RULE: Name = Name::new("compliance.rule");
    /// The row in force of one identity (place of law, channel, kind) at a place, in the publisher's own table,
    /// which only its verbs write: every field the judge reads and the id of the record of its words (the
    /// publisher's `RuleInForce`; tokens, states, numbers and moments, no free text).
    pub const RULE_IN_FORCE: Name = Name::new("compliance.rule_in_force");
    /// The table of [`RULE_IN_FORCE`].
    pub const TABLE_RULE_IN_FORCE: Name = RULE_IN_FORCE;
    /// A claim on a person's entity: this person is being worked, by which pack, since when (the publisher's
    /// `GovernedValue` as the claim's value).
    pub const GOVERNED: Name = Name::new("compliance.governed");
    /// A claim on a person's entity: the lawful-basis facts for one channel, with its evidence rows as sources
    /// ([`super::BasisValue`]).
    pub const BASIS: Name = Name::new("compliance.basis");
    /// A claim on a person's entity: the place of law observed, with how sure ([`super::PlaceValue`]).
    pub const PLACE: Name = Name::new("compliance.place");
}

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

/// A row named by its identity.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RuleRef {
    pub place: String,
    pub channel: String,
    pub kind: RuleKind,
}

/// `compliance.basis`: the lawful-basis facts of one person for one channel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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

/// A person's basis record, as the evaluator may see it: all false with no record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        self.published_by_receiver
            && self.in_course_of_business
            && self.no_marketing_statement_attached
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderFacts {
    pub sender_identity_present: bool,
    pub physical_address_present: bool,
    pub optout_mechanism_present: bool,
    pub commercial_marking_present: bool,
}

/// What the evaluator knows of one receiver.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiverFacts {
    pub places: Vec<PlaceObservation>,
    pub legal_form: Option<String>,
    pub list_source: Option<String>,
    pub publication: Option<PublicationFacts>,
    pub basis: BasisFacts,
}

/// `compliance.judge`: receivers, one channel, the sender's facts. At most `MOST_RECEIVERS` receivers (the
/// publisher's `judge`).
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

/// What `compliance.judge` answers: one verdict per receiver, in the order handed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdicts {
    pub verdicts: Vec<Verdict>,
}

impl Verdict {
    pub fn passes(&self) -> bool {
        self.asks.is_empty()
    }
}

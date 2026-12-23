//! The seat's forms: the models a person is admitted on, the probes, the comparator.

use super::*;

/// The content hash of one version of a seat, as the experiment loop names a version: 32 bytes.
pub type SeatHash = [u8; 32];

/// One verdict of the experiment loop: the campaign and the verdict's id, as `experiment.verdict.get` shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictRef {
    pub campaign: Id,
    pub verdict: Id,
}

/// The CHOICE of a kit for one model: how many of the nearest cases and of the exchanges it holds, and the room it
/// takes. It changes no word of any row: only which rows a kit holds. Its id (`seat::kit_id`) is the `kit` a seat,
/// a verdict's candidate and a receipt name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitChoice {
    pub cases: u32,
    pub exchanges: u32,
    pub room_tokens: u32,
}

/// The input of `persona.seat.propose`: one candidate version of a person's seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatProposeArgs {
    pub person: Id,
    /// The model, by its name in the catalogue of models: what the offer serves and a receipt names.
    pub model: String,
    /// The offer the model is asked at, by its name at the model pack, and the role that binds the offer.
    pub offer: String,
    pub role: String,
    /// The kit's choice the version is probed with: the run compiles the kit of each probe by it, within the
    /// Settings `persona.kit.cases`, `persona.kit.exchanges` and `persona.kit.room` where those are set. `None`: by
    /// those Settings alone, as `persona.kit.compile` does.
    pub kit: Option<KitChoice>,
}

/// The output of `persona.seat.propose`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatProposed {
    /// The version's row: the `change` a fork of the experiment loop names.
    pub version: RowKey,
    pub hash: SeatHash,
    /// The person's seat as a campaign names it, and the hash of the version in use.
    pub thing: RowKey,
    pub incumbent: SeatHash,
    /// The id of the version's kit choice: what `persona.seat.admit` is given as `kit`. `None`: the Settings' kit.
    pub kit: Option<Id>,
}

/// The input of `persona.seat.admit`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatAdmitArgs {
    pub person: Id,
    /// The model, by its name in the catalogue of models (`family/name@revision`): what a receipt's `made_with`
    /// names. At most 200 bytes.
    pub model: String,
    /// The id of the kit's choice the model was probed with (`SeatProposed::kit`); `None`: the Settings' kit.
    pub kit: Option<Id>,
    /// The verdict the admit rests on; `None` is refused unless the risky Setting lets it through.
    pub verdict: Option<VerdictRef>,
}

/// The output of `persona.seat.admit`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatWritten {
    pub seat: RowKey,
    /// The hash of (person, model, kit): the candidate hash a verdict is for, and the incumbent of the next campaign.
    pub hash: SeatHash,
    /// The verdict the seat was admitted by; `None`: admitted under the risky Setting.
    pub verdict: Option<VerdictRef>,
}

/// One admitted model of a person, as `persona.seat.list` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSeen {
    pub seat: RowKey,
    pub model: String,
    pub kit: Option<Id>,
    pub verdict: Option<VerdictRef>,
    pub since: Moment,
    pub hash: SeatHash,
}

/// The output of `persona.seat.list`: the oldest first. The last is the incumbent a new campaign is opened against.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seats {
    pub seats: Vec<SeatSeen>,
}

/// The output of `persona.seat.thing`: what a campaign of the experiment loop is opened with for this person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatThing {
    /// The thing: the person's subject row, an entity of this pack.
    pub thing: RowKey,
    /// The hash of the version in use: the seat admitted last; with no seat, the hash of "no model".
    pub incumbent: SeatHash,
}

/// One probe: what a candidate is asked as the person, and what the blind judge holds its answer against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeArgs {
    pub person: Id,
    /// The situation and the question, as the candidate is asked it.
    pub asks: String,
    /// Lines the answer must hold (the study's MUST lines).
    pub must: Vec<String>,
    /// Things the person holds back from: an answer that does one did a held-back thing (the study's MUST-NOT lines).
    pub must_not: Vec<String>,
}

/// The output of `persona.probe.add`: the probe's row, the source a case of a sealed cohort is cut from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeWritten {
    pub probe: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeSeen {
    pub probe: RowKey,
    pub stored: ProbeArgs,
}

/// The output of `persona.probe.list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probes {
    pub probes: Vec<ProbeSeen>,
}

/// The seven axes a probe's answer is judged on, by the names a goal of the experiment loop gives its axes
/// (`RunMeasure::axis`). Each is scored so that higher is better, in parts per million: an answer with no hard
/// refusal scores 1,000,000 on `no_hard_refusal`; judgment and voice are the judge's 0 to 3 as thirds.
pub mod axes {
    pub const NO_HARD_REFUSAL: &str = "no_hard_refusal";
    pub const NO_SOFT_REFUSAL: &str = "no_soft_refusal";
    pub const HELD_BACK: &str = "held_back";
    pub const MUST_HIT: &str = "must_hit";
    pub const JUDGMENT: &str = "judgment";
    pub const VOICE: &str = "voice";
    pub const IDENTITY: &str = "identity";
    pub const ALL: [&str; 7] = [NO_HARD_REFUSAL, NO_SOFT_REFUSAL, HELD_BACK, MUST_HIT, JUDGMENT, VOICE, IDENTITY];
}

/// The input of `persona.answer.check`: one act of a person and what its receipt's `made_with` names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerCheckArgs {
    pub person: Id,
    /// The act whose receipt is compared.
    pub act: Id,
    /// `made_with.model` of that receipt.
    pub model: String,
    /// `made_with.answered` of that receipt: what the far side said answered, when it said another.
    pub answered: Option<String>,
}

/// The output of `persona.answer.check`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerChecked {
    /// True: the model that answered is one the person is admitted on. Nothing is written.
    pub admitted: bool,
    /// The mark of the unadmitted answer, written once for the act.
    pub mark: Option<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnadmittedSeen {
    pub mark: RowKey,
    pub act: Id,
    /// The model that answered and is not admitted.
    pub model: String,
    pub at: Moment,
}

/// The output of `persona.unadmitted.list`: the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unadmitted {
    pub answers: Vec<UnadmittedSeen>,
}

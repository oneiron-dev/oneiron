//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`) and the
//! output bytes of each verb, encoded with postcard, fields in the order written. Three other packs build against
//! these bytes (`agent-loop`, `outcome-attribution`, `trusted-contact`): a field is only ever added at the end, with a
//! default.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const STANDING_CLAIM_ARGS: Name = Name::new("persona.form.standing_claim_args");
    pub const STANDING_WRITTEN: Name = Name::new("persona.form.standing_written");
    pub const STANDING_REF: Name = Name::new("persona.form.standing_ref");
    pub const STANDING_COMPILE_ARGS: Name = Name::new("persona.form.standing_compile_args");
    pub const STANDING_BLOCK: Name = Name::new("persona.form.standing_block");
    pub const EXPRESSION_CHANGE: Name = Name::new("persona.form.expression_change");
    pub const EXPRESSION_WRITTEN: Name = Name::new("persona.form.expression_written");
    pub const EXPRESSION_REF: Name = Name::new("persona.form.expression_ref");
    pub const EXPRESSION_RETRACTED: Name = Name::new("persona.form.expression_retracted");
    pub const EXPRESSION_GET_ARGS: Name = Name::new("persona.form.expression_get_args");
    pub const EXPRESSION_SET: Name = Name::new("persona.form.expression_set");
    pub const CARD_ARGS: Name = Name::new("persona.form.card_args");
    pub const CARD_PREVIEW: Name = Name::new("persona.form.card_preview");
    pub const CARD_EXPORT_ARGS: Name = Name::new("persona.form.card_export_args");
    pub const CARD_EDIT_ARGS: Name = Name::new("persona.form.card_edit_args");
    pub const CARD_WRITTEN: Name = Name::new("persona.form.card_written");
    pub const CARD_GET_ARGS: Name = Name::new("persona.form.card_get_args");
    pub const CARD: Name = Name::new("persona.form.card");
    pub const TURN_LIST_ARGS: Name = Name::new("persona.form.turn_list_args");
    pub const TURNS: Name = Name::new("persona.form.turns");
    pub const EXCHANGE_ARGS: Name = Name::new("persona.form.exchange_args");
    pub const EXCHANGE_WRITTEN: Name = Name::new("persona.form.exchange_written");
    pub const EXCHANGES_ARGS: Name = Name::new("persona.form.exchanges_args");
    pub const EXCHANGES_WRITTEN: Name = Name::new("persona.form.exchanges_written");
    pub const OF_PERSON: Name = Name::new("persona.form.of_person");
    pub const EXCHANGES: Name = Name::new("persona.form.exchanges");
    pub const CASE_ARGS: Name = Name::new("persona.form.case_args");
    pub const CASE_WRITTEN: Name = Name::new("persona.form.case_written");
    pub const CASE_REF: Name = Name::new("persona.form.case_ref");
    pub const CASES: Name = Name::new("persona.form.cases");
    pub const RULING_ARGS: Name = Name::new("persona.form.ruling_args");
    pub const RULING_WRITTEN: Name = Name::new("persona.form.ruling_written");
    pub const RULINGS: Name = Name::new("persona.form.rulings");
    pub const KIT_COMPILE_ARGS: Name = Name::new("persona.form.kit_compile_args");
    pub const KIT: Name = Name::new("persona.form.kit");
    pub const SEAT_PROPOSE_ARGS: Name = Name::new("persona.form.seat_propose_args");
    pub const SEAT_PROPOSED: Name = Name::new("persona.form.seat_proposed");
    pub const SEAT_ADMIT_ARGS: Name = Name::new("persona.form.seat_admit_args");
    pub const SEAT_WRITTEN: Name = Name::new("persona.form.seat_written");
    pub const SEATS: Name = Name::new("persona.form.seats");
    pub const SEAT_THING: Name = Name::new("persona.form.seat_thing");
    pub const PROBE_ARGS: Name = Name::new("persona.form.probe_args");
    pub const PROBE_WRITTEN: Name = Name::new("persona.form.probe_written");
    pub const PROBES: Name = Name::new("persona.form.probes");
    pub const ANSWER_CHECK_ARGS: Name = Name::new("persona.form.answer_check_args");
    pub const ANSWER_CHECKED: Name = Name::new("persona.form.answer_checked");
    pub const UNADMITTED: Name = Name::new("persona.form.unadmitted");
}

/// The predicates of the kind `persona.expression`, one live value each for a subject.
pub mod predicates {
    use core_pack_api::base::register::Name;
    pub const LANGUAGE: Name = Name::new("persona.expression.language");
    pub const REGISTER: Name = Name::new("persona.expression.register");
    pub const FORMALITY: Name = Name::new("persona.expression.formality");
    pub const STYLE: Name = Name::new("persona.expression.style");
    /// The one predicate of the kind `persona.standing`: a thing the agent holds about itself.
    pub const STANDING: Name = Name::new("persona.standing.holds");
    /// The one predicate of the kind `persona.case`: a worked case the person holds.
    pub const CASE: Name = Name::new("persona.case.holds");
}

// ---- What other packs call --------------------------------------------------------------------------------------

/// A claim's state as a write answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimState {
    /// It is live: a read builds on it now.
    Live,
    /// It waits for a person's accept; a read does not build on it.
    Proposed,
}

/// How formal the words are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Register {
    Casual,
    Neutral,
    Formal,
}

/// The level of honorific speech (Japanese keigo), the old family's fourth value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Formality {
    None,
    Teineigo,
    Sonkeigo,
    Kenjogo,
    Adaptive,
}

/// One value of the expression family. `Language` is a language tag of at most 35 bytes (BCP 47's longest);
/// `Style` one token of at most 64 bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpressionValue {
    Language(String),
    Register(Register),
    Formality(Formality),
    Style(String),
}

/// Who said a value, read from the claim's source: a person's own word, what an agent noticed, what was inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SaidBy {
    Stated,
    Observed,
    Inferred,
}

/// `persona.expression.set` and `persona.expression.propose`: a value of how `subject` wants to be spoken to. The
/// act's place is the person's place (the frame's `place`). Who said it is the caller the Gate proved, never a field:
/// a person about themselves states; an agent observes; `propose` infers. `from`: when it holds from (`None`: now;
/// never later than now). `sources`: the rows it was read from (a measured correction), shown to the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionChange {
    pub subject: Id,
    pub value: ExpressionValue,
    pub from: Option<Moment>,
    pub sources: Vec<RowKey>,
}

/// The answer of `set` and `propose`: the claim's key and whether it is live or waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionWritten {
    pub claim: RowKey,
    pub state: ClaimState,
}

/// `persona.expression.retract` and `persona.expression.accept`: the claim to take back, or the proposed one to accept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionRef {
    pub claim: RowKey,
}

/// The answer of `retract`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionRetracted {
    pub claim: RowKey,
}

/// `persona.expression.get`: whose values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionGetArgs {
    pub subject: Id,
}

/// One live value: the value, who said it, the claim it stands on and since when it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionLive {
    pub value: ExpressionValue,
    pub said_by: SaidBy,
    pub claim: RowKey,
    pub since: Moment,
}

/// The answer of `get`: at most one live value for each predicate, in the order language, register, formality,
/// style; a predicate with no live value the reader may see is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExpressionSet {
    pub live: Vec<ExpressionLive>,
}

/// `persona.standing.propose` and `persona.standing.set`: one thing `agent` holds about itself at the world of the
/// call (the frame's `place`). `text` is the claim's words; `sources` the rows they were read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingClaimArgs {
    pub agent: Id,
    pub text: String,
    pub sources: Vec<RowKey>,
}

/// The answer of `propose` and `set`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingWritten {
    pub claim: RowKey,
    pub state: ClaimState,
}

/// `persona.standing.accept`: the standing claim that waits, by the key `propose` answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingRef {
    pub claim: RowKey,
}

/// `persona.standing.compile` (read by `agent-loop` at the start of a session): the block of `agent` at the world of
/// the call. `room_tokens`: the tokens the session has; the block takes the smaller of it and
/// `persona.standing.reserve`, and a reserve that does not fit is cut, never refused. The audience the block will be
/// spoken to is the frame's `audience`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingCompileArgs {
    pub agent: Id,
    pub room_tokens: Option<u32>,
}

/// The block. `name` empty: there is no block (no name set, or a reserve of 0), and `text` is empty. `claims`: the
/// live claims the text was compiled from, in the order used. `cut`: the claims left out for room. `tokens`: the
/// room the block was cut to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StandingBlock {
    pub name: String,
    pub text: String,
    pub claims: Vec<RowKey>,
    pub cut: u32,
    pub tokens: u32,
}

// ---- The records a person crosses a model switch with: exchanges, cases, rulings ---------------------------------

/// One turn of a landed document: the document's entity row, the version of that row when the turn was read, and
/// the segment: the fingerprint ([`crate::turn::segment_id`]) of one block of the document's text between blank
/// lines, as an import lands one turn. `persona.turn.list` gives the references of a document.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TurnRef {
    pub document: RowKey,
    pub version: Id,
    pub segment: Id,
}

/// `persona.turn.list`: the landed document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnListArgs {
    pub document: RowKey,
}

/// One turn the caller is shown: its reference and its bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnSeen {
    pub turn: TurnRef,
    pub text: String,
}

/// The answer of `persona.turn.list`: the turns in the document's order; empty when the document is not shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Turns {
    pub turns: Vec<TurnSeen>,
}

/// What the owner's next message said of an exchange: the study's mark of a good example.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Signal {
    Approved,
    Corrected,
    Unmarked,
}

/// `persona.exchange.add`: what the owner asked, what `person` said, and the owner's next message when there is
/// one. No words: three references. `model`: the model that wrote `said`, as the source states it (empty: not
/// stated); `session`: the source's id of the session; `at`: when `said` was said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeArgs {
    pub person: Id,
    pub asked: TurnRef,
    pub said: TurnRef,
    pub next: Option<TurnRef>,
    pub signal: Signal,
    pub model: String,
    pub session: String,
    pub at: Moment,
}

/// The answer of `persona.exchange.add`: the record's key. The same three turns of the same person are one record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeWritten {
    pub exchange: RowKey,
}

/// `persona.exchange.add_all`: the exchanges of one call, each as `persona.exchange.add` takes it. One that is
/// refused refuses the call, and nothing is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangesArgs {
    pub exchanges: Vec<ExchangeArgs>,
}

/// The answer of `persona.exchange.add_all`: the record's key of each exchange, in the order given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangesWritten {
    pub exchanges: Vec<RowKey>,
}

/// `persona.exchange.list`, `persona.case.list`, `persona.ruling.list`: whose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfPerson {
    pub person: Id,
}

/// One exchange as stored, and its words read NOW from the documents its turns name: `None` when a turn is gone
/// (its document erased or changed at that block) or not shown to the reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeSeen {
    pub exchange: RowKey,
    pub stored: ExchangeArgs,
    pub asked: Option<String>,
    pub said: Option<String>,
    pub next: Option<String>,
}

/// The answer of `persona.exchange.list`, in the order of `at`, then of the key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Exchanges {
    pub exchanges: Vec<ExchangeSeen>,
    /// The records of the kind about the person that are not served, each with why (`persona.not_the_packs_row`).
    pub cut: Vec<KitCut>,
}

/// The owner's words inside a case: `words` must be a byte-for-byte part of the turn `said_in` (the quote door),
/// said at `said_at`. A case stores where the words sit, never the words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub words: String,
    pub said_in: TurnRef,
    pub said_at: Moment,
}

/// `persona.case.propose`: one worked case of `person`. The stored text has the situation first, then the tempting
/// move, the call, the owner's words, why, and the rule as its last line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseArgs {
    pub person: Id,
    pub situation: String,
    pub tempting: String,
    pub call: String,
    pub quotes: Vec<Quote>,
    pub why: String,
    pub rule: String,
}

/// The answer of `propose` and `accept`: the claim's key and whether it is live or waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseWritten {
    pub claim: RowKey,
    pub state: ClaimState,
}

/// `persona.case.accept` and `persona.case.strike`: the case, by the key `propose` answered. `strike` answers it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRef {
    pub claim: RowKey,
}

/// One case: `text` is the case with each quote read NOW from its turn; a quote whose turn is gone or not shown
/// reads as `[the words are not shown]` and is counted in `quotes_gone`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseSeen {
    pub claim: RowKey,
    pub state: ClaimState,
    pub text: String,
    pub quotes_gone: u32,
}

/// The answer of `persona.case.list`: the live cases and the ones that wait, in key order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Cases {
    pub cases: Vec<CaseSeen>,
}

/// `persona.ruling.add`: what `person` was told, in the words it was said in, at `said_at`. `said_in`: the turn that
/// holds the words, whoever adds the ruling (the quote door). `about`: the subjects it rules on. `replaces`: an
/// older ruling this one stands in for; the older one stays and reads as before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulingArgs {
    pub person: Id,
    pub words: String,
    pub said_at: Moment,
    pub said_in: TurnRef,
    pub about: Vec<Name>,
    pub replaces: Option<RowKey>,
}

/// The answer of `persona.ruling.add`: the record's key, the fingerprint of (person, said at, words).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulingWritten {
    pub ruling: RowKey,
}

/// One ruling as it was added, and the later rulings that name it in `replaces`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulingSeen {
    pub ruling: RowKey,
    pub stored: RulingArgs,
    pub replaced_by: Vec<RowKey>,
}

/// The answer of `persona.ruling.list`, in the order of `said_at`, then of the key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Rulings {
    pub rulings: Vec<RulingSeen>,
    /// The records of the kind about the person that are not served, each with why (`persona.not_the_packs_row`).
    pub cut: Vec<KitCut>,
}

// ---- The kit: what the next model is handed ----------------------------------------------------------------------

/// Where the reader of a kit runs: on this machine, on the Owner's machines, or at a provider with a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LeavesTo {
    Home,
    OwnMachines,
    Hosted,
}

/// `persona.kit.compile`: the kit of `person` at the place of the call for one `situation` (the words of what is
/// asked now), cut to the smaller of `room_tokens` and the Setting `persona.kit.room` (a caller that knows no window
/// of its reader names `u32::MAX`). `reader`: the model the kit is handed to, as the model pack names it
/// (`family/name@revision`); it changes no byte of the text. `leaves_to`: where that reader runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitCompileArgs {
    pub person: Id,
    pub situation: String,
    pub room_tokens: u32,
    pub reader: String,
    pub leaves_to: LeavesTo,
}

/// The part of a kit a row was served in, in the kit's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum KitSection {
    Persona,
    Ruling,
    Case,
    Exchange,
}

/// One row served: its part, its key and the version of the row as read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitPart {
    pub section: KitSection,
    pub row: RowKey,
    pub version: Id,
}

/// One row chosen and left out, and the word that says why (`persona.kit.cut.room`: it did not fit the room).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitCut {
    pub section: KitSection,
    pub row: RowKey,
    pub why: Name,
}

/// The kit. `text`: persona facts, then rulings, then the casebook, then the exchanges; no adjective and no trait
/// label is written by the compile. `kit`: the fingerprint of the (key, version) of every row served, in order, and
/// of the text: two calls with nothing changed answer the same `kit`. `parts`: the rows served, in the text's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kit {
    pub text: String,
    pub kit: Id,
    pub parts: Vec<KitPart>,
    pub cut: Vec<KitCut>,
}

// ---- The seat: the models a person is admitted on, the probes, the comparator --------------------------------------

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
    /// The kit's choice the version is probed with: the run compiles the kit of each probe by it. `None`: by the
    /// Settings `persona.kit.cases`, `persona.kit.exchanges` and `persona.kit.room`, as `persona.kit.compile` does.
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

// ---- The card ---------------------------------------------------------------------------------------------------

/// `persona.snapshot.preview`: the card of `subject` (a person), for `for_contact` when named. `add`: rows struck by
/// default that the person puts in; `strike`: rows the person takes out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardArgs {
    pub subject: Id,
    pub for_contact: Option<Id>,
    pub add: Vec<RowKey>,
    pub strike: Vec<RowKey>,
}

/// One row of a card: the claim, its predicate, its words and its sources; `struck`: left out of both renderings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRow {
    pub claim: RowKey,
    pub predicate: Name,
    pub value: String,
    pub sources: Vec<RowKey>,
    pub struck: bool,
}

/// The preview: the rows, the stamp of what they were compiled from, and the line that a copy handed on is a copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardPreview {
    pub rows: Vec<CardRow>,
    pub stamp: Id,
    pub copy_line: String,
}

/// `persona.snapshot.export`: the same arguments as the preview and the stamp the yes was given to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardExportArgs {
    pub card: CardArgs,
    pub stamp: Id,
}

/// `persona.snapshot.edit`: a new record of a kept card with other strikes, bound to the stamp previewed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardEditArgs {
    pub card: RowKey,
    pub add: Vec<RowKey>,
    pub strike: Vec<RowKey>,
    pub stamp: Id,
}

/// The answer of `export` and `edit`: the kept card's key and its stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardWritten {
    pub card: RowKey,
    pub stamp: Id,
}

/// `persona.snapshot.get`: a kept card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardGetArgs {
    pub card: RowKey,
}

/// A kept card, rendered from its record at each read: with the refs, and the copy with the refs left out (the same
/// rows and stamp). `stale`: older than `persona.snapshot.stale_after` (a hint, no expiry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub card: RowKey,
    pub subject: Id,
    pub stamp: Id,
    pub exported_by: Id,
    pub for_contact: Option<Id>,
    pub at: Moment,
    pub rows: Vec<CardRow>,
    pub with_refs: String,
    pub without_refs: String,
    pub stale: bool,
}

// ---- The board's port, spelt again from `context-board`'s published names ----------------------------------------

/// The forms of the port `board.section`, field for field as `context-board` publishes them.
pub mod board {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Part {
        State,
        Query,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ActorClass {
        Human,
        Agent,
        System,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum WhoFilter {
        Mine,
        Actor(Id),
        Class(ActorClass),
        Group(Id),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct SectionLayoutState {
        pub folded: bool,
        pub keep: Vec<RowKey>,
        pub who: Option<WhoFilter>,
        pub status: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SectionRequest {
        pub part: Part,
        pub message: Option<String>,
        pub budget_tokens: u32,
        pub rows_max: u32,
        pub after: Option<RowKey>,
        pub layout: SectionLayoutState,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Count {
        pub label: String,
        pub count: u64,
        pub rows: Vec<RowKey>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct SectionAnswer {
        pub rows: Vec<TypedRow>,
        pub total: u64,
        pub counts: Vec<Count>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CellValue {
        Text(String),
        Int(i64),
        Flag(bool),
        At(Moment),
        Row(RowKey),
        Person(Id),
        Word(Name),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Cell {
        pub label: String,
        pub value: CellValue,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TypedRow {
        pub key: RowKey,
        pub cells: Vec<Cell>,
        pub verbs: Vec<Name>,
        pub pinned: bool,
    }
}

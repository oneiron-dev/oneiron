//! The forms of `recall.ask`: a question with how hard to work on it, how much of an answer its reader can take and, where
//! the caller says so, the plan it is searched by; and the reply: the rows served with the signals of their scores, the
//! rows cut, why the reply is not full, what the plan found. And the two forms of an ARM, the read a leg of a plan names,
//! which any pack may answer ([`names`]). Every other crate that sends or reads one names this crate:
//! `pack-recall-ranking` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in
//! the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! stands in the middle of another's bytes has no end to add at: what it takes on goes into its last option ([`Grown`]).
//! A form that grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added
//! there and none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-recall-ranking` keeps are in [`kinds`]: a pack that hears or reads one names the constant.
//! To name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The kinds of row `recall-ranking` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One run row per ask that was not skipped (`pack-recall-ranking`'s `RunRow`): no word of a question or of a row.
    pub const RUN: Name = Name::new("recall.run");
    pub const TABLE_RUN: Name = RUN;
    /// One version of a saved plan: a record of Memory's whose text is the plan as JSON, written once and found by no
    /// word of it.
    pub const PLAN: Name = Name::new("recall.plan");
    /// Where the versions of the saved plans stand, and which is the newest of each: ids and numbers, no word of a plan.
    pub const PLAN_INDEX: Name = Name::new("recall.plan_index");
    pub const TABLE_PLAN_INDEX: Name = PLAN_INDEX;
    /// One question kept with the rows that bear on it: a record of Memory's whose text is the question, written from
    /// those rows and found by no word of it.
    pub const QUESTION: Name = Name::new("recall.question");
    /// What one version of a plan served for a kept question: a record of Memory's written from the question, whose
    /// text is the keys of those rows, one a line.
    pub const QUESTION_ANSWER: Name = Name::new("recall.question.answer");
}

/// What makes a read an ARM, of any pack: its declaration says that it takes [`ArmAsked`] and answers [`ArmRows`], or
/// [`ArmFinds`] where it says in which part of a row it found, by these two names. A pack that publishes one names them
/// here.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const ARM_ASKED: Name = Name::new("recall.form.arm_asked");
    pub const ARM_ROWS: Name = Name::new("recall.form.arm_rows");
}

/// Writes a form that ends in a tail: its head whole, then each field of its tail that says something or that one after
/// it does, so that every field is read where it stands. It names each field of the form: one that is added and not
/// written here does not build.
#[macro_export]
macro_rules! ends_in_a_tail {
    ($form:ident { $($head:ident),+ } then $($tail:ident),+) => {
        impl serde::Serialize for $form {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let $form { $($head,)+ $($tail),+ } = self;
                let fields = [$(stringify!($head),)+ $(stringify!($tail)),+].len();
                let mut out = to.serialize_struct(stringify!($form), fields)?;
                $(out.serialize_field(stringify!($head), $head)?;)+
                $crate::ends_in_a_tail!(@write out $($tail)+);
                out.end()
            }
        }
    };
    (@write $to:ident $field:ident $($after:ident)*) => {
        if $crate::says_something($field) $(|| $crate::says_something($after))* {
            $to.serialize_field(stringify!($field), $field)?;
        } else {
            $to.skip_field(stringify!($field))?;
        }
        $crate::ends_in_a_tail!(@write $to $($after)*);
    };
    (@write $to:ident) => {};
}

/// A form of this crate that ends in a tail: the fields after `then` are those added since, in the order they came, each
/// read by [`read_tail`]. What is written is made from this one list ([`ends_in_a_tail`]), so no field of it is left out.
macro_rules! a_form_with_a_tail {
    (
        $(#[$of_form:meta])*
        pub struct $form:ident {
            $($(#[$of_head:meta])* pub $head:ident: $is:ty,)+
        }
        then {
            $($(#[$of_tail:meta])* pub $tail:ident: $late:ty,)+
        }
    ) => {
        $(#[$of_form])*
        pub struct $form {
            $($(#[$of_head])* pub $head: $is,)+
            $(
                $(#[$of_tail])*
                #[serde(default, deserialize_with = "read_tail")]
                pub $tail: $late,
            )+
        }
        ends_in_a_tail!($form { $($head),+ } then $($tail),+);
    };
}

a_form_with_a_tail! {
/// `recall.ask`: a question, how hard to work on it, and how much of an answer the reader can take.
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
pub struct AskArgs {
    /// The question's words. Empty with a `vector`: a search by the vector alone.
    pub question: String,
    /// The question's vector, made by the caller's embedder. `None`: the embedder bound to the vault's index makes
    /// one of the question's words (`CoreCalls::question_vector`); with none bound the words answer alone.
    pub vector: Option<Vec<f32>>,
    /// The space `vector` was made in (the id the embedder names); `None`: an embedder that names none.
    pub vector_space: Option<Id>,
    /// Only rows of these kinds; empty: every kind.
    pub kinds: Vec<Name>,
    /// Rows to walk the graph from (medium effort and above): an entity from itself, a claim from its subject; a row
    /// with no entity starts nothing. Empty: the word read's best rows.
    pub seeds: Vec<RowKey>,
    /// A window by time; `None`: the effort's anchor of now.
    pub window: Option<TimeWindow>,
    /// `light`, `medium`, `high`, `xhigh`, `max`, or `call` (light under the call deadline, 100 ms); `None`:
    /// `recall.effort.default`. Another word: `recall.unknown_effort`.
    pub effort: Option<String>,
    /// How many rows to serve; 0: as many as the ceiling of the code. `None`: the plan's number, else
    /// `recall.rows.default`; where that is 0, as shipped, the best rows until the reader's budget is full.
    pub rows: Option<u32>,
    /// The model that reads the reply, by the name `recall.reader_budget` keys its budget under; `None`: the default.
    pub reader: Option<String>,
    /// The reader's budget in tokens, which wins over `recall.reader_budget`; `Some(0)`: no cut.
    pub reader_tokens: Option<u64>,
    /// The deadline in milliseconds. Once the act has spent it, the read the core is making stops where it is and no
    /// further one is made: the reply is of what was found by then, `Partial`, and its rows are served as shorter
    /// passages. A reply made too late to be with its caller by the deadline is `Partial` too. `None`: 5,000 in light
    /// effort and 100 in call mode, past which no further read is begun; nothing else is cut. Zero is refused; no upper
    /// bound refuses one.
    pub deadline_ms: Option<u64>,
    /// The form the reply's text is written in: `toon`, `md`, `json`, `yaml`, `txt`, `openai-compat`,
    /// `anthropic-messages`, `gemini`; `None`: rows only, no text. Another word: `recall.unknown_form`.
    pub form: Option<String>,
}
then {
    /// In how many stretches of time to spread the rows that match the question: each stretch gives its best row in
    /// its turn, so they come from across the time and not from where the most of them are. The time of a row is when
    /// what it says occurred, else when the vault learned it. A `window` is cut into so many equal parts; with none the
    /// stretches are made where the rows are. `None` (the tail not sent) or 0: the rows stand best first, wherever they
    /// are in time.
    pub spread_stretches: Option<u32>,
    /// How the question is searched, as data ([`Plan`]): which reads, how far, and what is done with what they
    /// find. `None`: the plan `recall.effort.plans` names for the effort at the place, else at medium the shipped
    /// `unicode_v3`, where no leg can read by a vector (the caller hands in none, and no embedder is bound) and Code Mode is
    /// there for the asker, else the effort's own. One that does not hold together: `recall.plan_unfit`; a saved one the
    /// asker is not given: `recall.no_such_plan`.
    pub plan: Option<PlanAsked>,
    /// Only rows inside one of these places. It narrows what the asker is given and never widens it: a row outside is
    /// not served and adds nothing to a count or a score, as if the vault did not hold it, and a place the asker may
    /// not read answers as one that holds nothing. Empty (the tail not sent): what `recall.inside_default` says, which
    /// is wherever the asker reads until it is set to the place of the call.
    pub inside: Vec<Place>,
    /// Only rows that writers of these classes wrote, whatever read finds them, here and in each step that goes on from
    /// this ask. The class of a row is the one the Gate proved when it was written: never a word of the caller's, nor one
    /// the row says of itself. A message that is found is served as its turn where such a writer wrote the turn, else as
    /// itself where one wrote the message. `None` (the tail not sent) or empty: whoever wrote them.
    pub writer_classes: Option<Vec<WriterClass>>,
    /// `Some(true)`: with each served row the vector the vault keeps of it (`Reply::vectors`), in each step that goes on
    /// from this ask too. `None` (the tail not sent) or `Some(false)`: none is read.
    pub include_vectors: Option<bool>,
    /// Explicit typed target places that every reader of this ask must hold live read sight over
    /// (strict `All` semantics). When non-empty, any uncovered place refuses the ask uniformly
    /// (`grant.missing_power`) before any Store content read, and effective search places narrow
    /// to `required_places` (or its pairwise `stricter` intersection with `inside` when `inside`
    /// is non-empty). Empty (the tail not sent): `inside` and `recall.inside_default` behave
    /// unchanged.
    pub required_places: Vec<Place>,
}
}

/// A window by time on a row's clocks, in milliseconds since the epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeWindow {
    pub from_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub clock: Clock,
}

/// Which clock of a row a window reads. A row that names no time it occurred (an entity, a record put without one, a
/// claim that holds at all times) has the learned clock alone: `Occurred` and `Both` never find it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clock {
    /// When the thing happened (a claim's `holds`, a record's `occurred`): a moment of it lies in the window. Records
    /// that nothing but such a window asks for are served in that order, the first of them first.
    Occurred,
    /// When the vault learned it (the row's write).
    Learned,
    /// Either clock may meet the window.
    #[default]
    Either,
    /// Both clocks must meet it.
    Both,
}

/// What an ARM is asked: a read, of the publisher or of any other pack, that a leg of a plan names ([`Leg::read`]). What an
/// arm does not understand it leaves aside; it may narrow by itself and never has to, for each key it hands in is read
/// again and held to the kinds, places, fields and writers asked. A row of `seeds` is no find of it.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArmAsked {
    /// The words asked with. Empty: there are none.
    pub question: String,
    /// The vector its asker handed in for those words, and the space it was made in. `None`: there is none; an arm that
    /// reads by one asks the vault's own embedder (`CoreCalls::question_vector`).
    pub vector: Option<Vec<f32>>,
    pub vector_space: Option<Id>,
    /// Only rows of these kinds; empty: every kind.
    pub kinds: Vec<Name>,
    /// Only rows inside one of these places; empty: wherever its asker reads.
    pub inside: Vec<Place>,
    /// The rows to start from.
    pub seeds: Vec<RowKey>,
    pub window: Option<TimeWindow>,
    /// How many rows to hand in at most; `None` or 0: as many as the arm does of itself.
    pub rows: Option<u32>,
    /// What only this read understands, in its own words.
    pub with: BTreeMap<String, String>,
}

/// What an ARM answers: KEYS AND SCORES, never a text. A key gives nobody its row: whoever asked reads each again through
/// the view of their own act.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct ArmRows {
    /// Best first, each row once.
    pub rows: Vec<ArmRow>,
    /// It stopped at the rows asked, at a limit of its own or at the deadline in the frame it was asked by: there may be
    /// more.
    pub stopped_at_limit: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmRow {
    pub key: RowKey,
    /// Its raw score, on the arm's own scale. At zero or below it is no find.
    pub score: f32,
}

a_form_with_a_tail! {
/// What an ARM answers that says WHERE it found: its rows, and of each the part of its text. An [`ArmRows`] is a whole one
/// of these that says no part.
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
pub struct ArmFinds {
    /// Best first, each row once.
    pub rows: Vec<ArmRow>,
    /// It stopped at the rows asked, or at a limit of its own: there may be more.
    pub stopped_at_limit: bool,
}
then {
    /// For each of `rows`, in their order, the part of its text it was found by; `None`: the arm says none of that row.
    /// It is what the row is served as, where no order says another.
    pub spans: Option<Vec<Option<Span>>>,
}
}

/// A part of a row's text, in BYTES of it as UTF-8, counted from 0: `from` is the first in it and `to` the first after it.
/// The unit is one wherever a part is said: by an arm ([`ArmFinds::spans`]) and by an order ([`Ranked::span`]). It carries
/// no text: whoever serves the row cuts it from the row they read themselves ([`Span::of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    #[serde(deserialize_with = "byte_of_a_text")]
    pub from: u32,
    #[serde(deserialize_with = "byte_of_a_text")]
    pub to: u32,
}

impl Span {
    /// The part of `text` it names. `None`: it is no part of it, for it is empty or reversed, passes the end or cuts a
    /// character. It is never moved to one that is.
    pub fn of<'t>(&self, text: &'t str) -> Option<&'t str> {
        let part = text.get(self.from as usize..self.to as usize)?;
        (!part.is_empty()).then_some(part)
    }
}

/// What the help of a form says of each number of a [`Span`].
const COUNTS_BYTES: &str = "a whole number of bytes of the row's text in UTF-8, counted from 0 (`from` is the first of the \
    part, `to` the first after it), and not of the UTF-16 units a JavaScript string counts in";

/// Reads a number of a [`Span`]. In JSON, which people and programs write, it says what it counts.
fn byte_of_a_text<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    struct Byte;
    impl serde::de::Visitor<'_> for Byte {
        type Value = u32;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(COUNTS_BYTES)
        }
        fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<u32, E> {
            u32::try_from(n)
                .map_err(|_| E::invalid_value(serde::de::Unexpected::Unsigned(n), &self))
        }
    }
    if from.is_human_readable() {
        from.deserialize_any(Byte)
    } else {
        u32::deserialize(from)
    }
}

a_form_with_a_tail! {
/// What `recall.ask` and `recall.step` answer.
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
pub struct Reply {
    pub mark: Mark,
    /// Why the mark is not `Full`; also what a full reply left out by plan (a read the core lacks). A reply whose
    /// every row the reader's budget cut is `Degraded` with this empty: `empty` and each `cut` say so.
    pub why: Vec<Why>,
    /// The effort the reply was made at, by name.
    pub effort: String,
    /// The rows that bear on the question, best first (spread over time, the best of each stretch in turn). Where no
    /// window was named, the rows nearest now take the room they leave, after them, each with `Matched` 0.
    pub rows: Vec<Served>,
    /// Rows ranked but not served, and why.
    pub cut: Vec<Cut>,
    /// How many rows a floor withheld as no evidence (counted, never named).
    pub withheld_by_floor: u32,
    /// Nothing served: the reason and its hint.
    pub empty: Option<Empty>,
    /// Each read made, with how many hits it gave the reader.
    pub reads: Vec<ReadMade>,
    /// The run's id: `None` while `recall.capture.runs` is off (the default) and on a skipped reply. With it on, the
    /// id the hook's work writes the run row under; that work runs after the act, so the id may name no row (when
    /// the work fails or is not taken): a caller treats a run with no row as never recorded.
    pub run: Option<Id>,
    /// The rows written in the asked form; `None` when no form was asked.
    pub text: Option<String>,
    /// `recall.step`: the handle to hand the next step; `None` from `recall.ask` and after `Step::Stop`.
    pub handle: Option<Vec<u8>>,
}
then {
    /// Which texts are passages and what opens the whole of each, and whether the rows are spread over time. `None`
    /// (the tail not written): every text is whole, and the rows are not spread.
    pub served_as: Option<ServedAs>,
    /// The plan that made the reply, and what each leg of it found: the one the caller handed in or named, else the one
    /// `recall.effort.plans` names, else the shipped one that was the default ([`AskArgs::plan`]). `None`: the effort's own
    /// plan made it. That one made it too where a program of the plan did not run, or where the Setting names a plan the
    /// asker could not be given (`name` is then the entry that names it): `PlanRan::not_run` says which, and why.
    pub plan: Option<PlanRan>,
    /// The version of the saved plan `plan` tells of, by its id: it names one record of the vault, the same on every
    /// machine. `None`: that plan is no saved one.
    pub plan_version: Option<Id>,
    /// For each of `Reply::cut`, in their order: the claim that replaced it, where it was cut as `CutWhy::Replaced` and
    /// says by which. A key and no row: it is read as any other, and may be one the asker is not given. `None` (not
    /// written): no row that was cut names one. [`Reply::replacer_of`] reads it.
    pub replaced_by: Option<Vec<Option<RowKey>>>,
    /// For each of `Reply::rows`, in their order: the vector the vault keeps of it, `None` for a row of which it keeps
    /// none. `None` (not written): they were not asked for (`AskArgs::include_vectors`), or no row is served.
    /// [`Reply::stored_vector_of`] reads it.
    pub vectors: Option<Vec<Option<StoredVector>>>,
    /// For each of `Reply::rows`, in their order: the current visible document version (`heads`) of a served
    /// entity row whose document has operations and is shown whole to this viewer, `None` for non-document rows
    /// or entities whose document is not shown. `None` (not written): no served row has a visible document head.
    /// [`Reply::document_version_of`] reads it.
    pub document_versions: Option<Vec<Option<core_pack_api::document::Version>>>,
}
}

impl Reply {
    /// The claim that replaced the claim at `key`, where this reply cut that one and says by which.
    pub fn replacer_of(&self, key: &RowKey) -> Option<&RowKey> {
        let at = self.cut.iter().position(|cut| cut.key == *key)?;
        self.replaced_by.as_ref()?.get(at)?.as_ref()
    }

    /// The vector of the served row at `key`, where the vectors were asked for and the vault keeps one of it.
    pub fn stored_vector_of(&self, key: &RowKey) -> Option<&StoredVector> {
        let at = self.rows.iter().position(|row| row.key == *key)?;
        self.vectors.as_ref()?.get(at)?.as_ref()
    }

    /// The document heads shown for this row, distinct from the row's own `Served::version`.
    pub fn document_version_of(&self, key: &RowKey) -> Option<&core_pack_api::document::Version> {
        let at = self.rows.iter().position(|row| row.key == *key)?;
        self.document_versions.as_ref()?.get(at)?.as_ref()
    }

    /// The document's pin where this reply shows exactly one head.
    pub fn document_pin_of(&self, key: &RowKey) -> Option<core_pack_api::document::OpId> {
        self.document_version_of(key).and_then(|v| v.pin())
    }
}

/// The vector the vault keeps of a row's words, and the space it was made in: two vectors are compared in one space only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredVector {
    pub vector: Vec<f32>,
    pub space: Id,
}

/// How the rows of a reply are served, where that is not each whole and all best first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedAs {
    /// For each of `Reply::rows`, in their order: whether its text is all of its words.
    pub texts: Vec<ServedText>,
    /// The rows are spread over time, as asked: over how many stretches (those that hold a row that matches, no more
    /// than were asked for). `None`: no spread was asked for.
    pub spread_stretches: Option<u32>,
}

/// Whether the text of a served row is all of its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServedText {
    Whole,
    /// The part of them that an arm or an order of the plan said ([`Span`]); else the piece of them that bears on the
    /// question: they are longer than `recall.passage_tokens`, or than the reader's whole budget. `whole` opens them all:
    /// the reference of a `Step::Expand`.
    Passage {
        whole: String,
    },
}

/// The quality mark of a reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    Full,
    /// A stage was not made (a model, a route, a read the core lacks); the rows are those of the other stages. Also a
    /// reply of a plan with a step that was not run, or that said a part of a row which is none of its text (`Reply::plan`
    /// names it; that no row holds what was asked for to the letter is no such step), and a reply whose every row the
    /// reader's budget cut: that is said in `empty` (its reason and hint) and in each `cut` (`ReaderBudget`), not in `why`.
    Degraded,
    /// The deadline was reached; the rows are those ranked by then.
    Partial,
    /// The evidence floors found nothing that bears on the question; no row is served.
    Abstained,
    /// No ranked search was made (`recall.reader_budget` is `none`).
    Skipped,
    /// The caller's loop ended (`Step::Stop`): nothing was read.
    Stopped,
}

/// One reason a reply is not full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// `recall.reader_budget` is `none`: no ranked search.
    SkippedByProfile,
    /// The deadline that cut the plan.
    Deadline { deadline_ms: u64 },
    /// A read of the plan was not made: the core has no such read yet; `need` is the need's id.
    ReadNotMade { read: Read, need: String },
    /// A model stage was not started; `why` names the reason (no model, it would ask, no line to pay on).
    StageNotStarted { stage: ModelStage, why: String },
    /// Every score lay under its floor with no word hit, or the question was malformed text.
    NoEvidence,
    /// A read met a ceiling of the code: it read `at_most` rows and stopped, so rows past them were not ranked.
    ReadCeiling { read: Read, at_most: u32 },
    /// The rows asked (0, no cut, or more than the ceiling) met the ceiling of the code: at most `at_most` rows are
    /// served, and more stood. Where nobody said a number, only a reply that serves so many says it.
    RowsCeiling { at_most: u32 },
}

/// The reads of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Read {
    Words,
    Vector,
    Sounds,
    Time,
    /// A walk of the graph from the caller's seeds, or from the word read's best rows when none is named.
    Walk,
    /// The rows a row was written from.
    Sources,
    /// A rung of a document's ladder.
    Ladder,
}

/// The stages that call a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStage {
    /// A model-written answer as a second question.
    SecondQuestion,
    Rerank,
}

/// One served row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Served {
    pub key: RowKey,
    /// The version served (the row's own version).
    pub version: Id,
    pub kind: Name,
    pub place: Place,
    /// The rows it was written from that the reader is shown, and how many it is not shown.
    pub sources: Vec<RowKey>,
    pub sources_not_shown: u32,
    pub score: f32,
    /// Why it was kept: each signal that made its score.
    pub parts: Vec<Part>,
    /// Its words as the reader is given them, whole or a passage of them (`Reply::served_as` says which).
    pub text: String,
    /// When what it says occurred: the moment a record was put with; the start of the time a claim holds, or its end
    /// where it names no start. `None` for a record or a claim that names no time and for an entity.
    pub occurred: Option<Moment>,
    /// When the vault learned it: the write of the version served.
    pub learned: Moment,
}

/// One signal of a score.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub signal: Signal,
    pub value: f32,
}

/// The signals a score is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    /// The word read's raw score.
    Words,
    /// The vector read's raw cosine.
    Vector,
    /// The channel relevance: each read's z in its own list, summed.
    Fused,
    /// Recency by the kind's half-life, `2^(-age/half_life)`: one modulator of the blend.
    Recency,
    /// The question matched it (1) or did not (0).
    Matched,
    /// The walk's raw weight of the entity the row is or is about: the row is linked to a seed. It is no match: it
    /// orders the rows the question did not match, below those it did.
    Walk,
}

/// A row ranked and not served.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub key: RowKey,
    pub why: CutWhy,
}

/// Why a ranked row was not served.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutWhy {
    /// Past the rows asked for.
    Rows,
    /// Past the reader's budget.
    ReaderBudget,
    /// A claim another claim replaced: the vault no longer believes it (the status gate). `Reply::replaced_by` says by
    /// which.
    Replaced,
    /// A claim withdrawn: the vault no longer believes it (the status gate).
    Withdrawn,
    /// A claim not approved: proposed for review or rejected (the status gate).
    NotApproved,
}

/// Nothing served: why, and a hint for the reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {
    pub reason: String,
    pub hint: String,
}

/// One read made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadMade {
    pub read: Read,
    pub hits: u32,
}

/// The plan of one ask, as data: which reads are made, in what order and how far, and what is done with what they
/// found. A plan is a list of rounds. In each, GATHER makes its legs, whose finds join the set by union; then PROCESS
/// answers two things: the operations on the set, and what comes next. A number a plan does not say is the Setting's. No
/// plan holds or names what its asker may see: the act's view is the core's, and every row a leg names is read again
/// through it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// What people and agents call it.
    pub name: String,
    pub rounds: Vec<Round>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    /// None: the process is asked over the set as it stands (at the start: over nothing, to say what to read).
    #[serde(default)]
    pub gather: Vec<Leg>,
    pub process: Process,
}

/// One read of a round. What it leaves out is the ask's own. A read that needs what the ask does not hold (a vector, a
/// window, a seed) is not made, as before. (Its bytes are not these fields one after another: [`Grown`].)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Leg {
    /// A read verb that answers `recall.form.arm_rows`: this pack's own, or any other pack's.
    pub read: Name,
    /// What a program knows its finds by. Empty: the name of the read. No two legs of a round share one.
    #[serde(default)]
    pub named: String,
    #[serde(default)]
    pub question: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Name>,
    /// Only rows inside one of these places; empty: wherever the ask looks. It narrows and never widens.
    #[serde(default)]
    pub inside: Vec<Place>,
    /// The rows it starts from, where its read starts from any. It never answers one of them.
    #[serde(default)]
    pub seeds: Vec<RowKey>,
    #[serde(default)]
    pub window: Option<TimeWindow>,
    /// The leg's budget: how many rows it hands on at most; `None` or 0: as many as today's reads do.
    #[serde(default)]
    pub rows: Option<u32>,
    /// What this list counts for in the blend, in thousandths. `None`: 1000.
    #[serde(default)]
    pub weight: Option<u32>,
    /// What only this read understands, in its own words (`links` of the walk).
    #[serde(default)]
    pub with: BTreeMap<String, String>,
    /// Only rows whose own fields hold each of these with this very value: a row without the field does not match. It
    /// narrows and never widens, whatever the read; empty: whatever their fields.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
}

/// A process is known in advance or is logic: a program the plan holds, or a block its publisher ships. A step that asks a
/// model comes as a value at the end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Process {
    Fixed(Decision),
    /// A program that is shown each row whole.
    Program(ProgramStep),
    /// A program that is shown of each row its fields and the first `characters` of its text, so that long rows do not use
    /// up what a program is given to run with. It is no word of what is served: the asker is given the row as ever. (A
    /// case of its own, and no field of the step: the step stands in the middle of a plan's bytes and has no option.)
    ProgramShown {
        characters: u32,
        program: ProgramStep,
    },
    /// A block that is shown of each row what such a program is.
    Block(BlockStep),
    /// A program that is shown more than the rows: whatever its step names, beside all that a program is told as ever. (A
    /// case of its own for the reason `ProgramShown` is one: a step that names nothing keeps its bytes.)
    ProgramShownMore {
        /// The first so many characters of each row's text; `None`: all of them.
        #[serde(default)]
        characters: Option<u32>,
        /// Each thing once.
        more: Vec<ShownMore>,
        program: ProgramStep,
    },
}

/// The two outputs of a process.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub operations: Vec<Operation>,
    pub next: Next,
}

/// A program of Code Mode, in JavaScript, that only reads. Its input is the pack's `ProgramAsked` as JSON;
/// it ends by `finish(<a Decision as JSON>)`. One that fails, is refused or answers anything else did not run: the
/// effort's own plan answers the whole ask, and the reply says the word. Of what it says nothing reaches the reply but an
/// order of rows and which part of each to serve, or that no row holds what was asked for to the letter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramStep {
    pub code: String,
    /// The read verbs it calls itself.
    #[serde(default)]
    pub calls: Vec<Name>,
    /// Numbers, words and places beside the code, so that a change of one is no change of the logic.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

/// One thing a step names to be shown beside the rows ([`Process::ProgramShownMore`]). It stands in the program's input
/// under its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShownMore {
    pub name: More,
    /// Of the first so many rows the program is shown; `None` or 0: of all of them. No number is too large: what it costs
    /// is paid from the program's own fuel and the deadline of the ask.
    #[serde(default)]
    pub rows: Option<u32>,
}

/// Everything a step may name. Each tells of the rows the program is shown and of no other row: one the asker is not given
/// stands nowhere in it, not even as a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum More {
    /// The vector the vault keeps of each row, with the space it lies in, and the question's.
    Vectors,
    /// The cosine of every two rows whose vectors lie in one space, and of the question with each.
    Similarities,
    /// What a claim is about, which row it supersedes, and which rows a row was written from.
    Links,
}

/// A block: logic its publisher ships under a name and any plan may call. It is told what a program is told and ends by a
/// [`Decision`] as one does, but it is no program: it has no code to run, uses no fuel and calls no read. What it goes by
/// stands in the plan that calls it, so whoever owns the plan changes what the block does there. A plan that names a block
/// nobody ships, or that does not say its values as the block reads them, is refused before anything is read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockStep {
    pub name: Name,
    /// The first so many characters of each row's text are shown to it, beside the row's fields.
    pub characters: u32,
    /// The numbers and the words it goes by, by the names the block gives them.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

/// What is done with the set, one after another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Operation {
    /// The floors of evidence (`recall.floor`): a row with too little is withheld and counted; where nothing is left
    /// that bears on the question, the reply abstains.
    Floors,
    /// Where the finds leave room, the rows nearest now, below them. `both_clocks`: both of a row's clocks meet now.
    NearestNow { both_clocks: bool },
    /// The blend of the lists, recency and decay into one score. A weight said here (thousandths) stands before
    /// `recall.blend.w`.
    Blend {
        #[serde(default)]
        weights: BTreeMap<String, u32>,
    },
    /// The best `rows` reordered by the reranking model. No such stage is started yet, and the reply says so (G41).
    Rerank { rows: u32 },
    /// An order given row by row, as a program gives one, and what part of a row to serve. A row it leaves out is not
    /// served. A blend after it orders anew, and what the order said of a row goes with it.
    Order { rows: Vec<Ranked> },
    /// At most `rows`; `None`: as many as asked. A number the caller said wins. Where the ask has its rows spread over
    /// time (`AskArgs::spread_stretches`), the last cut is made of the rows so spread.
    Cut { rows: Option<u32> },
    /// The reader's budget, best first; `tokens` never passes the budget in force. A row of which a part was said
    /// ([`Span`]) is served as that part, and it counts as many tokens as the part does; any other too long to serve whole
    /// is served as its passage (`recall.passage_tokens`).
    Pack { tokens: Option<u64> },
    /// What is served stands in the order of its time.
    ByTime,
}

/// One row of an order. (Its bytes are not these fields one after another: [`Grown`].)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Ranked {
    /// The row's number in the program's input, from 0.
    pub row: u32,
    pub score: f32,
    /// The moment `ByTime` puts it at; `None`: when it occurred, else when the vault learned it.
    #[serde(default)]
    pub at: Option<u64>,
    /// The part of the row's text to serve; `None`: the part an arm found it by, else the row whole or its passage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Next {
    /// The set as it stands is the answer.
    Return,
    /// There is no answer: the reply abstains.
    Nothing,
    /// The next round of the plan (after the last one, the last again). `gather`: these legs in place of its own.
    Again {
        #[serde(default)]
        gather: Option<Vec<Leg>>,
    },
    /// No row holds what was asked for to the letter. The effort's own plan answers the whole ask, and the reply says so
    /// (`recall.no_exact_hit`). Only a program can know it.
    NoExactHit,
}

/// The caller's word in `recall.ask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlanAsked {
    /// A saved plan, by an id `recall.plan.save` answered: a plan's, for its newest version, or a version's, for exactly
    /// that one. `version` stays `None`: a number is what people call a version by and names no one record (two machines
    /// apart may give one number to two versions), so a call that says one is refused.
    Saved { plan: Id, version: Option<u32> },
    /// A plan written out in the call and kept nowhere: how one is tried before it is saved.
    Written(Plan),
    /// A plan the publisher ships, by its name: `exact`, `unicode_v3`, or `medium`, that effort's own.
    Shipped { name: String },
}

/// The plan a reply was made by. A reply made by an effort's own plan carries none, but where that one answered for a
/// plan `recall.effort.plans` names and the asker could not be given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanRan {
    /// What the plan is called; of one that could not be given, the entry that names it.
    pub name: String,
    /// `None`: no saved plan.
    pub version: Option<PlanVersion>,
    pub legs: Vec<LegMade>,
    /// The leg that was refused, the step for which the effort's own plan answered instead, or the leg or the step that
    /// said a part of a row which is none of its text, so that the row is served as if no part were said
    /// (`recall.span_unfit`): each with its word.
    pub not_run: Vec<NotRun>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanVersion {
    pub plan: Id,
    /// The number people call it by, and no more: `Reply::plan_version` and `row` say which version it is.
    pub version: u32,
    /// The record that holds exactly this version.
    pub row: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegMade {
    pub round: u32,
    /// Its name; of a leg a program asked for, the name of its read.
    pub leg: String,
    /// The rows it found that the asker is given and may be served.
    pub hits: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRun {
    /// From 1; 0: before the first, the whole plan.
    pub round: u32,
    /// The leg's name, `process`, or `recall.effort.plans` where the plan that Setting names could not be given.
    pub step: String,
    pub word: Name,
}

/// A leg that says nothing but its read: all else is the ask's.
impl From<Name> for Leg {
    fn from(read: Name) -> Leg {
        Leg {
            read,
            named: String::new(),
            question: None,
            kinds: Vec::new(),
            inside: Vec::new(),
            seeds: Vec::new(),
            window: None,
            rows: None,
            weight: None,
            with: BTreeMap::new(),
            fields: BTreeMap::new(),
        }
    }
}

/// What stands in the bytes of a [`Leg`] and of a [`Ranked`] where an option stood before they grew: both stand in the
/// middle of a plan, where no tail is read. The first two cases are that option's own, so a value that says nothing new is
/// written as it was before; the third holds the option and what came since. A build from before refuses it and never
/// drops it: an option has no third case.
#[derive(Serialize, Deserialize)]
enum Grown<T, Since> {
    Unsaid,
    Said(T),
    With(Option<T>, Since),
}

impl<T, Since> Grown<T, Since> {
    fn of(before: Option<T>, since: Option<Since>) -> Grown<T, Since> {
        match (before, since) {
            (before, Some(since)) => Grown::With(before, since),
            (Some(said), None) => Grown::Said(said),
            (None, None) => Grown::Unsaid,
        }
    }

    fn apart(self) -> (Option<T>, Option<Since>) {
        match self {
            Grown::Unsaid => (None, None),
            Grown::Said(said) => (Some(said), None),
            Grown::With(before, since) => (before, Some(since)),
        }
    }
}

impl Serialize for Leg {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            return Leg::serialize(self, to);
        }
        let Leg {
            read,
            named,
            question,
            kinds,
            inside,
            seeds,
            window,
            rows,
            weight,
            with,
            fields,
        } = self;
        let fields = Some(fields).filter(|fields| !fields.is_empty());
        let weight = Grown::of(weight.as_ref(), fields);
        (
            read, named, question, kinds, inside, seeds, window, rows, weight, with,
        )
            .serialize(to)
    }
}

impl<'de> Deserialize<'de> for Leg {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Leg, D::Error> {
        if from.is_human_readable() {
            return Leg::deserialize(from);
        }
        let (read, named, question, kinds, inside, seeds, window, rows, weight, with) =
            Deserialize::deserialize(from)?;
        let (weight, fields) = Grown::apart(weight);
        let fields = fields.unwrap_or_default();
        Ok(Leg {
            read,
            named,
            question,
            kinds,
            inside,
            seeds,
            window,
            rows,
            weight,
            with,
            fields,
        })
    }
}

impl Serialize for Ranked {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            return Ranked::serialize(self, to);
        }
        let Ranked {
            row,
            score,
            at,
            span,
        } = self;
        (row, score, Grown::of(at.as_ref(), span.as_ref())).serialize(to)
    }
}

impl<'de> Deserialize<'de> for Ranked {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Ranked, D::Error> {
        if from.is_human_readable() {
            return Ranked::deserialize(from);
        }
        let (row, score, at) = Deserialize::deserialize(from)?;
        let (at, span) = Grown::apart(at);
        Ok(Ranked {
            row,
            score,
            at,
            span,
        })
    }
}

impl Leg {
    pub fn name(&self) -> &str {
        if self.named.is_empty() {
            self.read.as_str()
        } else {
            &self.named
        }
    }
}

impl Process {
    /// Whether a program decides, however much that is shown.
    pub fn is_program(&self) -> bool {
        matches!(
            self,
            Process::Program(_) | Process::ProgramShown { .. } | Process::ProgramShownMore { .. }
        )
    }

    /// Whether logic decides, a program or a block: what it will decide nobody knows before it is told the rows.
    pub fn is_logic(&self) -> bool {
        !matches!(self, Process::Fixed(_))
    }
}

/// The weights of the blend a plan may say.
const WEIGHTS: [&str; 5] = ["confidence", "gravity", "recency", "relevance", "salience"];

impl Plan {
    /// What does not hold together, and where; it is said before anything is read.
    pub fn check(&self) -> Result<(), String> {
        let Some(last) = self.rounds.last() else {
            return Err("a plan has at least one round".into());
        };
        if matches!(
            &last.process,
            Process::Fixed(Decision {
                next: Next::Again { .. },
                ..
            })
        ) {
            return Err(format!(
                "round {}: the last round goes again and nothing in it can end it: a fixed process there ends in Return or Nothing",
                self.rounds.len()
            ));
        }
        for (n, round) in (1..).zip(&self.rounds) {
            legs_hold(&round.gather).map_err(|why| format!("round {n}: {why}"))?;
            if let Process::Fixed(decision) = &round.process {
                if decision.next == Next::NoExactHit {
                    let why = "a fixed process cannot know that no row holds what was asked for";
                    return Err(format!("round {n}: {why}"));
                }
                decision
                    .check()
                    .map_err(|why| format!("round {n}: {why}"))?;
            }
            if let Process::ProgramShownMore { more, .. } = &round.process {
                let mut named = BTreeSet::new();
                if let Some(twice) = more.iter().find(|more| !named.insert(more.name)) {
                    let name = format!("{:?}", twice.name).to_lowercase();
                    return Err(format!("round {n}: the program names {name} twice"));
                }
            }
        }
        Ok(())
    }

    /// The decision a plan ends by, where it is known in advance: the first that does not go again. After a program or a
    /// block, which may end the plan itself, none is known.
    pub fn end(&self) -> Option<&Decision> {
        for round in &self.rounds {
            match &round.process {
                Process::Fixed(decision) if !matches!(decision.next, Next::Again { .. }) => {
                    return Some(decision);
                }
                Process::Fixed(_) => {}
                Process::Program(_)
                | Process::ProgramShown { .. }
                | Process::ProgramShownMore { .. }
                | Process::Block(_) => return None,
            }
        }
        None
    }

    /// How many rows the plan itself says to serve: the last [`Operation::Cut`] of the decision it ends by.
    pub fn rows(&self) -> Option<u32> {
        let cuts = self.end()?.operations.iter().filter_map(|operation| {
            if let Operation::Cut { rows } = operation {
                Some(*rows)
            } else {
                None
            }
        });
        cuts.last().flatten()
    }
}

impl Decision {
    /// Asked of a fixed process with its plan, and of what a program answered before any of it is done.
    pub fn check(&self) -> Result<(), String> {
        for operation in &self.operations {
            if let Operation::Blend { weights } = operation
                && let Some(name) = weights
                    .keys()
                    .find(|name| !WEIGHTS.contains(&name.as_str()))
            {
                return Err(format!(
                    "the blend has no weight named {name}: {}",
                    WEIGHTS.join(", ")
                ));
            }
        }
        match &self.next {
            Next::Again { gather: Some(legs) } => legs_hold(legs),
            _ => Ok(()),
        }
    }
}

fn legs_hold(legs: &[Leg]) -> Result<(), String> {
    let mut names = BTreeSet::new();
    match legs.iter().find(|leg| !names.insert(leg.name())) {
        Some(twice) => Err(format!(
            "two legs are named {}: give one of them a name of its own (`named`)",
            twice.name()
        )),
        None => Ok(()),
    }
}

/// Whether a field of a form's tail says something: it is not what [`read_tail`] reads where the form's bytes end before
/// it.
pub fn says_something<T: Default + PartialEq>(field: &T) -> bool {
    *field != T::default()
}

/// Reads a field of a form's tail: nothing said where the form's bytes end before it. A field that is begun is read whole
/// or refused, and one byte alone begins none: a tail is written up to a field that says something
/// ([`ends_in_a_tail`]), and that takes more. In JSON it is a key like any other.
pub fn read_tail<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    struct Tail<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de> + Default> serde::de::Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a tail of the form, or the form's end")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<T, A::Error> {
            // postcard says of two elements that they stand there only while two bytes are left.
            if seq.size_hint().is_some() {
                return Ok(seq.next_element::<T>()?.unwrap_or_default());
            }
            match seq.next_element::<u8>() {
                Ok(Some(_)) => Err(serde::de::Error::custom("a byte that begins no field")),
                Ok(None) | Err(_) => Ok(T::default()),
            }
        }
    }
    from.deserialize_tuple(2, Tail(std::marker::PhantomData))
}

#[test]
fn doc_heads_search_reply_tail_wire_compat() {
    use core_pack_api::document::{OpId, Version};

    let (hex, json) = include_str!("../kept_bytes.tsv")
        .lines()
        .find_map(|line| line.strip_prefix("Reply, with `replaced_by` and `vectors`\t"))
        .expect("the previous tail")
        .split_once('\t')
        .unwrap();
    let bytes = core_pack_api::base::hex::decode_vec(hex).unwrap();
    let mut reply: Reply = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(reply.document_versions, None);
    assert_eq!(postcard::to_allocvec(&reply).unwrap(), bytes);
    assert_eq!(serde_json::from_str::<Reply>(json).unwrap(), reply);
    assert_eq!(serde_json::to_string(&reply).unwrap(), json);

    let heads = Version::of([OpId::of(&[b"left"]), OpId::of(&[b"right"])]);
    reply.document_versions = Some(vec![Some(heads)]);
    let extended = postcard::to_allocvec(&reply).unwrap();
    assert!(extended.starts_with(&bytes));
    assert_eq!(postcard::from_bytes::<Reply>(&extended).unwrap(), reply);
    let json = serde_json::to_string(&reply).unwrap();
    assert_eq!(serde_json::from_str::<Reply>(&json).unwrap(), reply);
}

//! The input and output forms of `recall.ask` and `recall.step` (the `args` inside the core's frame, and the output
//! bytes), in postcard. Frozen for the packs that call them (`context-board`, `meetings`, `voice`): a field is never
//! added in the middle, a value of an enum only at its end; the core never reads them. `Served` took its two times at
//! its end in one change with every copy of it in this tree (`agent-loop`, `voice`): postcard reads the fields in order,
//! so a copy without them misreads a reply that holds a row. `AskArgs` and `Reply` each end in a TAIL, the fields added
//! since, in the order they came: it is written up to the last of them that says something (`ends_in_a_tail`), so an ask
//! or reply that says nothing there is the bytes of the form before it, and one that ends before a field of its tail is
//! read as saying nothing there (`read_tail`).

use crate::plan::{PlanAsked, PlanRan};
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const ASK_ARGS: Name = Name::new("recall.form.ask_args");
    pub const STEP_ARGS: Name = Name::new("recall.form.step_args");
    pub const REPLY: Name = Name::new("recall.form.reply");
    pub const RUN_WORK: Name = Name::new("recall.form.run_work");
    pub const RUN_ROW: Name = Name::new("recall.form.run_row");
}

/// The bytes of one piece of the work `recall.run.record`, made by the hook after `recall.ask`: the id of the ask's
/// act, never its question or a row it served (work keeps no sources an erase could follow).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunWork {
    pub act: Id,
}

/// The run row of one ask, keyed by its run id (`crate::run_of`): which act, and when it was recorded. It holds no
/// word of a question or of a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub run: Id,
    pub act: Id,
    pub at: core_pack_api::rows::scope::Moment,
}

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
    /// How many rows to serve; `None`: `recall.rows.default`.
    pub rows: Option<u32>,
    /// The model that reads the reply, by the name `recall.reader_budget` keys its budget under; `None`: the default.
    pub reader: Option<String>,
    /// The reader's budget in tokens, which wins over `recall.reader_budget`; `Some(0)`: no cut.
    pub reader_tokens: Option<u64>,
    /// The deadline in milliseconds; `None`: 5,000 (100 in call mode). It cuts the plan by the time the act has spent.
    /// Zero is refused; no upper bound refuses one.
    pub deadline_ms: Option<u64>,
    /// The form the reply's text is written in: `toon`, `md`, `json`, `yaml`, `txt`, `openai-compat`,
    /// `anthropic-messages`, `gemini`; `None`: rows only, no text. Another word: `recall.unknown_form`.
    pub form: Option<String>,
    /// In how many stretches of time to spread the rows that match the question: each stretch gives its best row in
    /// its turn, so they come from across the time and not from where the most of them are. The time of a row is when
    /// what it says occurred, else when the vault learned it. A `window` is cut into so many equal parts; with none the
    /// stretches are made where the rows are. `None` (the tail not sent) or 0: the rows stand best first, wherever they
    /// are in time.
    #[serde(default, deserialize_with = "read_tail")]
    pub spread_stretches: Option<u32>,
    /// How the question is searched, as data (`crate::plan`): which reads, how far, and what is done with what they
    /// find. `None`: the effort's own plan. One that does not hold together: `recall.plan_unfit`.
    #[serde(default, deserialize_with = "read_tail")]
    pub plan: Option<PlanAsked>,
}

/// A window by time on a row's clocks, in milliseconds since the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TimeWindow {
    pub from_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub clock: Clock,
}

/// Which clock of a row a window reads. A row that names no time it occurred (a record, an entity, a claim that holds
/// at all times) has the learned clock alone: `Occurred` and `Both` never find it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Clock {
    /// When the thing happened (a claim's `holds`): a moment of it lies in the window.
    Occurred,
    /// When the vault learned it (the row's write).
    Learned,
    /// Either clock may meet the window.
    #[default]
    Either,
    /// Both clocks must meet it.
    Both,
}

/// `recall.step`: one step of an agent's own loop on the handle the last step answered. The handle is the
/// caller's to keep; it is data and gives no power: every step reads again through the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepArgs {
    /// The handle of the last step (`Reply::handle`); `None` only with `Step::Search` and with an `Expand` that opens
    /// the whole of a served row. One that does not read: `recall.no_such_handle`.
    pub handle: Option<Vec<u8>>,
    pub step: Step,
}

/// The steps of the loop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// A new search; the handle, if any, is dropped.
    Search(AskArgs),
    /// The next rows after those already served.
    Continue,
    /// The same question with twice the rows, the window widened.
    Widen,
    /// The rows a served row was written from (its sources), as the reader is shown them.
    Drill { row: RowKey },
    /// What a reference opens: the whole words of a row served as a passage (`ServedText::Passage`), read again through
    /// the view and cut to no budget; or the next rung of a document read back summary first (a reference of the
    /// ladder), a read the core lacks.
    Expand { reference: String },
    /// The loop ends; nothing is read.
    Stop,
}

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
    /// Which texts are passages and what opens the whole of each, and whether the rows are spread over time. `None`
    /// (the tail not written): every text is whole, and the rows are not spread.
    #[serde(default, deserialize_with = "read_tail")]
    pub served_as: Option<ServedAs>,
    /// The plan the caller handed in, and what each leg of it found; `None`: the effort's own plan made the reply.
    #[serde(default, deserialize_with = "read_tail")]
    pub plan: Option<PlanRan>,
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
    /// The piece of them that bears on the question: they are longer than `recall.passage_tokens`, or than the reader's
    /// whole budget. `whole` opens them all: the reference of a `Step::Expand`.
    Passage { whole: String },
}

/// The quality mark of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    Full,
    /// A stage was not made (a model, a route, a read the core lacks); the rows are those of the other stages. Also a
    /// reply of a plan with a step that was not run (`Reply::plan` names it), and
    /// a reply whose every row the reader's budget cut: that is said in `empty` (its reason and hint) and in each
    /// `cut` (`ReaderBudget`), not in `why`.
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// served, and more stood.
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
    /// Its words as the reader is given them, whole or the passage of them that bears on the question
    /// (`Reply::served_as` says which).
    pub text: String,
    /// When what it says occurred: the start of the time a claim holds, or its end where it names no start. `None` for
    /// a claim that names no time and for a row that is no claim.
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// A claim another claim replaced: the vault no longer believes it (the status gate).
    Replaced,
    /// A claim withdrawn: the vault no longer believes it (the status gate).
    Withdrawn,
    /// A claim not approved: proposed for review or rejected (the status gate).
    NotApproved,
}

/// Nothing served: why, and a hint for the reader.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

/// Writes a form that ends in a tail: its head whole, then each field of its tail that says something or that one after
/// it does, so that every field is read where it stands. It names each field of the form: one that is added and not
/// written here does not build.
macro_rules! ends_in_a_tail {
    ($form:ident { $($head:ident),+ } then $($tail:ident),+) => {
        impl serde::Serialize for $form {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let $form { $($head,)+ $($tail),+ } = self;
                let fields = [$(stringify!($head),)+ $(stringify!($tail)),+].len();
                let mut out = to.serialize_struct(stringify!($form), fields)?;
                $(out.serialize_field(stringify!($head), $head)?;)+
                crate::forms::ends_in_a_tail!(@write out $($tail)+);
                out.end()
            }
        }
    };
    (@write $to:ident $field:ident $($after:ident)*) => {
        if $field.is_some() $(|| $after.is_some())* {
            $to.serialize_field(stringify!($field), $field)?;
        } else {
            $to.skip_field(stringify!($field))?;
        }
        crate::forms::ends_in_a_tail!(@write $to $($after)*);
    };
    (@write $to:ident) => {};
}
pub(crate) use ends_in_a_tail;

ends_in_a_tail!(AskArgs {
    question, vector, vector_space, kinds, seeds, window, effort, rows, reader, reader_tokens,
    deadline_ms, form
} then spread_stretches, plan);
ends_in_a_tail!(Reply {
    mark, why, effort, rows, cut, withheld_by_floor, empty, reads, run, text, handle
} then served_as, plan);

/// Reads a field of a form's tail: nothing said where the form's bytes end before it (postcard says there that no element
/// is left). A field that is begun is read whole or refused. In JSON it is a key like any other.
pub(crate) fn read_tail<'de, D, T>(from: D) -> Result<T, D::Error>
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
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?.ok_or_else(|| serde::de::Error::missing_field("tail"))
        }
    }
    from.deserialize_tuple(1, Tail(std::marker::PhantomData))
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): the ask's and the step's arguments inside the core's frame and their reply; the run
/// record's work, inside the core's frame of a try, and the run row it answers.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<AskArgs>(names::ASK_ARGS);
    w.form::<StepArgs>(names::STEP_ARGS);
    w.form::<Reply>(names::REPLY);
    w.form::<RunWork>(names::RUN_WORK);
    w.form::<RunRow>(names::RUN_ROW);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}

#[cfg(test)]
mod tail {
    use super::*;

    /// A caller that spells the twelve fields an ask had before its tail is read as before, inside a step too; an ask
    /// that says nothing in its tail is those bytes; and a tail that is begun and not ended is refused.
    #[test]
    fn an_ask_that_ends_before_its_tail_is_read_and_one_with_nothing_there_is_the_same_bytes() {
        let bytes = |ask: &AskArgs| postcard::to_allocvec(ask).expect("plain data");
        let read = |bytes: &[u8]| postcard::from_bytes::<AskArgs>(bytes);
        let ask = AskArgs {
            question: "heron".into(),
            kinds: vec![Name::new("memory.record")],
            rows: Some(3),
            form: Some("txt".into()),
            ..AskArgs::default()
        };
        let a = &ask;
        let read_by = (&a.vector, &a.vector_space, &a.kinds, &a.seeds, &a.window, &a.effort);
        let served_to = (&a.rows, &a.reader, &a.reader_tokens, &a.deadline_ms, &a.form);
        let twelve = postcard::to_allocvec(&(&a.question, read_by, served_to)).expect("plain data");
        assert_eq!(bytes(&ask), twelve);
        assert_eq!(read(&twelve).as_ref(), Ok(&ask));
        let step = StepArgs { handle: None, step: Step::Search(ask.clone()) };
        let of_a_step = postcard::to_allocvec(&step).expect("plain data");
        assert_eq!(of_a_step, [vec![0, 0], twelve.clone()].concat());
        assert_eq!(postcard::from_bytes::<StepArgs>(&of_a_step).as_ref(), Ok(&step));

        let spread = AskArgs { spread_stretches: Some(5), ..ask };
        let longer = bytes(&spread);
        assert_eq!(longer, [twelve, vec![1, 5]].concat(), "the tail comes after every field");
        assert_eq!(read(&longer).as_ref(), Ok(&spread));
        assert!(read(&longer[..longer.len() - 1]).is_err());
    }

    /// A field said after one that is not: the one before is written as nothing, so each is read where it stands. Neither
    /// said, no byte of either. A field broken off is refused.
    #[test]
    fn a_tail_is_written_up_to_the_last_field_that_says_something() {
        use crate::plan::Plan;
        let bytes = |ask: &AskArgs| postcard::to_allocvec(ask).expect("plain data");
        let read = |bytes: &[u8]| postcard::from_bytes::<AskArgs>(bytes);
        let plan = Plan { name: "own".into(), rounds: Vec::new() };
        let plain = AskArgs { question: "heron".into(), ..AskArgs::default() };
        let head = bytes(&plain);
        let planned = AskArgs { plan: Some(PlanAsked::Written(plan)), ..plain };
        let written = [1, 1, 3, b'o', b'w', b'n', 0];
        for (spread_stretches, before) in [(None, vec![0]), (Some(5), vec![1, 5])] {
            let ask = AskArgs { spread_stretches, ..planned.clone() };
            let whole = bytes(&ask);
            assert_eq!(whole, [&head[..], &before, &written].concat());
            assert_eq!(read(&whole).as_ref(), Ok(&ask));
            for end in head.len() + before.len() + 1..whole.len() {
                assert!(read(&whole[..end]).is_err(), "a plan broken off at byte {end}");
            }
        }

        let bytes = |reply: &Reply| postcard::to_allocvec(reply).expect("plain data");
        let (name, version) = ("own".into(), None);
        let ran = PlanRan { name, version, legs: Vec::new(), not_run: Vec::new() };
        let reply = Reply { plan: Some(ran), ..Reply::default() };
        let said_after_nothing = vec![0, 1, 3, b'o', b'w', b'n', 0, 0, 0];
        assert_eq!(bytes(&reply), [bytes(&Reply::default()), said_after_nothing].concat());
        assert_eq!(postcard::from_bytes(&bytes(&reply)).as_ref(), Ok(&reply));
    }
}

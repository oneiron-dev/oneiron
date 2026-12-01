//! The compiled body of the call-volume pack. A body does not write: it answers a batch. It judges no power and
//! refuses no call for its volume: a report below the threshold, or with `volume.on` off, opens nothing and
//! answers at once.

use crate::declaration::declaration;
use crate::forms::tasks::{AskArgs, AskOption, AskSpec, Asked, DefaultBranch, Rec};
use crate::forms::{
    AnswerArgs, AnsweredBy, Label, LabelArgs, Moved, QuestionRef, QuestionRow, QuestionSeen, QuestionState, QuestionsArgs,
    QuestionsSeen, ReportArgs, Reported, Swept, Verdict,
};
use crate::ladder::{self, MAX_NAMES_TAKEN_IN, Rung, Thresholds};
use crate::{PACK, keys, kinds, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The typed question's text, as the old worker worded it (`wire_health.rs` `WORDING`).
pub const WORDING: &str = "Is everything okay past this threshold: a bot, or a valid burst?";

/// The key of a subject's question: its id's 33 stored bytes, then `/question`.
pub fn question_key(question: &Id) -> RowKey {
    let mut key = question.to_stored().to_vec();
    key.extend_from_slice(b"/question");
    RowKey::new(kinds::TABLE_QUESTION, key)
}

/// The key of the settlement row of an ask of `tasks` (`<ask>/settlement`). NAMES[tasks], section 4.
fn settlement_key(ask: &Id) -> RowKey {
    let mut key = ask.to_stored().to_vec();
    key.extend_from_slice(b"/settlement");
    RowKey::new(Name::new("tasks.settlement"), key)
}

#[derive(Clone, Debug)]
pub struct VolumeBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for VolumeBody {
    fn default() -> Self {
        VolumeBody::new()
    }
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments do not decode: {e}")))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form is plain data")
}

fn unreadable(e: impl std::fmt::Display) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("a stored question does not read: {e}"))
}

/// A question row read by its key, cut to `place`: a row out of reach reads as no row.
fn question_at(view: &dyn View, place: &Place, question: &Id) -> Result<Option<(Row, QuestionRow)>, Refusal> {
    match view.get(&question_key(question)) {
        Some(row) if row.place.is_inside(place) => {
            let q = row.read_in_form::<QuestionRow>().map_err(unreadable)?;
            Ok(Some((row, q)))
        }
        _ => Ok(None),
    }
}

impl VolumeBody {
    pub fn new() -> VolumeBody {
        let declaration = declaration();
        let pin = declaration.pin();
        VolumeBody { declaration, pin }
    }

    /// A whole-number Setting; a value that does not read as one counts as the key's strictest.
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key);
        match cx.settings.get(key) {
            Some(v) => v.as_int().or_else(|| decl.and_then(|k| k.strictest.as_int())),
            None => decl.and_then(|k| k.default.as_int()),
        }
        .unwrap_or(0)
    }

    fn on(&self, cx: &ActContext) -> bool {
        cx.settings.get(&keys::ON).and_then(|v| v.as_bool()).unwrap_or(true)
    }

    fn thresholds(&self, cx: &ActContext) -> Thresholds {
        let u = |key: &Name| u64::try_from(self.int(cx, key)).unwrap_or(0);
        Thresholds {
            window_seconds: u(&keys::WINDOW),
            per_verb: u(&keys::PER_VERB),
            per_caller: u(&keys::PER_CALLER),
            covers_seconds: u(&keys::ANSWER_COVERS_SECONDS),
            max_names: usize::try_from(self.int(cx, &keys::QUESTION_MAX_NAMES)).unwrap_or(0),
        }
    }

    fn put(&self, cx: &ActContext, key: RowKey, read: Option<&Row>, row: &QuestionRow) -> Result<Batch, Refusal> {
        let place = read.map_or(cx.place, |r| r.place);
        let draft = Draft::in_form(key.clone(), kinds::QUESTION, place, row).map_err(unreadable)?;
        // A row gone since it was read stays gone (old `put_check`): the batch expects the row as read.
        let expected = read.map_or(Expected::Absent, |r| Expected::Version(r.version()));
        Ok(Batch::new().expect(key, expected).put(draft))
    }

    /// `volume.report`: fold one crossing into its subject's question. The call that crossed is not touched.
    fn report(&self, cx: &ActContext, view: &dyn View, args: ReportArgs) -> Result<Answer, Refusal> {
        if args.names.len() > MAX_NAMES_TAKEN_IN {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("a report names at most {MAX_NAMES_TAKEN_IN} names (a ceiling in code)")));
        }
        let t = self.thresholds(cx);
        if !self.on(cx) || !ladder::crosses(&args.subject, args.tally, &t) {
            return Ok(Answer { output: encode(&Reported { question: None, opened: false, crossings: 0 }), ..Answer::default() });
        }
        let id = args.subject.id();
        let existing = question_at(view, &cx.place, &id)?;
        let (read, old) = existing.map_or((None, None), |(r, q)| (Some(r), Some(q)));
        let (row, opened) = ladder::fold(old, &args, cx.at, &t);
        let batch = self.put(cx, question_key(&id), read.as_ref(), &row)?;
        Ok(Answer { output: encode(&Reported { question: Some(id), opened, crossings: row.crossings }), batch, ..Answer::default() })
    }

    /// The settled answer of the ask of `tasks` a question waits on: the option and the person who gave it.
    /// NAMES[tasks]: the row `tasks.settlement` (`SettlementRow { ask, how: Settled, answers }`), stored by name.
    fn settled(&self, view: &dyn View, ask: &Id) -> Option<(Verdict, Id)> {
        let row = view.get(&settlement_key(ask))?;
        let s: tasks_rows::SettlementRow = row.read_in_form().ok()?;
        match s.how {
            tasks_rows::Settled::Collected { words } => {
                let (by, option) = words.into_iter().next()?;
                Some((Verdict::from_option(&option)?, by))
            }
            _ => None,
        }
    }

    /// The ask of the last rung: one question of `tasks` to the people that may answer. Answers the ask's id, or
    /// `None` when it was not made (held, refused, nobody to name): the question stays open for the next sweep.
    fn ask_person(&self, core: &dyn CoreCalls, who: Vec<Id>) -> Result<Option<Id>, HeldAct> {
        if who.is_empty() {
            return Ok(None);
        }
        let option = |v: Verdict| AskOption { id: v.option().to_string(), then: String::from("the question is answered; nothing else changes") };
        let spec = AskSpec {
            what: WORDING.to_string(),
            options: vec![option(Verdict::ValidBurst), option(Verdict::ABot)],
            rec: None::<Rec>,
            who,
            need: 1,
            decide: None,
            until: None,
            default: DefaultBranch::AskMe,
            consult: false,
        };
        // A held ask is waited on (the sweep's act runs again when it is decided and gets the same inner act):
        // left open, it would be asked a second time by the next sweep.
        // OPEN[vol-not-at-hand]: `DoneNotAtHand` (the ask was applied, its id is not at hand) leaves the question
        // open; reachable only once VOL-ROLE-HOLDERS names whom to ask.
        match core.call_verb(&outside::TASKS_ASK, &encode(&AskArgs { task: None, spec })) {
            InnerCall::Done(bytes) => Ok(postcard::from_bytes::<Asked>(&bytes).ok().map(|a| a.ask)),
            InnerCall::Held(held) => Err(held),
            _ => Ok(None),
        }
    }

    /// The people the last rung asks: the role that may answer, ending at the vault owner role. A body cannot read
    /// who holds a role today (need VOL-ROLE-HOLDERS): nobody is named and the question stays open.
    fn answerers(&self) -> Vec<Id> {
        Vec::new()
    }

    /// Whether the subject is known under a Grant that covers what it called. A body cannot read a Grant today
    /// (need VOL-GRANT-COVERS): false, and the question goes on to the next rung.
    fn known_under_grant(&self, _row: &QuestionRow) -> bool {
        false
    }

    /// `volume.sweep`, the job: each open question, in key order, at most `volume.sweep.page`.
    fn sweep(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let mut swept = Swept::default();
        let mut batch = Batch::new();
        if !self.on(cx) {
            return Ok(Answer { output: encode(&swept), ..Answer::default() });
        }
        let page = usize::try_from(self.int(cx, &keys::SWEEP_PAGE)).unwrap_or(0);
        let open = view
            .scan(&kinds::TABLE_QUESTION, &[])
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| row.read_in_form::<QuestionRow>().ok().map(|q| (key, row, q)))
            .filter(|(_, _, q)| ladder::is_open(&q.state))
            .take(page);
        for (key, read, mut q) in open {
            let next = match &q.state {
                QuestionState::Open => match ladder::rung(self.known_under_grant(&q), false) {
                    Rung::Rule => {
                        swept.passed_by_rule += 1;
                        Some(ladder::answered(Verdict::ValidBurst, AnsweredBy::Rule, cx.at))
                    }
                    // G9: the typed path is not built; `rung` never answers it while `typed_path` is false.
                    Rung::Typed => None,
                    Rung::Person => match self.ask_person(core, self.answerers()) {
                        Ok(asked) => asked.map(|ask| {
                            swept.asked += 1;
                            QuestionState::Asked { ask }
                        }),
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    },
                },
                QuestionState::Asked { ask } => self.settled(view, ask).map(|(verdict, by)| {
                    swept.answered += 1;
                    ladder::answered(verdict, AnsweredBy::Person(by), cx.at)
                }),
                QuestionState::Answered { .. } => None,
            };
            match next {
                Some(state) => {
                    q.state = state;
                    let rk = RowKey::new(kinds::TABLE_QUESTION, key);
                    let b = self.put(cx, rk, Some(&read), &q)?;
                    batch = batch.and(b);
                }
                None => swept.left_open += 1,
            }
        }
        Ok(Answer { output: encode(&swept), batch, ..Answer::default() })
    }

    /// `volume.answer`: the pack's own act; the answer and its source are read from `tasks`, never from the input.
    fn answer(&self, cx: &ActContext, view: &dyn View, args: AnswerArgs) -> Result<Answer, Refusal> {
        if !cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(words::NOT_OWN_ACT, "volume.answer is the pack's own act: its job reads the answer from tasks"));
        }
        let Some((read, mut q)) = question_at(view, &cx.place, &args.question)? else {
            return Err(Refusal::new(words::NO_SUCH_QUESTION, "no such question here"));
        };
        let QuestionState::Asked { ask } = q.state else {
            return Err(Refusal::new(words::NOT_SETTLED, "the question waits on no ask"));
        };
        let Some((verdict, by)) = self.settled(view, &ask) else {
            return Err(Refusal::new(words::NOT_SETTLED, "the ask is not settled with one of the two answers"));
        };
        q.state = ladder::answered(verdict, AnsweredBy::Person(by), cx.at);
        let batch = self.put(cx, question_key(&args.question), Some(&read), &q)?;
        Ok(Answer { output: encode(&Moved { question: args.question, state: q.state, label: q.label }), batch, ..Answer::default() })
    }

    /// `volume.label`: what happened next, while `volume.outcome.horizon_seconds` allows. It changes no Grant.
    // CHOICE[vol-4]: the answer "a bot" changes no Grant; a person acts on it.
    fn label(&self, cx: &ActContext, view: &dyn View, args: LabelArgs) -> Result<Answer, Refusal> {
        let Some((read, mut q)) = question_at(view, &cx.place, &args.question)? else {
            return Err(Refusal::new(words::NO_SUCH_QUESTION, "no such question here"));
        };
        let horizon = u64::try_from(self.int(cx, &keys::OUTCOME_HORIZON_SECONDS)).unwrap_or(0);
        if !ladder::label_in_horizon(&q, cx.at, horizon) {
            return Err(Refusal::new(
                words::PAST_HORIZON,
                format!("the question is older than the key {} allows a label for", keys::OUTCOME_HORIZON_SECONDS),
            ));
        }
        q.label = Some(Label { verdict: args.verdict, by: cx.actor.id, at: cx.at });
        let batch = self.put(cx, question_key(&args.question), Some(&read), &q)?;
        Ok(Answer { output: encode(&Moved { question: args.question, state: q.state, label: q.label }), batch, ..Answer::default() })
    }

    fn get(&self, cx: &ActContext, view: &dyn View, args: QuestionRef) -> Result<Answer, Refusal> {
        let Some((_, row)) = question_at(view, &cx.place, &args.question)? else {
            return Err(Refusal::new(words::NO_SUCH_QUESTION, "no such question here"));
        };
        Ok(Answer { output: encode(&QuestionSeen { question: args.question, row }), ..Answer::default() })
    }

    fn questions(&self, cx: &ActContext, view: &dyn View, args: QuestionsArgs) -> Result<Answer, Refusal> {
        let count = match args.count {
            0 => usize::try_from(self.int(cx, &keys::SWEEP_PAGE)).unwrap_or(0),
            n => n as usize,
        };
        let mut seen: Vec<QuestionSeen> = view
            .scan(&kinds::TABLE_QUESTION, &[])
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(_, row)| {
                let q = row.read_in_form::<QuestionRow>().ok()?;
                (!args.open_only || ladder::is_open(&q.state)).then(|| QuestionSeen { question: q.subject.id(), row: q })
            })
            .take(count.saturating_add(1))
            .collect();
        let more = seen.len() > count;
        seen.truncate(count);
        Ok(Answer { output: encode(&QuestionsSeen { questions: seen, more }), ..Answer::default() })
    }
}

impl CompiledBody for VolumeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let Some(decl) = self.declaration.verbs.iter().find(|v| &v.name == name) else {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not an entry of the pack")));
        };
        let frame = read_input(decl, &cx.place, input)?;
        let args = &frame.args;
        match name.as_str() {
            n if n == verbs::REPORT.as_str() => self.report(cx, view, decode(args)?),
            n if n == verbs::SWEEP.as_str() => self.sweep(cx, view, core),
            n if n == verbs::ANSWER.as_str() => self.answer(cx, view, decode(args)?),
            n if n == verbs::LABEL.as_str() => self.label(cx, view, decode(args)?),
            n if n == verbs::GET.as_str() => self.get(cx, view, decode(args)?),
            n if n == verbs::QUESTIONS.as_str() => self.questions(cx, view, decode(args)?),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not an entry of the pack"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook}: the pack declares no hook")))
    }
}

/// The rows of `tasks` this pack reads, spelt again by name (NAMES[tasks], section 3: `SettlementRow`, `Settled`).
mod tasks_rows {
    use super::Id;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum DefaultBranch {
        Proceed,
        Hold,
        AskMe,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Settled {
        Decided { option: String },
        Collected { words: Vec<(Id, String)> },
        ByDefault { branch: DefaultBranch },
        NoAnswer,
        No,
        Conflict,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SettlementRow {
        pub ask: Id,
        pub how: Settled,
        pub answers: Vec<Id>,
    }
}

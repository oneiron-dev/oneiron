//! The compiled body of the call-volume pack. A body does not write: it answers a batch. It judges no power and
//! refuses no call for its volume: a report below the threshold, or with `volume.on` off, opens nothing and
//! answers at once.

use crate::declaration::{PER_CALLER, PER_VERB, SWEEP_PAGE, declaration};
use crate::forms::tasks::{AskArgs, Settled, SettlementRow, TaskRef, TaskSeen, TaskState};
use crate::forms::{
    AnsweredBy, Label, LabelArgs, Moved, QuestionRef, QuestionRow, QuestionSeen, QuestionState, QuestionsArgs, QuestionsSeen, ReportArgs,
    Reported, Scrubbed, Subject, SweepPlace, Swept, Verdict,
};
use crate::ladder::{self, Rung, Thresholds};
use crate::{keys, kinds, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeardChanges, HeardHow, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The key of the question of one subject and kind: the subject's id (33 stored bytes), `/question/`, the kind's
/// name. A caller's question so stands under the caller's id and goes with the erase of that caller.
pub fn question_key(subject: &Id, kind: &Name) -> RowKey {
    RowKey::new(kinds::TABLE_QUESTION, [subject.to_stored().as_slice(), b"/question/", kind.as_str().as_bytes()].concat())
}

/// The key of the settlement row of an ask of `tasks` (`<ask>/settlement`). NAMES[tasks], section 4.
fn settlement_key(ask: &Id) -> RowKey {
    RowKey::new(outside::TASKS_SETTLEMENT, [ask.to_stored().as_slice(), b"/settlement"].concat())
}

/// The key of the row that keeps where the sweep at `place` stopped: one row for each place swept.
pub fn sweep_place_key(place: &Place) -> RowKey {
    RowKey::new(kinds::TABLE_SWEEP_PLACE, encode(place))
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
fn question_at(view: &dyn View, place: &Place, question: &QuestionRef) -> Result<Option<(Row, QuestionRow)>, Refusal> {
    match view.get(&question_key(&question.subject, &question.kind)) {
        Some(row) if row.place.is_inside(place) => {
            let q = row.read_in_form::<QuestionRow>().map_err(unreadable)?;
            Ok(Some((row, q)))
        }
        _ => Ok(None),
    }
}

/// A put of one of the pack's rows that expects the row as it was read (absent when none was): a row gone or
/// changed since it was read is not written over (old `put_check`).
fn put<T: Serialize>(key: RowKey, kind: Name, place: Place, read: Option<&Row>, row: &T) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key.clone(), kind, place, row).map_err(unreadable)?;
    let expected = read.map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Ok(Batch::new().expect(key, expected).put(draft))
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

    /// The sweep's page; like a threshold, 0 or below reads as the default (a page of 0 would sweep nothing).
    fn page(&self, cx: &ActContext) -> usize {
        usize::try_from(ladder::threshold_or_default(self.int(cx, &keys::SWEEP_PAGE), SWEEP_PAGE)).unwrap_or(usize::MAX)
    }

    fn thresholds(&self, cx: &ActContext) -> Thresholds {
        let u = |key: &Name| u64::try_from(self.int(cx, key)).unwrap_or(0);
        Thresholds {
            window_seconds: u(&keys::WINDOW),
            per_verb: ladder::threshold_or_default(self.int(cx, &keys::PER_VERB), PER_VERB),
            per_caller: ladder::threshold_or_default(self.int(cx, &keys::PER_CALLER), PER_CALLER),
            covers_seconds: u(&keys::ANSWER_COVERS_SECONDS),
            max_names: usize::try_from(self.most(cx, &keys::QUESTION_MAX_NAMES))
                .unwrap_or(usize::MAX),
        }
    }

    /// The number of a limit; one that is not set is no limit.
    fn most(&self, cx: &ActContext, key: &Name) -> u64 {
        match cx.settings.get(key) {
            None | Some(Value::Absent) => u64::MAX,
            Some(_) => u64::try_from(self.int(cx, key)).unwrap_or(0),
        }
    }

    /// `volume.report`: fold one crossing into the question of its subject and kind. The call that crossed is not
    /// touched. The names are cut to the kept number, never refused. A caller (a person or an agent: the form's
    /// one kind of caller) whose row of `people.person` the act's view does not give, erased or withheld from the
    /// reporter, is no subject and no name (old `still_kept` and `health_crossing_drop_erased_in_write_txn`,
    /// FIX 3520: a live window can count an erased actor into a crossing kept after its erase).
    fn report(&self, cx: &ActContext, view: &dyn View, mut args: ReportArgs) -> Result<Answer, Refusal> {
        let t = self.thresholds(cx);
        let stands = |name: &Subject| match name {
            Subject::Caller(id) => view.get(&RowKey::by_id(TABLE_ENTITY, *id)).is_some_and(|row| row.kind == kinds::PERSON),
            Subject::Verb(_) => true,
        };
        args.names.retain(|n| stands(&n.name));
        if !self.on(cx) || !stands(&args.subject) || !ladder::crosses(&args.subject, &args.kind, args.tally, &t) {
            return Ok(Answer { output: encode(&Reported { question: None, opened: false, crossings: 0 }), ..Answer::default() });
        }
        let id = args.subject.id();
        let key = question_key(&id, &args.kind);
        let read = view.get(&key);
        if let Some(standing) = read.as_ref().filter(|row| !row.place.is_inside(&cx.place)) {
            return Err(Refusal::new(
                words::QUESTION_STANDS_ELSEWHERE,
                format!("the question of this subject and kind stands at {:?}: report there, or at a place it is inside", standing.place),
            ));
        }
        let old = read.as_ref().map(|row| row.read_in_form::<QuestionRow>().map_err(unreadable)).transpose()?;
        let (row, opened) = ladder::fold(old, &args, cx.at, &t);
        let place = read.as_ref().map_or(cx.place, |r| r.place);
        let batch = put(key, kinds::QUESTION, place, read.as_ref(), &row)?;
        Ok(Answer { output: encode(&Reported { question: Some(id), opened, crossings: row.crossings }), batch, ..Answer::default() })
    }

    /// The settlement of the ask of `tasks` a question waits on, and its moment (the Gate's stamp on that row).
    /// NAMES[tasks]: the row `tasks.settlement`, stored by name.
    fn settled(&self, view: &dyn View, ask: &Id) -> Option<(Settled, Moment)> {
        let row = view.get(&settlement_key(ask))?;
        let s: SettlementRow = row.read_in_form().ok()?;
        Some((s.how, row.stamp.when))
    }

    /// The ask of the last rung: one question of `tasks`, at the question's place, to the people that may answer.
    /// `None`: no ask was made (refused, or nobody to name) and the question stays open for the next sweep. Once
    /// the ask is MADE the question is written as asked in this same act, whether or not the ask's id reads back
    /// (`ask: None`): no later sweep asks a second time. A held ask is waited on (the sweep's act runs again
    /// when it is decided and gets the same inner act).
    fn ask_person(&self, core: &dyn CoreCalls, place: Place, q: &QuestionRow, who: Vec<Id>) -> Result<Option<QuestionState>, HeldAct> {
        if who.is_empty() {
            return Ok(None);
        }
        let args = encode(&AskArgs { task: None, spec: ladder::ask_spec(q, who) });
        match core.call_verb(&outside::TASKS_ASK, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()) {
            InnerCall::Held(held) => Err(held),
            InnerCall::Refused(_) => Ok(None),
            made => Ok(Some(ladder::asked(&made))),
        }
    }

    /// The people the last rung asks: the vault owner role, the Owners the core tells a body (old `wire_health.rs`
    /// asked the owner's queue alone). The Admin step before them waits (need VOL-ROLE-HOLDERS: the holders of a
    /// role are not told to a body). A core that tells of no Owner: nobody is asked and the question stays open.
    fn answerers(&self, core: &dyn CoreCalls) -> Vec<Id> {
        core.owners().unwrap_or_default()
    }

    /// The withdrawal of an ask a question owes one, at the question's place. `Ok(Some(ended))`: the ask no longer
    /// stands: withdrawn (done, or done and not at hand: `Open`), or refused by `tasks` because it ended before
    /// (settled, cancelled by the Owner, gone: `outside::TASKS_ASK_ENDED`), and then what its settlement holds, so
    /// that an answer given before is kept. `Ok(None)`: refused by the Gate; the owed mark stays for the next sweep.
    /// A held withdrawal is waited on.
    fn withdraw(&self, core: &dyn CoreCalls, view: &dyn View, place: Place, ask: &Id) -> Result<Option<QuestionState>, HeldAct> {
        let input = ActInput { place: Some(place), args: encode(&TaskRef { task: *ask }), ..ActInput::default() }.encode();
        match core.call_verb(&outside::TASKS_ASK_WITHDRAW, &input) {
            InnerCall::Held(held) => Err(held),
            InnerCall::Refused(r) if outside::TASKS_ASK_ENDED.contains(&r.word) => {
                Ok(Some(self.settled(view, ask).map_or(QuestionState::Open, |(how, at)| ladder::after_settlement(&how, at))))
            }
            InnerCall::Refused(_) => Ok(None),
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Some(QuestionState::Open)),
        }
    }

    /// Whether the ask a question waits on reads withdrawn in `tasks` (the Owner cancelled it: no settlement will
    /// come), read with `tasks.get` at the question's place. NAMES[tasks]: `TaskSeen`. A held read is
    /// waited on; a refused or unreadable one reads as standing.
    fn ask_withdrawn(&self, core: &dyn CoreCalls, place: Place, ask: &Id) -> Result<bool, HeldAct> {
        let input = ActInput { place: Some(place), args: encode(&TaskRef { task: *ask }), ..ActInput::default() }.encode();
        match core.call_verb(&outside::TASKS_GET, &input) {
            InnerCall::Held(held) => Err(held),
            InnerCall::Done(bytes) => Ok(postcard::take_from_bytes::<TaskSeen>(&bytes)
                .is_ok_and(|(seen, _)| seen.state == TaskState::Withdrawn)),
            InnerCall::Refused(_) | InnerCall::DoneNotAtHand(_) => Ok(false),
        }
    }

    /// Whether the subject is known under a Grant that covers what it called. A body cannot read a Grant today
    /// (need VOL-GRANT-COVERS): false, and the question goes on to the next rung.
    fn known_under_grant(&self, _row: &QuestionRow) -> bool {
        false
    }

    /// `volume.sweep`, the job: the questions it has work on (`ladder::due`) in the sweep's order, at most
    /// `volume.sweep.page`, from after the last one the sweep before took at this place (kept in the row
    /// `volume.sweep_place` as a fingerprint of its key) and round to the first.
    fn sweep(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let mut swept = Swept::default();
        let mut batch = Batch::new();
        if !self.on(cx) {
            return Ok(Answer { output: encode(&swept), ..Answer::default() });
        }
        let page = self.page(cx);
        let covers_seconds = self.thresholds(cx).covers_seconds;
        let mut open: Vec<(Vec<u8>, Vec<u8>, Row, QuestionRow)> = view
            .scan(&kinds::TABLE_QUESTION, &[])
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| row.read_in_form::<QuestionRow>().ok().map(|q| (ladder::sweep_order(&key), key, row, q)))
            .filter(|(_, _, _, q)| ladder::due(q, cx.at, covers_seconds))
            .collect();
        open.sort_by(|a, b| a.0.cmp(&b.0));
        let place_key = sweep_place_key(&cx.place);
        let place_row = view.get(&place_key);
        let last = place_row.as_ref().and_then(|row| row.read_in_form::<SweepPlace>().ok()).unwrap_or_default().last;
        let orders: Vec<&[u8]> = open.iter().map(|(order, ..)| order.as_slice()).collect();
        let taken = ladder::page_after(&orders, &last, page);
        for i in &taken {
            let (_, key, read, q) = &open[*i];
            let mut row = q.clone();
            // An owed withdrawal first: only once the ask is gone is the question open, and asked again in this act
            // while it has asks left (`ASKS_AT_MOST` counts the withdrawn one).
            if let QuestionState::Withdrawing { ask } = row.state {
                match self.withdraw(core, view, read.place, &ask) {
                    Ok(Some(ended)) => row = ladder::reopened(row, ended),
                    Ok(None) => {}
                    Err(held) => return Ok(Answer::waiting_on(held)),
                }
            }
            let next = match &row.state {
                QuestionState::Open if ladder::may_ask(&row) => match ladder::rung(&row.kind, self.known_under_grant(&row)) {
                    Rung::Rule => Some(QuestionState::Answered { verdict: Verdict::ValidBurst, by: AnsweredBy::Rule, at: cx.at }),
                    Rung::Person => match self.ask_person(core, read.place, &row, self.answerers(core)) {
                        Ok(asked) => asked,
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    },
                },
                // No settlement past `covers_seconds`: an ask the Owner cancelled gets none; the question opens as
                // after a settlement with no answer.
                QuestionState::Asked { ask: Some(ask) } => match self.settled(view, ask) {
                    Some((how, at)) => Some(ladder::after_settlement(&how, at)),
                    None if ladder::overdue(&row, cx.at, covers_seconds) => match self.ask_withdrawn(core, read.place, ask) {
                        Ok(withdrawn) => withdrawn.then_some(QuestionState::Open),
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    },
                    None => None,
                },
                // Withdrawn with no ask left, still owed, or not due (`ladder::due`).
                QuestionState::Open | QuestionState::Withdrawing { .. } | QuestionState::Asked { ask: None } | QuestionState::Answered { .. } => None,
            };
            match &next {
                Some(QuestionState::Answered { by: AnsweredBy::Rule, .. }) => swept.passed_by_rule += 1,
                Some(QuestionState::Answered { .. }) => swept.answered += 1,
                Some(QuestionState::Asked { .. }) => swept.asked += 1,
                // Not asked, not settled yet, owed a withdrawal, or settled with no answer of the two: the next sweep
                // takes it again.
                Some(QuestionState::Open | QuestionState::Withdrawing { .. }) | None => swept.left_open += 1,
            }
            if let Some(state) = next {
                row = ladder::moved(&row, state, cx.at);
            }
            if &row != q {
                batch = batch.and(put(RowKey::new(kinds::TABLE_QUESTION, key.clone()), kinds::QUESTION, read.place, Some(read), &row)?);
            }
        }
        // The sweep's place moves in the same act as what the sweep did.
        if let Some(new_last) = taken.last().map(|i| open[*i].0.clone()).filter(|new_last| new_last != &last) {
            batch = batch.and(put(place_key, kinds::SWEEP_PLACE, cx.place, place_row.as_ref(), &SweepPlace { last: new_last })?);
        }
        Ok(Answer { output: encode(&swept), batch, ..Answer::default() })
    }

    /// `volume.label`: what happened next, while `volume.outcome.horizon_seconds` allows (not set: at any time).
    /// It changes no Grant.
    // CHOICE[vol-4]: the answer "a bot" changes no Grant; a person acts on it.
    fn label(&self, cx: &ActContext, view: &dyn View, args: LabelArgs) -> Result<Answer, Refusal> {
        let Some((read, mut q)) = question_at(view, &cx.place, &args.question)? else {
            return Err(Refusal::new(words::NO_SUCH_QUESTION, "no such question here"));
        };
        let horizon = self.most(cx, &keys::OUTCOME_HORIZON_SECONDS);
        if !ladder::label_in_horizon(&q, cx.at, horizon) {
            return Err(Refusal::new(
                words::PAST_HORIZON,
                format!("the question is older than the key {} allows a label for", keys::OUTCOME_HORIZON_SECONDS),
            ));
        }
        q.label = Some(Label { verdict: args.verdict, by: Some(cx.actor.id), at: cx.at });
        let batch = put(question_key(&args.question.subject, &args.question.kind), kinds::QUESTION, read.place, Some(&read), &q)?;
        Ok(Answer { output: encode(&Moved { question: args.question, state: q.state, label: q.label }), batch, ..Answer::default() })
    }

    /// `volume.heard`, the entry that hears: when a person or an agent is erased, every question that names that
    /// id inside its body is written again without it (old FIX 3520), at the tick after the erase (not in its
    /// commit); an ask that carried the id is marked owed a withdrawal, which the sweep makes (this entry calls
    /// nothing that can be held). Every row `volume.sweep_place` is written back to empty: its fingerprint may be of
    /// a key that began with the id (the next sweep starts at the first question). The questions ABOUT that caller
    /// went in the erase's own commit (the kind goes with the person); their asks are `about` that caller and go with
    /// the same erase in `tasks`. One read of each of the pack's two tables for each stretch that holds such an erase.
    fn heard(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let gone: Vec<Id> = heard
            .changes
            .iter()
            .filter(|change| change.kind == kinds::PERSON && matches!(change.how, HeardHow::Erased))
            .filter_map(|change| Id::from_stored(&change.key.key))
            .collect();
        let mut batch = Batch::new();
        let mut questions = 0;
        let rows = if gone.is_empty() { Vec::new() } else { view.scan(&kinds::TABLE_QUESTION, &[]) };
        for (key, read) in rows {
            let Ok(q) = read.read_in_form::<QuestionRow>() else { continue };
            let mut clean = ladder::without(q.clone(), &gone);
            if let Some(ask) = ladder::ask_to_withdraw(&q, &gone) {
                clean = ladder::owed(clean, ask);
            }
            if clean != q {
                questions += 1;
                batch = batch.and(put(RowKey::new(kinds::TABLE_QUESTION, key), kinds::QUESTION, read.place, Some(&read), &clean)?);
            }
        }
        let places = if gone.is_empty() { Vec::new() } else { view.scan(&kinds::TABLE_SWEEP_PLACE, &[]) };
        for (key, read) in places {
            if read.read_in_form::<SweepPlace>().is_ok_and(|p| !p.last.is_empty()) {
                batch = batch.and(put(RowKey::new(kinds::TABLE_SWEEP_PLACE, key), kinds::SWEEP_PLACE, read.place, Some(&read), &SweepPlace::default())?);
            }
        }
        Ok(Answer { output: encode(&Scrubbed { questions }), batch, ..Answer::default() })
    }

    fn get(&self, cx: &ActContext, view: &dyn View, args: QuestionRef) -> Result<Answer, Refusal> {
        let Some((_, row)) = question_at(view, &cx.place, &args)? else {
            return Err(Refusal::new(words::NO_SUCH_QUESTION, "no such question here"));
        };
        Ok(Answer { output: encode(&QuestionSeen { question: args, row }), ..Answer::default() })
    }

    fn questions(&self, cx: &ActContext, view: &dyn View, args: QuestionsArgs) -> Result<Answer, Refusal> {
        let count = match args.count {
            0 => self.page(cx),
            n => n as usize,
        }
        .min(ladder::QUESTIONS_AT_MOST);
        let mut seen: Vec<QuestionSeen> = view
            .scan(&kinds::TABLE_QUESTION, &[])
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(_, row)| {
                let q = row.read_in_form::<QuestionRow>().ok()?;
                (!args.open_only || ladder::is_open(&q.state)).then(|| QuestionSeen { question: QuestionRef { subject: q.subject.id(), kind: q.kind.clone() }, row: q })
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
        if name == &verbs::HEARD {
            return self.heard(view, input);
        }
        let frame = read_input(decl, &cx.place, input)?;
        let args = &frame.args;
        match name.as_str() {
            n if n == verbs::REPORT.as_str() => self.report(cx, view, decode(args)?),
            n if n == verbs::SWEEP.as_str() => self.sweep(cx, view, core),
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

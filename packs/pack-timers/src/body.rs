use crate::forms::{
    ArmArgs, ArmWatchArgs, ChangeArgs, LastFiring, State, TimerList, TimerRef, TimerSeen, TimerSet,
    WatchAnswer, WatchProgram, WatchSeen,
};
use crate::rows::{
    Fired, Occurrence, Plan, WatchRow, WatchSpec, occurrence_key, plan_key, timer_key, under,
    watch_key,
};
use crate::{DISPATCH_WAKE, PACK, declaration, keys, kinds, verbs, when, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, WriteContext, Writer, WriterClass, read_entity,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, View, subject_of_key};
use core_pack_api::{
    ActContext, ActInput, Answer, ArmersProgramCall, CompiledBody, CoreCalls, Declaration,
    HookOutcome, HookPoint, InnerCall, Pin, armed_about, read_input,
};
use forms_dispatch::{Cause, WakeArgs};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The body of the timers pack.
pub struct TimersBody {
    declaration: Declaration,
}

impl TimersBody {
    pub fn new() -> TimersBody {
        TimersBody {
            declaration: declaration(),
        }
    }

    /// The verb's own form: the frame read as the verb's declaration says, then the whole of its `args`.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .expect("a verb of this pack");
        let frame = read_input(decl, &cx.place, input)?;
        match postcard::take_from_bytes(&frame.args) {
            Ok((args, [])) => Ok(args),
            _ => Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its form"),
            )),
        }
    }
}

impl Default for TimersBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for TimersBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act = Act {
            cx,
            view,
            core,
            kind: self
                .declaration
                .kinds
                .iter()
                .find(|kind| kind.name == kinds::TIMER)
                .expect("a kind of this pack"),
        };
        match name {
            n if *n == verbs::ARM => act.arm(self.args(n, cx, input)?),
            n if *n == verbs::ARM_WATCH => act.arm_watch(self.args(n, cx, input)?),
            n if *n == verbs::CHANGE => act.change(self.args(n, cx, input)?),
            n if *n == verbs::PAUSE => act.turn(self.args(n, cx, input)?, State::Paused),
            n if *n == verbs::RESUME => act.turn(self.args(n, cx, input)?, State::Armed),
            n if *n == verbs::DISARM => act.turn(self.args(n, cx, input)?, State::Disarmed),
            n if *n == verbs::READ => act.read(self.args(n, cx, input)?),
            n if *n == verbs::LIST => {
                self.args::<()>(n, cx, input)?;
                act.list()
            }
            n if *n == verbs::FIRE || *n == verbs::FIRE_WATCH => act.fire(n, input),
            other => Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("the timers pack has no verb or job {other}"),
            )),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One act: what the Gate handed the body, and the kind of a timer's own row.
struct Act<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    kind: &'a KindDecl,
}

/// A timer as the act's view shows it.
struct Timer {
    id: Id,
    place: Place,
    words: String,
    plan: Plan,
}

enum ReadMode {
    Single,
    List,
}

impl Act<'_> {
    fn arm(&self, args: ArmArgs) -> Result<Answer, Refusal> {
        let armer = self.cx.actor.person_id().ok_or_else(|| {
            Refusal::new(
                words::NOBODY_TO_WAKE,
                "a timer wakes the person or the agent who armed it, and this act is neither's",
            )
        })?;
        self.may_be_set_to(&args.when)?;
        self.one_more()?;
        self.start(armer, args, None)
    }

    fn arm_watch(&self, args: ArmWatchArgs) -> Result<Answer, Refusal> {
        let armer = self.cx.actor.person_id().ok_or_else(|| {
            Refusal::new(
                words::NOBODY_TO_WAKE,
                "a watch runs as and wakes the person or agent who armed it, and this act is neither's",
            )
        })?;
        if self.cx.for_whom != self.cx.actor {
            return Err(Refusal::new(
                words::NOT_YOURS,
                "nobody arms a watch that runs as somebody else",
            ));
        }
        self.may_be_set_to(&args.when)?;
        self.one_more()?;
        self.own_program(&args.program, armer)?;
        let ArmWatchArgs {
            words,
            when,
            program,
            imports,
            language,
            value,
        } = args;
        let spec = WatchSpec {
            program,
            imports,
            language,
        };
        self.start(armer, ArmArgs { words, when }, Some((spec, value)))
    }

    fn start(
        &self,
        armer: Id,
        args: ArmArgs,
        watch: Option<(WatchSpec, Option<String>)>,
    ) -> Result<Answer, Refusal> {
        let origin = self.cx.act;
        let (timer, mut batch) = self.put_words(origin, args.words)?;
        let watch = if let Some((spec, value)) = watch {
            let row = WatchRow {
                value,
                last_answer: None,
                consecutive_failures: 0,
            };
            batch = batch.put(self.row(watch_key(timer), &row));
            Some(spec)
        } else {
            None
        };
        let plan = Plan {
            origin,
            armer,
            when: when::counted_from(args.when, self.cx.at),
            state: State::Armed,
            act: origin,
            watch,
            since: Some(self.cx.at),
        };
        Ok(self.set(timer, plan, batch))
    }

    fn own_program(&self, program: &WatchProgram, armer: Id) -> Result<(), Refusal> {
        let row = self
            .core
            .memory()
            .read_row(self.view, &program.row_key())
            .filter(|row| row.place.is_inside(&self.cx.place))
            .filter(|row| {
                matches!(program, WatchProgram::Record { .. })
                    || row.kind == forms_skills::kinds::SKILL
            })
            .ok_or_else(|| {
                let reason = match program {
                    WatchProgram::Record { .. } => {
                        "no kept program by that id is shown at this place"
                    }
                    WatchProgram::Skill { .. } => "no skill by that id is shown at this place",
                };
                Refusal::new(words::NO_SUCH_PROGRAM, reason)
            })?;
        if row.stamp.who != armer {
            return Err(Refusal::new(
                words::NOT_YOUR_PROGRAM,
                "a watch runs only a skill or kept program written by its armer",
            ));
        }
        Ok(())
    }

    fn change(&self, args: ChangeArgs) -> Result<Answer, Refusal> {
        let timer = self.own(args.timer)?;
        let batch = match args.words {
            Some(words) => self.put_words(timer.plan.origin, words)?.1,
            None => Batch::new(),
        };
        let Some(when) = args.when else {
            let TimerSeen {
                timer,
                state,
                next_due,
                ..
            } = self.seen(timer, ReadMode::Single)?;
            let set = TimerSet {
                timer,
                state,
                next_due,
            };
            return Ok(answer(&set, batch));
        };
        self.may_be_set_to(&when)?;
        let when = when::counted_from(when, self.cx.at);
        Ok(self.set(timer.id, Plan { when, ..timer.plan }, batch))
    }

    /// Pause, resume and disarm: the same timer in another state. One that is set going again is held to the bounds of
    /// its place as they are now.
    fn turn(&self, args: TimerRef, state: State) -> Result<Answer, Refusal> {
        let timer = self.own(args.timer)?;
        if state == State::Armed {
            self.may_be_set_to(&timer.plan.when)?;
        }
        if timer.plan.state == State::Disarmed && state != State::Disarmed {
            self.one_more()?;
        }
        // One that is in this state already entered it with an earlier act.
        let since = if timer.plan.state == state {
            timer.plan.since
        } else {
            Some(self.cx.at)
        };
        Ok(self.set(
            timer.id,
            Plan {
                state,
                since,
                ..timer.plan
            },
            Batch::new(),
        ))
    }

    fn read(&self, args: TimerRef) -> Result<Answer, Refusal> {
        let timer = self.own(args.timer)?;
        Ok(answer(&self.seen(timer, ReadMode::Single)?, Batch::new()))
    }

    fn list(&self) -> Result<Answer, Refusal> {
        let here = self.standing(|place| place.is_inside(&self.cx.place));
        let shown = here.filter_map(|timer| self.timer(timer));
        let mut timers = shown
            .map(|timer| self.seen(timer, ReadMode::List))
            .collect::<Result<Vec<_>, _>>()?;
        timers.sort_by_key(|timer| (timer.next_due.is_none(), timer.next_due, timer.timer));
        Ok(answer(&TimerList { timers }, Batch::new()))
    }

    fn fire(&self, job: &Name, input: &[u8]) -> Result<Answer, Refusal> {
        if !self.cx.is_own_act_of(&PACK) {
            let reason = if *job == verbs::FIRE_WATCH {
                "a watch is fired by the core alone, when it is due"
            } else {
                "a timer is fired by the core alone, when it is due"
            };
            return Err(Refusal::new(words::NOT_BY_HAND, reason));
        }
        let about = armed_about(input)?;
        let occurrence = self
            .view
            .get(&about)
            .and_then(|row| row.read_in_form::<Occurrence>().ok());
        let Some(occurrence) = occurrence.filter(|o| o.fired.is_none()) else {
            return Ok(Answer::default());
        };
        // Replication can leave an occurrence armed after its plan has changed or disappeared.
        let stale = || Answer {
            batch: Batch::new().delete(about.clone()),
            ..Answer::default()
        };
        let timer = subject_of_key(&about.key).and_then(|id| self.timer(id));
        let Some(mut timer) = timer.filter(|timer| timer.plan.act == occurrence.plan) else {
            return Ok(stale());
        };

        // Only the declared watch job may run a program under the armer's Grant.
        let watch = if *job == verbs::FIRE_WATCH {
            let Some(spec) = timer.plan.watch.take() else {
                return Ok(stale());
            };
            let program = spec.program.row_key();
            let row = self.run_watch(timer.id, occurrence.due, spec)?;
            Some((program, row))
        } else {
            None
        };
        let wants_wake = watch.as_ref().is_none_or(|(_, row)| {
            matches!(row.last_answer, Some(WatchAnswer::Wake { .. }))
                || row.consecutive_failures == 1
        });
        let mut woken = false;
        if wants_wake {
            let wake = wake_frame(&timer, &about);
            // An Owner's no settles the occurrence. A fresh refusal leaves it due for retry.
            if !matches!(
                self.core.inner_outcome(&DISPATCH_WAKE, &wake),
                Some(InnerCall::Refused(_))
            ) {
                match self.core.call_verb(&DISPATCH_WAKE, &wake) {
                    InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => woken = true,
                    InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                    InnerCall::Refused(inner) => {
                        return Err(Refusal::new(
                            words::WAKE_REFUSED,
                            format!("{DISPATCH_WAKE} refused: {}", inner.word),
                        ));
                    }
                }
            }
        }

        let mut batch = self
            .occurrences(timer.id)
            .filter(|other| other.due != occurrence.due)
            .fold(Batch::new(), |batch, other| {
                batch.delete(occurrence_key(timer.id, other.due))
            });
        let program = if let Some((key, row)) = watch {
            batch = batch.put(self.row(watch_key(timer.id), &row));
            Some(key)
        } else {
            None
        };
        let fired = Some(Fired {
            at: self.cx.at,
            woken,
        });
        let batch = batch.put(self.row(
            about,
            &Occurrence {
                fired,
                ..occurrence
            },
        ));
        let answer = answer(&(), batch);
        Ok(match when::next_after(&timer.plan.when, self.cx.at) {
            Some(due) => self.arming(answer, timer.id, timer.plan.act, due, program),
            None => answer,
        })
    }

    fn run_watch(&self, timer: Id, due: Moment, spec: WatchSpec) -> Result<WatchRow, Refusal> {
        let mut row = self.watch_row(timer)?;
        let fired_at = self.core.firing_started_at().unwrap_or(self.cx.at);
        let input = serde_json::to_vec(&serde_json::json!({
            "value": row.value,
            "due": due.0,
            "at": fired_at.0,
        }))
        .expect("plain JSON encodes");
        let ran = self.core.run_armers_program(&ArmersProgramCall {
            input,
            imports: spec.imports,
            language: spec.language.into(),
        });
        row.last_answer = Some(match interpret_watch_run(ran) {
            Ok((answer, value)) => {
                row.value = value;
                row.consecutive_failures = 0;
                answer
            }
            Err(error) => {
                row.consecutive_failures = row.consecutive_failures.saturating_add(1);
                WatchAnswer::Failed { error }
            }
        });
        Ok(row)
    }

    /// Writes how a timer is set. Whatever was still to come of it is taken off, and its arming with it; one that is
    /// armed is given its next occurrence.
    fn set(&self, timer: Id, plan: Plan, batch: Batch) -> Answer {
        let act = self.cx.act;
        let plan = Plan { act, ..plan };
        let mut batch = batch;
        let mut rung = None;
        for occurrence in self.occurrences(timer) {
            if occurrence.fired.is_some() {
                rung = Some(occurrence.due);
            } else {
                batch = batch.delete(occurrence_key(timer, occurrence.due));
            }
        }
        let next_due = match plan.state {
            State::Armed => when::due(&plan.when, self.cx.at, rung),
            State::Paused | State::Disarmed => None,
        };
        let set = TimerSet {
            timer,
            state: plan.state,
            next_due,
        };
        let program = plan.watch.as_ref().map(|w| w.program.row_key());
        let answer = answer(&set, batch.put(self.row(plan_key(timer), &plan)));
        match next_due {
            Some(due) => self.arming(answer, timer, act, due, program),
            None => answer,
        }
    }

    /// `answer`, with the occurrence of `timer` due at `due`: its row, and the one firing asked of the core for it.
    fn arming(
        &self,
        answer: Answer,
        timer: Id,
        plan: Id,
        due: Moment,
        program: Option<RowKey>,
    ) -> Answer {
        let key = occurrence_key(timer, due);
        let occurrence = Occurrence {
            due,
            plan,
            fired: None,
        };
        let batch = answer.batch.put(self.row(key.clone(), &occurrence));
        let answer = Answer { batch, ..answer };
        match program {
            Some(program) => answer.arming_program(verbs::FIRE_WATCH, key, due, program),
            None => answer.arming(verbs::FIRE, key, due),
        }
    }

    fn watch_row(&self, timer: Id) -> Result<WatchRow, Refusal> {
        let row = self
            .view
            .get(&watch_key(timer))
            .ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "the watch state is missing"))?;
        row.read_in_form()
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the watch state is unreadable"))
    }

    /// The timer's own row, with its words: put, or written again in place.
    fn put_words(&self, origin: Id, words: String) -> Result<(Id, Batch), Refusal> {
        let memory = self.core.memory();
        let writer = memory.writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Outside,
        });
        let source = match writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let at = self.cx.at;
        let new = NewEntity {
            origin: origin.to_stored().to_vec(),
            place: self.cx.place,
            label: words,
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: None,
            source,
            written_from: Vec::new(),
        };
        let write = WriteContext { writer, at };
        let (EntityId(timer), batch) = memory.put_entity(self.view, self.kind, &write, new)?;
        Ok((timer, batch))
    }

    /// The timer `id`, when the act's view shows it.
    fn timer(&self, id: Id) -> Option<Timer> {
        let (row, body) = read_entity(self.view, &EntityId(id))?;
        let plan = self.view.get(&plan_key(id))?.read_in_form().ok()?;
        Some(Timer {
            id,
            place: row.place,
            words: body.label,
            plan,
        })
    }

    /// The timer `id` for the one who armed it, at exactly its own place: a change made from a wider one would be held
    /// to the wider one's bounds.
    fn own(&self, id: Id) -> Result<Timer, Refusal> {
        let here = |timer: &Timer| timer.place == self.cx.place;
        let timer = self.timer(id).filter(here).ok_or_else(|| {
            Refusal::new(words::NO_SUCH_TIMER, "no such timer stands at this place")
        })?;
        if self.cx.actor.person_id() != Some(timer.plan.armer) {
            return Err(Refusal::new(
                words::NOT_YOURS,
                "a timer is its armer's to read, change, pause, resume and disarm",
            ));
        }
        Ok(timer)
    }

    /// The occurrences of a timer that stand, in the order they are due: the last one fired, and the next.
    fn occurrences(&self, timer: Id) -> impl Iterator<Item = Occurrence> {
        self.view
            .scan(&kinds::OCCURRENCE, &under(timer, b""))
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form().ok())
    }

    fn seen(&self, timer: Timer, mode: ReadMode) -> Result<TimerSeen, Refusal> {
        let mut last = None;
        let mut next_due = None;
        for occurrence in self.occurrences(timer.id) {
            if let Some(fired) = occurrence.fired {
                last = Some(LastFiring {
                    due: occurrence.due,
                    at: fired.at,
                    woken: fired.woken,
                });
            } else if next_due.is_none() && occurrence.plan == timer.plan.act {
                next_due = Some(occurrence.due);
            }
        }
        let watch = if let Some(spec) = timer.plan.watch {
            let (value, last_answer) = match (self.watch_row(timer.id), mode) {
                (Ok(row), _) => (row.value, row.last_answer),
                // The plan still identifies the watch for disarming. Only its state is unknown.
                (Err(e), ReadMode::List) if e.word == words::INPUT_UNREADABLE => (None, None),
                (Err(e), _) => return Err(e),
            };
            Some(WatchSeen {
                program: spec.program,
                language: spec.language,
                imports: spec.imports,
                value,
                last_answer,
            })
        } else {
            None
        };
        Ok(TimerSeen {
            timer: timer.id,
            armer: timer.plan.armer,
            place: timer.place,
            words: timer.words,
            next_due,
            last,
            when: timer.plan.when,
            state: timer.plan.state,
            watch,
            since: timer.plan.since,
        })
    }

    /// Every timer that is not disarmed and stands where `here` says.
    fn standing(&self, here: impl Fn(&Place) -> bool) -> impl Iterator<Item = Id> {
        let plans = self.view.scan(&kinds::PLAN, b"").into_iter();
        plans
            .filter(move |(_, row)| here(&row.place))
            .filter(|(_, row)| {
                let plan = row.read_in_form::<Plan>();
                plan.is_ok_and(|plan| plan.state != State::Disarmed)
            })
            .filter_map(|(key, _)| subject_of_key(&key))
    }

    /// The bound the place sets under `key`; none while nobody set one.
    fn bound(&self, key: &Name) -> Option<u64> {
        let set = self.cx.settings.get(key).and_then(Value::as_int)?;
        Some(u64::try_from(set).unwrap_or(0))
    }

    /// Whether `when` can come at all, and no more often than the place allows.
    fn may_be_set_to(&self, when: &Trigger) -> Result<(), Refusal> {
        if let Some(why) = when::refusal(when) {
            return Err(Refusal::new(words::NEVER_DUE, why));
        }
        match (when.period_ms(), self.bound(&keys::PERIOD_MIN_MS)) {
            (Some(period), Some(least)) if period < least => Err(Refusal::new(
                words::PERIOD_TOO_SHORT,
                format!("{} is {least} at this place", keys::PERIOD_MIN_MS),
            )),
            _ => Ok(()),
        }
    }

    /// Whether the place allows one timer more.
    fn one_more(&self) -> Result<(), Refusal> {
        let Some(most) = self.bound(&keys::COUNT_MAX) else {
            return Ok(());
        };
        let stand = self.standing(|place| *place == self.cx.place).count();
        if (stand as u64) < most {
            return Ok(());
        }
        Err(Refusal::new(
            words::TOO_MANY,
            format!(
                "{} is {most} at this place, and {stand} stand",
                keys::COUNT_MAX
            ),
        ))
    }

    /// A row of one of the pack's own tables, at the place of the act.
    fn row<T: Serialize>(&self, key: RowKey, value: &T) -> Draft {
        let kind = key.table.clone();
        Draft::in_form(key, kind, self.cx.place, value).expect("ids, moments and names encode")
    }
}

/// The input of `dispatch.wake` for one occurrence. `from` is the timer's own row, where its words are. A wake that
/// waits for the Owner is bound to the occurrence: once the timer is paused, changed or disarmed, his yes wakes nobody.
fn wake_frame(timer: &Timer, occurrence: &RowKey) -> Vec<u8> {
    let wake = WakeArgs {
        agent: timer.plan.armer,
        cause: Cause {
            kind: kinds::OCCURRENCE,
            row: occurrence.clone(),
        },
        line: None,
        class: None,
        job: None,
        from: Some(timer_key(timer.id)),
    };
    ActInput {
        args: encode(&wake),
        binds: vec![occurrence.clone()],
        ..ActInput::default()
    }
    .encode()
}

fn encode<T: Serialize>(form: &T) -> Vec<u8> {
    postcard::to_allocvec(form).expect("a form encodes: every field is plain data")
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    }
}

/// OWN FORM: the prefix of `pack_code_mode::forms::RunAnswer` (no published `forms-code-mode` crate exists).
#[derive(serde::Deserialize)]
struct CodeModeRunAnswer {
    _run: Id,
    state: CodeModeRunState,
    _calls: u64,
    output: Vec<u8>,
}

/// OWN FORM: `pack_code_mode::forms::RunState` variants in exact wire order.
#[derive(serde::Deserialize)]
enum CodeModeRunState {
    Running,
    Finished,
    Failed { word: Name },
    Cancelled,
    AwaitingReview,
    EndedOnHeld { _held: Option<Id> },
    Expired,
}

type WatchOutput = Result<(WatchAnswer, Option<String>), String>;

fn interpret_watch_run(ran: InnerCall) -> WatchOutput {
    let bytes = match ran {
        InnerCall::Done(bytes) => bytes,
        InnerCall::DoneNotAtHand(why) => {
            return Err(format!("watch program answer not at hand: {why:?}"));
        }
        InnerCall::Held(_) => return Err("watch program waited on a person's approval".into()),
        InnerCall::Refused(refusal) => return Err(format!("{}: {}", refusal.word, refusal.why)),
    };
    let answer = postcard::from_bytes::<CodeModeRunAnswer>(&bytes)
        .map_err(|_| "watch run answer could not be read")?;
    match answer.state {
        CodeModeRunState::Finished => parse_watch_output(&answer.output),
        CodeModeRunState::Failed { word } => {
            let detail = String::from_utf8_lossy(&answer.output);
            let detail = detail.trim();
            Err(if detail.is_empty() {
                word.to_string()
            } else {
                format!("{word}: {detail}")
            })
        }
        CodeModeRunState::EndedOnHeld { .. } => {
            Err("watch program stopped on an act awaiting a person's approval".into())
        }
        CodeModeRunState::AwaitingReview => Err("watch program awaits code review".into()),
        CodeModeRunState::Expired => Err("watch program expired".into()),
        CodeModeRunState::Running | CodeModeRunState::Cancelled => {
            Err("watch program did not finish".into())
        }
    }
}

fn parse_watch_output(output: &[u8]) -> WatchOutput {
    use serde_json::Value;
    let json = serde_json::from_slice::<Value>(output).map_err(|_| {
        format!(
            "watch answer is not valid JSON: {}",
            String::from_utf8_lossy(output)
        )
    })?;
    let Value::Object(mut map) = json else {
        return Err("watch answer must be a JSON object with an action field".into());
    };
    let answer = match map.get("action").and_then(Value::as_str) {
        Some("nothing") => WatchAnswer::Nothing,
        Some("wake") => match map.get("words").and_then(Value::as_str) {
            Some(words) if !words.is_empty() => WatchAnswer::Wake {
                words: words.to_owned(),
            },
            _ => return Err("watch wake answer requires non-empty words".into()),
        },
        other => {
            return Err(format!(
                "watch answer action must be 'wake' or 'nothing', got {other:?}"
            ));
        }
    };
    let value = match map.remove("value") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(other) => Some(other.to_string()),
    };
    Ok((answer, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::WatchLanguage;
    use core_pack_api::rows::store::{Change, Op};
    use proofs_host::{Build, Steered, Steps, Vault, log_place, refused};

    #[test]
    fn timers_list_survives_one_missing_or_corrupt_watch_row_while_fire_watch_refuses() {
        let steps = Steps::default();
        let code = Steered::new(pack_code_mode::body(), steps.clone());
        let build = Build::default()
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(pack_code_mode::declaration(), code)
            .with_pack(declaration(), TimersBody::new());
        let mut vault = Vault::open(build);
        vault.install(&pack_agent_dispatch::declaration());
        vault.install(&pack_code_mode::declaration());
        vault.install(&declaration());
        vault.never_ask_for_reversible_work();
        let place = log_place();
        let key = vault.keep_record("return { action: 'nothing' };", place);
        let program = WatchProgram::Record {
            record: Id::from_stored(&key.key).unwrap(),
        };
        let due = Moment(vault.now() + 10_000);
        let watch = |words: &str, at| ArmWatchArgs {
            words: words.into(),
            when: Trigger::At(at),
            program,
            imports: vec![],
            language: WatchLanguage::JavaScript,
            value: Some("carried".into()),
        };
        let args = ArmArgs {
            words: "plain".into(),
            when: Trigger::At(Moment(due.0 + 20_000)),
        };
        let plain: TimerSet = vault.owner(verbs::ARM, &args, place);
        let good = watch("healthy", Moment(due.0 + 10_000));
        let healthy: TimerSet = vault.owner(verbs::ARM_WATCH, &good, place);
        let broken: TimerSet = vault.owner(verbs::ARM_WATCH, &watch("broken", due), place);
        let timer = broken.timer;
        let pending = occurrence_key(timer, due);
        vault.close();
        let before = {
            let (store, mut writer) = vault.machine.closed_store_with_writer();
            let op = Op::Delete {
                key: watch_key(timer),
            };
            writer
                .apply(Change {
                    expects: vec![],
                    ops: vec![op],
                })
                .unwrap();
            store.snapshot().get(&pending).unwrap()
        };
        vault.reopen();

        let list: TimerList = vault.owner(verbs::LIST, &(), place);
        let [bad, good, alarm] = list.timers.as_slice() else {
            panic!("all three timer ids should remain discoverable");
        };
        assert_eq!(alarm.timer, plain.timer);
        assert!(alarm.watch.is_none());
        assert_eq!(good.timer, healthy.timer);
        assert_eq!(
            good.watch.as_ref().unwrap().value.as_deref(),
            Some("carried")
        );
        assert_eq!(bad.timer, timer);
        let watch = bad.watch.as_ref().unwrap();
        assert_eq!(watch.program, program);
        assert!(watch.value.is_none() && watch.last_answer.is_none());
        let read = vault.owner_answer(verbs::READ, &TimerRef { timer }, place);
        assert_eq!(refused(read).word, words::INPUT_UNREADABLE);

        // Only the damaged watch is due. It must stop before calling the program.
        steps.next(pack_code_mode::verbs::EXECUTE, |_| panic!("program ran"));
        vault.machine.at(due.0);
        let (_, refusals) = vault.ticks_and_refusals(1);
        assert_eq!(refusals.len(), 1, "{refusals:?}");
        assert_eq!(refusals[0].word, words::INPUT_UNREADABLE);
        vault.close();
        let view = vault.machine.closed_store().snapshot();
        assert!(view.get(&watch_key(timer)).is_none());
        assert_eq!(view.get(&pending), Some(before));
    }
}

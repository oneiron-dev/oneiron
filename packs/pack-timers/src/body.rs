//! The compiled body: one entry for each verb, and the job. The writes say how a timer is set and arm its next
//! occurrence; a firing wakes the armer, says what became of the occurrence, and arms the one after it.

use crate::forms::{
    ArmArgs, ChangeArgs, LastFiring, State, TimerList, TimerRef, TimerSeen, TimerSet,
};
use crate::rows::{Fired, Occurrence, Plan, occurrence_key, plan_key, timer_key, under};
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
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InnerCall, Pin, armed_about, read_input,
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
        let mut declared = self.declaration.verbs.iter();
        let decl = declared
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
        let mut declared = self.declaration.kinds.iter();
        let kind = declared.find(|kind| kind.name == kinds::TIMER);
        let act = Act {
            cx,
            view,
            core,
            kind: kind.expect("a kind of this pack"),
        };
        match name {
            n if *n == verbs::ARM => act.arm(self.args(n, cx, input)?),
            n if *n == verbs::CHANGE => act.change(self.args(n, cx, input)?),
            n if *n == verbs::PAUSE => act.turn(self.args(n, cx, input)?, State::Paused),
            n if *n == verbs::RESUME => act.turn(self.args(n, cx, input)?, State::Armed),
            n if *n == verbs::DISARM => act.turn(self.args(n, cx, input)?, State::Disarmed),
            n if *n == verbs::READ => act.read(self.args(n, cx, input)?),
            n if *n == verbs::LIST => {
                self.args::<()>(n, cx, input)?;
                Ok(act.list())
            }
            n if *n == verbs::FIRE => act.fire(input),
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

impl Act<'_> {
    fn arm(&self, args: ArmArgs) -> Result<Answer, Refusal> {
        let nobody = || {
            Refusal::new(
                words::NOBODY_TO_WAKE,
                "a timer wakes the person or the agent who armed it, and this act is neither's",
            )
        };
        let armer = self.cx.actor.person_id().ok_or_else(nobody)?;
        self.may_be_set_to(&args.when)?;
        self.one_more()?;
        let origin = self.cx.act;
        let (timer, batch) = self.put_words(origin, args.words)?;
        let plan = Plan {
            origin,
            armer,
            when: when::counted_from(args.when, self.cx.at),
            state: State::Armed,
            act: origin,
        };
        Ok(self.set(timer, plan, batch))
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
            } = self.seen(timer);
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
        Ok(self.set(
            timer.id,
            Plan {
                state,
                ..timer.plan
            },
            Batch::new(),
        ))
    }

    fn read(&self, args: TimerRef) -> Result<Answer, Refusal> {
        let timer = self.own(args.timer)?;
        Ok(answer(&self.seen(timer), Batch::new()))
    }

    fn list(&self) -> Answer {
        let here = self.standing(|place| place.is_inside(&self.cx.place));
        let shown = here.into_iter().filter_map(|timer| self.timer(timer));
        let mut timers: Vec<TimerSeen> = shown.map(|timer| self.seen(timer)).collect();
        timers.sort_by_key(|timer| (timer.next_due.is_none(), timer.next_due, timer.timer));
        answer(&TimerList { timers }, Batch::new())
    }

    /// The job: the occurrence at the key the core hands in is due.
    fn fire(&self, input: &[u8]) -> Result<Answer, Refusal> {
        if !self.cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(
                words::NOT_BY_HAND,
                "a timer is fired by the core alone, when it is due",
            ));
        }
        let about = armed_about(input)?;
        let row = self.view.get(&about);
        let occurrence = row.and_then(|row| row.read_in_form::<Occurrence>().ok());
        // Taken off since, or rung already on another machine.
        let Some(occurrence) = occurrence.filter(|occurrence| occurrence.fired.is_none()) else {
            return Ok(Answer::default());
        };
        // Set otherwise since on another machine, or shown to nobody now (archived): this occurrence is no one's.
        let timer = subject_of_key(&about.key).and_then(|timer| self.timer(timer));
        let Some(timer) = timer.filter(|timer| timer.plan.act == occurrence.plan) else {
            return Ok(Answer {
                batch: Batch::new().delete(about),
                ..Answer::default()
            });
        };
        let wake = wake_frame(&timer, &about);
        // The Owner was asked, and said no: this occurrence is over, and the timer goes on. Every other refusal ends
        // the firing, and the core tries the same occurrence again after its back-off.
        let refused = matches!(
            self.core.inner_outcome(&DISPATCH_WAKE, &wake),
            Some(InnerCall::Refused(_))
        );
        let woken = !refused
            && match self.core.call_verb(&DISPATCH_WAKE, &wake) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => true,
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(inner) => {
                    return Err(Refusal::new(
                        words::WAKE_REFUSED,
                        format!("{DISPATCH_WAKE} refused: {}", inner.word),
                    ));
                }
            };
        let fired = Some(Fired {
            at: self.cx.at,
            woken,
        });
        // Of what has fired, the last one alone is kept.
        let others = self.occurrences(timer.id).into_iter();
        let batch = others
            .filter(|other| other.due != occurrence.due)
            .fold(Batch::new(), |batch, other| {
                batch.delete(occurrence_key(timer.id, other.due))
            })
            .put(self.row(
                about,
                &Occurrence {
                    fired,
                    ..occurrence
                },
            ));
        let answer = answer(&(), batch);
        Ok(match when::next_after(&timer.plan.when, self.cx.at) {
            Some(due) => self.arming(answer, timer.id, timer.plan.act, due),
            None => answer,
        })
    }

    /// Writes how a timer is set. Whatever was still to come of it is taken off, and its arming with it; one that is
    /// armed is given its next occurrence.
    fn set(&self, timer: Id, plan: Plan, batch: Batch) -> Answer {
        let act = self.cx.act;
        let plan = Plan { act, ..plan };
        let (fired, to_come): (Vec<_>, Vec<_>) = self
            .occurrences(timer)
            .into_iter()
            .partition(|occurrence| occurrence.fired.is_some());
        let batch = to_come.iter().fold(batch, |batch, occurrence| {
            batch.delete(occurrence_key(timer, occurrence.due))
        });
        let rung = fired.last().map(|occurrence| occurrence.due);
        let next_due = match plan.state {
            State::Armed => when::due(&plan.when, self.cx.at, rung),
            State::Paused | State::Disarmed => None,
        };
        let set = TimerSet {
            timer,
            state: plan.state,
            next_due,
        };
        let answer = answer(&set, batch.put(self.row(plan_key(timer), &plan)));
        match next_due {
            Some(due) => self.arming(answer, timer, act, due),
            None => answer,
        }
    }

    /// `answer`, with the occurrence of `timer` due at `due`: its row, and the one firing asked of the core for it.
    fn arming(&self, answer: Answer, timer: Id, plan: Id, due: Moment) -> Answer {
        let key = occurrence_key(timer, due);
        let occurrence = Occurrence {
            due,
            plan,
            fired: None,
        };
        let batch = answer.batch.put(self.row(key.clone(), &occurrence));
        Answer { batch, ..answer }.arming(verbs::FIRE, key, due)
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
    fn occurrences(&self, timer: Id) -> Vec<Occurrence> {
        let rows = self.view.scan(&kinds::OCCURRENCE, &under(timer, b""));
        rows.into_iter()
            .filter_map(|(_, row)| row.read_in_form().ok())
            .collect()
    }

    fn seen(&self, timer: Timer) -> TimerSeen {
        let occurrences = self.occurrences(timer.id);
        let to_come = |o: &&Occurrence| o.fired.is_none() && o.plan == timer.plan.act;
        let last = |o: &Occurrence| {
            o.fired.map(|fired| LastFiring {
                due: o.due,
                at: fired.at,
                woken: fired.woken,
            })
        };
        TimerSeen {
            timer: timer.id,
            armer: timer.plan.armer,
            place: timer.place,
            words: timer.words,
            next_due: occurrences.iter().find(to_come).map(|o| o.due),
            last: occurrences.iter().rev().find_map(last),
            when: timer.plan.when,
            state: timer.plan.state,
        }
    }

    /// Every timer that is not disarmed and stands where `here` says.
    fn standing(&self, here: impl Fn(&Place) -> bool) -> Vec<Id> {
        let plans = self.view.scan(&kinds::PLAN, b"").into_iter();
        plans
            .filter(|(_, row)| here(&row.place))
            .filter(|(_, row)| {
                let plan = row.read_in_form::<Plan>();
                plan.is_ok_and(|plan| plan.state != State::Disarmed)
            })
            .filter_map(|(key, _)| subject_of_key(&key))
            .collect()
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
        let stand = self.standing(|place| *place == self.cx.place).len();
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

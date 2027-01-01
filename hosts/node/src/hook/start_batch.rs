//! A start requests proofs for both batches in one challenge. The second batch
//! can omit reads or move the opening to a later request. Each call must keep
//! its assigned proof even when the requests go out in a different order.

use super::*;
use core_pack_api::rows::scope::Moment;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Slot {
    Plan,
    Post,
    Given,
    Questions,
    Direction,
    Charter,
    Sign,
    Carried(usize),
    Outside,
}

type Answer = Result<Value, String>;

type Proofs = BTreeMap<Slot, Told>;
struct Challenge {
    recall: Vec<Told>,
    names: Vec<Told>,
    arrived: Option<Value>,
    later: Proofs,
}

impl Hook {
    fn start_proofs(
        &self,
        recall: usize,
        room: Option<&str>,
        named: bool,
    ) -> Result<Challenge, String> {
        use Slot::*;

        let mut later = vec![Plan, Post];
        if self.table.is_some() {
            later.extend([Given, Questions, Direction]);
        }
        if self.place.is_some() {
            later.push(Charter);
        }
        // The sign is unknown until recall. Reserve the memory list, handover,
        // previous turns and outside asks even for an already-opened session.
        if named {
            later.push(Sign);
            later.extend((0..2 + FIRST_TURNS).map(Carried));
            later.push(Outside);
        }
        let arrival = room.and_then(|room| self.arrived_kept(room).map(|kept| (room, kept)));
        let arrived_n = match arrival {
            Some((_, Some(_))) if self.key.is_some() => ARRIVED_PROOFS,
            _ => 0,
        };
        let names_n = if named { 0 } else { view::name_reads() };
        let arrival_start = recall + later.len();
        let mut proofs = self.told(arrival_start + arrived_n + names_n)?;
        let names = proofs.split_off(arrival_start + arrived_n);
        let arrived =
            arrival.map(|(room, kept)| self.arrived_params(room, kept, &proofs[arrival_start..]));
        let later = later.into_iter().zip(proofs.drain(recall..)).collect();
        Ok(Challenge {
            recall: proofs,
            later,
            arrived,
            names,
        })
    }
}

#[derive(Default)]
pub(super) struct Replies {
    pub named: BTreeMap<Slot, Answer>,
    pub carried: Vec<Answer>,
    pub outside: Option<Answer>,
}

pub(super) struct FollowUp<'a> {
    pub sign: Option<&'a str>,
    pub plan: Option<&'a str>,
    pub post: Option<&'a str>,
    pub given: Option<&'a str>,
    pub questions: Option<&'a str>,
    pub direction: Option<&'a str>,
    pub charter: Option<&'a str>,
    pub carried: &'a [(&'static str, String)],
    pub outside: Option<&'a str>,
}

impl FollowUp<'_> {
    pub(super) fn ask(self, hook: &Hook, proofs: &Proofs) -> Replies {
        use Slot::*;
        let mut replies = Replies::default();
        let carried = self
            .carried
            .iter()
            .enumerate()
            .map(|(i, (verb, args))| (Carried(i), *verb, Some(args.as_str())));
        // Read the session sign before the post can change the newest turn.
        let calls: Vec<_> = [
            (Sign, "talk.read.room", self.sign),
            (Plan, "memory.read_document_at", self.plan),
            (Post, POST, self.post),
            (Given, GIVEN_VERB, self.given),
            (Questions, QUESTIONS_VERB, self.questions),
            (Direction, "memory.read_document_at", self.direction),
            (Charter, "memory.read_document_at", self.charter),
        ]
        .into_iter()
        .chain(carried)
        .chain([(Outside, "talk.read.room", self.outside)])
        .filter_map(|(slot, verb, args)| Some((slot, verb, args?, proofs.get(&slot)?)))
        .collect();
        if calls.is_empty() {
            return replies;
        }
        let params: Vec<_> = calls
            .iter()
            .map(|&(slot, verb, args, told)| {
                let at = match slot {
                    Given | Questions | Direction => hook.table.as_deref(),
                    _ => hook.place.as_deref(),
                };
                hook.params_at(at, verb, args, Some(told))
            })
            .collect();
        let mut answers = door::ask_calls(&hook.door, &params).map(Vec::into_iter);
        for (slot, verb, args, told) in calls {
            let answer = match &mut answers {
                Ok(answers) => {
                    let Some(answer) = answers.next() else { break };
                    hook.answered_raw(verb, args, told, answer)
                }
                Err(e) => Err(format!("{verb}: {e}")),
            };
            match slot {
                Carried(_) => replies
                    .carried
                    .push(answer.and_then(|mut a| take_result(verb, &mut a))),
                Outside => {
                    replies.outside = Some(answer.and_then(|mut a| take_result(verb, &mut a)))
                }
                _ => {
                    replies.named.insert(slot, answer);
                }
            }
        }
        replies
    }
}

pub(super) fn list_of(kind: &str) -> String {
    format!(
        "{{\"kind\":{},\"tag\":null,\"about\":null,\"count\":{PLANS}}}",
        json!(kind)
    )
}

struct Call<'a> {
    label: &'a str,
    verb: &'static str,
    args: String,
    place: Option<&'a str>,
}

pub(super) struct Recall<'a> {
    calls: Vec<Call<'a>>,
    pub asked_at: Moment,
}

impl Hook {
    pub(super) fn recall_reads<'a>(
        &'a self,
        search: Option<&str>,
        elsewhere: &'a [resumed::OpenElsewhere],
        unknown: &'a [OpenUnknown],
    ) -> Recall<'a> {
        let place = self.place.as_deref();
        let here = |(label, verb, args): (&'static str, &'static str, String)| Call {
            label,
            verb,
            args,
            place,
        };
        let mut calls = Vec::new();
        if let Some(args) = search {
            calls.push(here(("notes.find", "notes.find", args.to_owned())));
        }
        if place.is_some() {
            for kind in std::iter::once(PLAN_KIND).chain(NEWEST_KINDS) {
                calls.push(here((kind, "notes.list", list_of(kind))));
            }
        }
        if let Some(room) = self.room.as_deref() {
            let args = if search.is_some() {
                newest_cut_args(room, ROOM_TURNS, SCORE_BYTES)
            } else {
                newest_headers_args(room, ROOM_TURNS)
            };
            calls.push(here(("talk.read.room", "talk.read.room", args)));
            if let Some(thread) = self.placing.thread() {
                calls.push(here((
                    "thread.anchor",
                    READ_TURN,
                    turn_args(room, &json!(thread)),
                )));
                calls.push(here((
                    "thread.replies",
                    READ_THREAD,
                    thread_args(room, thread, &Value::Null, Some(READ_ROOM_ROWS)),
                )));
            }
        }
        calls.extend(elsewhere.iter().map(|open| Call {
            label: &open.label,
            verb: READ_TURN,
            args: open.args(),
            place: open.place.as_deref().or(place),
        }));
        calls.extend(unknown.iter().map(|open| Call {
            label: &open.label,
            verb: READ_TURN,
            args: open.args(),
            place: open.place.as_deref().or(place),
        }));
        calls.extend(start_blocks::question("asks").map(here));
        if let Some(table) = self.table.as_deref() {
            calls.push(Call {
                label: DIRECTION_TAG,
                verb: "notes.list",
                place: Some(table),
                args: format!(
                    "{{\"kind\":null,\"tag\":{},\"about\":null,\"count\":4}}",
                    json!(DIRECTION_TAG)
                ),
            });
        }
        let asked_at = start_blocks::now();
        if place.is_some() {
            for question in ["conduct", "charter"] {
                calls.extend(start_blocks::question(question).map(here));
            }
            calls.extend(standing::policy_calls().map(here));
            calls.extend(stream::calls().map(here));
            if !gpu_report::skipped(self.folder.as_deref()) {
                calls.push(here((
                    gpu_report::GPU_REPORT_PAGE,
                    gpu_report::GPU_REPORT_PAGE,
                    r#"{"after":null,"limit":64}"#.into(),
                )));
            }
            calls.push(here(start_blocks::peek(asked_at)));
        }
        Recall { calls, asked_at }
    }
}

pub(super) struct Recalled<'a> {
    pub answered: stream::Answers<'a>,
    pub arrived_asked: Option<Value>,
    pub elapsed: Duration,
    pub proofs: Proofs,
}

impl<'a> Recall<'a> {
    pub(super) fn ask(
        &self,
        hook: &Hook,
        room: Option<&str>,
        named: bool,
    ) -> Result<Recalled<'a>, String> {
        let proofs = hook.start_proofs(self.calls.len(), room, named)?;
        let calls = self.calls.iter().zip(&proofs.recall);
        let params: Vec<_> = calls
            .clone()
            .map(|(call, proof)| hook.params_at(call.place, call.verb, &call.args, Some(proof)))
            .chain(hook.name_params(&proofs.names))
            .collect();
        let reading = Instant::now();
        let (mut answers, arrived_asked, moments) =
            door::ask_calls_with_moments(&hook.door, &params, proofs.arrived.as_ref())
                .map_err(|why| why.to_string())?;
        hook.observe_host_moments(moments);
        hook.take_names(&proofs.names, answers.split_off(self.calls.len()));
        let answered = calls
            .zip(answers)
            .map(|((call, proof), answer)| {
                if call.label == gpu_report::GPU_REPORT_PAGE {
                    gpu_report::note(hook.folder.as_deref(), &answer);
                }
                (
                    call.label,
                    hook.answered(call.verb, &call.args, proof, answer),
                )
            })
            .collect();
        Ok(Recalled {
            answered,
            arrived_asked,
            elapsed: reading.elapsed(),
            proofs: proofs.later,
        })
    }

    /// A policy lookup alone cannot rescue a start whose content reads all failed.
    pub(super) fn failure<'b>(&self, answered: &'b stream::Answers<'_>) -> Option<&'b str> {
        if answered.get("notes.find").is_some_and(Result::is_ok) {
            return None;
        }
        let mut reads = self
            .calls
            .iter()
            .filter(|c| {
                !matches!(
                    c.verb,
                    "setting.read" | "pack.list_catalogue" | "board.frame.peek"
                )
            })
            .map(|c| &answered[c.label]);
        let first = reads.next()?.as_ref().err()?;
        reads.all(Result::is_err).then_some(first.as_str())
    }
}

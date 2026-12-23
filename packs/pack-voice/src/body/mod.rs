//! The compiled body: three verbs. Between two acts it keeps one small row for each live call (ids, a number, a
//! digest and the moment it started: no word, no sound); everything it starts is a nested call of another pack's verb, judged by the Gate as
//! an act of its own.

mod say;
mod session;

use crate::called::{PlanRan, ServedAs, names};
use crate::forms::{CallLive, CallRow, SessionsLive, call_is_live, calls_of, read_exactly};
use crate::settings::InForce;
use crate::{PACK, declaration, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body of the pack `voice`.
pub struct VoiceBody {
    decl: Declaration,
    pin: Pin,
}

impl VoiceBody {
    pub fn new() -> VoiceBody {
        let decl = declaration();
        VoiceBody { pin: decl.pin(), decl }
    }
}

impl Default for VoiceBody {
    fn default() -> Self {
        VoiceBody::new()
    }
}

impl CompiledBody for VoiceBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.decl.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no entry {name}")))?;
        // The frame is read as the verb's declaration says: the audience of a part of a call is the frame's.
        let frame = core_pack_api::read_input(verb, &cx.place, input)?;
        let at = At { cx, view, core };
        if name == &verbs::SAY {
            at.say(args(name, &frame.args)?)
        } else if name == &verbs::SESSION {
            at.session(args(name, &frame.args)?, &frame.audience)
        } else {
            // `voice.sessions`: the CALLER'S OWN calls AT THIS PLACE whose row is live. A live call is its person's:
            // the rows are read by the key of the proved actor alone, so nobody lists another person's call,
            // whoever they are and wherever they were let in; and an act reads at the place it was judged at. (The
            // kind declares no reader rule, so no read of another pack is given its rows; the rule that names the
            // subject of a key is refused at the install today, VOICE-N4.) A call's row is put again by every part
            // and deleted by the part that ends the call; one that no part
            // has touched for the ceiling is of a caller that is gone, and is not listed ([`call_is_live`]). An
            // act that stays open for the length of a call, which ends with its process, is the core's G75.
            if !frame.args.is_empty() {
                return Err(unreadable(name));
            }
            let calls = view
                .scan(&kinds::CALL, &calls_of(cx.actor.id))
                .into_iter()
                .filter(|(_, row)| row.kind == kinds::CALL && row.place == cx.place && call_is_live(row.stamp.when, cx.at))
                .filter_map(|(_, row)| row.read_in_form::<CallRow>().ok().map(|call| CallLive { place: row.place, started: call.started }))
                .collect();
            Ok(done(&SessionsLive { calls }))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no hook {hook}")))
    }

    /// Whether `input` reads as the form this pack declares for `verb`: the Gate asks before it holds an act.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        let Ok(frame) = postcard::from_bytes::<ActInput>(input) else { return false };
        if verb == &verbs::SAY {
            read_exactly::<crate::forms::SayAsked>(&frame.args).is_some()
        } else if verb == &verbs::SESSION {
            read_exactly::<crate::forms::SessionPart>(&frame.args).is_some()
        } else {
            verb == &verbs::SESSIONS && frame.args.is_empty()
        }
    }
}

fn unreadable(verb: &Name) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form"))
}

fn args<T: DeserializeOwned>(verb: &Name, bytes: &[u8]) -> Result<T, Refusal> {
    read_exactly(bytes).ok_or_else(|| unreadable(verb))
}

/// An answer with these output bytes and no row.
fn done<T: Serialize>(output: &T) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("plain data"), ..Answer::default() }
}

/// One act: its context and its calls of the core.
struct At<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

/// How a nested call ended, when it was not refused by this body's own rule.
enum Inner<O> {
    Done(O),
    /// The inner act waits for a person's yes. No act of this body waits with it (see [`held`]).
    Held(HeldAct),
    /// The inner act was refused, with its own word.
    Refused(Refusal),
}

/// This body's refusal for a nested call that is HELD. An act that waits on an inner act is kept by the Gate with
/// its whole input until the yes, and the input of a part of a call is the person's sound and the call's state,
/// the input of `voice.say` its text: so no act of this body ever waits. It ends refused, nothing of it is kept,
/// and the caller sends it again once the ask is answered. The Gate ends the held inner act, and its ask, with an
/// outer act that ends refused. An act that told a stop first is ANSWERED (`NotDone` beside the stop), and an act
/// that ends done would keep its held inner act, with its input: so a part that told a stop starts no hearing,
/// recall, reply, verdict or speech call after it, and leaves that work to the part sent next
/// (`Run::holds_nothing_after_a_stop`; VOICE-N3 in `CORE-CHANGE-REQUESTS.md` would let the Gate drop it).
fn held(verb: &Name, held: &HeldAct) -> Refusal {
    Refusal::new(words::INNER_ACT_HELD, format!("{verb} waits for a yes (the held act {:?}); this act does not wait with it, since its sound, its words and its state would be kept with the wait: send it again once the ask is answered", held.0))
}

impl At<'_> {
    fn settings(&self) -> InForce<'_> {
        InForce(&self.cx.settings)
    }

    /// Calls a verb of another pack at this act's place, for the caller alone.
    ///
    /// A kind of call of the hub can be HELD FIRST (a member's call under an asking policy): it names the fill turn
    /// of this act's place in `binds`, the row the hub's walk binds its fill to, so that the one yes covers the
    /// walk below it (the hub's names page, part 0a: the exact line). No other row's content goes into a request
    /// this body makes: its requests are made from the act's input and the state, and the call's own row holds
    /// ids and a number.
    fn call<A: Serialize, O: DeserializeOwned>(&self, verb: &Name, asked: &A) -> Result<Inner<O>, Refusal> {
        let binds = if names::HUB_CALLS.contains(verb) { vec![RowKey::new(names::MODEL_FILL, postcard::to_allocvec(&self.cx.place).expect("plain data"))] } else { Vec::new() };
        self.call_framed(verb, ActInput { args: postcard::to_allocvec(asked).expect("plain data"), binds, ..ActInput::default() })
    }

    /// Calls a verb of another pack with the frame given: one that reads its place or its audience from it.
    fn call_framed<O: DeserializeOwned>(&self, verb: &Name, input: ActInput) -> Result<Inner<O>, Refusal> {
        match self.core.call_verb(verb, &input.encode()) {
            InnerCall::Done(bytes) => read_answer(verb, &bytes)
                .map(Inner::Done)
                .ok_or_else(|| Refusal::new(words::CALL_REFUSED, format!("the answer of {verb} does not read as its output form"))),
            InnerCall::Held(held) => Ok(Inner::Held(held)),
            // The act ran again and finds the inner act done before; its answer is kept nowhere or withheld. The
            // act cannot go on, and nothing is asked a second time by itself: a part or a text sent again is a
            // NEW act, whose nested calls are made again, and the refusal says so.
            InnerCall::DoneNotAtHand(why) => Err(Refusal::new(
                words::ANSWER_NOT_AT_HAND,
                format!("{verb} was done by an earlier run of this act and its answer is not at hand ({why:?}): the act ends here. A part or a text sent again is a new act, and its nested calls are made a second time (a model is asked, and paid, again); a turn is still written once"),
            )),
            InnerCall::Refused(refusal) => Ok(Inner::Refused(refusal)),
        }
    }

    /// The same call, where a refusal or a hold of the inner act ends this act.
    fn call_or_refuse<A: Serialize, O: DeserializeOwned>(&self, verb: &Name, asked: &A) -> Result<O, Refusal> {
        match self.call(verb, asked)? {
            Inner::Done(answer) => Ok(answer),
            Inner::Held(waits) => Err(held(verb, &waits)),
            Inner::Refused(refusal) => Err(refused(verb, &refusal)),
        }
    }
}

/// The answer of `verb`, read whole. A kind of call of the hub says after its form where it ran (the host of the offer
/// that served, or none), and recall which texts of its reply are passages, where any is, and then the plan that made it,
/// where one was handed in: that is read past, an answer without it reads as before, and any other end is refused.
fn read_answer<O: DeserializeOwned>(verb: &Name, bytes: &[u8]) -> Option<O> {
    let with_host =
        || read_exactly::<(O, Option<String>)>(bytes).filter(|_| names::HUB_CALLS.contains(verb));
    let with_passages =
        || read_exactly::<(O, Option<ServedAs>)>(bytes).filter(|_| *verb == names::RECALL_ASK);
    let with_a_plan = || {
        read_exactly::<(O, Option<ServedAs>, Option<PlanRan>)>(bytes)
            .filter(|(_, _, plan)| *verb == names::RECALL_ASK && plan.is_some())
    };
    read_exactly(bytes)
        .or_else(|| with_host().map(|(answered, _)| answered))
        .or_else(|| with_passages().map(|(answered, _)| answered))
        .or_else(|| with_a_plan().map(|(answered, _, _)| answered))
}

/// This body's refusal for a nested call that was refused: it names the verb and the inner word.
fn refused(verb: &Name, inner: &Refusal) -> Refusal {
    Refusal::new(words::CALL_REFUSED, format!("{verb} was refused ({}): {}", inner.word, inner.why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_of_the_hub_reads_with_where_it_ran_and_without_it_and_with_no_other_end() {
        let words = "what was heard".to_string();
        let old = postcard::to_allocvec(&words).unwrap();
        let ran = |host: Option<&str>| postcard::to_allocvec(&(&words, host)).unwrap();
        let hub = &names::MODEL_TRANSCRIBE_UNKEPT;
        for answer in [&old, &ran(None), &ran(Some("a.example.com"))] {
            assert_eq!(read_answer(hub, answer), Some(words.clone()));
        }
        let and_a_byte = [ran(None), vec![0]].concat();
        assert_eq!(read_answer::<String>(hub, &and_a_byte), None);
        assert_eq!(
            read_answer::<String>(&names::VOICE_FOR, &ran(None)),
            None,
            "another pack's answer ends at its form"
        );
    }

    #[test]
    fn a_reply_of_recall_reads_with_what_it_says_of_its_passages_and_with_no_other_end() {
        use crate::called::ServedText;
        let words = "what was said".to_string();
        let whole = "memory.record/0102".to_string();
        let texts = vec![ServedText::Whole, ServedText::Passage { whole }];
        let served_as = ServedAs { texts, spread_stretches: None };
        let reply = postcard::to_allocvec(&(&words, Some(served_as))).unwrap();
        assert_eq!(read_answer(&names::RECALL_ASK, &reply), Some(words));
        let and_a_byte = [reply.clone(), vec![0]].concat();
        for (verb, bytes) in [(&names::RECALL_ASK, &and_a_byte), (&names::VOICE_FOR, &reply)] {
            assert_eq!(read_answer::<String>(verb, bytes), None);
        }
    }

    /// A plan is the last thing a reply says, whether it says something of its passages before it or not.
    #[test]
    fn a_reply_of_recall_reads_with_the_plan_that_made_it() {
        use crate::called::{LegMade, NotRun, ServedText};
        let words = "what was said".to_string();
        let leg = "recall.arm.words".to_string();
        let step = "process".to_string();
        let plan = PlanRan {
            name: "mine".to_string(),
            version: None,
            legs: vec![LegMade { round: 1, leg, hits: 2 }],
            not_run: vec![NotRun { round: 2, step, word: names::RECALL_ASK }],
        };
        let texts = vec![ServedText::Whole];
        let spread = ServedAs { texts, spread_stretches: Some(3) };
        for served_as in [None, Some(spread)] {
            let reply = postcard::to_allocvec(&(&words, &served_as, Some(&plan))).unwrap();
            assert_eq!(read_answer(&names::RECALL_ASK, &reply), Some(words.clone()));
            let and_a_byte = [reply.clone(), vec![0]].concat();
            let broken_off = reply[..reply.len() - 1].to_vec();
            for (verb, bytes) in [
                (&names::RECALL_ASK, &and_a_byte),
                (&names::RECALL_ASK, &broken_off),
                (&names::VOICE_FOR, &reply),
            ] {
                assert_eq!(read_answer::<String>(verb, bytes), None);
            }
        }
    }
}

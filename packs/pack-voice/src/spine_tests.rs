//! The body on a bench: every nested call is answered by a script that keeps what it was asked, so each rule of
//! the spine is read from the calls it made and the parts it gave out. The pack through the real Gate is under
//! `tests/voice/`.

use crate::called::{AskArgs, Bind, CallAnswered, CallAsked, CallKind, Finish, JudgeArgs, Locality, Mark, OfferAble, OffersAsked, OffersShown, PaidBy, Part, Reply, Role, ServedBy, TurnEnd, TurnPost, TurnPosted, Verdict, VoiceFor, VoiceGiven, names};
use crate::forms::{CallStart, PartIn, PartOut, Said, SayAsked, SessionPart, SessionParts, VoiceWanted};
use crate::{body, declaration, keys, receipt_words, verbs, words};
use base64::Engine;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey, Stamp, View, Want};
use core_pack_api::{ActContext, ActInput, Answer, Audience, CompiledBody, CoreCalls, HeldAct, InnerCall, SettingsInForce};
use proptest::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

const RATE: u32 = 16_000;
/// The script's sound: ten milliseconds for each byte of the text spoken.
const SAMPLES_A_BYTE: usize = 160;
const FIRST: &str = "The first sentence is here.";
const SECOND: &str = " The second one follows it.";

fn id(text: &str) -> Id {
    Id::of(Purpose::new("voice.bench"), &[text.as_bytes()])
}

/// One nested call the body made.
#[derive(Clone, Debug, PartialEq)]
enum Made {
    Hear { wav_bytes: usize },
    Reply { messages: Vec<(Role, String)> },
    Speak { text: String, voice: Option<String> },
    Judge { text: String },
    Turn { text: String, thread: Option<Id>, end: TurnEnd },
    VoiceFor { voice: String },
    /// The hub was asked which offers would speak.
    Offers,
    Recall { question: String, rows: Option<u32>, deadline_ms: Option<u64>, effort: Option<String>, heard_by: Vec<Audience>, at_the_calls_place: bool },
}

/// What the packs this body calls answer in one test.
struct Script {
    /// What each hearing call hears, in order, and round again.
    heard: Vec<&'static str>,
    reply: &'static str,
    finish: Finish,
    /// The pack `talk` is installed.
    talk: bool,
    /// The pack `egress-policy` is installed, and stops a clause that holds this word.
    stops: Option<&'static str>,
    /// The pack `egress-policy` refuses to judge a sentence that holds this word.
    judge_refuses: Option<&'static str>,
    /// The pack `agent-voices` is installed and hands out this id; an empty id: it has no voice it may hand out.
    voice: Option<&'static str>,
    /// The pack `recall-ranking` is installed and answers this mark and text.
    recall: Option<(Mark, &'static str)>,
    /// The speech call is held for an ask.
    speech_held: bool,
    /// This verb was done by an earlier run of the act, and its answer is kept nowhere.
    not_at_hand: Option<Name>,
    /// The hub refuses this kind of call (a role with no offer that can serve).
    refuses: Option<Name>,
    /// The offers that can speak, in the order the hub's walk tries them: (offer, provider).
    speaks: Vec<(&'static str, &'static str)>,
    /// The offer that serves a speech call.
    served: &'static str,
    /// How many hearing calls were answered.
    hears: std::cell::Cell<usize>,
    made: RefCell<Vec<Made>>,
    /// The once-key of each turn posted, in the order of the posts.
    once: RefCell<Vec<Option<Id>>>,
    /// The rows each nested call named in its frame (`ActInput::binds`), by verb.
    named: RefCell<Vec<(Name, Vec<RowKey>)>>,
}

impl Default for Script {
    fn default() -> Script {
        Script { heard: vec!["what is the plan"], reply: "The first sentence is here. The second one follows it.", finish: Finish::Stop, talk: true, stops: None, judge_refuses: None, voice: None, recall: None, speech_held: false, not_at_hand: None, refuses: None, speaks: vec![("offer", "provider")], served: "offer", hears: std::cell::Cell::new(0), made: RefCell::new(Vec::new()), once: RefCell::new(Vec::new()), named: RefCell::new(Vec::new()) }
    }
}

fn answered(parts: Vec<Part>, finish: Finish) -> InnerCall {
    answered_by("offer", parts, finish)
}

fn answered_by(offer: &str, parts: Vec<Part>, finish: Finish) -> InnerCall {
    let served = ServedBy { offer: offer.into(), model: "family/model".into(), locality: Locality::ThirdParty, passed_over: Vec::new(), cost: None, attempt: id("attempt"), model_answered: None };
    done(&CallAnswered { parts, finish, usage: None, served, partial: None })
}

fn done<T: serde::Serialize>(value: &T) -> InnerCall {
    InnerCall::Done(postcard::to_allocvec(value).unwrap())
}

fn absent(verb: &Name) -> InnerCall {
    InnerCall::Refused(Refusal::new(Name::new("pack.not_installed"), format!("the pack of {verb} is not installed")))
}

fn clip(text: &str) -> String {
    let wav = crate::pcm::pcm16_wav(RATE, 1, &vec![1_u8; text.len() * SAMPLES_A_BYTE * 2]).unwrap();
    base64::engine::general_purpose::STANDARD.encode(wav)
}

impl CoreCalls for Script {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let frame = postcard::from_bytes::<ActInput>(input).expect("the body frames its calls");
        self.named.borrow_mut().push((verb.clone(), frame.binds.clone()));
        let args = frame.args;
        let text_of = |asked: &CallAsked| asked.messages.iter().flat_map(|m| m.parts.iter().map(move |p| (m.role, p))).filter_map(|(role, p)| if let Part::Text { text, .. } = p { Some((role, text.clone())) } else { None }).collect::<Vec<_>>();
        let mut made = self.made.borrow_mut();
        if self.not_at_hand.as_ref() == Some(verb) {
            return InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept);
        }
        if self.refuses.as_ref() == Some(verb) {
            return InnerCall::Refused(Refusal::new(Name::new("model.no_offer"), "no offer can serve this call"));
        }
        if verb == &names::MODEL_TRANSCRIBE {
            let asked: CallAsked = postcard::from_bytes(&args).unwrap();
            let Part::Audio { data, .. } = &asked.messages[0].parts[0] else { panic!("a hearing call carries sound") };
            let nth = self.hears.replace(self.hears.get() + 1);
            made.push(Made::Hear { wav_bytes: base64::engine::general_purpose::STANDARD.decode(data).unwrap().len() });
            answered(vec![Part::Text { text: self.heard[nth % self.heard.len()].to_string(), signature: None }], Finish::Stop)
        } else if verb == &names::MODEL_GENERATE_UNKEPT {
            made.push(Made::Reply { messages: text_of(&postcard::from_bytes(&args).unwrap()) });
            answered(vec![Part::Text { text: self.reply.to_string(), signature: None }], self.finish.clone())
        } else if verb == &names::MODEL_SPEAK {
            let asked: CallAsked = postcard::from_bytes(&args).unwrap();
            let text = text_of(&asked).remove(0).1;
            made.push(Made::Speak { text: text.clone(), voice: asked.voice });
            if self.speech_held {
                return InnerCall::Held(HeldAct(id("held-speech")));
            }
            answered_by(self.served, vec![Part::Audio { media_type: "audio/wav".into(), data: clip(&text) }], Finish::Stop)
        } else if verb == &names::MODEL_OFFERS {
            let asked: OffersAsked = postcard::from_bytes(&args).unwrap();
            assert_eq!((asked.bind, asked.kind), (Bind::Role("tts_deferred".into()), CallKind::Speak), "the offers of the role speech is bound by");
            made.push(Made::Offers);
            let able = self.speaks.iter().map(|(offer, provider)| OfferAble { offer: offer.to_string(), model: "family/model".into(), provider: provider.to_string(), locality: Locality::ThirdParty, paid: PaidBy::Free }).collect();
            done(&OffersShown { role: "tts_deferred".into(), able, unable: Vec::new() })
        } else if verb == &names::EGRESS_JUDGE {
            let Some(stops) = self.stops else { return absent(verb) };
            let asked: JudgeArgs = postcard::from_bytes(&args).unwrap();
            let deliver = !asked.text.contains(stops);
            made.push(Made::Judge { text: asked.text.clone() });
            if self.judge_refuses.is_some_and(|word| asked.text.contains(word)) {
                return InnerCall::Refused(Refusal::new(Name::new("egress.source_required"), "a rule routes to help and `about` is absent"));
            }
            done(&Verdict { word: Name::new(if deliver { "egress.passed" } else { "egress.stopped" }), rule: None, deliver, matched: Vec::new(), not_judged: Vec::new(), help: None })
        } else if verb == &names::TALK_TURN_POST {
            if !self.talk {
                return absent(verb);
            }
            let post: TurnPost = postcard::from_bytes(&args).unwrap();
            self.once.borrow_mut().push(post.once_for);
            made.push(Made::Turn { text: post.parts.concat(), thread: post.thread, end: post.end });
            done(&TurnPosted { turn: id("turn") })
        } else if verb == &names::RECALL_ASK {
            let Some((mark, text)) = self.recall else { return absent(verb) };
            let asked: AskArgs = postcard::from_bytes(&args).unwrap();
            assert_eq!((asked.form.as_deref(), asked.kinds.len()), (Some("txt"), 0));
            made.push(Made::Recall { question: asked.question, rows: asked.rows, deadline_ms: asked.deadline_ms, effort: asked.effort, heard_by: frame.audience, at_the_calls_place: frame.place == Some(Place::whole_world(id("home"))) });
            done(&Reply { mark, why: Vec::new(), effort: "light".into(), rows: Vec::new(), cut: Vec::new(), withheld_by_floor: 0, empty: None, reads: Vec::new(), run: None, text: Some(text.to_string()), handle: None })
        } else if verb == &names::VOICE_FOR {
            let Some(voice) = self.voice else { return absent(verb) };
            let asked: VoiceFor = postcard::from_bytes(&args).unwrap();
            made.push(Made::VoiceFor { voice: asked.voice });
            if voice.is_empty() {
                return InnerCall::Refused(Refusal::new(Name::new("agentvoice.no_voice"), "no voice it may use: evicted or stale"));
            }
            done(&VoiceGiven::Target { provider_voice_id: voice.to_string() })
        } else {
            panic!("the body called {verb}, which its Grant does not name")
        }
    }
    fn call_port(&self, call: &core_pack_api::PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        panic!("the body reaches no port, and called {}", call.port)
    }
    fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        panic!("the body stages no bytes")
    }
    fn read_blob(&self, _: &dyn View, _: &core_pack_api::rows::store::RowKey, _: &core_pack_api::rows::store::BlobHash, _: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        panic!("the body reads no bytes")
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
}

fn defaults() -> SettingsInForce {
    declaration().keys.into_iter().map(|k| (k.name, k.default)).collect()
}

/// The rows the body put, as its view gives them. The batch of an act that is done is applied as the Gate applies
/// it: whole, and only while what it expects still stands.
#[derive(Default)]
struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter().filter(|(key, _)| &key.table == table && key.key.starts_with(prefix)).map(|(key, row)| (key.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

impl Rows {
    fn apply(&mut self, batch: Batch, who: Id, when: Moment) {
        for expected in &batch.expects {
            let stands = self.0.get(&expected.key).map(Row::version);
            match expected.is {
                Expected::Absent => assert_eq!(stands, None, "the batch expects no row"),
                Expected::Present => assert!(stands.is_some(), "the batch expects a row"),
                Expected::Version(version) => assert_eq!(stands, Some(version), "the batch expects the row as the act read it"),
            }
        }
        let stamp = Stamp { who, when, basis: id("act"), machine: id("machine") };
        for want in batch.wants {
            match want {
                Want::Put(draft) => {
                    let (key, row) = draft.stamped(&stamp);
                    self.0.insert(key, row);
                }
                Want::Delete(key) => {
                    self.0.remove(&key);
                }
                Want::Owe { work, .. } => panic!("the body owes no work, and owed {work}"),
            }
        }
    }
}

/// One call on the bench: the script, the Settings in force, and the state the last part handed out.
struct Call {
    script: Script,
    settings: SettingsInForce,
    state: Option<Vec<u8>>,
    /// Who heard the last part (the property test carries it from part to part).
    roster: Vec<Audience>,
    rows: RefCell<Rows>,
    /// The bench plays the caller's player: after a part that ends in a clause of sound it asks for the next
    /// clause (`More`, heard by the same people) until the reply is rendered or stopped. Off: one part at a time.
    asks_for_more: bool,
    /// Who calls, and where: the Owner at home unless a test says otherwise.
    actor: Holder,
    place: Place,
    acts: Cell<u64>,
    /// The clock of the acts, in milliseconds: 1,000 unless a test moves it.
    now: u64,
}

impl Call {
    fn new(script: Script) -> Call {
        Call { script, settings: defaults(), state: None, roster: Vec::new(), rows: RefCell::default(), asks_for_more: true, actor: Holder::person(id("owner")), place: Place::whole_world(id("home")), acts: Cell::new(0), now: 1_000 }
    }

    fn body_call(&self, verb: &Name, args: Vec<u8>, audience: &[Audience]) -> Result<Answer, Refusal> {
        let (actor, place) = (self.actor, self.place);
        let act = id(&format!("act {}", self.acts.replace(self.acts.get() + 1)));
        let cx = ActContext { actor, for_whom: actor, place, settings: self.settings.clone(), at: Moment(self.now), act, scope: ScopeValue::nothing(actor.id, Moment(self.now)) };
        let input = ActInput { args, audience: audience.to_vec(), ..ActInput::default() }.encode();
        let mut answer = body().call(verb, &cx, &*self.rows.borrow(), &input, &self.script)?;
        assert_eq!(answer.waits_on, None, "no act of this body waits on an inner act");
        assert!(verb == &verbs::SESSION || answer.batch.is_empty(), "only a part of a call puts a row");
        self.rows.borrow_mut().apply(std::mem::take(&mut answer.batch), actor.id, Moment(self.now));
        Ok(answer)
    }

    /// One part of the call, heard by `audience`; the state goes on with a part that is done.
    fn part_heard_by(&mut self, at_ms: u64, part: PartIn, audience: &[Audience]) -> Result<(Vec<PartOut>, Option<Name>), Refusal> {
        let (mut out, mut word) = self.one_part(at_ms, part, audience)?;
        while let (true, Some(PartOut::Sound { epoch, .. })) = (self.asks_for_more, out.last()) {
            let (more, ends_in) = self.one_part(at_ms, PartIn::More { epoch: *epoch }, audience)?;
            out.extend(more);
            word = ends_in.or(word);
        }
        Ok((out, word))
    }

    fn one_part(&mut self, at_ms: u64, part: PartIn, audience: &[Audience]) -> Result<(Vec<PartOut>, Option<Name>), Refusal> {
        let asked = SessionPart { state: self.state.clone(), at_ms, part };
        let answer = self.body_call(&verbs::SESSION, postcard::to_allocvec(&asked).unwrap(), audience)?;
        let parts: SessionParts = postcard::from_bytes(&answer.output).unwrap();
        self.state = Some(parts.state);
        Ok((parts.parts, answer.ends_in))
    }

    fn part(&mut self, at_ms: u64, part: PartIn) -> (Vec<PartOut>, Option<Name>) {
        self.part_heard_by(at_ms, part, &[]).expect("the part is done")
    }

    fn started(script: Script) -> Call {
        let mut call = Call::new(script);
        assert_eq!(call.part(0, start()), (Vec::new(), None));
        call
    }

    /// A started call whose first utterance was heard and answered at 1,000 ms: the reply 1 plays.
    fn answering(script: Script) -> Call {
        let mut call = Call::started(script);
        let (parts, _) = call.part(1_000, utterance(500));
        assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 1 })), "{parts:?}");
        call.script.made.borrow_mut().clear();
        call
    }

    fn made(&self) -> Vec<Made> {
        self.script.made.borrow().clone()
    }
}

fn start() -> PartIn {
    PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: Some(id("thread")), voice: None })
}

/// An utterance of `ms` milliseconds, ended.
fn utterance(ms: usize) -> PartIn {
    PartIn::Sound { pcm: vec![0; RATE as usize * 2 * ms / 1_000], stopped: true }
}

fn speaking(words: &str) -> PartIn {
    PartIn::Speaking { speaking: true, words: words.into() }
}

fn samples_of(text: &str) -> u64 {
    (text.len() * SAMPLES_A_BYTE) as u64
}

fn turn(text: &str, end: TurnEnd) -> Made {
    Made::Turn { text: text.into(), thread: Some(id("thread")), end }
}

#[test]
fn one_spoken_question_is_heard_once_answered_once_and_spoken_clause_by_clause_in_order() {
    let mut call = Call::started(Script::default());
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    let (parts, word) = call.part(1_000, utterance(500));
    let sounds: Vec<(u64, usize)> = parts.iter().filter_map(|p| if let PartOut::Sound { epoch: 1, sound } = p { Some((sound.clause, sound.pcm.len())) } else { None }).collect();
    assert_eq!(parts.first(), Some(&PartOut::Heard { text: "what is the plan".into() }));
    assert_eq!(sounds, [(0, FIRST.len() * SAMPLES_A_BYTE * 2), (1, SECOND.len() * SAMPLES_A_BYTE * 2)], "one stretch of sound a clause, in order");
    assert_eq!(parts.last(), Some(&PartOut::ReplyRendered { epoch: 1 }));
    assert_eq!(word, None, "a part that cut nothing ends in no word");
    assert_eq!(
        call.made(),
        [
            Made::Hear { wav_bytes: 44 + RATE as usize },
            Made::Reply { messages: vec![(Role::User, "what is the plan".into())] },
            Made::Speak { text: FIRST.into(), voice: None },
            Made::Speak { text: SECOND.into(), voice: None },
        ]
    );
}

#[test]
fn an_answered_exchange_is_two_turns_in_the_calls_thread_and_the_agents_turn_is_written_when_its_sound_was_played() {
    let mut call = Call::answering(Script::default());
    assert_eq!(call.made(), [], "no turn is written by the act that makes the reply: a reply that fails leaves none behind");
    call.part(3_900, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + samples_of(SECOND) });
    assert_eq!(call.part(4_000, PartIn::Drained { epoch: 1 }), (Vec::new(), None));
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn("The first sentence is here. The second one follows it.", TurnEnd::Complete)], "both turns, in order, once the reply is over");
    // The same drain again, and a late one, write nothing twice.
    call.part(4_100, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made().len(), 2);
}

// Reading line 9: what was PLAYED is what the player confirmed. The old spine wrote everything handed out down as
// said when no count had come, at a drain as at a stop.
#[test]
fn with_no_count_from_the_player_nothing_of_a_reply_is_recorded_as_said_and_a_count_short_of_the_reply_records_the_clauses_it_confirms() {
    // Drained, and the player never reported a count: the person's turn is written, none of the agent's.
    let mut call = Call::answering(Script::default());
    call.part(4_000, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete)]);
    // Drained with a count that covers the first clause alone: the turn holds that clause, marked incomplete.
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    call.part(1_000, utterance(500));
    call.script.made.borrow_mut().clear();
    call.part(3_900, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + 3 });
    call.part(4_000, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn(FIRST.trim(), TurnEnd::Incomplete)]);
    // A stop the player never acknowledged, with no count before it: nothing is recorded as said when the next
    // reply starts, and nothing when the call ends.
    for ends in [false, true] {
        let mut call = Call::answering(Script::default());
        call.part(2_000, speaking(""));
        assert_eq!(call.part(2_700, speaking("")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
        call.part(4_000, if ends { PartIn::HangUp } else { utterance(500) });
        let turns: Vec<Made> = call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).collect();
        assert_eq!(turns, [turn("what is the plan", TurnEnd::Complete)], "ends: {ends}");
    }
}

#[test]
fn a_reply_whose_model_call_ended_without_a_stop_keeps_every_word_as_an_incomplete_turn() {
    // FIX 7808 of the old reply builder: only a stop completes an answer.
    let mut call = Call::answering(Script { finish: Finish::Length, ..Script::default() });
    call.part(3_900, PartIn::Played { epoch: 1, samples: u64::MAX });
    call.part(4_000, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made()[1..], [turn("The first sentence is here. The second one follows it.", TurnEnd::Incomplete)]);
}

#[test]
fn keeping_switched_off_during_a_call_drops_the_turns_owed_and_writes_none_and_a_value_that_does_not_read_keeps_none() {
    // Old `voice_host/record.rs`, `keeps_turns`: the switch is read at each turn.
    let guest = [Audience::Contact(id("guest"))];
    let turns = |call: &Call| call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).collect::<Vec<_>>();
    let mut call = Call::new(Script::default());
    call.part_heard_by(0, start(), &guest).unwrap();
    call.part_heard_by(1_000, utterance(500), &guest).unwrap();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    call.part_heard_by(2_000, PartIn::Drained { epoch: 1 }, &guest).unwrap();
    assert_eq!(turns(&call), [], "switched off before the exchange settled: its turns are dropped");
    // Switched on again: kept from the next turn; what was owed before is gone.
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(true));
    call.part_heard_by(3_000, utterance(500), &guest).unwrap();
    call.part_heard_by(3_400, PartIn::Played { epoch: 2, samples: u64::MAX }, &guest).unwrap();
    call.part_heard_by(3_500, PartIn::Drained { epoch: 2 }, &guest).unwrap();
    assert_eq!(turns(&call), [turn("what is the plan", TurnEnd::Complete), turn("The first sentence is here. The second one follows it.", TurnEnd::Complete)]);
    call.part_heard_by(3_600, utterance(500), &guest).unwrap();
    // A value that does not read keeps none.
    call.script.made.borrow_mut().clear();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Int(1));
    call.part_heard_by(4_000, PartIn::HangUp, &guest).unwrap();
    assert!(call.made().is_empty(), "{:?}", call.made());
}

#[test]
fn with_the_pack_talk_not_installed_the_reply_is_spoken_a_cut_still_stops_the_player_and_the_part_that_settles_the_turns_is_refused_and_names_them() {
    let mut call = Call::started(Script { talk: false, ..Script::default() });
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 1 })));
    let before = call.state.clone();
    let refusal = call.part_heard_by(2_000, PartIn::Drained { epoch: 1 }, &[]).unwrap_err();
    assert_eq!(refusal.word, words::CALL_REFUSED);
    assert!(refusal.why.contains("talk.turn.post") && refusal.why.contains("pack.not_installed"), "{refusal}");
    // The refused part changed nothing the caller holds; a cut is not stopped by a turn that cannot be written.
    call.state = before;
    call.part(2_100, speaking(""));
    assert_eq!(call.part(2_300, speaking("wait stop")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    // The turns stay owed: the next utterance, which settles them first, is refused before any reply is made.
    call.script.made.borrow_mut().clear();
    assert_eq!(call.part_heard_by(3_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize }], "no reply was asked for");
}

#[test]
fn speech_held_for_the_cut_hold_with_a_word_stops_the_player_and_the_agents_turn_holds_only_what_was_played() {
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    call.part(1_000, utterance(500));
    call.script.made.borrow_mut().clear();
    // The first clause was played whole and a part of the second, then the person cuts in.
    assert_eq!(call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + 7 }), (Vec::new(), None));
    assert_eq!(call.part(2_000, speaking("")), (Vec::new(), None), "speech starts: nothing yet");
    let (parts, word) = call.part(2_130, speaking("wait stop"));
    assert_eq!(parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    assert_eq!(word, Some(receipt_words::CUT_BY_SPEAKER), "the receipt ends in the cut's word");
    // The cut waited on nothing: the person's turn is written at once. What the person HEARD waits for the
    // player's acknowledgement of the stop (FIX 4899), which names the samples it played.
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete)]);
    assert_eq!(call.part(2_200, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + 9 }), (Vec::new(), None));
    assert_eq!(call.made()[1..], [turn(FIRST.trim(), TurnEnd::Incomplete)], "the agent's turn holds what was PLAYED, marked incomplete");
    // Late parts of the retired reply change nothing, wherever they arrive (VOICE-I3): a second count, a drain,
    // a failed player.
    assert_eq!(call.part(2_250, PartIn::Played { epoch: 1, samples: 1_000_000 }), (Vec::new(), None));
    assert_eq!(call.part(2_300, PartIn::Drained { epoch: 1 }), (Vec::new(), None));
    assert_eq!(call.part(2_400, PartIn::OutputFailed { epoch: 1 }), (Vec::new(), None));
    assert_eq!(call.made().len(), 2, "each turn is written once");
    // The next reply's model is told what the person heard of the reply before.
    call.part(3_000, utterance(500));
    let made = call.made();
    let Made::Reply { messages } = &made[3] else { panic!("{made:?}") };
    assert_eq!(messages[0].0, Role::System);
    assert!(messages[0].1.starts_with("What the person heard of the answer above") && messages[0].1.contains("1 of the 2 sentences"), "{}", messages[0].1);
    assert_eq!(messages[1], (Role::User, "what is the plan".to_string()));
}

#[test]
fn a_stop_the_player_never_acknowledges_settles_on_the_count_it_reported_before_when_the_call_ends() {
    // FIX 4899 of the old speech driver: a count reported BEFORE the stop stands when no acknowledgement follows;
    // the end of the call settles it. (With no count at all nothing is recorded as said: the test of reading
    // line 9, above.)
    let mut call = Call::answering(Script::default());
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    call.part(2_000, speaking(""));
    call.part(2_700, speaking(""));
    let (parts, word) = call.part(3_000, PartIn::HangUp);
    assert_eq!((parts, word), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn(FIRST, TurnEnd::Incomplete)]);
}

#[test]
fn a_listeners_sound_of_any_length_changes_nothing() {
    // VOICE-I5, and the brief's reading of the sustained hold (CHOICE[VOICE-sustained]).
    let mut call = Call::answering(Script { heard: vec!["what is the plan", "yeah yeah"], ..Script::default() });
    for (at, words) in [(2_000, "mm"), (2_130, "mm-hmm"), (2_700, "mm-hmm"), (9_000, "mm-hmm yeah")] {
        assert_eq!(call.part(at, speaking(words)), (Vec::new(), None), "at {at} ms");
    }
    // An utterance of three seconds whose words are a listener's sound: it is told, and nothing else follows.
    let (parts, word) = call.part(12_000, utterance(3_000));
    assert_eq!((parts, word), (vec![PartOut::Heard { text: "yeah yeah".into() }], None));
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize * 2 * 3 }], "no reply, no speech, no turn");
    // The reply still plays: its drain ends it whole.
    call.part(13_000, PartIn::Drained { epoch: 1 });
    assert!(matches!(call.made().last(), Some(Made::Turn { end: TurnEnd::Complete, .. })));
}

#[test]
fn speech_held_for_the_sustained_hold_takes_the_floor_with_no_clear_word() {
    let mut call = Call::answering(Script::default());
    assert_eq!(call.part(2_000, speaking("")), (Vec::new(), None));
    assert_eq!(call.part(2_599, speaking("")), (Vec::new(), None), "one millisecond short of voice.cut.sustained");
    assert_eq!(call.part(2_600, speaking("")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    assert_eq!(call.part(2_900, speaking("")), (Vec::new(), None), "one cut for one run of speech");
}

#[test]
fn someone_who_enters_during_a_reply_stops_it_and_the_receipt_ends_in_the_roster_word() {
    let guest = [Audience::Contact(id("guest"))];
    let mut call = Call::answering(Script::default());
    let (parts, word) = call.part_heard_by(2_000, PartIn::Roster, &guest).unwrap();
    assert_eq!(parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }]);
    assert_eq!(word, Some(receipt_words::CUT_ROSTER_CHANGED));
    // The next reply is made for the new audience: what was said to the old one is not carried into it.
    call.script.made.borrow_mut().clear();
    call.part_heard_by(3_000, utterance(500), &guest).unwrap();
    let made = call.made();
    assert!(made.contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{made:?}");
    // The same roster again changes nothing; the guest leaving is a change too.
    assert_eq!(call.part_heard_by(3_100, PartIn::Roster, &guest).unwrap(), (Vec::new(), None));
    // (A stop retires its reply's number, so the reply after the cut of reply 1 is reply 3.)
    assert_eq!(call.part(3_200, PartIn::Roster).0, [PartOut::StopPlaying { epoch: 3, word: receipt_words::CUT_ROSTER_CHANGED }]);
}

#[test]
fn a_verdict_that_does_not_deliver_cuts_the_reply_at_its_sentence_and_nothing_of_that_sentence_or_after_it_reaches_a_speech_call() {
    // The second sentence is stopped: both were judged when the reply was made, before any state was answered, and
    // only the first is spoken and handed out.
    let mut call = Call::started(Script { stops: Some("second"), ..Script::default() });
    let (parts, word) = call.part(1_000, utterance(500));
    assert!(matches!(parts[1], PartOut::Sound { epoch: 1, .. }) && parts.len() == 3, "{parts:?}");
    assert_eq!(parts[2], PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }, "no sound of the stopped sentence is handed out");
    assert_eq!(word, Some(receipt_words::CUT_BY_VERDICT));
    let made = call.made();
    assert_eq!(
        made[2..],
        [Made::Judge { text: FIRST.into() }, Made::Judge { text: SECOND.into() }, Made::Speak { text: FIRST.into(), voice: None }, turn("what is the plan", TurnEnd::Complete)],
        "every sentence is judged before anything of the reply is spoken; the person's turn is kept"
    );
    // What the person heard of it waits for the player's count, as after any stop of a reply that gave out sound.
    call.script.made.borrow_mut().clear();
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    assert_eq!(call.made(), [turn(FIRST, TurnEnd::Incomplete)], "the agent's turn holds the sentence that was played, and no word of the stopped one");
    // The first sentence is stopped: nothing is spoken, and the next reply's model is told so.
    let mut call = Call::started(Script { stops: Some("first"), ..Script::default() });
    let (parts, _) = call.part(1_000, utterance(500));
    assert_eq!(parts[1..], [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }], "no sound of the stopped reply is handed out");
    assert_eq!(call.made()[2..], [Made::Judge { text: FIRST.into() }, turn("what is the plan", TurnEnd::Complete)], "the agent said nothing");
    call.script.stops = Some("no such word");
    call.script.made.borrow_mut().clear();
    call.part(2_000, PartIn::Sound { pcm: vec![0; 16_000], stopped: true });
    let made = call.made();
    let Made::Reply { messages } = &made[1] else { panic!("{made:?}") };
    assert_eq!(messages[0], (Role::System, "What the person heard of the answer above: nothing; none of it was spoken.".to_string()));
}

#[test]
fn a_reply_is_made_from_what_recall_found_for_the_roster_of_that_moment_and_then_the_transcript() {
    let guest = [Audience::Contact(id("guest"))];
    let mut call = Call::new(Script { recall: Some((Mark::Full, "- the plan is to leave at nine")), ..Script::default() });
    call.settings.insert(keys::RECALL_DEADLINE, Value::Int(80));
    call.part_heard_by(0, start(), &guest).unwrap();
    call.part_heard_by(1_000, utterance(500), &guest).unwrap();
    let made = call.made();
    // Recall is asked at the call's place, with the roster as its audience: its view narrows to what each
    // listener may read. The numbers are the Settings' (`voice.recall.deadline`, `voice.early_recall.rows`).
    assert_eq!(made[1], Made::Recall { question: "what is the plan".into(), rows: Some(32), deadline_ms: Some(80), effort: Some("call".into()), heard_by: guest.to_vec(), at_the_calls_place: true }, "{made:?}");
    assert_eq!(made[2], Made::Reply { messages: vec![(Role::User, "- the plan is to leave at nine".into()), (Role::User, "what is the plan".into())] });
    // A reply that found nothing, or was skipped, adds nothing to the reply's request.
    let mut none = Call::started(Script { recall: Some((Mark::Abstained, "nothing of note")), ..Script::default() });
    none.part(1_000, utterance(500));
    assert!(none.made().contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{:?}", none.made());
}

#[test]
fn hanging_up_ends_the_call_once_and_a_part_after_it_is_refused() {
    let mut call = Call::answering(Script::default());
    let (parts, word) = call.part(2_000, PartIn::HangUp);
    assert_eq!(parts, [PartOut::Ended], "the end is told, never as a cut");
    assert_eq!(word, Some(receipt_words::ENDED));
    for part in [utterance(100), PartIn::HangUp, PartIn::Roster] {
        assert_eq!(call.part_heard_by(3_000, part, &[]).unwrap_err().word, words::CALL_ENDED);
    }
}

#[test]
fn a_part_is_refused_when_it_does_not_follow_from_the_state() {
    let mut call = Call::new(Script::default());
    assert_eq!(call.part_heard_by(0, utterance(100), &[]).unwrap_err().word, words::NOT_STARTED, "a first part that is no start");
    call.part(500, start());
    assert_eq!(call.part_heard_by(600, start(), &[]).unwrap_err().word, words::NOT_STARTED, "a second start");
    assert_eq!(call.part_heard_by(499, PartIn::Roster, &[]).unwrap_err().word, words::PART_REFUSED, "a moment that goes back");
    let odd = PartIn::Sound { pcm: vec![0; 3], stopped: false };
    assert!(call.part_heard_by(700, odd, &[]).is_ok(), "half a sample waits for its other half");
    let good = call.state.clone().unwrap();
    for bad in [Vec::new(), vec![9], [good.clone(), vec![0]].concat(), good[..good.len() - 1].to_vec()] {
        call.state = Some(bad);
        assert_eq!(call.part_heard_by(800, PartIn::Roster, &[]).unwrap_err().word, words::STATE_UNREADABLE);
    }
    // A text of more pieces than the ceiling is refused before any speech call, and the refusal names the ceiling.
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(1));
    let long = SayAsked { text: "a".repeat(crate::heard::MAX_HEARD_CLAUSES + 1), voice: None };
    let refusal = call.body_call(&verbs::SAY, postcard::to_allocvec(&long).unwrap(), &[]).unwrap_err();
    assert!(refusal.word == words::PART_REFUSED && refusal.why.contains("MAX_HEARD_CLAUSES") && call.made().is_empty(), "{refusal}");
    let unheard = CallStart { sample_rate: 0, channels: 1, language: "en".into(), thread: None, voice: None };
    call.state = None;
    assert_eq!(call.part_heard_by(0, PartIn::Start(unheard), &[]).unwrap_err().word, words::SOUND_REFUSED);
}

#[test]
fn a_cut_hold_outside_100_to_150_ms_is_refused_and_the_refusal_names_the_key() {
    let mut call = Call::started(Script::default());
    call.settings.insert(keys::CUT_HOLD, Value::Int(99));
    let refusal = call.part_heard_by(1_000, speaking(""), &[]).unwrap_err();
    assert_eq!(refusal.word, words::SETTING_REFUSED);
    assert!(refusal.why.contains("voice.cut.hold") && refusal.why.contains("100 to 150"), "{refusal}");
}

#[test]
fn an_utterance_longer_than_voice_utterance_max_seconds_is_heard_as_several_calls_and_answered_once() {
    let mut call = Call::started(Script { heard: vec!["one", "two", "three"], ..Script::default() });
    call.settings.insert(keys::UTTERANCE_MAX_SECONDS, Value::Int(1));
    let (parts, _) = call.part(3_000, utterance(2_500));
    assert_eq!(parts[0], PartOut::Heard { text: "one two three".into() });
    let made = call.made();
    assert_eq!(made[..3], [Made::Hear { wav_bytes: 44 + 32_000 }, Made::Hear { wav_bytes: 44 + 32_000 }, Made::Hear { wav_bytes: 44 + 16_000 }]);
    assert_eq!(made.iter().filter(|m| matches!(m, Made::Reply { .. })).count(), 1);
}

// Reading line 2: an act that waits on an inner act is kept by the Gate with its whole input until the yes; the
// input of a part is the person's sound and the call's state. So no act of this body waits.
#[test]
fn a_part_of_a_call_and_a_say_whose_inner_call_is_held_end_refused_and_never_wait_and_the_same_part_sent_again_is_done() {
    let mut call = Call::started(Script { speech_held: true, ..Script::default() });
    let sequence_before = call.rows.borrow().0.values().next().unwrap().version();
    let refusal = call.part_heard_by(1_000, utterance(500), &[]).unwrap_err();
    assert_eq!(refusal.word, words::INNER_ACT_HELD);
    assert!(refusal.why.contains("model.speak") && refusal.why.contains("send it again"), "{refusal}");
    assert_eq!(call.rows.borrow().0.values().next().unwrap().version(), sequence_before, "the refused part moved nothing");
    // The ask is answered: the same part with the same state is done.
    call.script.speech_held = false;
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 1 })), "{parts:?}");
    let held = Call::new(Script { speech_held: true, ..Script::default() });
    let refusal = held.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: None }).unwrap(), &[]).unwrap_err();
    assert_eq!(refusal.word, words::INNER_ACT_HELD);
}

#[test]
fn say_speaks_a_long_text_as_several_calls_in_order_in_the_agents_voice_and_refuses_a_text_with_no_word() {
    let mut call = Call::new(Script { voice: Some("provider-voice-0001"), ..Script::default() });
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    let wanted = VoiceWanted { label: "narrator".into(), provider: Name::new("provider") };
    let say = |call: &Call, text: &str, voice: Option<VoiceWanted>| call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: text.into(), voice }).unwrap(), &[]);
    // A text is cut after a sentence where one falls inside the bound (the copied `speakable`), not by the cadence.
    let (one, two) = ("The first sentence is here. ", "The second one follows it.");
    let said: Said = postcard::from_bytes(&say(&call, &format!("{one}{two}"), Some(wanted.clone())).unwrap().output).unwrap();
    assert_eq!(said.parts.iter().map(|p| (p.clause, p.sample_rate, p.pcm.len())).collect::<Vec<_>>(), [(0, RATE, one.len() * 320), (1, RATE, two.len() * 320)]);
    let voice = Some("provider-voice-0001".to_string());
    assert_eq!(call.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Offers, Made::Speak { text: one.into(), voice: voice.clone() }, Made::Offers, Made::Speak { text: two.into(), voice }], "the offer that would speak is asked of the hub before each clause");
    assert_eq!(say(&call, " \n ", None).unwrap_err().word, words::TEXT_EMPTY);
    // With the pack `agent-voices` not installed a text is said in the speech offer's own voice.
    let plain = Call::new(Script::default());
    assert!(say(&plain, "hello there", Some(wanted.clone())).is_ok());
    assert_eq!(plain.made(), [Made::Speak { text: "hello there".into(), voice: None }]);
    // A voice that was asked for and is withdrawn, evicted or stale says nothing: never in another voice.
    let withdrawn = Call::new(Script { voice: Some(""), ..Script::default() });
    let refusal = say(&withdrawn, "hello there", Some(wanted.clone())).unwrap_err();
    assert!(refusal.word == words::CALL_REFUSED && refusal.why.contains("agentvoice.no_voice"), "{refusal}");
    assert_eq!(withdrawn.made(), [Made::VoiceFor { voice: "narrator".into() }], "no speech call was made");
    // In a call the voice is bound before the reply's model is asked: a withdrawn voice stops the reply there.
    let mut call = Call::new(Script { voice: Some(""), ..Script::default() });
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted) }));
    assert_eq!(call.part_heard_by(1_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize }, Made::VoiceFor { voice: "narrator".into() }], "no reply was asked for and nothing was said");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    // VOICE-I3 and "one floor" over any order of parts: nothing of a stopped reply is given out after its stop, a
    // stop names the reply that plays, a new reply starts only when none plays, every part is taken, and the state
    // a caller carries is the sound not heard yet and a small rest that does not grow with the call.
    #[test]
    fn whatever_parts_arrive_a_stopped_reply_gives_no_more_sound_and_one_reply_plays_at_a_time(steps in prop::collection::vec((0_u8..10, 1_u64..700, 0_usize..4), 1..48)) {
        let heard = vec!["what is the plan", "yeah", "no stop that", "mm-hmm", "and then what"];
        let mut call = Call::started(Script { heard, ..Script::default() });
        let guests = [Audience::Contact(id("guest-a")), Audience::Person(id("guest-b"))];
        let (mut at_ms, mut plays, mut newest, mut stopped, mut unheard) = (0_u64, None::<u64>, 0_u64, BTreeSet::new(), 0_usize);
        for (kind, later, pick) in steps {
            at_ms += later;
            let said = ["", "wait", "mm-hmm", "no stop that"][pick];
            let mut audience: &[Audience] = &[];
            let part = match kind {
                0 | 1 => PartIn::Sound { pcm: vec![0; later as usize * 32], stopped: true },
                2 => PartIn::Sound { pcm: vec![0; later as usize * 32], stopped: false },
                3 | 4 => speaking(said),
                5 => PartIn::Speaking { speaking: false, words: String::new() },
                6 => PartIn::Played { epoch: newest.saturating_sub(pick as u64 % 2), samples: later * 97 },
                7 => PartIn::Drained { epoch: newest.saturating_sub(pick as u64 % 2) },
                8 => {
                    audience = &guests[..pick.min(2)];
                    PartIn::Roster
                }
                _ => PartIn::OutputFailed { epoch: newest },
            };
            let sound = if let PartIn::Sound { pcm, .. } = &part { pcm.len() } else { 0 };
            let drains = matches!(part, PartIn::Drained { epoch } if Some(epoch) == plays);
            let ends_an_utterance = matches!(part, PartIn::Sound { stopped: true, .. });
            let keeps_roster = !matches!(part, PartIn::Roster);
            // A part that does not change the roster is heard by the roster of the part before it.
            let audience: Vec<Audience> = if keeps_roster { call.roster.clone() } else { audience.to_vec() };
            let (mut parts, _) = call.part_heard_by(at_ms, part, &audience).expect("every part of a live call is taken");
            // A part that told a stop leaves the reply to its words for the part sent next: the caller sends it.
            if let Some(PartOut::NotDone { word, .. }) = parts.last().filter(|out| matches!(out, PartOut::NotDone { word, .. } if *word == words::LEFT_FOR_THE_NEXT_PART)) {
                prop_assert_eq!(word, &words::LEFT_FOR_THE_NEXT_PART);
                parts.pop();
                parts.extend(call.part_heard_by(at_ms, PartIn::Sound { pcm: Vec::new(), stopped: true }, &audience).expect("the part sent next is taken").0);
            }
            call.roster = audience;
            if drains {
                plays = None;
            }
            for out in parts {
                match out {
                    PartOut::StopPlaying { epoch, .. } => {
                        prop_assert_eq!(Some(epoch), plays, "a stop names the reply that plays");
                        stopped.insert(epoch);
                        plays = None;
                    }
                    PartOut::Sound { epoch, .. } | PartOut::ReplyRendered { epoch } => {
                        prop_assert!(!stopped.contains(&epoch), "sound of the stopped reply {epoch}");
                        prop_assert!(epoch >= newest && (epoch == newest || plays.is_none()), "reply {epoch} starts while reply {plays:?} plays");
                        (plays, newest) = (Some(epoch), epoch);
                    }
                    PartOut::Heard { .. } => {}
                    PartOut::Ended => prop_assert!(false, "nobody hung up"),
                    PartOut::NotDone { word, why } => prop_assert!(false, "no nested call is refused here: {word} {why}"),
                }
            }
            // The state carries the sound of an utterance that has not ended (the caller chose to hand it in before
            // its end) and, beside it, a small rest that does not grow with the call.
            unheard = if ends_an_utterance { 0 } else { unheard + sound };
            let carried = call.state.as_ref().map_or(0, Vec::len);
            prop_assert!(carried < unheard + 2_000, "the state is {carried} bytes with {unheard} bytes of sound not heard yet");
        }
    }
}

// Reading line 1 (the state a caller hands back is data, never truth).
#[test]
fn a_state_is_taken_once_and_only_from_the_actor_and_at_the_place_it_was_handed_to_and_the_calls_row_holds_no_word_and_goes_with_the_call() {
    let mut call = Call::started(Script::default());
    let after_start = call.state.clone();
    call.part(1_000, utterance(500));
    let after_reply = call.state.clone();
    let refused = |call: &mut Call, state: &Option<Vec<u8>>, part: PartIn| {
        let kept = call.state.replace(state.clone().unwrap());
        let refusal = call.part_heard_by(5_000, part, &[]).unwrap_err();
        call.state = kept;
        refusal.word
    };
    // An older state (a replay: the floor, the words heard and the turns owed of an earlier moment) is refused.
    assert_eq!(refused(&mut call, &after_start, utterance(500)), words::STATE_UNREADABLE);
    // The current state with one byte changed is refused, wherever the byte sits.
    let current = after_reply.clone().unwrap();
    for at in (1..current.len()).step_by(current.len() / 23 + 1) {
        let mut changed = current.clone();
        changed[at] ^= 0x01;
        let word = refused(&mut call, &Some(changed), PartIn::Roster);
        assert!(word == words::STATE_UNREADABLE || word == words::CALL_ENDED, "byte {at}: {word}");
    }
    // Another proved actor, and the same actor at another place, hand the current state in: refused.
    let owner = std::mem::replace(&mut call.actor, Holder::person(id("someone else")));
    assert!([words::STATE_UNREADABLE, words::CALL_ENDED].contains(&refused(&mut call, &after_reply, PartIn::Roster)));
    call.actor = owner;
    let home = std::mem::replace(&mut call.place, Place::whole_world(id("elsewhere")));
    assert!([words::STATE_UNREADABLE, words::CALL_ENDED].contains(&refused(&mut call, &after_reply, PartIn::Roster)));
    call.place = home;
    // None of that moved the call: its own next part is done.
    call.part(5_000, PartIn::Played { epoch: 1, samples: 1 });
    // One row for the call, and no word and no sound in it: not what was heard, not the reply.
    {
        let rows = call.rows.borrow();
        assert_eq!(rows.0.len(), 1, "one small row a call");
        let (key, row) = rows.0.iter().next().unwrap();
        assert!(key.key.starts_with(&id("owner").to_stored()) && key.key[33] == b'/', "the row is keyed by the person, so it goes with them");
        assert!(row.body.len() < 256, "{} bytes", row.body.len());
        for words in ["what is the plan", "The first sentence"] {
            assert!(!row.body.windows(words.len()).any(|window| window == words.as_bytes()));
        }
    }
    // The part that ends the call deletes the row, and a state handed in after it finds no call.
    call.part(6_000, PartIn::HangUp);
    assert!(call.rows.borrow().0.is_empty(), "the call's row is deleted when the call ends");
    assert_eq!(call.part_heard_by(7_000, PartIn::Roster, &[]).unwrap_err().word, words::CALL_ENDED);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    // Reading line 1: nothing a caller hands in as a state makes the body panic, and none is taken that the
    // pack did not hand out last.
    #[test]
    fn no_bytes_handed_in_as_a_state_are_taken_or_make_the_body_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512), at in any::<proptest::sample::Index>(), flip in 1_u8..=255) {
        let mut call = Call::started(Script::default());
        call.part(1_000, utterance(500));
        let current = call.state.clone().unwrap();
        let mut changed = current.clone();
        let at = at.index(changed.len());
        changed[at] ^= flip;
        for state in [bytes, changed, current[..at].to_vec()] {
            call.state = Some(state);
            prop_assert!(call.part_heard_by(2_000, PartIn::Roster, &[]).is_err());
        }
    }
}

// Reading lines 3 and 8 (the audience a caller submits is not proof; an empty roster is not the Owner's private
// call). Until a host proves who is present (the core's need G119) no call is taken for the caller's own.
#[test]
fn no_call_is_private_without_proof_with_keeping_off_a_call_with_an_empty_roster_is_refused_like_any_other_and_a_call_does_not_become_private_when_its_guest_leaves() {
    let turns = |call: &Call| call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).count();
    // Nobody is named in any frame, and keeping is off: the old spine took this for the caller's own call and
    // kept its turns whatever the switch said. It is a call like any other: with keeping off it does not start.
    let mut unproved = Call::new(Script::default());
    unproved.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    assert_eq!(unproved.part_heard_by(0, start(), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    // A call with a guest, who leaves: the roster is empty from then on, and the call is no more private for it.
    // Keeping is switched off after the reply: its turns are dropped, and the call hears nothing more.
    let guest = [Audience::Contact(id("guest"))];
    let mut left = Call::new(Script::default());
    left.part_heard_by(0, start(), &guest).unwrap();
    left.part(500, PartIn::Roster);
    left.part(1_000, utterance(500));
    left.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    left.part(2_000, PartIn::Drained { epoch: 1 });
    assert_eq!(left.part_heard_by(2_500, utterance(500), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    left.part(3_000, PartIn::HangUp);
    assert_eq!(turns(&left), 0, "{:?}", left.made());
}

// Reading line 3: the sound of a reply is released clause by clause, and only while the roster is the one the
// reply was made for. A join or a leave cuts the queue FIRST: the clause that would have followed is never spoken.
#[test]
fn a_replys_sound_is_handed_out_one_clause_a_part_and_a_join_or_a_leave_before_the_next_clause_cuts_the_reply_first_and_speaks_no_more_of_it() {
    let (guest, joined) = ([Audience::Contact(id("guest"))], [Audience::Contact(id("guest")), Audience::Contact(id("newcomer"))]);
    let sounds = |parts: &[PartOut]| parts.iter().filter_map(|out| if let PartOut::Sound { sound, .. } = out { Some(sound.clause) } else { None }).collect::<Vec<_>>();
    let speaks = |call: &Call| call.made().into_iter().filter_map(|made| if let Made::Speak { text, .. } = made { Some(text) } else { None }).collect::<Vec<_>>();
    let one_clause_out = || {
        let mut call = Call::new(Script::default());
        call.asks_for_more = false;
        call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
        call.part_heard_by(0, start(), &guest).unwrap();
        let (parts, _) = call.part_heard_by(1_000, utterance(500), &guest).unwrap();
        assert_eq!((sounds(&parts), parts.last().is_some_and(|out| matches!(out, PartOut::Sound { .. }))), (vec![0], true), "the part that makes the reply hands out its first clause and no more: {parts:?}");
        assert_eq!(speaks(&call), [FIRST], "and only that clause was spoken");
        call
    };
    // The same people still hear: the next clause, then the end of the reply.
    let mut call = one_clause_out();
    let (parts, _) = call.part_heard_by(1_200, PartIn::More { epoch: 1 }, &guest).unwrap();
    assert_eq!((sounds(&parts), parts.last()), (vec![1], Some(&PartOut::ReplyRendered { epoch: 1 })));
    assert_eq!(call.part_heard_by(1_300, PartIn::More { epoch: 1 }, &guest).unwrap(), (Vec::new(), None), "nothing is left to hand out");
    // Someone joined before the next clause, and in another call the guest left: the reply is cut first, and
    // the second clause is never spoken.
    for now in [&joined[..], &[][..]] {
        let mut call = one_clause_out();
        let (parts, word) = call.part_heard_by(1_200, PartIn::More { epoch: 1 }, now).unwrap();
        assert_eq!((parts, word), (vec![PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }], Some(receipt_words::CUT_ROSTER_CHANGED)));
        assert_eq!(speaks(&call), [FIRST], "no clause was spoken for the changed roster");
        assert_eq!(call.part_heard_by(1_300, PartIn::More { epoch: 1 }, now).unwrap(), (Vec::new(), None), "and none follows");
    }
}

// Reading line 4: a stop to the player and the end of a call are answered BEFORE any work that can fail. The old
// spine put them in the answer of a part that was then refused as a whole, and they were lost.
#[test]
fn a_join_told_with_a_sound_part_whose_hearing_is_refused_still_stops_the_player_and_the_part_sent_again_is_heard() {
    let joined = [Audience::Contact(id("newcomer"))];
    let mut call = Call::answering(Script::default());
    // The part that told the stop asks no hearing after it (a hearing call can be held, and a held inner act of
    // an answered part would stand with the sound): the hearing is left for the part sent next.
    let (parts, word) = call.part_heard_by(2_000, utterance(500), &joined).expect("the stop is answered");
    let [PartOut::StopPlaying { epoch: 1, word: stop }, PartOut::NotDone { word: not_done, why }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((stop, not_done, word.as_ref()), (&receipt_words::CUT_ROSTER_CHANGED, &words::LEFT_FOR_THE_NEXT_PART, Some(&receipt_words::CUT_ROSTER_CHANGED)));
    assert!(why.contains("hearing"), "{why}");
    assert!(call.made().iter().all(|made| matches!(made, Made::Turn { .. })), "no nested call but a turn's post after the stop: {:?}", call.made());
    // Nothing else of the part was taken: the same part sent again is heard and answered.
    let (parts, _) = call.part_heard_by(2_100, utterance(500), &joined).unwrap();
    assert_eq!(parts.first(), Some(&PartOut::Heard { text: "what is the plan".into() }));
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 3 })), "{parts:?}");
}

#[test]
fn a_cut_by_the_speaker_stands_when_the_reply_to_their_words_is_refused_and_an_ended_sound_of_no_bytes_asks_for_it_again_without_hearing_twice() {
    let mut call = Call::answering(Script::default());
    call.script.refuses = Some(names::MODEL_GENERATE_UNKEPT);
    // The person speaks over the reply for 700 ms and stops: the reply is cut, the words are heard, and the reply
    // is left for the part sent next (a part that told a stop asks no nested call that can be held).
    let (parts, word) = call.part_heard_by(2_000, utterance(700), &[]).expect("the stop is answered");
    let [PartOut::StopPlaying { epoch: 1, word: stop }, PartOut::Heard { text }, PartOut::NotDone { word: not_done, .. }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((stop, text.as_str(), not_done, word), (&receipt_words::CUT_BY_SPEAKER, "what is the plan", &words::LEFT_FOR_THE_NEXT_PART, Some(receipt_words::CUT_BY_SPEAKER)));
    // The ended sound of no bytes asks for the reply; its model call is refused, and with it the whole part.
    let refusal = call.part_heard_by(2_050, PartIn::Sound { pcm: Vec::new(), stopped: true }, &[]).unwrap_err();
    assert_eq!(refusal.word, words::CALL_REFUSED);
    call.script.refuses = None;
    call.script.made.borrow_mut().clear();
    let (parts, _) = call.part(2_100, PartIn::Sound { pcm: Vec::new(), stopped: true });
    assert!(matches!(parts.first(), Some(PartOut::Sound { .. })) && matches!(parts.last(), Some(PartOut::ReplyRendered { .. })), "the words are answered and not told twice: {parts:?}");
    assert!(call.made().iter().all(|made| !matches!(made, Made::Hear { .. })), "nothing is heard twice: {:?}", call.made());
    assert!(call.made().contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{:?}", call.made());
}

#[test]
fn the_end_of_a_call_is_told_when_its_turns_cannot_be_written_and_a_hang_up_again_writes_them_once_and_deletes_the_calls_row() {
    let mut call = Call::answering(Script { talk: false, ..Script::default() });
    let (parts, word) = call.part_heard_by(2_000, PartIn::HangUp, &[]).expect("the end is answered");
    let [PartOut::Ended, PartOut::NotDone { word: not_done, why }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((not_done, word), (&words::CALL_REFUSED, Some(receipt_words::ENDED)));
    assert!(why.contains("talk.turn.post"), "{why}");
    assert_eq!(call.rows.borrow().0.len(), 1, "the call's row stays while its turns are owed");
    // The call HAS ended: no other part is taken.
    assert_eq!(call.part_heard_by(2_100, utterance(500), &[]).unwrap_err().word, words::CALL_ENDED);
    // The pack `talk` serves again: a HangUp again writes the turn owed, once, and the row goes.
    call.script.talk = true;
    assert_eq!(call.part(2_200, PartIn::HangUp), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    let turns: Vec<Made> = call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).collect();
    assert_eq!(turns.first(), Some(&turn("what is the plan", TurnEnd::Complete)), "{turns:?}");
    assert!(turns.iter().enumerate().all(|(nth, one)| !turns[..nth].contains(one)), "each turn owed is written once: {turns:?}");
    assert!(call.rows.borrow().0.is_empty());
    assert_eq!(call.part_heard_by(2_300, PartIn::HangUp, &[]).unwrap_err().word, words::CALL_ENDED, "and the call is over for good");
}

// Reading line 5: the egress check judges each ORIGINAL clause whole, before it is cut into the pieces speech
// takes. The old spine judged the pieces, and a pattern that lay across a cut was never seen.
#[test]
fn a_pattern_that_lies_across_the_cut_of_a_long_clause_stops_the_reply_and_no_piece_of_it_is_spoken() {
    let mut call = Call::started(Script { stops: Some("first sentence"), ..Script::default() });
    // Ten bytes a piece: the first clause is cut inside the pattern ("The first " and "sentence ").
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(10));
    assert!(crate::speakable::pieces(FIRST, 10).iter().all(|piece| !piece.contains("first sentence")), "no piece holds the pattern");
    let (parts, word) = call.part(1_000, utterance(500));
    assert_eq!(parts, [PartOut::Heard { text: "what is the plan".into() }, PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }]);
    assert_eq!(word, Some(receipt_words::CUT_BY_VERDICT));
    let made = call.made();
    assert!(made.contains(&Made::Judge { text: FIRST.into() }), "the clause was judged whole: {made:?}");
    assert!(made.iter().all(|made| !matches!(made, Made::Speak { .. })), "nothing of the stopped reply was spoken: {made:?}");
}

// Reading line 6: with keeping off NOTHING of a call may be kept anywhere the pack can reach, and the hub's
// hearing and speaking calls keep their answers. Until it has twins of them that keep none, such a call does not
// start, hear or speak; the old spine heard and spoke through the kept calls and wrote only no turn.
#[test]
fn with_keeping_off_a_call_does_not_start_hear_or_speak_and_the_refusal_names_the_key_and_a_live_call_is_still_stopped_and_ended() {
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    let refusal = call.part_heard_by(0, start(), &[]).unwrap_err();
    assert_eq!(refusal.word, words::KEEPING_OFF_NOT_SERVED);
    assert!(["voice.transcripts.keep", "model.transcribe.unkept", "model.speak.unkept", "on to let it through"].iter().all(|said| refusal.why.contains(said)), "{refusal}");
    assert!(call.rows.borrow().0.is_empty() && call.made().is_empty(), "no call started");
    // A live call whose keeping is switched off in the middle of a reply: no further clause, no hearing.
    let mut call = Call::new(Script::default());
    call.asks_for_more = false;
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    call.part(1_000, utterance(500));
    call.script.made.borrow_mut().clear();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    assert_eq!(call.part_heard_by(1_100, PartIn::More { epoch: 1 }, &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    assert_eq!(call.part_heard_by(1_200, utterance(500), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    // The parts that stop and end a call are taken, and no turn of it is written.
    assert_eq!(call.part(1_300, PartIn::Played { epoch: 1, samples: 10 }), (Vec::new(), None));
    assert_eq!(call.part(1_400, PartIn::HangUp), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(call.made(), [], "nothing was heard, nothing spoken and nothing written");
    assert!(call.rows.borrow().0.is_empty());
}

// Reading line 7 (the key's strictest value), through the Setting's own fold over the pack's own declaration: a
// vault whose accepted default of the key is lost reads the strictest value, and that value is OFF.
#[test]
fn where_voice_transcripts_keep_cannot_be_read_the_settings_own_fold_hands_the_body_off_and_the_call_is_refused_and_the_default_stays_on() {
    let declared = declaration().keys;
    let key = declared.iter().find(|key| key.name == keys::TRANSCRIPTS_KEEP).unwrap();
    assert_eq!(key.default, Value::Bool(true), "keeping is on by default");
    let table = core_setting::KeyTable::build(declared.iter().cloned().map(|key| (key.name.clone(), key))).unwrap();
    let in_force = core_setting::value_in_force(&Rows::default(), &table, &keys::TRANSCRIPTS_KEEP, &core_setting::ReadAt::vault()).unwrap();
    assert_eq!((in_force.value.clone(), in_force.source), (Value::Bool(false), core_setting::Source::DefaultLost));
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::TRANSCRIPTS_KEEP, in_force.value);
    assert_eq!(call.part_heard_by(0, start(), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
}

// Reading line 10: the two turns of an exchange are posted by two nested acts that commit apart, and a part that
// is refused after them is handed in again under a fresh act. Each turn carries a once-key made from the call, the
// exchange and the turn's place in it: the same turn carries the same key again, and no two turns share one.
#[test]
fn a_part_refused_after_it_posted_turns_and_sent_again_posts_them_under_the_same_once_keys_and_every_turn_of_a_call_has_its_own() {
    let mut call = Call::answering(Script::default());
    // The reply is cut while the pack `talk` refuses: both turns of the exchange stay owed.
    call.script.talk = false;
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    call.part(2_000, speaking(""));
    call.part(2_130, speaking("wait stop"));
    call.part(2_200, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    assert_eq!(call.script.once.borrow().len(), 0, "nothing was posted");
    // The next utterance settles the turns owed first, and then its reply's model call is refused: the whole
    // part is refused AFTER two turns were posted, and the caller hands the same part in again.
    call.script.talk = true;
    call.script.refuses = Some(names::MODEL_GENERATE_UNKEPT);
    assert_eq!(call.part_heard_by(3_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
    let first: Vec<Option<Id>> = call.script.once.borrow().clone();
    assert!(first.len() == 2 && first[0].is_some() && first[1].is_some() && first[0] != first[1], "{first:?}");
    call.script.refuses = None;
    call.part(3_000, utterance(500));
    assert_eq!(call.script.once.borrow()[2..], first[..], "the same two turns, posted again under the same keys: written once");
    // The turns of the next exchange have keys of their own.
    call.part(5_000, PartIn::Played { epoch: 3, samples: u64::MAX });
    call.part(5_100, PartIn::Drained { epoch: 3 });
    let all: Vec<Option<Id>> = call.script.once.borrow().clone();
    assert_eq!(all.len(), 6, "{:?}", call.made());
    assert!(all[4].is_some() && all[5].is_some() && all[4] != all[5] && !first.contains(&all[4]) && !first.contains(&all[5]), "{all:?}");
    // Another call's first exchange shares no key with this one's.
    let mut other = Call::new(Script::default());
    other.acts.set(1_000);
    other.part(0, start());
    other.part(1_000, utterance(500));
    other.part(2_000, PartIn::Drained { epoch: 1 });
    assert!(!all.contains(&other.script.once.borrow()[0]));
}

// Reading line 11: a voice's id is the id of ONE provider, and the hub's walk chooses the offer. The offer that
// speaks is bound to the voice's provider and checked again before each clause; a sound another provider's offer
// made is never handed out. The old spine handed the id to whatever offer the walk chose.
#[test]
fn a_voice_speaks_only_through_an_offer_of_its_own_provider_checked_before_each_clause_and_no_sound_of_another_offer_is_handed_out() {
    let wanted = VoiceWanted { label: "narrator".into(), provider: Name::new("provider") };
    let say = |call: &Call| call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: Some(wanted.clone()) }).unwrap(), &[]);
    let voiced = |script: Script| Call::new(Script { voice: Some("provider-voice-0001"), ..script });
    // The offer the walk would start at is another provider's: nothing is sent to it.
    let elsewhere = voiced(Script { speaks: vec![("offer-elsewhere", "another-provider"), ("offer", "provider")], ..Script::default() });
    let refusal = say(&elsewhere).unwrap_err();
    assert_eq!(refusal.word, words::VOICE_NOT_BOUND);
    assert!(refusal.why.contains("offer-elsewhere") && refusal.why.contains("another-provider") && refusal.why.contains("in another voice"), "{refusal}");
    assert_eq!(elsewhere.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Offers], "no speech call was made");
    // No offer can speak at all: the same refusal.
    assert_eq!(say(&voiced(Script { speaks: Vec::new(), ..Script::default() })).unwrap_err().word, words::VOICE_NOT_BOUND);
    // The walk started at the voice's provider and failed over: another provider's offer served. Its sound is dropped.
    let failed_over = voiced(Script { speaks: vec![("offer", "provider"), ("offer-elsewhere", "another-provider")], served: "offer-elsewhere", ..Script::default() });
    let refusal = say(&failed_over).unwrap_err();
    assert!(refusal.word == words::VOICE_NOT_BOUND && refusal.why.contains("its sound is dropped"), "{refusal}");
    // A text said with no voice asked for is not bound to a provider: the hub is not asked.
    let plain = Call::new(Script { speaks: vec![("offer-elsewhere", "another-provider")], served: "offer-elsewhere", ..Script::default() });
    assert!(plain.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: None }).unwrap(), &[]).is_ok());
    assert_eq!(plain.made(), [Made::Speak { text: "hello there".into(), voice: None }]);
    // In a call the binding is checked again before EACH clause: the catalogue changes after the first clause,
    // and the second is never spoken.
    let mut call = voiced(Script::default());
    call.asks_for_more = false;
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted.clone()) }));
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::Sound { .. })), "{parts:?}");
    call.script.speaks = vec![("offer-elsewhere", "another-provider"), ("offer", "provider")];
    call.script.made.borrow_mut().clear();
    assert_eq!(call.part_heard_by(1_200, PartIn::More { epoch: 1 }, &[]).unwrap_err().word, words::VOICE_NOT_BOUND);
    assert_eq!(call.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Offers], "the second clause was not sent");
    // A reply whose voice cannot be bound at its start is stopped before its model is asked.
    let mut call = voiced(Script { speaks: vec![("offer-elsewhere", "another-provider")], ..Script::default() });
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted.clone()) }));
    assert_eq!(call.part_heard_by(1_000, utterance(500), &[]).unwrap_err().word, words::VOICE_NOT_BOUND);
    assert!(call.made().iter().all(|made| !matches!(made, Made::Reply { .. } | Made::Speak { .. })), "{:?}", call.made());
}

// The hub's names page, part 0a (a caller held first), and the rule of the landing that made a cover name its
// rows: each kind of call of the hub this body makes names the fill turn of the act's place, and no other call
// names a row.
#[test]
fn every_call_of_the_hub_names_the_fill_turn_of_the_acts_place_and_no_other_nested_call_names_a_row() {
    let mut call = Call::started(Script { stops: Some("no such word"), recall: Some((Mark::Full, "found")), ..Script::default() });
    call.part(1_000, utterance(500));
    call.part(1_900, PartIn::Played { epoch: 1, samples: u64::MAX });
    call.part(2_000, PartIn::Drained { epoch: 1 });
    let fill_turn = RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&Place::whole_world(id("home"))).unwrap());
    let named = call.script.named.borrow().clone();
    for hub in [names::MODEL_TRANSCRIBE, names::MODEL_GENERATE_UNKEPT, names::MODEL_SPEAK] {
        let binds: Vec<_> = named.iter().filter(|(verb, _)| verb == &hub).map(|(_, binds)| binds.clone()).collect();
        assert!(!binds.is_empty() && binds.iter().all(|binds| binds == &[fill_turn.clone()]), "{hub}: {binds:?}");
    }
    let others: BTreeSet<Name> = named.iter().filter(|(verb, binds)| !names::HUB_CALLS.contains(verb) && binds.is_empty()).map(|(verb, _)| verb.clone()).collect();
    assert_eq!(others, [names::EGRESS_JUDGE, names::RECALL_ASK, names::TALK_TURN_POST].into_iter().collect(), "{named:?}");
    assert!(named.iter().all(|(verb, binds)| names::HUB_CALLS.contains(verb) || binds.is_empty()));
}

// Reading line 23 (VOICE-I5 over parts): a listener's sound handed in in parts, before its end, is sound whose
// words are not known yet. The old spine counted it as speech and cut the reply at the sustained hold.
#[test]
fn a_listeners_sound_handed_in_in_parts_before_its_end_takes_the_floor_by_no_hold() {
    let mut call = Call::answering(Script { heard: vec!["what is the plan", "yeah yeah"], ..Script::default() });
    let second = PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: false };
    assert_eq!(call.part(3_000, second.clone()), (Vec::new(), None), "one second of sound not heard yet");
    assert_eq!(call.part(4_000, second), (Vec::new(), None), "two seconds: past voice.cut.sustained, and no cut");
    let (parts, word) = call.part(5_000, PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: true });
    assert_eq!((parts, word), (vec![PartOut::Heard { text: "yeah yeah".into() }], None), "its words are a listener's sound: nothing follows");
    // Words that are not a listener's sound still cut at the end of the sound that carried them.
    let mut call = Call::answering(Script::default());
    call.part(3_000, PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: false });
    let (parts, _) = call.part(4_000, PartIn::Sound { pcm: vec![0; RATE as usize * 2], stopped: true });
    assert_eq!(parts[..2], [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }, PartOut::Heard { text: "what is the plan".into() }]);
}

// Reading line 24: a reply whose model call ended CANCELLED is not spoken (a reply cut short by its length is:
// the test of FIX 7808 above).
#[test]
fn a_reply_whose_model_call_was_cancelled_is_not_spoken_and_the_part_is_refused() {
    let mut call = Call::started(Script { finish: Finish::Cancelled, ..Script::default() });
    let refusal = call.part_heard_by(1_000, utterance(500), &[]).unwrap_err();
    assert!(refusal.word == words::CALL_REFUSED && refusal.why.contains("cancelled"), "{refusal}");
    assert!(call.made().iter().all(|made| !matches!(made, Made::Speak { .. } | Made::Judge { .. })), "{:?}", call.made());
}

// Reading lines 19, 22 and 28, as the mends of lines 3 and 4 left them: a clause whose speech call is refused
// stays the next clause and nothing rendered before it is lost; a final that meets a reply still live is kept and
// answered by the next ended sound.
#[test]
fn a_clause_whose_speech_is_refused_stays_next_and_a_final_that_meets_a_live_reply_is_kept_for_the_next_ended_sound() {
    let mut call = Call::new(Script::default());
    call.asks_for_more = false;
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::Sound { sound, .. }) if sound.clause == 0), "{parts:?}");
    call.script.refuses = Some(names::MODEL_SPEAK);
    assert_eq!(call.part_heard_by(1_100, PartIn::More { epoch: 1 }, &[]).unwrap_err().word, words::CALL_REFUSED);
    call.script.refuses = None;
    let (parts, _) = call.part(1_200, PartIn::More { epoch: 1 });
    assert!(matches!(&parts[..], [PartOut::Sound { sound, .. }, PartOut::ReplyRendered { epoch: 1 }] if sound.clause == 1 && sound.pcm.len() == SECOND.len() * SAMPLES_A_BYTE * 2), "the same clause, once speech serves again: {parts:?}");
    // Fifty milliseconds of speech with words, under the cut hold, while the reply plays: told, not answered.
    let mut call = Call::answering(Script { heard: vec!["what is the plan", "and then what"], ..Script::default() });
    assert_eq!(call.part(2_000, utterance(50)).0, [PartOut::Heard { text: "and then what".into() }]);
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize / 10 }], "no reply replaces the one that plays");
    call.part(3_000, PartIn::Drained { epoch: 1 });
    call.script.made.borrow_mut().clear();
    let (parts, _) = call.part(3_100, PartIn::Sound { pcm: Vec::new(), stopped: true });
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 2 })), "{parts:?}");
    assert!(call.made().contains(&Made::Reply { messages: vec![(Role::User, "and then what".into())] }), "the kept words are answered: {:?}", call.made());
}

mod second_reading;
mod third_reading;

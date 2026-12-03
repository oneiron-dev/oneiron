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
        if verb == &names::MODEL_TRANSCRIBE_UNKEPT {
            let asked: CallAsked = postcard::from_bytes(&args).unwrap();
            let Part::Audio { data, .. } = &asked.messages[0].parts[0] else { panic!("a hearing call carries sound") };
            let nth = self.hears.replace(self.hears.get() + 1);
            made.push(Made::Hear { wav_bytes: base64::engine::general_purpose::STANDARD.decode(data).unwrap().len() });
            answered(vec![Part::Text { text: self.heard[nth % self.heard.len()].to_string(), signature: None }], Finish::Stop)
        } else if verb == &names::MODEL_GENERATE_UNKEPT {
            made.push(Made::Reply { messages: text_of(&postcard::from_bytes(&args).unwrap()) });
            answered(vec![Part::Text { text: self.reply.to_string(), signature: None }], self.finish.clone())
        } else if verb == &names::MODEL_SPEAK_UNKEPT {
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

mod floor;
mod keeping;
mod replies;
mod second_reading;
mod state;
mod third_reading;
mod turns;
mod voices;

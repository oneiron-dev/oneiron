//! The compiled body of the tag pack: the entry that hears turns (`tag.mark`), the job for one turn (`tag.pay`),
//! the job that arms what is missing (`tag.remark`), a person's `tag.turn` and `tag.forget`, and the two reads.
//!
//! A turn is in one of four states by the pack's own rows: it waits for a reading (`tag.armed`), it holds a
//! current observation (`tag.current`), it was read and shows no text (`tag.empty`), or it has no row.
//!
//! A body does not write: every entry answers output bytes and a batch. Both kinds of row are written with
//! Memory's move for a table row with sources, so the view gives them only to whoever reads every source, and an
//! erase of a source takes them. No row and no answer of a write holds a word of a turn.

use crate::check::{check_moved, check_span_order, kept, onto_shown};
use crate::declaration::{declaration, defaults};
use crate::forms::{
    Envelope, ForgetArgs, ForgetOutput, Freshness, MadeBy, Marked, Observation, Outcome, ReadArgs, ReadOutput, Reading, StatusArgs, StatusOutput, TurnArgs, TurnArmed,
    TurnObserved, TurnOutput,
};
use crate::input::{LABELS, Shown, WindowBounds, live_window};
use crate::slot::{Bind, CallAnsweredHead, CallAsked, CallKind, Message, NO_TAGGER_WORDS, OffersAsked, OffersShownHead, Part, Role, TagAnswer};
use crate::talk::{key_of_hex, read_turn, to_hex, turn_of_message};
use crate::{PACK, keys, kinds, theirs, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Filter, NewRecord, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeardChanges, HeardHow, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, armed_about, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub struct TagBody(Declaration);

/// The most turns one call of `tag.read` or `tag.status` may name. It keeps one call's work bounded (each turn
/// asked is read with its window); it is no policy, and a caller with more turns asks again.
pub const TURNS_ASKED_CEILING: usize = 4_096;

impl TagBody {
    pub fn new() -> TagBody {
        TagBody(declaration())
    }
}

impl Default for TagBody {
    fn default() -> TagBody {
        TagBody::new()
    }
}

/// The row an arming of `tag.pay` is about: which reading the turn waits for, since when, and for a second
/// reading the later turns the tagger is shown. Keys and a moment: no word of a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Armed {
    pub reading: Reading,
    pub armed_at: Moment,
    pub later: Vec<RowKey>,
}

/// Which observation is the current one of a turn: the key of its record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Current {
    pub record: RowKey,
}

/// The row of this pack about a turn: the turn's own key bytes in the pack's table.
pub fn own_key(kind: Name, turn: &RowKey) -> RowKey {
    RowKey::new(kind, turn.key.clone())
}

fn turn_of(own: &RowKey) -> RowKey {
    RowKey::new(TABLE_ENTITY, own.key.clone())
}

fn output<T: Serialize>(value: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() }
}

impl CompiledBody for TagBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let act = Act { decl: &self.0, cx, view, core };
        match name.as_str() {
            "tag.read" => act.read(act.args(name, input)?),
            "tag.status" => act.status(act.args(name, input)?),
            "tag.mark" => act.mark(HeardChanges::read(input)?),
            "tag.pay" => act.pay(input),
            "tag.remark" => act.remark(),
            "tag.turn" => act.turn(act.args(name, input)?),
            "tag.forget" => act.forget(act.args(name, input)?),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the tag pack has no entry named {name}"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One act: what the Gate handed the body for it.
struct Act<'a> {
    decl: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

impl Act<'_> {
    fn args<T: DeserializeOwned>(&self, verb: &Name, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.decl.verbs.iter().find(|each| each.name == *verb).expect("a verb of the declaration");
        let frame = read_input(decl, &self.cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }

    fn within_ceiling(&self, asked: usize) -> Result<(), Refusal> {
        if asked <= TURNS_ASKED_CEILING {
            return Ok(());
        }
        Err(Refusal::new(words::INPUT_UNREADABLE, format!("one call names at most {TURNS_ASKED_CEILING} turns (the ceiling of one call); {asked} were named")))
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|kind| kind.name == *name).expect("a kind of the declaration")
    }

    fn int(&self, key: &Name, default: i64) -> usize {
        usize::try_from(self.cx.settings.get(key).and_then(Value::as_int).unwrap_or(default)).unwrap_or(0)
    }

    fn on(&self) -> bool {
        self.cx.settings.get(&keys::ON).and_then(Value::as_bool).unwrap_or(true)
    }

    fn writer(&self) -> WriteContext {
        WriteContext { writer: Writer { id: self.cx.actor.id, class: WriterClass::Agent }, at: self.cx.at }
    }

    /// The fingerprint of the decode parameters in force: the label map and the window, as the old envelope's.
    /// The relation map is read at use and enters nothing: a new one needs no new reading.
    fn labels_hash(&self) -> Id {
        let value = |key: &Name| postcard::to_allocvec(&self.cx.settings.get(key)).expect("plain data");
        Id::of(LABELS, &[&value(&keys::LABELS), &value(&keys::CONTEXT)])
    }

    /// A map of texts in force, as `tag.read` answers it.
    fn text_map(&self, key: &Name) -> std::collections::BTreeMap<String, String> {
        let entries = self.cx.settings.get(key).and_then(Value::as_map).into_iter().flatten();
        entries.filter_map(|(label, names)| Some((label.clone(), names.as_text()?.to_string()))).collect()
    }

    /// The current observation of a turn, as this act's view gives it: the key of its record, its place, itself.
    fn observation(&self, turn: &RowKey) -> Option<(RowKey, Place, Observation)> {
        let current: Current = self.view.get(&own_key(kinds::CURRENT, turn))?.read_in_form().ok()?;
        let row = self.view.get(&current.record).filter(|row| row.kind == kinds::OBSERVATION)?;
        let observation = serde_json::from_str(&row.read::<RecordBody>()?.text).ok()?;
        Some((current.record, row.place, observation))
    }

    /// The turn a key asked of `tag.read` names: a turn's own key, or the key of an observation as it was heard.
    fn turn_asked(&self, key: RowKey) -> Option<RowKey> {
        if key.table != TABLE_RECORD {
            return Some(key);
        }
        let row = self.view.get(&key).filter(|row| row.kind == kinds::OBSERVATION)?;
        key_of_hex(row.read::<RecordBody>()?.fields.get("turn")?)
    }

    /// Takes the current observation of a turn out of the reads, with the row that names it.
    fn retire(&self, turn: &RowKey) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        if let Some((record, ..)) = self.observation(turn) {
            batch = self.core.memory().archive(self.view, &self.writer(), &record)?;
        }
        Ok(self.without(batch, kinds::CURRENT, turn))
    }

    /// `batch`, which also deletes the pack's row of `kind` about `turn` when this act's view gives one.
    fn without(&self, batch: Batch, kind: Name, turn: &RowKey) -> Batch {
        let key = own_key(kind, turn);
        if self.view.get(&key).is_some() { batch.delete(key) } else { batch }
    }

    fn armed(&self, turn: &RowKey) -> Option<Armed> {
        self.view.get(&own_key(kinds::ARMED, turn))?.read_in_form().ok()
    }

    /// What a reading of `turn` shows the tagger now: the turn, the live window of earlier talk (the turns before
    /// it are walked nearest first, `tag.context` of them at most) and the later turns of a second reading.
    /// `None` for a turn that is gone, not shown to this act, or has no text.
    fn shown(&self, turn: &RowKey, later: &[RowKey], with_window: bool) -> Option<Shown> {
        let memory = self.core.memory();
        let seen = read_turn(self.view, memory, turn, usize::MAX)?;
        let tokens = if with_window { self.int(&keys::CONTEXT, defaults::CONTEXT) } else { 0 };
        let bounds = WindowBounds { tokens, messages_per_turn: self.int(&keys::CONTEXT_MESSAGES_PER_TURN, defaults::CONTEXT_MESSAGES_PER_TURN) };
        let mut next = seen.follows.clone();
        let earlier = std::iter::from_fn(|| {
            let turn = read_turn(self.view, memory, next.as_ref()?, bounds.messages_per_turn)?;
            next = turn.follows.clone();
            Some(turn)
        });
        let context = live_window(earlier.take(bounds.tokens), bounds);
        let following = later.iter().filter_map(|key| read_turn(self.view, memory, key, bounds.messages_per_turn)).filter(|turn| !turn.messages.is_empty());
        Shown::of(seen, context, following.collect())
    }

    /// Asks the tag slot. `Ok(Err(held))`: the inner act waits for a person, and so does this one.
    fn ask_tagger(&self, shown: &Shown, nobody_waits: bool) -> Result<Result<(String, TagAnswer), HeldAct>, Refusal> {
        let text = serde_json::to_string(&shown.request).expect("plain data");
        let asked = CallAsked {
            bind: Bind::Purpose(theirs::TAG_PURPOSE.to_string()),
            messages: vec![Message { role: Role::User, parts: vec![Part::Text { text, signature: None }] }],
            tools: Vec::new(),
            params: Default::default(),
            schema: None,
            deadline: None,
            nobody_waits,
            voice: None,
        };
        let unread = || Refusal::new(words::OUTPUT_REFUSED, "the answer of model.tag does not read as the tag slot's answer; nothing was saved");
        match self.core.call_verb(&theirs::MODEL_TAG, &ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode()) {
            InnerCall::Done(bytes) => {
                let (head, _) = postcard::take_from_bytes::<CallAnsweredHead>(&bytes).map_err(|_| unread())?;
                let Some(Part::Text { text, .. }) = head.parts.first() else { return Err(unread()) };
                Ok(Ok((head.served_model, serde_json::from_str(text).map_err(|_| unread())?)))
            }
            InnerCall::Held(held) => Ok(Err(held)),
            InnerCall::DoneNotAtHand(_) => Err(Refusal::new(words::TAGGER_REFUSED, "the tagger answered an earlier run of this act and its answer is not at hand; the turn stays armed")),
            InnerCall::Refused(refusal) if NO_TAGGER_WORDS.contains(&refusal.word.as_str()) => {
                Err(Refusal::new(words::NO_TAGGER_HERE, format!("no tagger serves the tag slot on this machine ({}); the turn stays armed", refusal.word)))
            }
            InnerCall::Refused(refusal) => Err(Refusal::new(words::TAGGER_REFUSED, format!("model.tag refused ({}); nothing was saved and the turn stays armed", refusal.word))),
        }
    }

    /// The model the tag slot would be served by now, when `model.offers` says one.
    fn tagger_now(&self) -> Option<String> {
        let asked = OffersAsked { bind: Bind::Purpose(theirs::TAG_PURPOSE.to_string()), kind: CallKind::Tag };
        let input = ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode();
        let InnerCall::Done(bytes) = self.core.call_verb(&theirs::MODEL_OFFERS, &input) else { return None };
        let (head, _) = postcard::take_from_bytes::<OffersShownHead>(&bytes).ok()?;
        head.able.into_iter().next().map(|offer| offer.model)
    }

    /// Checks an answer and saves it as the turn's one observation, replacing the old one whole; a turn that
    /// already holds an observation under the same envelope is left as it is. The reading is then done: the row
    /// its arming was about goes, and the arming with it.
    fn save(&self, shown: &Shown, reading: Reading, made_by: MadeBy, model: String, answer: &TagAnswer, in_order: bool) -> Result<Answer, Refusal> {
        let label_max = self.int(&keys::LABEL_MAX_BYTES, defaults::LABEL_MAX_BYTES);
        // The order rule first, where the spans were made: spans moved from another order were asked it there.
        let ordered = if in_order { check_span_order(answer) } else { Ok(()) };
        ordered.and_then(|()| check_moved(shown, answer, label_max)).map_err(|fault| {
            Refusal::new(words::OUTPUT_REFUSED, format!("the tagger's answer breaks a rule of its form ({fault:?}; a label is at most {} = {label_max} bytes); nothing was saved", keys::LABEL_MAX_BYTES))
        })?;
        let turn = &shown.turn.key;
        let held = self.observation(turn).map(|(_, _, held)| held);
        let text_hash = (reading == Reading::Second).then_some(shown.text_hash);
        let envelope = Envelope { input_hash: shown.hash, text_hash, reading, made_by, model, stack: answer.stack_sha16.clone(), labels_hash: self.labels_hash() };
        let mut batch = Batch::new();
        let outcome = if held.as_ref().is_some_and(|held| held.envelope == envelope) {
            Outcome::Unchanged
        } else {
            let (mentions, relations, mood, context_links, speaker_links) = kept(shown, answer, held.and_then(|held| held.mood.whole));
            let messages = shown.turn.messages.iter().map(|message| message.key.clone()).collect();
            let observation = Observation { envelope, mentions, relations, mood, context_links, speaker_links, observed_at: self.cx.at, messages };
            let memory = self.core.memory();
            // The observation it replaces leaves the reads in this commit; the new one is a record of this act.
            batch = self.retire(turn)?;
            let new = NewRecord {
                place: shown.turn.place,
                text: serde_json::to_string(&observation).expect("plain data"),
                fields: [("turn".to_string(), to_hex(&turn.key))].into_iter().collect(),
                source: Source::Inferred,
                level: shown.level(),
                written_from: shown.sources(),
                origin: self.cx.act.to_stored().to_vec(),
            };
            let (record, put) = memory.put_record(self.view, self.kind(&kinds::OBSERVATION), &self.writer(), new)?;
            let current = Draft::in_form(own_key(kinds::CURRENT, turn), kinds::CURRENT, shown.turn.place, &Current { record: record_key(record) }).expect("plain data");
            // The row that names it is written from the turn alone: a key, read by the turn's readers, while the
            // record keeps its own readers (every source). It must outlive an erase of other talk the tagger was
            // shown: Memory lets no row be made again at an erased key, and the turn is read again then.
            batch = batch.and(put).and(memory.put_table_row(self.view, self.kind(&kinds::CURRENT), &self.writer(), current, std::slice::from_ref(turn))?);
            Outcome::Saved
        };
        let done = output(&TurnOutput { turn: turn.clone(), outcome, mentions: answer.spans.len() as u32 }, self.without(batch, kinds::ARMED, turn));
        Ok(if outcome == Outcome::Saved { done.ending_in(words::SAVED) } else { done })
    }

    /// A turn that is gone or shows no text owes nothing: its observation leaves the reads and nothing waits for
    /// it. A turn that stands with no text gets the row that says so, once: `tag.remark` then passes it over,
    /// and the row goes when the turn is written again ([`Act::arm`]) or with the turn.
    fn owes_nothing(&self, turn: &RowKey) -> Result<Answer, Refusal> {
        let mut batch = self.without(self.retire(turn)?, kinds::ARMED, turn);
        let empty = own_key(kinds::EMPTY, turn);
        match (read_turn(self.view, self.core.memory(), turn, 0), self.view.get(&empty).is_some()) {
            (Some(seen), false) => {
                let draft = Draft::in_form(empty, kinds::EMPTY, seen.place, &()).expect("plain data");
                batch = batch.and(self.core.memory().put_table_row(self.view, self.kind(&kinds::EMPTY), &self.writer(), draft, std::slice::from_ref(turn))?);
            }
            (None, true) => batch = batch.delete(empty),
            _ => {}
        }
        Ok(output(&TurnOutput { turn: turn.clone(), outcome: Outcome::OwesNothing, mentions: 0 }, batch))
    }

    /// One reading of one turn by the tag slot's model.
    fn read_by_tagger(&self, turn: &RowKey, nobody_waits: bool) -> Result<Answer, Refusal> {
        let armed = self.armed(turn);
        let (reading, later) = armed.map_or((Reading::First, Vec::new()), |armed| (armed.reading, armed.later));
        let Some(shown) = self.shown(turn, &later, true) else { return self.owes_nothing(turn) };
        match self.ask_tagger(&shown, nobody_waits)? {
            Ok((model, answer)) => self.save(&shown, reading, MadeBy::Tagger, model, &answer, true),
            Err(held) => Ok(Answer::waiting_on(held)),
        }
    }

    /// `tag.pay`: the job's firing for one armed turn, at the turn's place. Only the core's firing is taken: a
    /// person tags a turn with `tag.turn`.
    fn pay(&self, input: &[u8]) -> Result<Answer, Refusal> {
        if !self.cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "tag.pay is the entry of the pack's own job; a person tags a turn with tag.turn"));
        }
        let turn = turn_of(&armed_about(input)?);
        if self.armed(&turn).is_none() {
            // The row this firing was armed about is gone (the turn was tagged by hand, forgotten or erased
            // while the firing waited): nothing is owed, no row is written and none is removed.
            return Ok(output(&TurnOutput { turn, outcome: Outcome::OwesNothing, mentions: 0 }, Batch::new()));
        }
        self.read_by_tagger(&turn, true)
    }

    /// `tag.turn`: a person tags one turn now, at the call's place; held tags land with no model call, checked
    /// against the turn's own text exactly as a model's answer is. As in the old `tagging/held.rs`, held tags
    /// land only on a turn that is owed a reading, and never over an observation a tagger made. The name they
    /// give for their maker is the caller's word: who landed them is the record's writer, the proved actor.
    fn turn(&self, args: TurnArgs) -> Result<Answer, Refusal> {
        let seen = read_turn(self.view, self.core.memory(), &args.turn, 0).filter(|turn| turn.place.is_inside(&self.cx.place));
        if seen.is_none() {
            return Err(Refusal::new(words::NO_SUCH_TURN, "no turn with that key is shown to you at this place"));
        }
        let Some(held) = args.held else { return self.read_by_tagger(&args.turn, false) };
        let by_a_tagger = self.observation(&args.turn).is_some_and(|(_, _, held)| held.envelope.made_by == MadeBy::Tagger);
        if self.armed(&args.turn).is_none() || by_a_tagger {
            return Err(Refusal::new(words::HELD_NOT_OWED, "held tags land only on a turn that waits for a reading (tag.status lists it) and holds no observation a tagger made; nothing was saved"));
        }
        let Some(shown) = self.shown(&args.turn, &[], false) else { return self.owes_nothing(&args.turn) };
        let refused = |why: String| Refusal::new(words::OUTPUT_REFUSED, format!("{why}; nothing was saved"));
        let answer: TagAnswer = serde_json::from_str(&held.answer).map_err(|_| refused("the held tags do not read as the tag slot's answer".into()))?;
        let Some(sent) = held.sent else { return self.save(&shown, Reading::First, MadeBy::Held, held.model, &answer, true) };
        // Tags read in another order of messages: the order rule holds there; then they are moved onto the turn's.
        check_span_order(&answer).map_err(|fault| refused(format!("the held tags break a rule of their form ({fault:?})")))?;
        let sent: Vec<(String, &str)> = sent.iter().map(|each| (to_hex(&each.message.key), each.text.as_str())).collect();
        let moved = onto_shown(&shown, &sent, &answer).map_err(|unread| Refusal::new(words::HELD_TEXT_UNREAD, format!("the held tags were not read from the text the turn shows ({unread:?}); nothing was saved")))?;
        self.save(&shown, Reading::First, MadeBy::Held, held.model, &moved, false)
    }

    /// `tag.forget`: takes a turn's observation out of the reads and drops the row its arming is about.
    fn forget(&self, args: ForgetArgs) -> Result<Answer, Refusal> {
        let inside = |kind: Name| self.view.get(&own_key(kind, &args.turn)).is_some_and(|row| row.place.is_inside(&self.cx.place));
        let mut batch = if inside(kinds::CURRENT) { self.retire(&args.turn)? } else { Batch::new() };
        if inside(kinds::ARMED) {
            batch = batch.delete(own_key(kinds::ARMED, &args.turn));
        }
        Ok(output(&ForgetOutput { turn: args.turn, dropped: !batch.is_empty() }, batch))
    }

    /// Puts the row an arming is about and, for a turn that does not wait yet, arms `tag.pay` for it, due at
    /// once. A turn that already waits keeps its arming and only its row is written again: the firing that is on
    /// its way reads the row and the turn as they are when it runs. (Arming a row again while a firing for it
    /// waits for a person leaves the job unable to fire for that row for good: request TAG-N7. No entry of the
    /// pack arms a waiting turn again.) The row that said the turn shows no text goes: it is written again.
    fn arm(&self, answer: Answer, turn: &RowKey, place: Place, reading: Reading, later: Vec<RowKey>) -> Result<Answer, Refusal> {
        let key = own_key(kinds::ARMED, turn);
        let waits = self.armed(turn);
        let armed_at = waits.as_ref().map_or(self.cx.at, |waits| waits.armed_at);
        let draft = Draft::in_form(key.clone(), kinds::ARMED, place, &Armed { reading, armed_at, later }).expect("plain data");
        let put = self.core.memory().put_table_row(self.view, self.kind(&kinds::ARMED), &self.writer(), draft, std::slice::from_ref(turn))?;
        let answer = Answer { batch: self.without(answer.batch.and(put), kinds::EMPTY, turn), ..answer };
        Ok(if waits.is_some() { answer } else { answer.arming(verbs::PAY, key, self.cx.at) })
    }

    /// `tag.mark`: the entry that hears turns and messages. A new or changed turn of a vault that is on is armed
    /// for a first reading; a new turn makes the turn `tag.again_after` turns before it due for its second
    /// reading, once. A turn that is erased, archived or no longer shown has its rows dropped. When talk was
    /// erased or deleted, the observations that were shown it went with it: the turns left with none are armed
    /// in this same pass (FIX 11314 of the old `tagging/tags.rs`). It refuses nothing of a stretch: a change it
    /// cannot read is passed over, so the stretch is acknowledged.
    fn mark(&self, heard: HeardChanges) -> Result<Answer, Refusal> {
        let memory = self.core.memory();
        let again_after = self.int(&keys::AGAIN_AFTER, defaults::AGAIN_AFTER);
        let mut arm: Vec<(RowKey, Place, Reading, Vec<RowKey>)> = Vec::new();
        let mut answer = Answer::default();
        let mut marked = Marked::default();
        let mut talk_went = false;
        for change in &heard.changes {
            talk_went |= change.how == HeardHow::Erased;
            let turn = if change.kind == theirs::MESSAGE { turn_of_message(self.view, &change.key) } else { Some(change.key.clone()) };
            let Some(turn) = turn else { continue };
            // A turn that was archived or erased owes nothing. Any change of a message is a change of its turn's
            // text: the turn, when it still reads, is read again.
            let gone = change.kind == theirs::TURN && !matches!(change.how, HeardHow::Written | HeardHow::Changed);
            let Some(seen) = read_turn(self.view, memory, &turn, 0).filter(|_| !gone) else {
                // A row this act cannot take out is passed over: the stretch is acknowledged all the same.
                let dropped = self.owes_nothing(&turn).map(|answer| answer.batch).unwrap_or_default();
                marked.dropped += u32::from(!dropped.is_empty());
                answer.batch = answer.batch.and(dropped);
                continue;
            };
            if !self.on() {
                continue;
            }
            if !arm.iter().any(|(armed, ..)| *armed == turn) {
                // An edit keeps the reading the turn already waits for.
                let (reading, later) = self.armed(&turn).map_or((Reading::First, Vec::new()), |armed| (armed.reading, armed.later));
                arm.push((turn.clone(), seen.place, reading, later));
            }
            if change.kind == theirs::TURN && change.how == HeardHow::Written && again_after > 0 {
                // Walk back `again_after` turns: the turn found there has that many later turns now.
                let mut later = vec![turn.clone()];
                let mut at = seen.follows.clone().and_then(|key| read_turn(self.view, memory, &key, 0));
                while let Some(earlier) = at.take() {
                    if later.len() == again_after {
                        let read_twice = self.observation(&earlier.key).is_some_and(|(_, _, held)| held.envelope.reading == Reading::Second);
                        if !read_twice {
                            arm.retain(|(armed, ..)| *armed != earlier.key);
                            arm.push((earlier.key, earlier.place, Reading::Second, later));
                        }
                        break;
                    }
                    later.insert(0, earlier.key.clone());
                    at = earlier.follows.and_then(|key| read_turn(self.view, memory, &key, 0));
                }
            }
        }
        if talk_went && self.on() {
            let armed_here: Vec<RowKey> = arm.iter().map(|(turn, ..)| turn.clone()).collect();
            arm.extend(self.missing(None, &mut marked, &armed_here).into_iter().map(|(turn, place)| (turn, place, Reading::First, Vec::new())));
        }
        marked.armed = arm.len() as u32;
        for (turn, place, reading, later) in arm {
            answer = self.arm(answer, &turn, place, reading, later)?;
        }
        Ok(Answer { output: postcard::to_allocvec(&marked).expect("plain data"), ..answer })
    }

    /// The turns that have no current observation and no row of the pack's: `tag.remark.turns_per_run` of them
    /// at most, the rest at a later pass. A turn that lacks one and already waits is left as it is and counted
    /// (the old sweep: "a turn already owed a pass is left as it is"); a turn that was read and shows no text,
    /// and one of `armed_here`, is passed over. With `tagger`, the model that serves the tag slot now, an
    /// observation that model did not make is not current: held tags are no reading of it, whatever they name.
    fn missing(&self, tagger: Option<String>, marked: &mut Marked, armed_here: &[RowKey]) -> Vec<(RowKey, Place)> {
        let own = self.cx.is_own_act_of(&PACK);
        let limit = self.int(&keys::REMARK_TURNS_PER_RUN, defaults::REMARK_TURNS_PER_RUN);
        let labels = self.labels_hash();
        let mut missing = Vec::new();
        for seen in self.core.memory().read_rows(self.view, &TABLE_ENTITY, &Filter { kinds: vec![theirs::TURN], ..Filter::default() }, 0) {
            if missing.len() == limit {
                break;
            }
            // A call by hand is cut to the call's place.
            let passed_over = armed_here.contains(&seen.key) || self.view.get(&own_key(kinds::EMPTY, &seen.key)).is_some();
            if passed_over || !(own || seen.row.place.is_inside(&self.cx.place)) {
                continue;
            }
            let current = self.observation(&seen.key).is_some_and(|(_, _, held)| {
                let by_this_tagger = tagger.as_ref().is_none_or(|now| held.envelope.made_by == MadeBy::Tagger && *now == held.envelope.model);
                held.envelope.labels_hash == labels && by_this_tagger
            });
            if current {
                continue;
            }
            if self.armed(&seen.key).is_some() { marked.waiting += 1 } else { missing.push((seen.key, seen.row.place)) }
        }
        missing
    }

    /// `tag.remark`: arms the turns whose observation is missing, or was made under another label map or by
    /// another tagger than the tag slot's now ([`Act::missing`]). It arms ONLY a turn that has no row: a turn
    /// that waits is counted in the answer and left alone, since its firing may wait for a person.
    fn remark(&self) -> Result<Answer, Refusal> {
        let mut answer = Answer::default();
        let mut marked = Marked::default();
        if self.on() {
            for (turn, place) in self.missing(self.tagger_now(), &mut marked, &[]) {
                answer = self.arm(answer, &turn, place, Reading::First, Vec::new())?;
                marked.armed += 1;
            }
        }
        Ok(Answer { output: postcard::to_allocvec(&marked).expect("plain data"), ..answer })
    }

    /// `tag.read`: the observations of the asked turns that the view gives this caller at the call's place. One
    /// whose input no longer matches what the turn reads as now is answered as stale, never withheld for it.
    fn read(&self, args: ReadArgs) -> Result<Answer, Refusal> {
        self.within_ceiling(args.turns.len())?;
        let mut turns = Vec::new();
        for asked in args.turns {
            let Some(turn) = self.turn_asked(asked) else { continue };
            let Some((_, place, observation)) = self.observation(&turn) else { continue };
            // An observation is answered while the text it was read from reads: its turn and every message the
            // tagger read are still given to this act.
            let reads = std::iter::once(&turn).chain(&observation.messages).all(|key| self.view.get(key).is_some());
            if !reads || !place.is_inside(&self.cx.place) {
                continue;
            }
            let state = if self.is_current(&turn, &observation.envelope) { Freshness::Current } else { Freshness::Stale };
            turns.push(TurnObserved { turn, state, observation });
        }
        let stale = turns.iter().any(|each| each.state == Freshness::Stale);
        let shown = output(&ReadOutput { turns, labels: self.text_map(&keys::LABELS), relations: self.text_map(&keys::RELATIONS) }, Batch::new());
        Ok(if stale { shown.ending_in(words::STALE) } else { shown })
    }

    /// Current when the envelope names the input the turn reads as now, with or without its window, or, for a
    /// reading that was shown later turns, the turn's own text now. A turn that reads gone or empty is stale.
    fn is_current(&self, turn: &RowKey, envelope: &Envelope) -> bool {
        self.shown(turn, &[], true).is_some_and(|now| envelope.input_hash == now.hash || envelope.input_hash == now.text_hash || envelope.text_hash == Some(now.text_hash))
    }

    /// `tag.status`: the turns that wait for a reading on this machine, of those the view gives this caller.
    fn status(&self, args: StatusArgs) -> Result<Answer, Refusal> {
        self.within_ceiling(args.turns.len())?;
        let keys: Vec<RowKey> = if args.turns.is_empty() {
            self.view.scan(&kinds::ARMED, &[]).into_iter().map(|(key, _)| RowKey::new(TABLE_ENTITY, key)).collect()
        } else {
            args.turns
        };
        let armed = keys.into_iter().filter_map(|turn| {
            let row = self.view.get(&own_key(kinds::ARMED, &turn)).filter(|row| row.place.is_inside(&self.cx.place))?;
            let armed: Armed = row.read_in_form().ok()?;
            Some(TurnArmed { turn, reading: armed.reading, armed_at: armed.armed_at })
        });
        Ok(output(&StatusOutput { armed: armed.collect() }, Batch::new()))
    }
}

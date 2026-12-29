//! The compiled body of the tag pack: the entry that hears turns (`tag.mark`), the job for one turn (`tag.pay`),
//! the job that arms what is missing (`tag.remark`), a person's `tag.turn` and `tag.forget`, and the two reads.
//!
//! A turn is in one of four states by the pack's own rows: a reading is owed it (`tag.armed`: a firing is on its
//! way, or its reading was refused and the sweep arms it again), it holds a current observation (`tag.current`),
//! the pack's own job passes it over (`tag.passed_over`: no text, forgotten, or declined), or it has no row.
//!
//! A body does not write: every entry answers output bytes and a batch. Both kinds of row are written with
//! Memory's move for a table row with sources, so the view gives them only to whoever reads every source, and an
//! erase of a source takes them. No row and no answer of a write holds a word of a turn.

use crate::check::{check_moved, check_span_order, kept, onto_shown};
use crate::declaration::{declaration, declaration_beside_keeper, defaults};
use crate::forms::{
    observation_origin, Envelope, ForgetArgs, ForgetOutput, Freshness, MadeBy, Marked, Observation, Outcome, ReadArgs, ReadOutput, Reading, StatusArgs, StatusOutput, TurnArgs, TurnArmed,
    TurnObserved, TurnOutput,
};
use crate::input::{LABELS, Shown, WindowBounds, live_window};
use crate::slot::{
    Bind, CallAnswered, CallAsked, CallKind, Message, NO_TAGGER_WORDS, OffersAsked, OffersShown,
    Part, Role, TagAnswer,
};
use crate::talk::keeper::{self, Labels};
use crate::talk::{TurnSeen, bytes_of_hex, read_turn, to_hex, turn_at, turn_of_message};
use crate::{PACK, keys, kinds, theirs, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::memory::{Filter, NewRecord, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeardChanges, HeardHow, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, armed_about, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub struct TagBody(Declaration);

/// The most turns one call of `tag.read` or `tag.status` may name. It keeps one call's work bounded (each turn
/// asked is read with its window); it is no policy, and a caller with more turns asks again.
pub const TURNS_ASKED_CEILING: usize = 4_096;

impl TagBody {
    pub fn new() -> TagBody {
        TagBody(declaration())
    }

    /// The body of [`declaration_beside_keeper`].
    pub fn beside_keeper() -> TagBody {
        TagBody(declaration_beside_keeper())
    }
}

impl Default for TagBody {
    fn default() -> TagBody {
        TagBody::new()
    }
}

/// The row an arming of `tag.pay` is about: which reading the turn waits for, since when, for a second reading
/// the later turns the tagger is shown, and whether the reading is still owed. Keys, a moment and a state: no
/// word of a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Armed {
    pub reading: Reading,
    pub armed_at: Moment,
    pub later: Vec<RowKey>,
    #[serde(default, skip_serializing_if = "ArmedState::is_owed")]
    pub state: ArmedState,
}

/// Whether the reading an arming is about is still owed. The row stands for as long as its firing is on its way
/// or waits for a person, and ONLY the firing takes it away: a key armed again under a waiting firing never
/// fires again (request TAG-N7). Every other verb that ends what the turn is owed marks the row, and the firing
/// ends by the mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArmedState {
    #[default]
    Owed,
    /// A person's `tag.turn` read the turn or landed held tags.
    TaggedByHand,
    /// A person's `tag.forget` disarmed it.
    Forgotten,
    /// The turn showed no text.
    NothingToRead,
    /// The firing ended with no reading: its answer was refused for good, or `tag.on` was off when it ran. NO
    /// firing is on its way for this row: the reading is still owed, `tag.remark` arms the row again as a new
    /// act, and any other verb that ends what the turn is owed takes the row away itself.
    ReadingRefused,
}

impl ArmedState {
    fn is_owed(&self) -> bool {
        *self == ArmedState::Owed
    }

    /// A reading is still owed: by the firing that is on its way, or by the sweep that arms a refused one again.
    fn owes(&self) -> bool {
        matches!(self, ArmedState::Owed | ArmedState::ReadingRefused)
    }
}

/// Why the pack's own job passes a turn over (the body of a row `tag.passed_over`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassedOver {
    NoText,
    Forgotten,
    /// The Owner said no to the firing's call of the tag slot: a no is a no, and the job asks him no more.
    Declined,
}

/// A reading that saved nothing, and how a firing ends by it.
struct Unsaved {
    refusal: Refusal,
    ends: Ends,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ends {
    /// A later try of the same act can pass: the try is refused and taken again after the back-off.
    TriedAgain,
    /// Every later try of the same act would end the same way, since a try taken again is handed the answer its
    /// inner act already has (request TAG-N2). The firing ends DONE in the word `tag.reading_refused` and leaves
    /// its row as [`ArmedState::ReadingRefused`]; `tag.remark` arms the row again as a new act.
    ForGood,
    /// The Owner said no to the act's call of the tag slot. The firing ends done and the turn is passed over.
    Declined,
}

impl From<Refusal> for Unsaved {
    fn from(refusal: Refusal) -> Unsaved {
        Unsaved { refusal, ends: Ends::TriedAgain }
    }
}

/// The Gate's words for an inner call whose request is not the one its act asked before (a turn edited while its
/// reading waited for a person): every try of that act is refused it. The first is the word of a verb call, the
/// second the word a fill hands the same refusal on as.
const REQUEST_CHANGED_WORDS: [&str; 2] = ["gate.call_id_reused", "gate.fill_changed"];

/// The Gate's word for a held inner act whose ask the Owner answered with a no.
const ASK_DENIED_WORD: &str = "gate.ask_denied";

/// Which observation is the current one of a turn: the key of its record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Current {
    pub record: RowKey,
    /// The number of that observation among a keeper's turn's ([`crate::forms::observation_key`]). The row of such a
    /// turn stands for as long as the turn, also while no observation does, so that no number is used twice.
    #[serde(default, skip_serializing_if = "is_first")]
    pub made: u64,
}

fn is_first(made: &u64) -> bool {
    *made == 0
}

/// The row of this pack about a turn: the turn's own key bytes in the pack's table.
pub fn own_key(kind: Name, turn: &RowKey) -> RowKey {
    RowKey::new(kind, turn.key.clone())
}

fn turn_of(own: &RowKey) -> RowKey {
    turn_at(own.key.clone())
}

fn output<T: Serialize>(value: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() }
}

impl CompiledBody for TagBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let act = Act { decl: &self.0, cx, view, core, firing: name.as_str() == "tag.pay" };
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

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            format!("the tagging pack declares no hook {hook}"),
        ))
    }
}

/// One act: what the Gate handed the body for it.
struct Act<'a> {
    decl: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    /// This act is the entry of the job for one turn (`tag.pay`): the one entry that takes a row `tag.armed` away.
    firing: bool,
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

    /// The longest label an answer may hold, in bytes: `tag.label.max_bytes`, any length while it is not set.
    fn label_max(&self) -> usize {
        match self.cx.settings.get(&keys::LABEL_MAX_BYTES) {
            None | Some(Value::Absent) => usize::MAX,
            Some(most) => most
                .as_int()
                .and_then(|most| usize::try_from(most).ok())
                .unwrap_or(0),
        }
    }

    fn on(&self) -> bool {
        self.cx.settings.get(&keys::ON).and_then(Value::as_bool).unwrap_or(true)
    }

    fn writer(&self) -> WriteContext {
        WriteContext {
            writer: self.core.memory().writer().unwrap_or(Writer {
                id: self.cx.actor.id,
                class: WriterClass::Agent,
            }),
            at: self.cx.at,
        }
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

    /// One turn as this act's view gives it: the keeper's, whose labels go to `labels`, or an older one.
    fn turn_seen(&self, turn: &RowKey, at_most: usize, labels: &mut Labels) -> Option<TurnSeen> {
        if turn.table == TABLE_TURN {
            return keeper::read(self.view, self.core, turn, at_most, labels);
        }
        read_turn(self.view, self.core.memory(), turn, at_most)
    }

    /// The turn without its text: that it stands and is shown, where, and which turn it follows.
    fn stands(&self, turn: &RowKey) -> Option<TurnSeen> {
        self.turn_seen(turn, 0, &mut Labels::default())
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
        bytes_of_hex(row.read::<RecordBody>()?.fields.get("turn")?).map(turn_at)
    }

    /// Takes the current observation of a turn out of the reads, with the row that names it. The row of a turn of the
    /// keeper's stands: it says which number comes next ([`Current::made`]).
    fn retire(&self, turn: &RowKey) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        if let Some((record, ..)) = self.observation(turn) {
            batch = self.core.memory().archive(self.view, &self.writer(), &record)?;
        }
        Ok(if turn.table == TABLE_TURN { batch } else { self.without(batch, kinds::CURRENT, turn) })
    }

    /// `batch`, which also deletes the pack's row of `kind` about `turn` when this act's view gives one.
    fn without(&self, batch: Batch, kind: Name, turn: &RowKey) -> Batch {
        let key = own_key(kind, turn);
        if self.view.get(&key).is_some() { batch.delete(key) } else { batch }
    }

    fn armed(&self, turn: &RowKey) -> Option<Armed> {
        self.view.get(&own_key(kinds::ARMED, turn))?.read_in_form().ok()
    }

    /// The act stands outside the place of a turn of the keeper's: there the core gives a pack's scan none of its
    /// messages, and a turn that reads empty is not known to be.
    fn outside(&self, turn: &RowKey) -> bool {
        let row = (turn.table == TABLE_TURN).then(|| self.view.get(turn)).flatten();
        row.is_some_and(|row| !self.cx.place.is_inside(&row.place))
    }

    /// The turn waits for a reading: its row stands and no verb ended what it is owed.
    fn owed(&self, turn: &RowKey) -> bool {
        self.armed(turn).is_some_and(|armed| armed.state.owes())
    }

    /// The turn's reading was refused for good: its row stands and no firing is on its way for it.
    fn refused(&self, turn: &RowKey) -> bool {
        self.armed(turn).is_some_and(|armed| armed.state == ArmedState::ReadingRefused)
    }

    fn passed_over(&self, turn: &RowKey) -> bool {
        self.view.get(&own_key(kinds::PASSED_OVER, turn)).is_some()
    }

    /// `batch`, which also ends what the row of the turn's arming is owed: the firing takes its own row away,
    /// and so does any verb for a row no firing is on its way for (a refused reading); any other verb marks the
    /// row with what it did and leaves it to the firing (see [`ArmedState`]).
    fn settled(&self, batch: Batch, turn: &RowKey, state: ArmedState) -> Result<Batch, Refusal> {
        if self.firing || self.refused(turn) {
            return Ok(self.without(batch, kinds::ARMED, turn));
        }
        Ok(batch.and(self.marked(turn, state)?))
    }

    /// A batch that writes the row of the turn's arming again with `state`, the rest as it stands.
    fn marked(&self, turn: &RowKey, state: ArmedState) -> Result<Batch, Refusal> {
        let key = own_key(kinds::ARMED, turn);
        let Some((place, armed)) = self.view.get(&key).and_then(|row| Some((row.place, row.read_in_form::<Armed>().ok()?))) else { return Ok(Batch::new()) };
        let draft = Draft::in_form(key, kinds::ARMED, place, &Armed { state, ..armed }).expect("plain data");
        self.core.memory().put_table_row(self.view, self.kind(&kinds::ARMED), &self.writer(), draft, std::slice::from_ref(turn))
    }

    /// `batch`, which also writes the row that keeps the pack's own job from the turn, where none stands.
    fn pass_over(&self, batch: Batch, turn: &RowKey, place: Place, why: PassedOver) -> Result<Batch, Refusal> {
        if self.passed_over(turn) {
            return Ok(batch);
        }
        let draft = Draft::in_form(own_key(kinds::PASSED_OVER, turn), kinds::PASSED_OVER, place, &why).expect("plain data");
        Ok(batch.and(self.core.memory().put_table_row(self.view, self.kind(&kinds::PASSED_OVER), &self.writer(), draft, std::slice::from_ref(turn))?))
    }

    /// What a reading of `turn` shows the tagger now: the turn, the live window of earlier talk (the turns before
    /// it are walked nearest first, `tag.context` of them at most) and the later turns of a second reading.
    /// `None` for a turn that is gone, not shown to this act, or has no text.
    fn shown(&self, turn: &RowKey, later: &[RowKey], with_window: bool) -> Option<Shown> {
        let mut labels = Labels::default();
        let seen = self.turn_seen(turn, usize::MAX, &mut labels)?;
        let tokens = if with_window { self.int(&keys::CONTEXT, defaults::CONTEXT) } else { 0 };
        let bounds = WindowBounds { tokens, messages_per_turn: self.int(&keys::CONTEXT_MESSAGES_PER_TURN, defaults::CONTEXT_MESSAGES_PER_TURN) };
        let mut next = seen.follows.clone();
        let earlier = std::iter::from_fn(|| {
            let turn = self.turn_seen(next.as_ref()?, bounds.messages_per_turn, &mut labels)?;
            next = turn.follows.clone();
            Some(turn)
        });
        let context = live_window(earlier.take(bounds.tokens), bounds);
        let most = bounds.messages_per_turn;
        let after = later.iter().filter_map(|key| self.turn_seen(key, most, &mut labels));
        let following = after.filter(|turn| !turn.messages.is_empty()).collect();
        Shown::labelled(seen, context, following, labels)
    }

    /// Asks the tag slot. `Ok(Err(held))`: the inner act waits for a person, and so does this one.
    fn ask_tagger(&self, shown: &Shown, nobody_waits: bool) -> Result<Result<(String, TagAnswer), HeldAct>, Unsaved> {
        let text = shown.sent.clone();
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
        let for_good = |word: Name, why: String| Unsaved { refusal: Refusal::new(word, why), ends: Ends::ForGood };
        let unread = || for_good(words::OUTPUT_REFUSED, "the answer of model.tag does not read as the tag slot's answer; nothing was saved".into());
        // Need BOUND-KEYS: under the Owner's one yes, a row the run binds goes with no second ask only when this call
        // names it. The serving pack's attempt binds its fill turn at this place (`model.fill`, keyed by the place's
        // encoding), so the call names that row; if another act puts it between the ask and the yes, the yes runs nothing.
        let fill_turn = RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&self.cx.place).expect("plain data"));
        match self.core.call_verb(&theirs::MODEL_TAG, &ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), binds: vec![fill_turn], ..ActInput::default() }.encode()) {
            InnerCall::Done(bytes) => {
                let (answered, _) = postcard::take_from_bytes::<CallAnswered>(&bytes)
                    .map_err(|_| unread())?;
                let Some(Part::Text { text, .. }) = answered.parts.first() else {
                    return Err(unread());
                };
                Ok(Ok((answered.served.model, serde_json::from_str(text).map_err(|_| unread())?)))
            }
            InnerCall::Held(held) => Ok(Err(held)),
            InnerCall::DoneNotAtHand(_) => Err(for_good(words::TAGGER_REFUSED, "the tagger answered an earlier run of this act and its answer is not at hand; nothing was saved".into())),
            InnerCall::Refused(refusal) if NO_TAGGER_WORDS.contains(&refusal.word.as_str()) => {
                Err(Refusal::new(words::NO_TAGGER_HERE, format!("no tagger serves the tag slot on this machine ({}); the turn stays armed", refusal.word)).into())
            }
            InnerCall::Refused(refusal) if REQUEST_CHANGED_WORDS.contains(&refusal.word.as_str()) => {
                Err(for_good(words::TAGGER_REFUSED, format!("the turn reads otherwise than when this act asked model.tag ({}); nothing was saved", refusal.word)))
            }
            InnerCall::Refused(refusal) if refusal.word.as_str() == ASK_DENIED_WORD => {
                let refusal = Refusal::new(words::TAGGER_REFUSED, format!("the Owner said no to this call of model.tag ({}); nothing was saved", refusal.word));
                Err(Unsaved { refusal, ends: Ends::Declined })
            }
            InnerCall::Refused(refusal) => Err(Refusal::new(words::TAGGER_REFUSED, format!("model.tag refused ({}); nothing was saved and the turn stays armed", refusal.word)).into()),
        }
    }

    /// Whether the tag slot can be served at the turn's place, and by which model. Only an
    /// empty able list or a refusal in [`NO_TAGGER_WORDS`] rules out a firing (B15).
    fn tagger_at(&self, place: Place) -> (bool, Option<String>) {
        let asked = OffersAsked {
            bind: Bind::Purpose(theirs::TAG_PURPOSE.to_string()),
            kind: CallKind::Tag,
        };
        let input = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&asked).expect("plain data"),
            ..ActInput::default()
        }
        .encode();
        match self.core.call_verb(&theirs::MODEL_OFFERS, &input) {
            InnerCall::Done(bytes) => {
                let Ok((shown, _)) = postcard::take_from_bytes::<OffersShown>(&bytes) else {
                    return (true, None);
                };
                let model = shown.able.into_iter().next().map(|offer| offer.model);
                (model.is_some(), model)
            }
            InnerCall::Refused(refusal) if NO_TAGGER_WORDS.contains(&refusal.word.as_str()) => {
                (false, None)
            }
            _ => (true, None),
        }
    }

    /// Checks an answer and saves it as the turn's one observation, replacing the old one whole; a turn that
    /// already holds an observation under the same envelope is left as it is. The reading is then done
    /// ([`Act::settled`]), and the pack's own job passes the turn over no longer.
    fn save(&self, shown: &Shown, reading: Reading, made_by: MadeBy, model: String, answer: &TagAnswer, in_order: bool) -> Result<Answer, Refusal> {
        let label_max = self.label_max();
        // The order rule first, where the spans were made: spans moved from another order were asked it there.
        let ordered = if in_order { check_span_order(answer) } else { Ok(()) };
        ordered.and_then(|()| check_moved(shown, answer, label_max)).map_err(|fault| {
            let bound = match label_max {
                usize::MAX => String::new(),
                most => format!("; a label is at most {} = {most} bytes", keys::LABEL_MAX_BYTES),
            };
            Refusal::new(
                words::OUTPUT_REFUSED,
                format!(
                    "the tagger's answer breaks a rule of its form ({fault:?}{bound}); nothing was saved"
                ),
            )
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
            // The observation it replaces leaves the reads in this commit. The new one is a record of this act, or for
            // a turn of the keeper's the next in number of that turn's.
            batch = self.retire(turn)?;
            let numbered = turn.table == TABLE_TURN;
            let before = self.view.get(&own_key(kinds::CURRENT, turn));
            let before = before.and_then(|row| row.read_in_form::<Current>().ok());
            let made = before.filter(|_| numbered).map_or(0, |before| before.made + 1);
            let write = self.writer();
            let new = NewRecord {
                place: shown.turn.place,
                text: serde_json::to_string(&observation).expect("plain data"),
                fields: [("turn".to_string(), to_hex(&turn.key))].into_iter().collect(),
                // The pack's own job writes as Outside: its record is the tagger's output.
                source: match write.writer.class {
                    WriterClass::Human | WriterClass::Agent => Source::Inferred,
                    _ => Source::ToolOutput,
                },
                level: shown.level(),
                written_from: shown.sources(),
                origin: if numbered { observation_origin(turn, made).to_vec() } else { self.cx.act.to_stored().to_vec() },
                occurred: None,
            };
            let (record, put) =
                memory.put_record(self.view, self.kind(&kinds::OBSERVATION), &write, new)?;
            let names = Current { record: record_key(record), made };
            let (key, place) = (own_key(kinds::CURRENT, turn), shown.turn.place);
            let current = Draft::in_form(key, kinds::CURRENT, place, &names).expect("plain data");
            // The row that names it is written from the turn alone: a key, read by the turn's readers, while the
            // record keeps its own readers (every source). It must outlive an erase of other talk the tagger was
            // shown: Memory lets no row be made again at an erased key, and the turn is read again then.
            batch = batch.and(put).and(memory.put_table_row(
                self.view,
                self.kind(&kinds::CURRENT),
                &write,
                current,
                std::slice::from_ref(turn),
            )?);
            Outcome::Saved
        };
        let batch = self.without(self.settled(batch, turn, ArmedState::TaggedByHand)?, kinds::PASSED_OVER, turn);
        let done = output(&TurnOutput { turn: turn.clone(), outcome, mentions: answer.spans.len() as u32 }, batch);
        Ok(if outcome == Outcome::Saved { done.ending_in(words::SAVED) } else { done })
    }

    /// A turn that is gone or shows no text owes nothing: its observation leaves the reads and nothing waits for
    /// it. A turn that stands with no text gets the row that says so, once: `tag.remark` then passes it over,
    /// and the row goes when the turn is written again ([`Act::arm`]) or with the turn. The row of an arming
    /// for a turn that is gone is the firing's to take: an erase took it with the turn already.
    fn owes_nothing(&self, turn: &RowKey) -> Result<Answer, Refusal> {
        let mut batch = self.retire(turn)?;
        match self.stands(turn) {
            Some(seen) => batch = self.settled(self.pass_over(batch, turn, seen.place, PassedOver::NoText)?, turn, ArmedState::NothingToRead)?,
            None => {
                batch = self.without(batch, kinds::PASSED_OVER, turn);
                if self.firing || self.refused(turn) {
                    batch = self.without(batch, kinds::ARMED, turn);
                }
            }
        }
        Ok(output(&TurnOutput { turn: turn.clone(), outcome: Outcome::OwesNothing, mentions: 0 }, batch))
    }

    /// One reading of one turn by the tag slot's model.
    fn read_by_tagger(&self, turn: &RowKey, nobody_waits: bool) -> Result<Answer, Unsaved> {
        let armed = self.armed(turn);
        let (reading, later) = armed.map_or((Reading::First, Vec::new()), |armed| (armed.reading, armed.later));
        let Some(shown) = self.shown(turn, &later, true) else { return Ok(self.owes_nothing(turn)?) };
        match self.ask_tagger(&shown, nobody_waits)? {
            // An answer that breaks the form is the answer this act keeps: no later try of it reads another.
            Ok((model, answer)) => self.save(&shown, reading, MadeBy::Tagger, model, &answer, true).map_err(|refusal| Unsaved { ends: if refusal.word == words::OUTPUT_REFUSED { Ends::ForGood } else { Ends::TriedAgain }, refusal }),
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
        let row = own_key(kinds::ARMED, &turn);
        let ended = |outcome: Outcome, batch: Batch| output(&TurnOutput { turn: turn.clone(), outcome, mentions: 0 }, batch);
        // The row went with its turn while the firing waited: nothing is owed, no row is written, none removed.
        let Some(armed) = self.armed(&turn) else { return Ok(ended(Outcome::OwesNothing, Batch::new())) };
        if !armed.state.owes() {
            // A verb ended what the turn was owed while the firing was on its way or waited for a person.
            return Ok(ended(Outcome::OwesNothing, Batch::new().delete(row)));
        }
        if !self.on() {
            // `tag.on` was switched off since the arming: nothing is read. The row stays as the sweep's, with
            // which reading it was and its later turns, and `tag.remark` arms it when the key is on again.
            return Ok(ended(Outcome::OwesNothing, self.marked(&turn, ArmedState::ReadingRefused)?));
        }
        match self.read_by_tagger(&turn, true) {
            // The row stays, with which reading it was and its later turns: the sweep arms it again. The
            // observation that stood before stays in the reads: stale after an edit, current otherwise.
            Err(Unsaved { ends: Ends::ForGood, .. }) => Ok(ended(Outcome::Refused, self.marked(&turn, ArmedState::ReadingRefused)?).ending_in(words::READING_REFUSED)),
            // A no is a no: the turn is passed over like a forgotten one, and the job asks the Owner no more.
            Err(Unsaved { ends: Ends::Declined, .. }) => {
                let place = self.view.get(&row).map(|stored| stored.place);
                let batch = place.map_or(Ok(Batch::new()), |place| self.pass_over(Batch::new(), &turn, place, PassedOver::Declined))?;
                Ok(ended(Outcome::OwesNothing, batch.delete(row)))
            }
            other => other.map_err(|unsaved| unsaved.refusal),
        }
    }

    /// `tag.turn`: a person tags one turn now, at the call's place; held tags land with no model call, checked
    /// against the turn's own text exactly as a model's answer is. As in the old `tagging/held.rs`, held tags
    /// land only on a turn that is owed a reading (its row says so: not one a person already tagged or forgot,
    /// and none where a firing ended), and never over an observation a tagger made. The name they
    /// give for their maker is the caller's word: who landed them is the record's writer, the proved actor.
    fn turn(&self, args: TurnArgs) -> Result<Answer, Refusal> {
        let seen = self.stands(&args.turn).filter(|turn| turn.place.is_inside(&self.cx.place));
        if seen.is_none() || self.outside(&args.turn) {
            return Err(Refusal::new(words::NO_SUCH_TURN, "no turn with that key is shown to you at this place"));
        }
        let Some(held) = args.held else { return self.read_by_tagger(&args.turn, false).map_err(|unsaved| unsaved.refusal) };
        let by_a_tagger = self.observation(&args.turn).is_some_and(|(_, _, held)| held.envelope.made_by == MadeBy::Tagger);
        if !self.owed(&args.turn) || by_a_tagger {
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

    /// `tag.forget`: takes a turn's observation out of the reads, ends the reading it waits for, and keeps the
    /// pack's own job from it (`tag.remark`, the arming after an erase, a second reading) until the turn is
    /// written again or a person calls `tag.turn` for it.
    fn forget(&self, args: ForgetArgs) -> Result<Answer, Refusal> {
        let inside = |kind: Name| self.view.get(&own_key(kind, &args.turn)).is_some_and(|row| row.place.is_inside(&self.cx.place));
        let mut batch = if inside(kinds::CURRENT) { self.retire(&args.turn)? } else { Batch::new() };
        let mut dropped = !batch.is_empty();
        if inside(kinds::ARMED) && self.owed(&args.turn) {
            batch = self.settled(batch, &args.turn, ArmedState::Forgotten)?;
            dropped = true;
        }
        if let Some(seen) = self.stands(&args.turn).filter(|turn| turn.place.is_inside(&self.cx.place)) {
            batch = self.pass_over(batch, &args.turn, seen.place, PassedOver::Forgotten)?;
        }
        Ok(output(&ForgetOutput { turn: args.turn, dropped }, batch))
    }

    /// Puts the row an arming is about, owed, and, for a turn that has no row yet, arms `tag.pay` for it, due at
    /// once. `second`: the later turns of a second reading that is due now; without it a row that stands keeps
    /// its reading and its later turns. A turn whose row stands keeps its arming and only its row is written
    /// again: the firing that is on its way reads the row and the turn as they are when it runs. (No entry of the
    /// pack arms a key whose firing is on its way or waits for a person: request TAG-N7.) A row whose reading was
    /// refused has no firing on its way: the `sweep` (`tag.remark`) alone arms it again, as a new act, and any
    /// other entry leaves it refused. The row that kept the pack's own job from the turn goes: the turn is
    /// written again. With `tag.on` off no firing is armed: the row waits for the sweep.
    /// `served`: whether a tagger can serve here ([`Act::tagger_at`], once per place per pass).
    /// Where none can (B15), the pass acts as with `tag.on` off: it puts the row for the sweep
    /// without arming a firing.
    fn arm(&self, answer: Answer, turn: &RowKey, place: Place, second: Option<Vec<RowKey>>, sweep: bool, served: bool) -> Result<Answer, Refusal> {
        let key = own_key(kinds::ARMED, turn);
        let waits = self.armed(turn);
        let refused = waits.as_ref().is_some_and(|waits| waits.state == ArmedState::ReadingRefused);
        let off = !self.on() || !served;
        let to_the_sweep = (refused && !sweep) || (waits.is_none() && off);
        let state = if to_the_sweep { ArmedState::ReadingRefused } else { ArmedState::Owed };
        let armed_at = waits.as_ref().map_or(self.cx.at, |waits| waits.armed_at);
        let stands = waits.as_ref().map_or((Reading::First, Vec::new()), |waits| (waits.reading, waits.later.clone()));
        let (reading, later) = second.map_or(stands, |later| (Reading::Second, later));
        let draft = Draft::in_form(key.clone(), kinds::ARMED, place, &Armed { reading, armed_at, later, state }).expect("plain data");
        let put = self.core.memory().put_table_row(self.view, self.kind(&kinds::ARMED), &self.writer(), draft, std::slice::from_ref(turn))?;
        let answer = Answer { batch: self.without(answer.batch.and(put), kinds::PASSED_OVER, turn), ..answer };
        let fires = !off && (waits.is_none() || (refused && sweep));
        Ok(if fires { answer.arming(verbs::PAY, key, self.cx.at) } else { answer })
    }

    /// `tag.mark`: the entry that hears turns and messages. A new or changed turn of a vault that is on is armed
    /// for a first reading; a new turn makes the turn `tag.again_after` turns before it due for its second
    /// reading, once. A turn that is erased, archived or no longer shown has its rows dropped. When talk was
    /// erased or deleted, the observations that were shown it went with it: exactly the turns whose row names
    /// an observation that is gone are armed in this same pass (FIX 11314 of the old `tagging/tags.rs`). It
    /// refuses nothing of a stretch: a change it cannot read is passed over, so the stretch is acknowledged.
    fn mark(&self, heard: HeardChanges) -> Result<Answer, Refusal> {
        let on = self.on();
        let again_after = self.int(&keys::AGAIN_AFTER, defaults::AGAIN_AFTER);
        let mut arm: Vec<(RowKey, Place, Option<Vec<RowKey>>)> = Vec::new();
        let mut answer = Answer::default();
        let mut marked = Marked::default();
        let mut talk_went = false;
        for change in &heard.changes {
            let of_a_turn = change.kind == theirs::KEPT_TURN;
            let turn = if of_a_turn {
                Some(change.key.clone())
            } else if change.kind == theirs::KEPT_MESSAGE {
                // A message that is gone still names its turn by its key.
                turn_of_message(self.view, &change.key).or_else(|| keeper::turn_under(&change.key))
            } else {
                continue;
            };
            talk_went |= change.how == HeardHow::Erased;
            let Some(turn) = turn else { continue };
            // A turn that was archived or erased owes nothing. Any change of a message is a change of its turn's
            // text: the turn, when it still reads, is read again.
            let gone = of_a_turn && !matches!(change.how, HeardHow::Written | HeardHow::Changed);
            let Some(seen) = self.stands(&turn).filter(|_| !gone) else {
                // A row this act cannot take out is passed over: the stretch is acknowledged all the same.
                let dropped = self.owes_nothing(&turn).map(|answer| answer.batch).unwrap_or_default();
                marked.dropped += u32::from(!dropped.is_empty());
                answer.batch = answer.batch.and(dropped);
                continue;
            };
            if !arm.iter().any(|(armed, ..)| *armed == turn) {
                // An edit keeps the reading the turn already waits for ([`Act::arm`]).
                arm.push((turn.clone(), seen.place, None));
            }
            if on && of_a_turn && change.how == HeardHow::Written && again_after > 0 {
                // Walk back `again_after` turns: the turn found there has that many later turns now.
                let mut later = vec![turn.clone()];
                let mut at = seen.follows.clone().and_then(|key| self.stands(&key));
                while let Some(earlier) = at.take() {
                    if later.len() == again_after {
                        let read_twice = self.observation(&earlier.key).is_some_and(|(_, _, held)| held.envelope.reading == Reading::Second);
                        if !read_twice && !self.passed_over(&earlier.key) {
                            arm.retain(|(armed, ..)| *armed != earlier.key);
                            arm.push((earlier.key, earlier.place, Some(later)));
                        }
                        break;
                    }
                    later.insert(0, earlier.key.clone());
                    at = earlier.follows.and_then(|key| self.stands(&key));
                }
            }
        }
        if talk_went && on {
            // The pack's own rows of keys are walked, and no turn is read but one that lost its observation.
            for (key, row) in self.view.scan(&kinds::CURRENT, &[]) {
                let turn = turn_at(key);
                let stands = row.read_in_form::<Current>().is_ok_and(|current| self.view.get(&current.record).is_some());
                if stands || self.passed_over(&turn) || arm.iter().any(|(armed, ..)| *armed == turn) {
                    continue;
                }
                arm.extend(self.stands(&turn).map(|seen| (turn, seen.place, None)));
            }
        }
        let mut served_at = BTreeMap::new();
        for (turn, place, second) in arm {
            let served = on && *served_at.entry(place).or_insert_with(|| self.tagger_at(place).0);
            answer = self.arm(answer, &turn, place, second, false, served)?;
            marked.armed += u32::from(served);
        }
        Ok(Answer { output: postcard::to_allocvec(&marked).expect("plain data"), ..answer })
    }

    /// The turns that have no current observation and are owed no reading yet: `tag.remark.turns_per_run` of
    /// them at most, the rest at a later pass. A turn that lacks one and already waits is left as it is and
    /// counted (the old sweep: "a turn already owed a pass is left as it is"); a turn that was read and shows
    /// no text, and one a person forgot or the Owner declined, is passed over. A turn whose reading was refused
    /// for good, or not read since `tag.on` was off, is among them whatever observation it holds: no firing is
    /// on its way for it. A turn with no able tagger at its place waits for a later sweep without
    /// counting against the limit. Where the model is known, only its own observation of the
    /// current text counts, not even held tags that name it.
    fn missing(&self, marked: &mut Marked) -> Vec<(RowKey, Place)> {
        let mut taggers = BTreeMap::new();
        let own = self.cx.is_own_act_of(&PACK);
        let limit = self.int(&keys::REMARK_TURNS_PER_RUN, defaults::REMARK_TURNS_PER_RUN);
        let labels = self.labels_hash();
        let mut missing = Vec::new();
        let listed = |(table, kind)| {
            let of_the_kind = Filter { kinds: vec![kind], ..Filter::default() };
            let rows = self.core.memory().read_rows(self.view, &table, &of_the_kind, 0).into_iter();
            rows.map(|seen| (seen.key, seen.row.place))
        };
        // The core gives a pack's scan the keeper's turns only from inside their conversation's place, and the pack's
        // own job stands outside every one: it finds them by the rows the pack keeps of each turn it heard.
        let own_rows = [kinds::ARMED, kinds::CURRENT].into_iter();
        let heard = own_rows.flat_map(|kind| self.view.scan(&kind, &[]));
        let heard = heard.map(|(key, _)| turn_at(key)).filter(|turn| turn.table == TABLE_TURN);
        let heard = heard.filter_map(|turn| self.stands(&turn).map(|seen| (turn, seen.place)));
        // The older turns, then the keeper's: each list is read only while the pass has turns left to arm.
        let turns = [(TABLE_ENTITY, theirs::TURN), (TABLE_TURN, theirs::KEPT_TURN)];
        let mut looked = BTreeSet::new();
        for (key, place) in turns.into_iter().flat_map(listed).chain(heard) {
            if missing.len() == limit {
                break;
            }
            // A call by hand is cut to the call's place.
            let here = own || place.is_inside(&self.cx.place);
            if !here || !looked.insert(key.clone()) || self.passed_over(&key) {
                continue;
            }
            let (can_serve, tagger) = taggers.entry(place).or_insert_with(|| self.tagger_at(place));
            if !*can_serve {
                continue;
            }
            let state = self.armed(&key).map(|armed| armed.state);
            let current = self.observation(&key).is_some_and(|(_, _, held)| {
                let by_this_tagger = tagger.as_ref().is_none_or(|now| held.envelope.made_by == MadeBy::Tagger && *now == held.envelope.model);
                // An observation of a text the turn no longer reads as is not current: an edit that was heard
                // while `tag.on` was off, or whose firing ended with no reading, is read by the sweep.
                held.envelope.labels_hash == labels && by_this_tagger && self.is_current(&key, &held.envelope)
            });
            if state == Some(ArmedState::ReadingRefused) {
                missing.push((key, place));
            } else if current {
                continue;
            } else if state == Some(ArmedState::Owed) {
                marked.waiting += 1
            } else {
                missing.push((key, place))
            }
        }
        missing
    }

    /// `tag.remark`: arms the turns whose observation is missing, or was made under another label map or by
    /// another tagger than the tag slot's now ([`Act::missing`]). It arms ONLY a turn that has no row or whose
    /// reading was refused for good (the reading and its later turns kept): a turn that waits is counted in the
    /// answer and left alone, since its firing may wait for a person; a turn whose row a verb marked has that
    /// row written again as owed, for the firing that is still on its way.
    fn remark(&self) -> Result<Answer, Refusal> {
        let mut answer = Answer::default();
        let mut marked = Marked::default();
        if self.on() {
            for (turn, place) in self.missing(&mut marked) {
                answer = self.arm(answer, &turn, place, None, true, true)?;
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
            if !self.still_reads(&turn, &observation) || !place.is_inside(&self.cx.place) {
                continue;
            }
            let state = if self.is_current(&turn, &observation.envelope) { Freshness::Current } else { Freshness::Stale };
            turns.push(TurnObserved { turn, state, observation });
        }
        let stale = turns.iter().any(|each| each.state == Freshness::Stale);
        let shown = output(&ReadOutput { turns, labels: self.text_map(&keys::LABELS), relations: self.text_map(&keys::RELATIONS) }, Batch::new());
        Ok(if stale { shown.ending_in(words::STALE) } else { shown })
    }

    /// The turn and every message the observation was read from are still given to this act. A part of an imported
    /// message is given by the keeper's record of it or, where that is not shown, by the message itself.
    fn still_reads(&self, turn: &RowKey, observation: &Observation) -> bool {
        let read = observation.messages.iter();
        let mut hidden = read.filter(|key| self.view.get(key).is_none()).peekable();
        if hidden.peek().is_none() || turn.table != TABLE_TURN {
            return hidden.peek().is_none() && self.view.get(turn).is_some();
        }
        let now = self.turn_seen(turn, usize::MAX, &mut Labels::default());
        now.is_some_and(|now| hidden.all(|key| now.messages.iter().any(|message| message.key == *key)))
    }

    /// Current when the envelope names the input the turn reads as now, with or without its window, or, for a
    /// reading that was shown later turns, the turn's own text now. A turn that reads gone or empty is stale.
    /// Where this act cannot read what a turn of the keeper's says ([`Act::outside`]), an observation is current while
    /// no reading is owed: the keeper writes a row once, and each new row of a turn is heard and owes it a reading.
    fn is_current(&self, turn: &RowKey, envelope: &Envelope) -> bool {
        if self.outside(turn) {
            return !self.owed(turn);
        }
        self.shown(turn, &[], true).is_some_and(|now| envelope.input_hash == now.hash || envelope.input_hash == now.text_hash || envelope.text_hash == Some(now.text_hash))
    }

    /// `tag.status`: the turns that wait for a reading on this machine, of those the view gives this caller.
    fn status(&self, args: StatusArgs) -> Result<Answer, Refusal> {
        self.within_ceiling(args.turns.len())?;
        let keys: Vec<RowKey> = if args.turns.is_empty() {
            self.view.scan(&kinds::ARMED, &[]).into_iter().map(|(key, _)| turn_at(key)).collect()
        } else {
            args.turns
        };
        let armed = keys.into_iter().filter_map(|turn| {
            let row = self.view.get(&own_key(kinds::ARMED, &turn)).filter(|row| row.place.is_inside(&self.cx.place))?;
            let armed = row.read_in_form::<Armed>().ok().filter(|armed| armed.state.owes())?;
            Some(TurnArmed { turn, reading: armed.reading, armed_at: armed.armed_at })
        });
        Ok(output(&StatusOutput { armed: armed.collect() }, Batch::new()))
    }
}

//! What the tagger is shown for one turn: the turn's messages, a bounded window of earlier talk and, at a second
//! reading, the later turns; and the fingerprints of it. Values in, values out.
//! Old code: `crates/oneiron/src/tagging/input.rs` (the live window) and `tagging/register.rs` (later turns).

use crate::slot::{TagMessage, TagRequest, TagTurn};
use crate::talk::keeper::{Labels, PartLabel, Stated};
use crate::talk::{MessageSeen, TurnSeen, to_hex};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::store::RowKey;
use serde::Serialize;

/// The fingerprint of an input the tagger is shown.
pub const INPUT: Purpose = Purpose::new("tag.input");
/// The fingerprint of the decode parameters: the label map and the window.
pub const LABELS: Purpose = Purpose::new("tag.labels");

/// Characters of earlier text the window carries for one tagger token. The pack cannot count the tagger's tokens,
/// so it sends more than enough: the runtime cuts the window to its tokens exactly.
pub const WINDOW_CHARS_PER_TOKEN: usize = 16;

/// The bounds of the window: `tag.context` and `tag.context.messages_per_turn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowBounds {
    pub tokens: usize,
    pub messages_per_turn: usize,
}

/// The live window from the earlier turns, handed NEAREST FIRST: oldest first in the answer, whole but for the
/// oldest, which is cut from the left to fit. At most `tokens` turns and `tokens` x 16 characters. A turn with no
/// text is passed over; a turn that names more than `messages_per_turn` messages ends the window before it.
pub fn live_window(earlier_nearest_first: impl IntoIterator<Item = TurnSeen>, bounds: WindowBounds) -> Vec<TurnSeen> {
    let mut remaining = bounds.tokens.saturating_mul(WINDOW_CHARS_PER_TOKEN);
    let mut window = Vec::new();
    for mut earlier in earlier_nearest_first {
        if window.len() == bounds.tokens || remaining == 0 || earlier.named > bounds.messages_per_turn {
            break;
        }
        let mut kept = Vec::new();
        // The newest message first, each cut to its newest characters that fit.
        for message in earlier.messages.into_iter().rev() {
            if remaining == 0 {
                break;
            }
            let chars = message.text.chars().count();
            let text = if chars <= remaining { message.text } else { message.text.chars().skip(chars - remaining).collect() };
            remaining -= chars.min(remaining);
            kept.push(MessageSeen { key: message.key, text });
        }
        kept.reverse();
        earlier.messages = kept;
        if !earlier.messages.is_empty() {
            window.push(earlier);
        }
    }
    window.reverse();
    window
}

/// Everything one reading shows the tagger, with its fingerprints and the rows it was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub request: TagRequest,
    /// The text the tagger is sent: the request as JSON and, in an imported turn, what the source states of the turn
    /// and the kind and the pin of each part beside its words.
    pub sent: String,
    /// The whole input: equal to `text_hash` when no other turn is shown.
    pub hash: Id,
    /// The turn's own messages alone.
    pub text_hash: Id,
    pub turn: TurnSeen,
    pub context: Vec<TurnSeen>,
    pub following: Vec<TurnSeen>,
    pub labels: Labels,
}

impl Shown {
    /// `None` for a turn with no text: it owes nothing.
    pub fn of(turn: TurnSeen, context: Vec<TurnSeen>, following: Vec<TurnSeen>) -> Option<Shown> {
        Shown::labelled(turn, context, following, Labels::default())
    }

    /// [`Shown::of`] with the labels of the imported turns among those shown. With none, the text sent is the plain
    /// request's, byte for byte.
    pub fn labelled(turn: TurnSeen, context: Vec<TurnSeen>, following: Vec<TurnSeen>, labels: Labels) -> Option<Shown> {
        if turn.messages.is_empty() {
            return None;
        }
        let sent = |messages: &[MessageSeen]| messages.iter().map(|m| TagMessage { id: to_hex(&m.key.key), text: m.text.clone() }).collect();
        let other = |turns: &[TurnSeen]| -> Vec<TagTurn> {
            turns.iter().map(|t| TagTurn { turn: to_hex(&t.key.key), messages: sent(&t.messages), speaker: side(t) }).collect()
        };
        let alone = TagRequest { turn: to_hex(&turn.key.key), messages: sent(&turn.messages), context: Vec::new(), following: Vec::new(), speaker: side(&turn) };
        let hash_of = |sent: &str| Id::of(INPUT, &[sent.as_bytes()]);
        let text_hash = hash_of(&sent_as(&alone, &labels));
        let request = TagRequest { context: other(&context), following: other(&following), ..alone };
        let sent = sent_as(&request, &labels);
        Some(Shown { hash: hash_of(&sent), request, sent, text_hash, turn, context, following, labels })
    }

    /// Every row the tagger was shown, each once: the observation is read by whoever reads all of them, and goes
    /// with each. A part of an imported message is shown by its message and by the keeper's record of it.
    pub fn sources(&self) -> Vec<RowKey> {
        let turns = std::iter::once(&self.turn).chain(&self.context).chain(&self.following);
        let mut named = std::collections::BTreeSet::new();
        let rows = turns.flat_map(|turn| {
            let texts = turn.messages.iter().flat_map(|message| self.rows_of(message));
            std::iter::once(&turn.key).chain(texts)
        });
        rows.filter(|key| named.insert(*key)).cloned().collect()
    }

    fn rows_of<'a>(&'a self, message: &'a MessageSeen) -> &'a [RowKey] {
        self.labels.parts.get(&to_hex(&message.key.key)).map_or(std::slice::from_ref(&message.key), |label| &label.rows)
    }

    /// The highest sensitivity level of what the tagger was shown: the level an observation is stamped with.
    pub fn level(&self) -> u8 {
        std::iter::once(&self.turn).chain(&self.context).chain(&self.following).map(|turn| turn.level).max().unwrap_or(0)
    }

    /// The text the input sent for `message` of the other turn `turn`, with where it stands.
    pub fn other_text(&self, turn: &str, message: &str) -> Option<(&TurnSeen, usize, &str)> {
        let found = self.context.iter().chain(&self.following).find(|each| to_hex(&each.key.key) == turn)?;
        let at = found.messages.iter().position(|each| to_hex(&each.key.key) == message)?;
        Some((found, at, found.messages[at].text.as_str()))
    }
}

/// A turn's side as the tagger reads it: `A` or `B`, and nothing for any other word (a role is never guessed).
fn side(turn: &TurnSeen) -> Option<String> {
    turn.side.clone().filter(|side| side == "A" || side == "B")
}

/// A message as it is sent for a part of an imported turn: its id and its words, then its kind and its pin.
#[derive(Serialize)]
struct LabelledMessage<'a> {
    #[serde(flatten)]
    message: &'a TagMessage,
    #[serde(flatten)]
    label: Option<&'a PartLabel>,
}

#[derive(Serialize)]
struct LabelledTurn<'a> {
    turn: &'a str,
    #[serde(flatten)]
    stated: Option<&'a Stated>,
    messages: Vec<LabelledMessage<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speaker: Option<&'a str>,
}

#[derive(Serialize)]
struct LabelledRequest<'a> {
    #[serde(flatten)]
    turn: LabelledTurn<'a>,
    context: Vec<LabelledTurn<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    following: Vec<LabelledTurn<'a>>,
}

impl<'a> LabelledTurn<'a> {
    fn of(turn: &'a str, messages: &'a [TagMessage], speaker: &'a Option<String>, labels: &'a Labels) -> LabelledTurn<'a> {
        let labelled = |message| LabelledMessage { message, label: labels.parts.get(&message.id) };
        let messages = messages.iter().map(labelled).collect();
        LabelledTurn { turn, stated: labels.turns.get(turn), messages, speaker: speaker.as_deref() }
    }

    fn all(turns: &'a [TagTurn], labels: &'a Labels) -> Vec<LabelledTurn<'a>> {
        turns.iter().map(|each| LabelledTurn::of(&each.turn, &each.messages, &each.speaker, labels)).collect()
    }
}

/// The text of a request: the plain form of the tag slot, and the same form with the labels where any turn has one.
fn sent_as(request: &TagRequest, labels: &Labels) -> String {
    if labels.turns.is_empty() {
        return serde_json::to_string(request).expect("plain data");
    }
    let turn = LabelledTurn::of(&request.turn, &request.messages, &request.speaker, labels);
    let context = LabelledTurn::all(&request.context, labels);
    let following = LabelledTurn::all(&request.following, labels);
    serde_json::to_string(&LabelledRequest { turn, context, following }).expect("plain data")
}

pub fn fingerprint(request: &TagRequest) -> Id {
    Id::of(INPUT, &[serde_json::to_vec(request).expect("plain data").as_slice()])
}

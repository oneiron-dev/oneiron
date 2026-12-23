//! Native speech continues a turn the host already opened. It never chooses a new turn.

use core_gate::CallId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use host_node::hook::SESSION;
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, ReadTurnArgs, TurnPlacing, TurnSeen};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub writer: Id,
    pub place: Place,
    pub room: Id,
    pub session: String,
    pub turn: Id,
}

#[derive(Clone, Debug)]
pub(crate) struct Evidence {
    pub binding: Binding,
    pub check_ok: bool,
    pub hand_in_ok: bool,
    pub check_ref: String,
    pub hand_in_ref: String,
}

/// The host calls Talk as the bound writer. A read also supplies the room's current head.
pub(crate) trait Talk {
    fn read(&mut self, place: Place, args: ReadTurnArgs) -> Option<(TurnSeen, Option<Id>)>;
    fn post(&mut self, call: CallId, place: Place, args: PostArgs) -> Option<Posted>;
}

// Talk can split one post across messages. Only the opening post's header names the
// session: neither the task after `asked:` nor a later utterance can supply the marker.
fn opening(turn: &TurnSeen) -> Option<String> {
    let mut text = String::new();
    for (order, message) in turn.messages.iter().enumerate() {
        if message.row.turn != turn.turn || message.row.order as usize != order {
            return None;
        }
        text.push_str(message.text.as_deref()?);
        if message.row.end.is_some() {
            return Some(text);
        }
    }
    None
}

impl Binding {
    /// This very turn with this end, opened by the bound session as the bound writer, and the room's head.
    pub(crate) fn read_at(&self, talk: &mut impl Talk, end: End) -> Option<(TurnSeen, Option<Id>)> {
        let args = ReadTurnArgs {
            room: self.room,
            turn: self.turn,
        };
        let (turn, head) = talk.read(self.place, args)?;
        // The stored turn's original end need not reflect a continuation.
        if turn.turn != self.turn
            || turn.row.room != self.room
            || turn.row.author != self.writer
            || turn.end != end
        {
            return None;
        }
        let text = opening(&turn)?;
        let mut markers = text
            .lines()
            .take_while(|line| !line.starts_with("asked:"))
            .filter_map(|line| line.strip_prefix(SESSION));
        if self.session.trim().is_empty()
            || markers.next()? != self.session
            || markers.next().is_some()
        {
            return None;
        }
        Some((turn, head))
    }

    /// The post that goes on with this very turn, behind the room's `head`.
    pub(crate) fn post(&self, head: Option<Id>, text: String, end: End) -> PostArgs {
        PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: Some(self.turn),
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs { text, quote: None }],
            end,
            level: None,
        }
    }

    fn speech(&self, text: &str, end: End, evidence: Option<&Evidence>) -> Option<String> {
        if text.trim().is_empty() {
            return None;
        }
        if end == End::Incomplete {
            return Some(text.to_owned());
        }
        let proof = evidence?;
        if proof.binding != *self
            || !proof.check_ok
            || !proof.hand_in_ok
            || proof.check_ref.trim().is_empty()
            || proof.hand_in_ref.trim().is_empty()
        {
            return None;
        }
        Some(format!(
            "{text}\ncheck: {}\nhand-in: {}",
            proof.check_ref, proof.hand_in_ref
        ))
    }
}

pub(crate) fn continue_turn(
    talk: &mut impl Talk,
    binding: &Binding,
    call: CallId,
    text: &str,
    end: End,
    evidence: Option<&Evidence>,
) -> Option<Posted> {
    let text = binding.speech(text, end, evidence)?;
    let (_, head) = binding.read_at(talk, End::Incomplete)?;
    let posted = talk.post(call, binding.place, binding.post(head, text, end))?;
    if posted.turn != binding.turn || posted.end != end {
        return None;
    }
    let (seen, _) = binding.read_at(talk, end)?;
    // For a say, even a stale read would still say Incomplete.
    let last = posted.messages.last()?;
    seen.messages
        .iter()
        .any(|m| m.message == *last)
        .then_some(posted)
}

// Included at both original declaration sites. The wire layout has one definition,
// while callers can still implement a trait separately on the two public Rust types.

/// What a write that makes or goes on with a turn answers: ids and states, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posted {
    pub turn: Id,
    /// The messages this act wrote, in order.
    pub messages: Vec<Id>,
    pub session: Id,
    /// This machine's head after the act, and whether the act moved it.
    pub head: Option<Id>,
    pub head_moved: bool,
    pub end: End,
}

/// One mark that stands on a turn or on a message: one mark, however many put it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionSeen {
    pub mark: String,
    /// Who put it, each once, in the order they did.
    pub by: Vec<ReactorSeen>,
}

/// Who put a mark: the person's id (as an author's is given), or the address at the platform it was put on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactorSeen {
    pub reactor: Reactor,
    /// The name People shows for the person now. `None`: somebody at a platform (their address says who), or a person
    /// whose own row this reader is not shown (the id alone says who, as it does for an author).
    pub name: Option<String>,
}

/// A form of a turn or a message whose last field is its standing marks, `reactions`. The bytes always hold the field
/// (a form's bytes are its fields in order). JSON leaves it out where no mark stands, so a turn nobody marked reads
/// as it did before there were marks.
macro_rules! with_reactions {
    ($form:ident: $($field:ident),+) => {
        impl Serialize for $form {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let $form { $($field,)+ reactions } = self;
                let given = !to.is_human_readable() || !reactions.is_empty();
                let fields = [$(stringify!($field)),+].len() + usize::from(given);
                let mut form = to.serialize_struct(stringify!($form), fields)?;
                $(form.serialize_field(stringify!($field), $field)?;)+
                if given {
                    form.serialize_field("reactions", reactions)?;
                }
                form.end()
            }
        }
    };
}
with_reactions!(MessageSeen: message, row, text);
with_reactions!(TurnSeen: turn, row, messages, end, answered);
with_reactions!(MessageHeader: order, bytes, shown, text);

/// A message as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageSeen {
    pub message: Id,
    pub row: Message,
    /// `None`: the reader's view does not give the text.
    pub text: Option<String>,
    /// The marks that stand on this message, the first put first.
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
}

/// A turn as a read gives it: its row and its messages in order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TurnSeen {
    pub turn: Id,
    pub row: Turn,
    pub messages: Vec<MessageSeen>,
    /// The end on its last message.
    pub end: End,
    /// The room ask this turn answers, only when both the message and its turn are shown.
    #[serde(default)]
    pub answered: Option<AnsweredLink>,
    /// The marks that stand on the turn as a whole, the first put first; one put on a message stands on that message.
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
}

turn_header_form!(TurnHeader: room, turn, at, seat, end, messages, follows);

/// A turn as a read of a room with `limit` gives it: where it stands and what it holds, its bodies cut.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(remote = "Self")]
pub struct TurnHeader {
    /// The room and the turn, as `talk.read.turn` takes them: hand both to it to read the turn whole.
    pub room: Id,
    pub turn: Id,
    pub at: Moment,
    /// Who wrote it: the turn's author.
    pub seat: Id,
    /// The end on its last message.
    pub end: End,
    pub messages: Vec<MessageHeader>,
    /// The turn it follows (`None`: the room's first turn, or one the reader is not shown): read it with
    /// `talk.read.turn` to walk the room back one turn at a time.
    pub follows: Option<Id>,
    /// Its room ask, if shown, even when the ask is not on this page.
    #[serde(default)]
    pub answered: Option<AnsweredLink>,
    /// The turn's standing marks, whole, whatever the `limit`: as [`TurnSeen::reactions`].
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
    /// The trunk turn whose thread it sits in, the message it answers and the people it addresses: each as the turn's
    /// row says it to the same reader ([`Turn::thread`], [`Turn::answers`], [`Turn::addressed_to`]). JSON leaves out all
    /// three where the turn says none of them.
    #[serde(default)]
    pub thread: Option<Id>,
    #[serde(default)]
    pub answers: Option<Id>,
    #[serde(default)]
    pub addressed_to: Vec<Id>,
}

/// A message as a header gives it: its place in the turn, its body's whole length, and as much of the body as asked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageHeader {
    pub order: u32,
    /// The body's whole length in bytes. `None` (here and below): the reader's view does not give the text.
    pub bytes: Option<u64>,
    /// How many of those bytes `text` shows; fewer than `bytes`: the body is cut.
    pub shown: Option<u64>,
    /// With `limit` 0 the body's first line, cut to a header's length; above 0 the body up to `limit` bytes, cut
    /// between characters.
    pub text: Option<String>,
    /// The message's standing marks, whole, whatever the `limit`: as [`MessageSeen::reactions`].
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
}

/// A page of a room. In the bytes its fields stand in the order written here. In JSON where to read on stands first,
/// before the rows, so a result that is cut still shows it: `after` (`read_on` again), `more` (whether more follows),
/// `head`, `next_after`, `read_on`, then the rows: `turn_headers` (left out when there are none) and `turns`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RoomPage {
    pub turns: Vec<TurnSeen>,
    /// `Some`: more follows; hand it in as `after`.
    pub next_after: Option<RoomAfter>,
    /// This machine's head.
    pub head: Option<Id>,
    /// What to hand in as `after`, in the same order, to read on from here, whether more follows now or not: the
    /// page's last turn, or the `after` it was handed when it gave none. `None`: the room gave no turn and none was
    /// named (read again with no `after`).
    #[serde(default)]
    pub read_on: Option<RoomAfter>,
    /// The page's turns as headers, when the read named a `limit` (`turns` is then empty).
    #[serde(default)]
    pub turn_headers: Vec<TurnHeader>,
}

impl RoomPage {
    /// Start the human-readable page with the cursor before any potentially long field.
    /// The caller writes `turns` and `extra` extension fields, then ends the struct.
    fn start_json<S: serde::Serializer>(
        &self,
        to: S,
        extra: usize,
    ) -> Result<S::SerializeStruct, S::Error> {
        use serde::ser::SerializeStruct;
        let headers = !self.turn_headers.is_empty();
        let mut page = to.serialize_struct("RoomPage", 6 + usize::from(headers) + extra)?;
        page.serialize_field("after", &self.read_on)?;
        page.serialize_field("head", &self.head)?;
        page.serialize_field("more", &self.next_after.is_some())?;
        page.serialize_field("next_after", &self.next_after)?;
        page.serialize_field("read_on", &self.read_on)?;
        if headers {
            page.serialize_field("turn_headers", &self.turn_headers)?;
        } else {
            page.skip_field("turn_headers")?;
        }
        Ok(page)
    }
}

impl Serialize for RoomPage {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        if !to.is_human_readable() {
            let mut page = to.serialize_struct("RoomPage", 5)?;
            page.serialize_field("turns", &self.turns)?;
            page.serialize_field("next_after", &self.next_after)?;
            page.serialize_field("head", &self.head)?;
            page.serialize_field("read_on", &self.read_on)?;
            page.serialize_field("turn_headers", &self.turn_headers)?;
            return page.end();
        }
        let mut page = self.start_json(to, 0)?;
        page.serialize_field("turns", &self.turns)?;
        page.end()
    }
}

/// What `talk.read.turn` answers. `None`: no such turn in the reader's view (not there and out of reach read the same).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRead {
    pub turn: Option<TurnSeen>,
    /// Only the reader's complete, framed messages. The signed writer is still `turn.row.author`.
    #[serde(default)]
    pub exchange: Option<[ExchangeRun; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeRun {
    pub role: ExchangeRole,
    pub parts: Vec<ExchangePart>,
}

/// Recorded speech, not authority. In particular the counterparty has no claimed person id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeRole {
    External,
    Lead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeKind {
    Text,
    ToolCall,
    ToolResult,
    ImageRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ExchangePart {
    pub kind: ExchangeKind,
    pub payload: String,
    pub call_id: Option<String>,
    pub name: Option<String>,
}

// Postcard needs both option tags, even where JSON leaves the fields out.
impl Serialize for ExchangePart {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let binary = !to.is_human_readable();
        let id = binary || self.call_id.is_some();
        let name = binary || self.name.is_some();
        let fields = 2 + usize::from(id) + usize::from(name);
        let mut part = to.serialize_struct("ExchangePart", fields)?;
        part.serialize_field("kind", &self.kind)?;
        part.serialize_field("payload", &self.payload)?;
        if id {
            part.serialize_field("call_id", &self.call_id)?;
        }
        if name {
            part.serialize_field("name", &self.name)?;
        }
        part.end()
    }
}

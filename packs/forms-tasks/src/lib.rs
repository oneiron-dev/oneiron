//! The forms of `tasks`' verbs and of its port `tasks.tracker`: a task, its brief and its states, an ask and its
//! settlement, the reads. Every other crate that sends or reads one names this crate: `pack-tasks` is the publisher,
//! and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

// Stored rows use named MessagePack, which, like Postcard, is not human-readable. Serde has
// no positional flag; both Postcard readers and writers use the same error type for all flavors.
fn is_postcard<E>() -> bool {
    std::any::type_name::<E>() == std::any::type_name::<postcard::Error>()
}

/// Only bytes ending before the first byte of an added field read as its default.
fn tail<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    use serde::de::{SeqAccess, Visitor};
    use std::marker::PhantomData;

    if !is_postcard::<D::Error>() {
        return T::deserialize(d);
    }

    struct Tail<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de> + Default> Visitor<'de> for Tail<T> {
        type Value = T;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a trailing field or end of input")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<T, A::Error> {
            // Postcard withholds the tuple's size hint if fewer bytes than elements remain.
            // For a one-element tuple this means zero bytes, even for a multi-byte field.
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?
                .ok_or_else(|| serde::de::Error::missing_field("tail"))
        }
    }
    d.deserialize_tuple(1, Tail(PhantomData))
}

/// One option of an ask: its stable id and what happens next if it is picked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub id: String,
    pub then: String,
}

/// The option the asker recommends, with one line of why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rec {
    pub option: String,
    pub why: String,
}

/// The asker's branch when nobody answers by "until": never an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DefaultBranch {
    Proceed,
    Hold,
    AskMe,
}

/// How an ask's words decide it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decide {
    /// The first counted word decides.
    First,
    /// Decided as `answer` when every one asked gave it; any other counted word decides it is not.
    All { answer: String },
    /// Decided as `answer` when at least `count` of those asked gave it.
    AtLeast { count: u16, answer: String },
}

/// The form of an ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpec {
    /// The question.
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    /// Who is asked. Each counts once.
    pub who: Vec<Id>,
    /// With no `decide`: how many counted words a collection needs (0 reads as every one asked).
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    /// A consult: the answer is evidence, or "I cannot tell"; at "until" it settles as "no answer came".
    pub consult: bool,
    /// The person or agent the ask is about, when it is about one: the ask is written from that one's row and goes
    /// with its erase. A read gives the form without it. (Added at the end of the form after its first
    /// publication; the first form, which ends at `consult`, still calls and reads.)
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub about: Option<Id>,
}

/// The first published form of [`AskSpec`], which ends at `consult`: what a caller built against it sends, what an
/// ask stored before the field holds, and what a read gives (a form inside a longer answer has no field to leave out).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpecFirst {
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    pub who: Vec<Id>,
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    pub consult: bool,
}

/// How an ask settled. It holds no go for any effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settled {
    Decided {
        option: String,
    },
    /// No rule: the counted words, by person, once they met the need.
    Collected {
        words: Vec<(Id, String)>,
    },
    /// The cutoff came first: the asker's default branch.
    ByDefault {
        branch: DefaultBranch,
    },
    /// A consult's cutoff: no answer came.
    NoAnswer,
    /// The rule's answer was not given and can no longer be: one asked said otherwise (all of a set), or too few
    /// are left to reach the number (at least N).
    No,
    /// The words disagree past the rule: as many for the answer as against it (all of a set), or two options each
    /// reached the number (at least N). Nobody is picked.
    Conflict,
    /// The answer is the ask's closing result. No option was picked.
    InWords,
}

/// How one try was disposed. A fact about the try, never a state of the task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TryDisposition {
    /// The start was refused: the try did not go on as a model's start.
    RefusedStart,
    /// The try went on. Recording it does not release an open try.
    Continued,
    /// A receipt of a row for this try. A different reason is a different receipt.
    RowReceipt,
}

/// The brief of a task. It is kept as the text document of the task's entity and nowhere else; a change of it
/// (`tasks.revise`) is a new revision in that document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    pub objective: String,
    pub intent: String,
    pub limits: Vec<String>,
    /// Handles of what to read first, never pasted text.
    pub read_first: Vec<String>,
    pub done_means: Vec<String>,
    pub ask_when: Vec<String>,
}

/// `tasks.revise`: what changes of a task; `None` leaves a part as it is. Called AT THE TASK'S PLACE by the task's
/// owner. A change of any part of the brief makes a new revision; the line and the priority are replaced in place.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReviseArgs {
    pub task: Id,
    pub line: Option<String>,
    pub objective: Option<String>,
    pub intent: Option<String>,
    pub limits: Option<Vec<String>>,
    pub read_first: Option<Vec<String>>,
    pub done_means: Option<Vec<String>>,
    pub ask_when: Option<Vec<String>>,
    /// A small number a tracker gives (0: none). Kept, never read by this pack.
    pub priority: Option<u8>,
    /// The task's edit number the caller read (`Revised::edits`; every revise that writes bumps it). The body of
    /// the tracker's pack MUST name it, and a task that moved since is refused `tasks.moved_since_read`, nothing
    /// written; for the owner it is optional. (Added at the end of the form after its first publication: written
    /// only when set, so a value without it is the first form byte for byte; the first form reads as `None`.)
    #[serde(default, deserialize_with = "tail")]
    pub expected: Option<u32>,
    /// What the task waits on, set again (`None` keeps it): an import that opened a row before the row it depends
    /// on wires the two once both stand. By the owner only. (Added at the end of the form after its third
    /// publication, with `open_to_take`.)
    #[serde(default, deserialize_with = "tail")]
    pub waits_on: Option<Vec<Id>>,
    /// Whether the task is open to take, set again (`None` keeps it). By the owner only.
    #[serde(default, deserialize_with = "tail")]
    pub open_to_take: Option<bool>,
}

/// The tail of the form is written as far as its last field that is set, each field before it in its own place
/// (`None` too), so a form with none of them set is the first form byte for byte, and a wiring with no `expected`
/// does not read as one.
impl Serialize for ReviseArgs {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut form = to.serialize_struct("ReviseArgs", 12)?;
        form.serialize_field("task", &self.task)?;
        form.serialize_field("line", &self.line)?;
        form.serialize_field("objective", &self.objective)?;
        form.serialize_field("intent", &self.intent)?;
        form.serialize_field("limits", &self.limits)?;
        form.serialize_field("read_first", &self.read_first)?;
        form.serialize_field("done_means", &self.done_means)?;
        form.serialize_field("ask_when", &self.ask_when)?;
        form.serialize_field("priority", &self.priority)?;
        let set = [
            self.expected.is_some(),
            self.waits_on.is_some(),
            self.open_to_take.is_some(),
        ];
        let last = set.iter().rposition(|set| *set).map_or(0, |at| at + 1);
        if last > 0 {
            form.serialize_field("expected", &self.expected)?
        } else {
            form.skip_field("expected")?
        }
        if last > 1 {
            form.serialize_field("waits_on", &self.waits_on)?
        } else {
            form.skip_field("waits_on")?
        }
        if last > 2 {
            form.serialize_field("open_to_take", &self.open_to_take)?
        } else {
            form.skip_field("open_to_take")?
        }
        form.end()
    }
}

impl ReviseArgs {
    /// A revision of this task that changes nothing yet.
    pub fn of(task: Id) -> ReviseArgs {
        ReviseArgs {
            task,
            line: None,
            objective: None,
            intent: None,
            limits: None,
            read_first: None,
            done_means: None,
            ask_when: None,
            priority: None,
            expected: None,
            waits_on: None,
            open_to_take: None,
        }
    }
}

/// What `tasks.revise` answers: the task and the number of the brief's newest revision. Never words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revised {
    pub task: Id,
    pub revision: u32,
    /// The task's edit number after this revise: name it as `ReviseArgs::expected` in the next one. (Added at the
    /// end after the form's first publication: a caller's copy that ends at `revision` reads the answer.)
    #[serde(default, deserialize_with = "tail")]
    pub edits: u32,
}

/// `tasks.create`. The task is made at the call's place (call it at the project).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateArgs {
    /// The one line.
    pub line: String,
    /// Any role but `Ask` (an ask is made by `tasks.ask`) and `Checkin` (by `tasks.checkin`).
    pub role: Role,
    pub brief: Brief,
    pub parent: Option<Id>,
    /// The tasks it waits on: it is ready when each has a result.
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    /// Its type: an id of the pack `task-types`. Kept, never read by this pack.
    pub type_ref: Option<Id>,
    /// Someone on the project's roster; `None` leaves it open.
    pub assignee: Option<Id>,
    /// `None` reads the key `tasks.open_to_take` (on by default; a watcher is never opened by it).
    pub open_to_take: Option<bool>,
    /// A watcher: at `due` the pack writes its result, and what waits on it is ready.
    pub watch: bool,
    /// The thread or message it was made from, when it was.
    pub origin: Option<Id>,
    /// The rows of Memory the task is made from (a repository, a finding): its entity is written from them, Memory
    /// refuses one the caller is not shown, and an erase of one takes the task and every row that hangs on it. At
    /// most `ceilings::SOURCES`. (Added at the end of the form after its first publication; the first form, which
    /// ends at `origin`, still reads as the real type, through `tail`.) Always written, so that the field after it
    /// reads in its own place.
    #[serde(default, deserialize_with = "tail")]
    pub written_from: Vec<RowKey>,
    /// A caller's key, at most `ceilings::CALLER_KEY_BYTES` bytes: with it the task's id is made from the key, the
    /// place and the maker, not from the act, so one caller asking for "the one task of this" from two acts gets
    /// one task: a create that finds the task of that key standing writes nothing and answers it
    /// (`Created::already_stood`). `None`: every create makes a task, as before. (Added at the end of the form after
    /// its second publication; the forms that end at `origin` and at `written_from` still call.)
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub caller_key: Option<Vec<u8>>,
}

/// `tasks.create` whole: the published [`CreateArgs`], which stays as the callers that spell out its every field
/// write it, then the two fields of the review, then the task's short name. A task with neither is made by
/// `CreateArgs` alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedCreateArgs {
    pub create: CreateArgs,
    /// Who accepts the task's result: a person of the vault, member or agent, who may accept at the task's place.
    /// With one named the holder's `tasks.finish` ends nothing: the result waits, the task reads `Blocked` on this
    /// one ([`WaitSeen::Review`]), who accepts it (`tasks.accept`), sends it back with words (`tasks.redo`) or hands
    /// the review to another person (`tasks.reassign`). `None`: a finish ends the task, as before.
    pub reviewer: Option<Id>,
    /// What happens when the reviewer does not answer: the result counts as accepted this long after it was put to
    /// them. `None`: it waits. Only with a `reviewer`, and more than 0.
    pub accept_after_ms: Option<u64>,
    /// A short name to show the task by beside its line ("Iroh P2P transport"). It is kept trimmed; one that is blank
    /// once trimmed is no short name. At most 40 characters (characters, not bytes) and no control character or line
    /// break: a longer one is refused `tasks.input_too_large`, one with a control character
    /// `tasks.input_unreadable`, and nothing is written. `None`: the task has none. (Added at the end of the form on
    /// 29 Dec 2026: written only when set, so a create without it is the form before, byte for byte.)
    pub short_name: Option<String>,
}

impl From<CreateArgs> for ReviewedCreateArgs {
    fn from(create: CreateArgs) -> ReviewedCreateArgs {
        ReviewedCreateArgs {
            create,
            reviewer: None,
            accept_after_ms: None,
            short_name: None,
        }
    }
}

/// One form with the fields of `create` first. With no reviewer and no short name it is `create`'s, byte for byte;
/// with either every field of the review stands in its place, a caller's key that is not there too, and the short
/// name follows only when set.
impl Serialize for ReviewedCreateArgs {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let ReviewedCreateArgs {
            create,
            reviewer,
            accept_after_ms,
            short_name,
        } = self;
        if reviewer.is_none() && accept_after_ms.is_none() && short_name.is_none() {
            return create.serialize(to);
        }
        let mut form = to.serialize_struct("CreateArgs", 15 + usize::from(short_name.is_some()))?;
        form.serialize_field("line", &create.line)?;
        form.serialize_field("role", &create.role)?;
        form.serialize_field("brief", &create.brief)?;
        form.serialize_field("parent", &create.parent)?;
        form.serialize_field("waits_on", &create.waits_on)?;
        form.serialize_field("due", &create.due)?;
        form.serialize_field("type_ref", &create.type_ref)?;
        form.serialize_field("assignee", &create.assignee)?;
        form.serialize_field("open_to_take", &create.open_to_take)?;
        form.serialize_field("watch", &create.watch)?;
        form.serialize_field("origin", &create.origin)?;
        form.serialize_field("written_from", &create.written_from)?;
        form.serialize_field("caller_key", &create.caller_key)?;
        form.serialize_field("reviewer", reviewer)?;
        form.serialize_field("accept_after_ms", accept_after_ms)?;
        if short_name.is_some() {
            form.serialize_field("short_name", short_name)?;
        } else {
            form.skip_field("short_name")?;
        }
        form.end()
    }
}

/// What `tasks.create` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Created {
    pub task: Id,
    pub state: TaskState,
    /// True when the create named a caller's key whose task stood already: nothing was made, and `task` and `state`
    /// are the standing task's. Older answers end at `state` and read as `false`; a present byte
    /// must be a valid flag.
    #[serde(default, deserialize_with = "tail")]
    pub already_stood: bool,
}

/// The input of `tasks.get`, `tasks.accept`, `tasks.take` and `tasks.ask.withdraw` (the ask's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// Opt in to a length-delimited dispatch projection after the normal `tasks.get` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchQuery {
    pub task: Id,
    pub dispatch_view: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchSeen {
    pub task: Id,
    pub place: Place,
    pub given: Id,
    pub by: Id,
    pub to: Id,
    pub attempt: Option<Id>,
    pub revision: u32,
    pub digest: [u8; 32],
    pub versions: Vec<(RowKey, Id)>,
}

/// A checkpoint of both exact-place tables. An absent identity must be
/// explicit, not a missing field. Program's cut has the same wire shape as T.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedState {
    pub tasks: TableCut,
    pub program: TableCut,
    #[serde(deserialize_with = "Option::deserialize")]
    pub holder: Option<Id>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub attempt: Option<Id>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub hand_in: Option<Id>,
}

/// Where "done means met" was judged: the revision of the brief it was judged against and who judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub brief_revision: u32,
    pub by: Id,
}

/// `tasks.finish`: the result of the caller's open try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishArgs {
    pub task: Id,
    /// The try the caller holds, as `tasks.accept` answered it; `None`: the caller's open try.
    pub attempt: Option<Id>,
    pub result: String,
    /// The ask or the review that stood behind this settlement, when one did.
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

/// What a move answers: the task, the state it reads as after the move, and the try the move opened or acted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub task: Id,
    pub state: TaskState,
    pub attempt: Option<Id>,
}

/// `tasks.ask`: an ask as a child of `task` (`None`: an ask of the caller's own, with no parent). The form as first
/// published with `about` (written only when set); a caller's key travels in `KeyedAskArgs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgs {
    pub task: Option<Id>,
    pub spec: AskSpec,
}

/// The first published form of [`AskArgs`] (its form ends at `consult`), which a caller built against it still sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskArgsFirst {
    pub task: Option<Id>,
    pub spec: AskSpecFirst,
}

/// The input of `tasks.ask` with a caller's key, at most `ceilings::CALLER_KEY_BYTES` bytes: with it the ask's id is
/// made from the key, the place, the asker and the calling pack, not from the act, so one asker asking "the one ask
/// of this" from two acts gets one ask: an ask that finds the ask of that key standing writes nothing and answers it
/// (`KeyedAsked::already_stood`). Without a key it is written as [`AskArgs`], byte for byte; with one, `about` is
/// written with its tag, then the key. Every form of `tasks.ask` reads as this (a missing tail is absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyedAskArgs {
    pub ask: AskArgs,
    pub caller_key: Option<Vec<u8>>,
}

impl Serialize for KeyedAskArgs {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(key) = &self.caller_key else {
            return self.ask.serialize(s);
        };
        (
            self.ask.task,
            AskSpecFirst::from(self.ask.spec.clone()),
            self.ask.spec.about,
            Some(key),
        )
            .serialize(s)
    }
}

impl<'de> Deserialize<'de> for KeyedAskArgs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<KeyedAskArgs, D::Error> {
        #[derive(Deserialize)]
        struct Written {
            task: Option<Id>,
            spec: AskSpecFirst,
            #[serde(default, deserialize_with = "tail")]
            about: Option<Id>,
            #[serde(default, deserialize_with = "tail")]
            caller_key: Option<Vec<u8>>,
        }
        let Written {
            task,
            spec,
            about,
            caller_key,
        } = Written::deserialize(d)?;
        Ok(KeyedAskArgs {
            ask: AskArgs {
                task,
                spec: AskSpec {
                    about,
                    ..spec.into()
                },
            },
            caller_key,
        })
    }
}

/// What `tasks.ask` and `tasks.consult` answer, at once: the handle. (The answer is a [`KeyedAsked`]; this form is
/// its head, as first published.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub ask: Id,
    pub state: TaskState,
}

/// The whole answer of `tasks.ask` and `tasks.consult`: [`Asked`], then `already_stood`: true when the ask named a
/// caller's key whose ask stood already: nothing was made, and the handle is the standing ask's. A caller's copy that
/// ends at `state` reads the answer, as postcard leaves trailing bytes unread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedAsked {
    pub asked: Asked,
    #[serde(default, deserialize_with = "tail")]
    pub already_stood: bool,
}

/// The result that closed a task, as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub outcome: Outcome,
    pub text: String,
    pub attempt: Option<Id>,
    pub by: Id,
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

/// One word on an ask, as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordSeen {
    pub by: Id,
    pub option: String,
    pub evidence: Vec<Id>,
    pub counted: bool,
}

/// An ask, as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSeen {
    pub asker: Id,
    /// The form as first published: a read does not give `about`, so a reader's copy from before it reads every ask.
    pub spec: AskSpecFirst,
    pub words: Vec<WordSeen>,
    pub settlement: Option<Settled>,
}

/// One task as a read gives it: its row, and what its facts, results and reports say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSeen {
    pub task: Id,
    pub line: String,
    pub role: Role,
    pub state: TaskState,
    /// Everything it waits on has a result. A dependency the reader cannot see counts as not done.
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
    /// The holder of the open try, and the try.
    pub holder: Option<Id>,
    pub attempt: Option<Id>,
    pub partner: Option<Id>,
    pub open_to_take: bool,
    pub watch: bool,
    /// What it waits on, while blocked: what its holder reported, or the reviewer its result waits for (a person's
    /// id; [`WaitSeen::Review`] says which of the two it is).
    pub blocked_on: Vec<Id>,
    /// Both people named, when two Assigned facts name different ones.
    pub fork: Option<(Id, Id)>,
    /// `tasks.get` gives the brief; `tasks.list` and `tasks.tree` leave it out.
    pub brief: Option<Brief>,
    pub result: Option<ResultSeen>,
    /// For the role `Ask`.
    pub ask: Option<AskSeen>,
    pub key: RowKey,
    pub done_at: Option<Moment>,
}

/// What a task waits on, by the KIND of the wait: the case's name is the kind. A read that gives one tells a result
/// that waits for its reviewer from every other block; a block its holder reported (`tasks.report`, `tasks.wait`) is
/// `TaskState::Blocked` with `TaskSeen::blocked_on` and none of these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitSeen {
    /// The holder's result is in and waits for the one who accepts it.
    Review(ReviewSeen),
}

/// A result that waits for its reviewer. It is not the task's yet: `TaskSeen::result` stays empty, and no row of
/// `tasks.result` stands, until it is accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSeen {
    /// Who accepts it or sends it back.
    pub reviewer: Id,
    /// The waiting result's own id: `tasks.tries` names it so when it was sent back.
    pub result: Id,
    pub attempt: Id,
    /// Who handed it in, when, and what `tasks.finish` said.
    pub by: Id,
    pub at: Moment,
    pub text: String,
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

/// What `tasks.get` says after its [`TaskSeen`], for a task with a reviewer or a short name only: a reader of
/// `TaskSeen` alone reads on, as postcard leaves trailing bytes unread, and an answer without it reads as a task with
/// no reviewer and no short name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskReview {
    /// Who accepts the task's result now: the one named at the create, or the one the review was handed to.
    #[serde(default, deserialize_with = "tail")]
    pub reviewer: Option<Id>,
    /// What happens when they do not answer: `None`, it waits; else the result counts as accepted after this time.
    #[serde(default, deserialize_with = "tail")]
    pub accept_after_ms: Option<u64>,
    /// The result that waits for them, while one does.
    #[serde(default, deserialize_with = "tail")]
    pub wait: Option<WaitSeen>,
    /// The task's short name ([`ReviewedCreateArgs::short_name`]), when it has one; a task made before the field
    /// has none. (Added at the end of the form on 29 Dec 2026: written only when set, so the answer of a task without
    /// one is the form before, byte for byte; with one and no reviewer the three fields above stand as `None`.)
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub short_name: Option<String>,
}

/// A task of a page of `tasks.list` or `tasks.tree` and what it waits on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskWait {
    pub task: Id,
    pub wait: WaitSeen,
}

/// A task of a page of `tasks.list` or `tasks.tree` and its short name ([`ReviewedCreateArgs::short_name`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskShortName {
    pub task: Id,
    pub short_name: String,
}

/// `tasks.list` with the optional cut flags. The original `ListArgs` of `pack-tasks` remains constructible by callers
/// that spell out every field of the published form.
#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    pub asked: Option<Id>,
    pub origin: Option<Id>,
    pub role: Option<Role>,
    pub live_only: bool,
    pub count: u32,
    #[serde(default, deserialize_with = "tail")]
    pub after: Option<Id>,
    #[serde(default, deserialize_with = "tail")]
    pub ready_only: bool,
    /// Include a cut of the whole table. Only for an unfiltered page.
    #[serde(default, deserialize_with = "tail")]
    pub cut: bool,
    /// A peer's local stamp read. Returns the same cut without loading a reply page.
    #[serde(default, deserialize_with = "tail")]
    pub stamp_only: bool,
    /// The newest made first, in place of the order of their ids (and, with `ready_only`, in place of the order their
    /// owner gave). Every task asked for is put in this order before the page is cut; `next` goes on in it.
    #[serde(default, deserialize_with = "tail")]
    pub newest_first: bool,
}

// Write through the last true flag, retaining intervening false tags in postcard.
impl Serialize for ListQuery {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let has_stamp = self.stamp_only || self.newest_first;
        let has_cut = self.cut || has_stamp;
        let has_ready = self.ready_only || has_cut;
        let tail = [has_ready, has_cut, has_stamp, self.newest_first];
        let len = 6 + tail.into_iter().filter(|written| *written).count();
        let mut form = to.serialize_struct("ListQuery", len)?;
        form.serialize_field("asked", &self.asked)?;
        form.serialize_field("origin", &self.origin)?;
        form.serialize_field("role", &self.role)?;
        form.serialize_field("live_only", &self.live_only)?;
        form.serialize_field("count", &self.count)?;
        form.serialize_field("after", &self.after)?;
        if has_ready {
            form.serialize_field("ready_only", &self.ready_only)?;
        }
        if has_cut {
            form.serialize_field("cut", &self.cut)?;
        }
        if has_stamp {
            form.serialize_field("stamp_only", &self.stamp_only)?;
        }
        if self.newest_first {
            form.serialize_field("newest_first", &true)?;
        }
        form.end()
    }
}

/// What `tasks.list` and `tasks.tree` answer: the `TasksSeen` prefix of `pack-tasks` followed, for an unfiltered cut
/// request only, by `cut`, where a task of the page has a result that waits for its reviewer, by `waits`, and where a
/// task of the page has a short name, by `short_names`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ListSeen {
    pub tasks: Vec<(u32, TaskSeen)>,
    pub more: bool,
    pub unreadable: u32,
    pub next: Option<Id>,
    #[serde(default, deserialize_with = "tail")]
    pub cut: Option<TableCut>,
    /// The tasks of this page whose result waits for a reviewer, in the page's order. A task that reads `Blocked` and
    /// is not among them waits on what its holder reported. (Added at the end of the form.)
    #[serde(default, deserialize_with = "tail")]
    pub waits: Vec<TaskWait>,
    /// The tasks of this page that have a short name, each with it, in the page's order. A task that is not among
    /// them has none. (Added at the end of the form on 29 Dec 2026.)
    #[serde(default, deserialize_with = "tail")]
    pub short_names: Vec<TaskShortName>,
}

// Positional bytes without a cut end where the published `TasksSeen` ends; the named form always says `cut`. A page on
// which no result waits for a reviewer says nothing of `waits`, and a page with no short name nothing of
// `short_names`, in either; positional bytes with short names write `cut` and `waits` in their places.
impl Serialize for ListSeen {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let positional = !to.is_human_readable();
        let with_names = !self.short_names.is_empty();
        let with_waits = !self.waits.is_empty() || (with_names && positional);
        let with_cut = self.cut.is_some() || with_waits || with_names || !positional;
        let len = 4 + usize::from(with_cut) + usize::from(with_waits) + usize::from(with_names);
        let mut form = to.serialize_struct("ListSeen", len)?;
        form.serialize_field("tasks", &self.tasks)?;
        form.serialize_field("more", &self.more)?;
        form.serialize_field("unreadable", &self.unreadable)?;
        form.serialize_field("next", &self.next)?;
        if with_cut {
            form.serialize_field("cut", &self.cut)?;
        }
        if with_waits {
            form.serialize_field("waits", &self.waits)?;
        }
        if with_names {
            form.serialize_field("short_names", &self.short_names)?;
        }
        form.end()
    }
}

/// A row of `tasks.result`. On a task with a reviewer it is written when the result is accepted, never before.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ResultRow {
    pub task: Id,
    pub attempt: Option<Id>,
    pub outcome: Outcome,
    pub text: String,
    /// Whose result it is: with a try, its holder's, also when a reviewer accepted it (the row's stamp names them).
    pub by: Id,
    #[serde(default)]
    pub behind: Option<Id>,
    #[serde(default)]
    pub judged: Option<Judged>,
}

// Positional readers need both option tags. Named rows must still omit absent fields so
// that a stored result reads and re-encodes to its original canonical bytes.
impl Serialize for ResultRow {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let positional = is_postcard::<S::Error>();
        let with_behind = positional || self.behind.is_some();
        let with_judged = positional || self.judged.is_some();
        let len = 5 + usize::from(with_behind) + usize::from(with_judged);
        let mut form = to.serialize_struct("ResultRow", len)?;
        form.serialize_field("task", &self.task)?;
        form.serialize_field("attempt", &self.attempt)?;
        form.serialize_field("outcome", &self.outcome)?;
        form.serialize_field("text", &self.text)?;
        form.serialize_field("by", &self.by)?;
        if with_behind {
            form.serialize_field("behind", &self.behind)?;
        }
        if with_judged {
            form.serialize_field("judged", &self.judged)?;
        }
        form.end()
    }
}

/// The one row of `tasks.settlement` of an ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementRow {
    pub ask: Id,
    pub how: Settled,
    /// The ids of the answers that settled it; empty when the cutoff did.
    pub answers: Vec<Id>,
}

/// How a task changed, as the tracker's filler is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackerHow {
    /// The task, one of its facts, or one of its results was written or changed.
    Changed,
    /// The task was archived, deleted or erased: `seen` is `None`.
    Gone,
}

/// The request of `tasks.tracker.changed`: a changed task with what its facts say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerChanged {
    pub task: Id,
    pub how: TrackerHow,
    pub seen: Option<TaskSeen>,
    /// The task's place, when the task is there to read: a filler's row about the task sits at this place, and a
    /// change from outside is a call of this pack's verbs AT this place. (Added at the end of the form.)
    pub place: Option<Place>,
    /// The task's edit number now (0 when it is gone): the tracker names it as `ReviseArgs::expected` in its revise.
    /// A task that moves after it is told again. (Added at the end of the form; a filler's copy that ends at `place`
    /// or before reads the head.)
    #[serde(default, deserialize_with = "tail")]
    pub edits: u32,
}

/// The answer of `tasks.tracker.changed`. A change from outside does not come back here: the filler calls this
/// pack's verbs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerTold {
    /// False when the filler keeps no mirror of this task.
    pub mirrored: bool,
}

/// `tasks.by_origin`: the tasks made from a thread or a message, at the call's place and at each of `also`, by their ids
/// and moments and with no word of a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByOriginArgs {
    /// Further places to read (a private thread's own), each as the reader is shown it.
    pub also: Vec<Place>,
}

/// One task that names what it was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginTask {
    pub task: Id,
    pub place: Place,
    /// The thread or message it was made from, as its maker named it.
    pub origin: Id,
    /// It has not ended.
    pub open: bool,
    /// Since when an open task waits: an ask for its answer; a task for what its holder reported, for its reviewer, or
    /// for its resume after a pause.
    pub wait_since: Option<Moment>,
    /// Who an open task is assigned to, and since when.
    pub with: Option<(Id, Moment)>,
    /// When it was done.
    pub completed_at: Option<Moment>,
}

/// What `tasks.by_origin` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByOriginSeen {
    pub tasks: Vec<OriginTask>,
    /// The rows there that do not read as a task.
    pub unreadable: u32,
}

/// The state a task reads as. The last three are an ask's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TaskState {
    /// No one is assigned.
    Open,
    Assigned,
    /// Accepted or taken: a try is open.
    Taken,
    /// Taken, and it waits: on what its holder reported, or for the reviewer of its holder's result.
    Blocked,
    /// A try lapsed and may not be taken again without a person.
    Unconfirmed,
    Done,
    Failed,
    Cancelled,
    /// Two Assigned facts name different people (two of the owner, or two takes that met): nobody is picked, both
    /// are named, and the task's owner resolves it by `assign` or `reassign`. A result either wrote is kept.
    Forked,
    /// An ask that waits for its answers.
    Asked,
    /// An ask with its one settlement.
    Settled,
    /// An ask its asker withdrew before it settled.
    Withdrawn,
}

/// How a result ends a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    Failed,
}

/// `T`, a cut of the task table at one exact place of the bound vault, compared only under the same authorized view.
/// `stamp` is opaque: a digest of the place and every standing row of the table by key, with its version
/// and the act that wrote it. `revision` counts those rows and the tasks' entity edits; `through` is the highest
/// carried source ordinal. Neither is a clock, and neither stands in for the stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableCut {
    pub stamp: Id,
    pub revision: u64,
    pub through: u64,
}

/// The role of a task's row. One kind of row, six roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    Task,
    Goal,
    Milestone,
    Habit,
    /// One occurrence of a habit: a child done at once.
    Checkin,
    /// A question to people (or, as a consult, to an agent): a child task assigned to each one asked.
    Ask,
}

impl From<AskSpecFirst> for AskSpec {
    fn from(first: AskSpecFirst) -> AskSpec {
        let AskSpecFirst {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
        } = first;
        AskSpec {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
            about: None,
        }
    }
}

impl From<AskSpec> for AskSpecFirst {
    fn from(spec: AskSpec) -> AskSpecFirst {
        let AskSpec {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
            about: _,
        } = spec;
        AskSpecFirst {
            what,
            options,
            rec,
            who,
            need,
            decide,
            until,
            default,
            consult,
        }
    }
}

impl CreateArgs {
    /// A task of one line and nothing else.
    pub fn line(line: &str) -> CreateArgs {
        CreateArgs {
            line: line.to_string(),
            role: Role::Task,
            brief: Brief::default(),
            parent: None,
            waits_on: Vec::new(),
            due: None,
            type_ref: None,
            assignee: None,
            open_to_take: None,
            watch: false,
            origin: None,
            written_from: Vec::new(),
            caller_key: None,
        }
    }
}

impl From<AskArgsFirst> for AskArgs {
    fn from(first: AskArgsFirst) -> AskArgs {
        AskArgs {
            task: first.task,
            spec: first.spec.into(),
        }
    }
}

impl TaskState {
    /// True for a state no move leaves but a redo: done, failed, cancelled, settled, withdrawn. A fork is no end:
    /// its owner resolves it, or cancels the task.
    pub fn is_end(self) -> bool {
        matches!(
            self,
            TaskState::Done
                | TaskState::Failed
                | TaskState::Cancelled
                | TaskState::Settled
                | TaskState::Withdrawn
        )
    }

    /// The state's word (`open`, `assigned`, `taken`, `blocked`, `unconfirmed`, `done`, `failed`, `cancelled`,
    /// `forked`, `asked`, `settled`, `withdrawn`).
    pub fn word(self) -> &'static str {
        match self {
            TaskState::Open => "open",
            TaskState::Assigned => "assigned",
            TaskState::Taken => "taken",
            TaskState::Blocked => "blocked",
            TaskState::Unconfirmed => "unconfirmed",
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Cancelled => "cancelled",
            TaskState::Forked => "forked",
            TaskState::Asked => "asked",
            TaskState::Settled => "settled",
            TaskState::Withdrawn => "withdrawn",
        }
    }
}

impl Role {
    /// The role's word, as a row's field and a refusal spell it (`task`, `goal`, `milestone`, `habit`, `checkin`, `ask`).
    pub fn word(self) -> &'static str {
        match self {
            Role::Task => "task",
            Role::Goal => "goal",
            Role::Milestone => "milestone",
            Role::Habit => "habit",
            Role::Checkin => "checkin",
            Role::Ask => "ask",
        }
    }

    /// The role a word spells; `None` for any other word.
    pub fn from_word(word: &str) -> Option<Role> {
        [
            Role::Task,
            Role::Goal,
            Role::Milestone,
            Role::Habit,
            Role::Checkin,
            Role::Ask,
        ]
        .into_iter()
        .find(|role| role.word() == word)
    }
}

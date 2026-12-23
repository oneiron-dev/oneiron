//! The compiled body of the views pack. Every entry reads through the view the Gate narrowed and answers with
//! output bytes and a batch; a read answers an empty batch and marks nothing. The power was judged before it runs.

mod activity;
mod mark;
mod section;

use crate::declaration::{PAGE_DEFAULT, SCAN_WINDOW, declaration, declared_kinds, declared_verbs};
use crate::forms::Mark;
use crate::order::MarkInForce;
use crate::{keys, kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The most bytes of one item's line, and the most people one item names: ceilings that keep the process alive,
/// not a policy (the chief's rule 5). A refusal names the ceiling.
pub const MAX_LINE_BYTES: usize = 16_384;
pub const MAX_CONCERNS: usize = 1_024;

/// An activity item as it is kept: the producer that acted (proved), what happened, the producer's event, one line
/// of the row it is about, and who it concerns. Its source is `about`: an erase of that row takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ItemRow {
    pub producer: Id,
    pub what: Name,
    pub event: Id,
    pub line: String,
    pub concerns: Vec<Id>,
    pub about: RowKey,
}

/// A reader's mark as it is kept: ids, a mark and moments, no word of content. Its source is the item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MarkRow {
    pub reader: Id,
    pub item: RowKey,
    pub mark: Mark,
    pub until: Option<Moment>,
    pub set_at: Moment,
}

impl MarkRow {
    /// The kept row in the form the rule reads, whether it stands or gave way (`activity::in_force` says which).
    pub fn kept(&self) -> MarkInForce {
        MarkInForce {
            mark: self.mark,
            until: self.until,
            set_at: self.set_at,
        }
    }
}

/// The bytes of a thread's id at the head of an item's key.
pub(crate) const THREAD_BYTES: usize = 33;

/// The key of an item: what makes it THIS item. First the thread (the row it is about), so the items of one thread
/// stand together; then a fingerprint of the place it was added at, the producer that acted, what happened and the
/// producer's event (old `notification_id`: producer and event). The same event of the same producer at the same
/// place about the same row lands on the same row, whoever's view is asked; at another place or about another row
/// it is another item, so no put lands on an item the act is not shown.
pub(crate) fn item_key(
    place: &Place,
    about: &RowKey,
    producer: &Id,
    what: &Name,
    event: &Id,
) -> RowKey {
    let place = postcard::to_allocvec(place).expect("a place encodes: plain data");
    let id = Id::of(
        purposes::ACTIVITY_ITEM,
        &[
            place.as_slice(),
            &producer.to_stored(),
            what.as_str().as_bytes(),
            &event.to_stored(),
        ],
    );
    RowKey::new(
        kinds::ACTIVITY_ITEM,
        [group_of(about).to_stored(), id.to_stored()].concat(),
    )
}

/// The key of a reader's mark on an item: the reader's id, then `/` and a fingerprint of the item. It hangs on the
/// reader's whole id, so the mark goes with the erase of that person or agent (the kind's `goes_with`).
pub(crate) fn mark_key(reader: &Id, item: &RowKey) -> RowKey {
    let of_item = Id::of(
        purposes::MARK,
        &[
            &reader.to_stored(),
            item.table.as_str().as_bytes(),
            &item.key,
        ],
    );
    RowKey::new(
        kinds::MARK,
        [reader.to_stored().as_slice(), b"/", &of_item.to_stored()].concat(),
    )
}

/// The group of lines about one row (a thread, a run).
pub(crate) fn group_of(about: &RowKey) -> Id {
    Id::of(
        purposes::GROUP,
        &[about.table.as_str().as_bytes(), &about.key],
    )
}

/// The body a host adds beside the declaration.
pub struct ViewsBody;

impl CompiledBody for ViewsBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name != &verbs::AGENT_INBOX {
            return Ok(PowerRequirement::ordinary());
        }
        let args: crate::forms::AgentInboxArgs = args_of(name, cx, input)?;
        if args.agent == cx.for_whom.id {
            return Ok(PowerRequirement::ordinary());
        }
        if pick.called_by_a_body() {
            return Err(Refusal::new(
                words::NOT_YOUR_MARK,
                "an inbox is read by its own reader, and another reader's by direct inbox authority",
            ));
        }
        Ok(PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::ACTIVITY_ADD {
            activity::add(cx, view, memory, args_of(name, cx, input)?)
        } else if name == &verbs::ACTIVITY {
            activity::read_activity(cx, view, args_of(name, cx, input)?)
        } else if name == &verbs::AGENT_INBOX {
            activity::read_agent_inbox(cx, view, core, args_of(name, cx, input)?)
        } else if name == &verbs::NEEDS_YOU {
            activity::read_needs_you(cx, view, args_of(name, cx, input)?)
        } else if name == &verbs::MARK {
            mark::mark(cx, view, memory, args_of(name, cx, input)?)
        } else if name == &verbs::BOARD_SECTION {
            section::fill(cx, view, args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The verb's own form: the frame read as its declaration says, then its `args`.
fn args_of<T: DeserializeOwned>(verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
    let decl = declared_verbs()
        .into_iter()
        .find(|v| &v.name == verb)
        .ok_or_else(|| no_such_entry(verb))?;
    let frame = read_input(&decl, &cx.place, input)?;
    postcard::from_bytes(&frame.args).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the arguments of {verb} do not read as its input form"),
        )
    })
}

pub(crate) fn kind(name: &Name) -> KindDecl {
    declared_kinds()
        .into_iter()
        .find(|k| &k.name == name)
        .expect("a kind of this pack is declared")
}

/// Memory is told the act's proved writer (a person, an agent, the outside); where the door names none, the proved
/// actor with a class that claims no person.
pub(crate) fn writer(cx: &ActContext, memory: &dyn MemoryCalls) -> WriteContext {
    WriteContext {
        writer: memory.writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Agent,
        }),
        at: cx.at,
    }
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: postcard::to_allocvec(output).expect("an output form encodes: plain data"),
        batch,
        ..Answer::default()
    })
}

/// A number of the vault's Settings, at least 1.
fn number(cx: &ActContext, key: &Name, default: i64) -> usize {
    cx.settings
        .get(key)
        .and_then(Value::as_int)
        .unwrap_or(default)
        .max(1) as usize
}

/// The rows a page was asked to hold, or the key `views.page_default`. Zero is refused; no ceiling cuts the ask (old #5059).
pub(crate) fn page_size(cx: &ActContext, asked: Option<u32>) -> Result<usize, Refusal> {
    match asked {
        Some(0) => Err(Refusal::new(
            words::PAGE_ZERO,
            "a page holds one row or more; read on with the cursor `next`",
        )),
        Some(n) => Ok(n as usize),
        None => Ok(number(cx, &keys::PAGE_DEFAULT, PAGE_DEFAULT)),
    }
}

/// The rows one window reads (the key `views.scan_window`).
pub(crate) fn scan_window(cx: &ActContext) -> usize {
    number(cx, &keys::SCAN_WINDOW, SCAN_WINDOW)
}

/// The bytes of a line quoted in a row of the board's section (the key `views.section.reason_bytes`): the whole line
/// while it is not set.
pub(crate) fn section_reason_bytes(cx: &ActContext) -> usize {
    match cx.settings.get(&keys::SECTION_REASON_BYTES) {
        None | Some(Value::Absent) => usize::MAX,
        Some(most) => most
            .as_int()
            .and_then(|most| usize::try_from(most).ok())
            .unwrap_or(0),
    }
}

/// Whether `views.needs_you.show` (or the caller's choice) puts exceptions first.
pub(crate) fn exceptions_first(cx: &ActContext, asked: Option<&Name>) -> bool {
    let show = asked
        .cloned()
        .or_else(|| match cx.settings.get(&keys::NEEDS_YOU_SHOW) {
            Some(Value::Name(n)) => Some(n.clone()),
            _ => None,
        });
    show.is_none_or(|n| n != keys::SHOW_EVERYTHING)
}

pub(crate) fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the views pack has no entry {name}"),
    )
}

pub(crate) fn no_such_item() -> Refusal {
    Refusal::new(
        words::NO_SUCH_ITEM,
        "no such item is shown to this reader at this place",
    )
}

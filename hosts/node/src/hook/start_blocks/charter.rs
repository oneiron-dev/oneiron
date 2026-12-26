//! The charter of a start: the person's own newest note of those its block asks for, not the room's. The list gives us a
//! version before we decide to read any text: a session's first start in a generation reads it and shows it whole, and
//! the next name the versioned read until the page or the context changes (the Setting `notes.start.charter`).
//!
//! A block that is folded shows that one line each time, and leaves the mark of what was delivered whole as it stands.

use super::super::standing::{self, Epoch, Stamp};
use super::super::stream::Answers;
use super::super::{
    CHARTER_SHOWN, DIRECTION_SHOWN, Hook, Part, Unread, document_slice, result_of, text_of,
    utc_text, view,
};
use super::{Answer, View, direct};
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::definition::Query;
use pack_notes::forms::ListArgs;
use serde_json::{Value, json};

/// The block of the view that shows it.
pub(super) const BLOCK: &str = "charter";
/// What the block reads, and what reads the text.
pub(super) const READ: &str = "notes.list";
const TEXT: &str = "memory.read_document_at";

/// What `query` asks of the list; `None` where it asks with something of its reader's, or with what does not read.
pub(super) fn list_args(query: &Query) -> Option<ListArgs> {
    let mut input = Vec::new();
    for source in &query.args {
        let ArgSource::Literal(bytes) = source else {
            return None;
        };
        input.extend_from_slice(bytes);
    }
    postcard::from_bytes(&input).ok()
}

/// The same as a start writes it at the door: an order and a moment only where one is said, for a door of before they
/// were.
pub(super) fn written(args: &ListArgs) -> String {
    let ListArgs {
        kind,
        tag,
        about,
        count,
        order,
        since,
        approved_only,
        include_above,
    } = args;
    let mut written = json!({"kind": kind, "tag": tag, "about": about, "count": count});
    if let Some(order) = order {
        written["order"] = json!(order);
    }
    if let Some(since) = since {
        written["since"] = json!(since);
    }
    if *approved_only {
        written["approved_only"] = json!(true);
    }
    if *include_above {
        written["include_above"] = json!(true);
    }
    written.to_string()
}

enum Delivery {
    Reference,
    Whole(Option<Stamp>),
}

pub(in crate::hook) struct Charter {
    note: Value,
    delivery: Delivery,
    /// Its block, by the block's number in the view.
    pub at: usize,
    /// Its block says a size of its own.
    pub sized: bool,
}

/// The charter of this start, where its view shows one, and whether it is shown whole. Its id goes to `recalled`.
pub(in crate::hook) fn select(
    hook: &Hook,
    view: &mut View,
    answers: &Answers<'_>,
    epoch: Option<Epoch>,
    recalled: &mut Vec<String>,
    unread: &mut Vec<Unread>,
) -> Option<Charter> {
    let at = view.blocks.iter().position(super::Block::is_charter)?;
    let block = &view.blocks[at];
    let own = block.query().and_then(|query| direct(query, answers));
    let listed = match &block.answer {
        Answer::Read(listed) => listed.as_array()?,
        // A start has never said that its own question was refused: a vault may have no notes at all.
        Answer::Unread(why) if own.is_none() => {
            unread.push(Unread::of("the charter", why));
            return None;
        }
        Answer::Unread(_) | Answer::Words(_) | Answer::Nothing => return None,
    };
    let writer = Some(&view.reader).filter(|reader| !reader.is_null())?;
    let policy = standing::policy(answers);
    if let (Some("title"), Some(epoch)) = (policy, &epoch) {
        epoch.charter(hook, writer, &Value::Null).forget();
    }
    let args = block.query().and_then(list_args);
    let tag = args.as_ref().and_then(|args| args.tag.as_deref());
    let own = |note: &&Value| {
        note["writer"] == *writer && tag.is_none_or(|tag| standing::has_tag(note, tag))
    };
    let newest = |notes: &[Value]| {
        let kept = block.keeps(notes.iter().filter(own));
        kept.first().map(|note| (*note).clone())
    };
    let mut note = newest(listed);
    // Keep the common indexed read small. Only if other writers fill the window do we need the entire authorized list,
    // in the same newest-first order.
    if note.is_none()
        && let Some(args) = &args
        && args
            .count
            .is_some_and(|window| listed.len() >= window as usize)
    {
        let all = ListArgs {
            count: None,
            ..args.clone()
        };
        let all = hook.call(READ, &written(&all)).ok();
        note = all.and_then(|all| newest(all["output"].as_array()?));
    }
    let (rows, folded, sized) = (listed.len(), block.folded, block.room.is_some());
    let stamp = epoch.zip(note.as_ref());
    let stamp = stamp.map(|(epoch, note)| epoch.charter(hook, writer, note));
    let block = &mut view.blocks[at];
    (block.rows, block.kept) = (rows, usize::from(note.is_some()));
    let note = note?;
    recalled.push(format!("note {}", text_of(&note["note"])));
    let delivery = if folded {
        Delivery::Reference
    } else {
        delivery(policy, stamp, &note)
    };
    Some(Charter {
        note,
        delivery,
        at,
        sized,
    })
}

fn delivery(policy: Option<&str>, stamp: Option<Stamp>, note: &Value) -> Delivery {
    if note["version"].is_null() {
        return Delivery::Whole(None);
    }
    if policy == Some("title") {
        return Delivery::Reference;
    }
    let Some(stamp) = stamp else {
        return Delivery::Whole(None);
    };
    if policy == Some("first") && stamp.noted() {
        return Delivery::Reference;
    }
    // An interrupted full delivery must retry even after a policy change.
    stamp.forget();
    Delivery::Whole(Some(stamp))
}

impl Charter {
    pub(in crate::hook) fn id(&self) -> String {
        text_of(&self.note["note"])
    }

    pub(in crate::hook) fn first_slice(&self) -> Option<String> {
        match self.delivery {
            Delivery::Reference => None,
            Delivery::Whole(_) => Some(document_slice(
                &self.note["note"],
                &self.note["version"],
                0,
                DIRECTION_SHOWN as u64,
            )),
        }
    }

    pub(in crate::hook) fn render(
        self,
        hook: &Hook,
        answer: Option<Result<Value, String>>,
        unread: &mut Vec<Unread>,
        lines: &mut Vec<String>,
        parts: &mut Vec<Part>,
    ) -> Option<Stamp> {
        let note = self.note;
        let id = &note["note"];
        let start = lines.len();
        let (args, pending) = match self.delivery {
            Delivery::Reference => {
                let args = read_args(id, &note["version"]);
                lines.push(reference(&note, &args)?);
                (args, None)
            }
            Delivery::Whole(stamp) => {
                let result = answer?.and_then(|a| result_of(TEXT, &a));
                let read = match result {
                    Ok(ref a) => &a["output"],
                    Err(e) => {
                        unread.push(Unread::of("the charter's text", &e));
                        return None;
                    }
                };
                let (text, stopped) = hook.charter_whole(id, read, unread);
                whole(lines, &note, read, &text, stopped);
                let pending = stamp.filter(|_| {
                    read["version"] == note["version"] && complete(read, &text, stopped)
                });
                (read_args(id, &read["version"]), pending)
            }
        };
        let name = view::line(format!("the charter, note {}", view::thing(text_of(id))));
        parts.push(Part::of(
            &lines[start],
            lines.len() - start,
            name,
            TEXT,
            &args,
            None,
        ));
        pending
    }
}

fn read_args(id: &Value, version: &Value) -> String {
    json!({"document": {"entity":id, "fork":null}, "at":version}).to_string()
}

fn reference(note: &Value, args: &str) -> Option<String> {
    let edited = utc_text(note["edited"].as_u64()? / 1000);
    let title = note["title"]
        .to_string()
        .replace('\u{85}', "\\u0085")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Some(view::line(format!(
        "- the charter at this place{}, {title}, edited {edited}: {}",
        view::stands(text_of(&note["note"])),
        view::call(format!("{TEXT} {args}"))
    )))
}

fn complete(read: &Value, text: &str, stopped: Option<u64>) -> bool {
    let Some(chars) = read["chars"].as_u64() else {
        return false;
    };
    let expected_stop = (chars > CHARTER_SHOWN).then_some(CHARTER_SHOWN);
    stopped == expected_stop && text.chars().count() as u64 == chars.min(CHARTER_SHOWN)
}

fn whole(lines: &mut Vec<String>, note: &Value, read: &Value, text: &str, stopped: Option<u64>) {
    let more = stopped
        .filter(|at| *at < CHARTER_SHOWN)
        .map(|at| format!("; more of it from character {at}, which {TEXT} reads"))
        .unwrap_or_default();
    lines.push(view::line(format!(
        "- the charter at this place, note {} at its version {}, written by {} ({} lines{more}):",
        view::thing(text_of(&note["note"])),
        view::thing(text_of(&read["pin"])),
        view::person(text_of(&note["writer"])),
        text.lines().count()
    )));
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    if let Some(at) = stopped.filter(|at| *at >= CHARTER_SHOWN) {
        let rest = json!({
            "document": { "entity": note["note"], "fork": null },
            "at": read["version"], "offset": at
        });
        lines.push(view::line(format!(
            "- the charter is shown to its first {at} of {} characters, the cap a start shows; \
             the rest, from character {at}: {}",
            text_of(&read["chars"]),
            view::call(format!("{TEXT} {rest}"))
        )));
    }
}

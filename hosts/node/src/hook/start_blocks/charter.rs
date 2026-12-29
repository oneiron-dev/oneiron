//! The charter of a start: the person's own newest note of those its block asks for, not the room's. The list gives us a
//! version before we decide to read any text: a session's first start in a generation reads it and shows it whole, and
//! the next name the versioned read until the page or the context changes (the Setting `notes.start.charter`).
//!
//! A block that is folded shows that one line each time, and leaves the mark of what was delivered whole as it stands.

use super::super::frame::{Unit, digest};
use super::super::standing::{self, Epoch, Stamp};
use super::super::stream::Answers;
use super::super::{
    CHARTER_SHOWN, DIRECTION_SHOWN, Hook, PERSONAL_NOTE, Part, Unread, document_slice, result_of,
    text_of, utc_text, view,
};
use super::{Answer, Page, View, direct};
use crate::door;
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::definition::Query;
use core_pack_api::rows::scope::{Axis, Place};
use pack_notes::forms::ListArgs;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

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
        exclude_writer_only,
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
    if let Some(exclude_writer_only) = exclude_writer_only {
        written["exclude_writer_only"] = json!(exclude_writer_only);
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
        note["kind"] != "conduct"
            && note["writer"] == *writer
            && tag.is_none_or(|tag| standing::has_tag(note, tag))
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
        "{PERSONAL_NOTE}{}, {title}, edited {edited}: {}",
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
        "{PERSONAL_NOTE}, note {} at its version {}, written by {} ({} lines{more}):",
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

/// A rule is read again where it stands: a list from below a project need not
/// carry its document. Only the same, still-approved version may supply text.
struct Rule {
    place: Place,
    note: Value,
    text: String,
    under: Value,
}

impl Rule {
    fn line(&self) -> String {
        let note = &self.note;
        let pin = note["pin"]
            .as_str()
            .map(view::thing)
            .unwrap_or_else(|| note["version"].to_string());
        view::line(format!(
            "- conduct note {} at its version {pin}, written by {}, approved by {} on {}, place {}:",
            view::thing(text_of(&note["note"])),
            view::person(text_of(&note["writer"])),
            view::person(text_of(&note["approved_by"])),
            utc_text(note["approved_at"].as_u64().unwrap() / 1000),
            view::thing(self.place_json()),
        ))
    }

    fn place_json(&self) -> String {
        self.note["place"].to_string()
    }

    fn read(&mut self, answer: Value) -> Result<(), String> {
        let out = &answer["output"];
        let now = &out["note"];
        let same = [
            "kind",
            "note",
            "place",
            "writer",
            "approved_by",
            "approved_at",
        ];
        if answer["receipt"]["partial"] == true
            || now["approved"] != true
            || now["status"] != "Sealed"
            || same.iter().any(|key| now[*key] != self.note[*key])
            || !now["approved_at"].is_u64()
            || !now["approved_by"].is_string()
            || !now["writer"].is_string()
            || now["version"].is_null()
            || now["version"] != out["version"]
            || (!self.note["version"].is_null() && self.note["version"] != now["version"])
        {
            return Err("the approval or version is unavailable or changed".into());
        }
        self.text = out["text"]
            .as_str()
            .ok_or("missing conduct text")?
            .to_owned();
        self.under = answer["receipt"]["under"].clone();
        self.note = now.clone();
        Ok(())
    }
}

/// The project read is made as the same reader, never as a vault-wide scanner.
/// Counting reachable ancestors gives a topological order even when a DAG has
/// a shortcut (one parent is also an ancestor of another parent).
fn projects(hook: &Hook, project: Axis) -> Result<BTreeSet<Axis>, String> {
    let Axis::One(id) = project else {
        return Ok(BTreeSet::new());
    };
    let read = hook.call("project.read_parent_chain", &json!(id).to_string())?;
    let places: Vec<(u32, Place)> =
        serde_json::from_value(read["output"]["ancestors"].clone()).map_err(|e| e.to_string())?;
    if read["receipt"]["partial"] == true || places.is_empty() {
        return Err("incomplete project ancestry".into());
    }
    Ok(places.into_iter().map(|(_, at)| at.project).collect())
}

fn rules(hook: &Hook, listed: &[Value], receipt: &Value) -> Result<Vec<Rule>, String> {
    let here = receipt
        .get("place")
        .cloned()
        .or_else(|| serde_json::from_str(hook.place.as_deref()?).ok());
    // Older doors need not return a typed place when there is no project.
    if listed.is_empty() && here.as_ref().is_none_or(|p| !p["project"].is_object()) {
        return Ok(Vec::new());
    }
    let here: Place =
        serde_json::from_value(here.unwrap_or_default()).map_err(|e| e.to_string())?;
    let family = projects(hook, here.project)?;
    let mut levels = BTreeMap::from([(here.project, family.len()), (Axis::Whole, 0)]);
    let mut seen = BTreeSet::new();
    let mut rules = Vec::new();
    for note in listed {
        if note["kind"] != "conduct" || note["approved"] != true || note["status"] != "Sealed" {
            return Err("the approved list is incomplete".into());
        }
        let place: Place =
            serde_json::from_value(note["place"].clone()).map_err(|e| e.to_string())?;
        // notes.list also admits places *inside* the call. A room below
        // this project (or another room) does not govern the project.
        let above = Place {
            project: place.project,
            ..here
        };
        if !above.is_inside(&place)
            || (place.project != Axis::Whole && !family.contains(&place.project))
        {
            continue;
        }
        let id = note["note"].as_str().ok_or("missing conduct id")?;
        if !seen.insert((id, note["version"].to_string())) {
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = levels.entry(place.project) {
            entry.insert(projects(hook, place.project)?.intersection(&family).count());
        }
        rules.push(Rule {
            place,
            note: note.clone(),
            text: String::new(),
            under: Value::Null,
        });
    }
    rules.sort_by_cached_key(|rule| {
        let p = rule.place;
        (
            levels[&p.project],
            p.project,
            p.relationship,
            p.facet,
            text_of(&rule.note["note"]),
        )
    });
    if !rules.is_empty() {
        read_rules(hook, &mut rules)?;
    }
    Ok(rules)
}

fn read_rules(hook: &Hook, rules: &mut [Rule]) -> Result<(), String> {
    const BRIEF: &str = "notes.brief.view";
    let told = hook.told(rules.len())?;
    let args: Vec<_> = rules
        .iter()
        .map(|rule| json!({"note":rule.note["note"]}).to_string())
        .collect();
    let calls = rules
        .iter()
        .zip(&args)
        .zip(&told)
        .map(|((rule, args), told)| {
            hook.params_at(Some(&rule.place_json()), BRIEF, args, Some(told))
        });
    let answers =
        door::ask_calls(&hook.door, &calls.collect::<Vec<_>>()).map_err(|e| e.to_string())?;
    if answers.len() != rules.len() {
        return Err("incomplete conduct read".into());
    }
    for (((rule, args), told), answer) in rules.iter_mut().zip(&args).zip(&told).zip(answers) {
        rule.read(hook.answered(BRIEF, args, told, answer)?)?;
    }
    Ok(())
}

/// Conduct is one atomic unit of the fit: cutting even the framing leaves
/// the whole generation due. Never infer an empty list from a missing read.
pub(in crate::hook) fn conduct(
    hook: &Hook,
    view: &mut View,
    answers: &Answers<'_>,
    epoch: Option<&Epoch>,
    page: &mut Page<'_>,
) -> Option<Stamp> {
    let at = view.blocks.iter().position(|b| b.id.0 == "conduct")?;
    let block = &mut view.blocks[at];
    let (label, verb, args) = super::question("conduct").expect("the shipped conduct question");
    let call = format!("{verb} {args}");
    let read = || {
        let answer = answers
            .get(label)
            .ok_or("not asked")?
            .as_ref()
            .map_err(String::as_str)?;
        let receipt = &answer["receipt"];
        if !matches!(block.answer, Answer::Read(_))
            || receipt["partial"] == true
            || answer["answer"] != "done"
            || receipt["actor"]["id"] != view.reader
        {
            return Err("conduct withheld or incomplete".to_owned());
        }
        let listed = answer["output"].as_array().ok_or("no conduct list")?;
        let rules = rules(hook, listed, receipt)?;
        Ok((receipt, listed.len(), rules))
    };
    let mut lines = Vec::new();
    let mut pending = None;
    match read() {
        Err(why) => {
            if let Some(epoch) = epoch {
                epoch.conduct(hook, &view.reader, "").forget();
            }
            page.unread.push(Unread::of("rules of conduct", &why));
            lines.push("Rules of conduct in force here: unavailable.".into());
        }
        Ok((receipt, rows, rules)) => {
            block.rows = rows;
            block.kept = rules.len();
            let policy = answers
                .get(standing::CONDUCT)
                .and_then(|answer| answer.as_ref().ok());
            let policy = policy.map(|a| &a["output"]);
            let first = policy.is_some_and(|p| p["value"]["Text"] == "first");
            let listed: Vec<_> = rules
                .iter()
                .map(|rule| (&rule.note, &rule.text, &rule.under))
                .collect();
            let revision = digest(
                json!([
                    receipt["actor"],
                    receipt["under"],
                    receipt["for_whom"],
                    listed,
                    view.framing,
                    policy
                ])
                .to_string()
                .as_bytes(),
            );
            let stamp = epoch.map(|e| e.conduct(hook, &view.reader, &revision));
            let reference = first && stamp.as_ref().is_some_and(Stamp::noted);
            if rules.is_empty() {
                lines.push("Rules of conduct in force here: none.".into());
            } else {
                lines.push("Rules of conduct in force here:".into());
            }
            for rule in rules {
                lines.push(rule.line());
                if !reference {
                    lines.extend(rule.text.lines().map(|line| format!("  | {line}")));
                }
            }
            if reference {
                lines.push(format!("Conduct version {revision} (unchanged)."));
            } else {
                if let Some(stamp) = &stamp {
                    stamp.forget();
                }
                pending = stamp;
                lines.extend(view.framing.lines().map(str::to_owned));
            }
        }
    }
    page.parts.push(Part::of(
        &lines[0],
        lines.len(),
        "rules of conduct".into(),
        verb,
        &args,
        None,
    ));
    page.add(at, lines, |lines| {
        Unit::new("conduct", "current", lines, call)
    });
    pending
}

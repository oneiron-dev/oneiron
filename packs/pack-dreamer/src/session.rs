//! A pass over IMPORTED turns: the case of `dreamer.pass` that also writes findings. The caller names turns of a
//! conversation the keeper brought in (`memory.turn`, or a `memory.message` of one), after the tagger has marked them,
//! and beside them the entities a finding can be about and any other row to read with them. The keeper's record of one
//! part, which is what extraction cites as its evidence, points at that part.
//!
//! What the model is shown comes from the rows. Every part of every message of a turn is there in its order, with the
//! kind the source gave it and the pin the keeper gave it, so a thought is `reasoning` and never speech. A part's words
//! are those of the keeper's record of that one part: whole, also where the message holds them behind a binding, and
//! masked where the keeper masked them. Who spoke is the source's word and no proof, and whoever ran the import is
//! named nowhere.
//!
//! What the pass writes: its one note, as ever, and for each finding of the answer a claim (`dreamer.finding`) through
//! Memory's own move. The model says what it found, about which subject, and in which words of which parts. A quote
//! counts only in the part it names. The claim's source and the rows it is written from are those parts' own pins:
//! nothing the model says of a source, a kind or a speaker is read. Whether the claim is approved is Memory's to say.

mod turns;

#[cfg(test)]
mod by_the_pins;

pub(crate) use turns::names_an_import;

use crate::body::{
    Found, Kinds, PageSize, ask, hex, key_text, pages_of, read_in_pages, read_one, words,
    write_note, written_by,
};
use crate::{PACK, findings};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    ClaimId, EntityBody, EntityId, NewClaim, Source, Stake, TABLE_ENTITY, WriteContext, Writer,
    WriterClass, claim_key,
};
use core_pack_api::rows::scope::{Place, Window};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use turns::{Head, PART, Part, Stated, Turn, in_order, turn_of};

/// What the request says of a link or an outcome the source left out.
const UNKNOWN: &str = "unknown";
/// The length of a conversation's key: the key of each of its turns begins with it.
const CONVERSATION_KEY_BYTES: usize = 33;

/// A row read beside the turns: an entity a finding can be about, or another row that can support one.
struct Beside {
    name: String,
    key: RowKey,
    kind: Name,
    /// True for an entity a finding can be about.
    subject: bool,
    /// False for a subject of another world than the turns' (a person of the vault is one). It is offered by its
    /// label alone: a row written from two worlds is read by no one, so it is named as a source of nothing.
    here: bool,
    text: String,
    level: u8,
}

/// What a pass over an import was handed, read.
struct Handed {
    /// The turns it is about, each conversation's in its own order.
    asked: Vec<Vec<Turn>>,
    /// The other turns of the last conversation named.
    others: Vec<Head>,
    /// The parts the caller points at, by their records.
    cited: BTreeSet<RowKey>,
    beside: Vec<Beside>,
}

impl Handed {
    fn read(
        view: &dyn View,
        core: &dyn CoreCalls,
        rows: &[RowKey],
        most: PageSize,
    ) -> Result<Handed, Refusal> {
        let (mut turns, mut cited) = (Vec::new(), BTreeSet::new());
        for key in rows {
            let Some(turn) = turn_of(view, key) else {
                continue;
            };
            if key.table != turn.table && view.get(key).is_some_and(|row| row.kind == PART) {
                cited.insert(key.clone());
            }
            if !turns.contains(&turn) {
                turns.push(turn);
            }
        }
        let world_of = |key: &RowKey| view.get(key).map(|row| row.place.world);
        let world = turns.first().and_then(world_of);
        let two_worlds = || {
            let why = "the rows are of two worlds: no one would read the note";
            Refusal::new(words::TWO_WORLDS, why)
        };
        if turns.iter().any(|turn| world_of(turn) != world) {
            return Err(two_worlds());
        }
        let mut beside: Vec<Beside> = Vec::new();
        for key in rows.iter().filter(|key| turn_of(view, key).is_none()) {
            let (Some(row), Some(read)) = (view.get(key), read_one(view, core, key)) else {
                let why = "a row named is not there or not shown to the caller";
                return Err(Refusal::new(words::SOURCE_NOT_SHOWN, why));
            };
            // The Dreamer's own notes and suggestions are entities too, and nothing is found about them.
            let entity = row.read::<EntityBody>().filter(|_| is_subject(key, &row));
            let (subject, here) = (entity.is_some(), Some(row.place.world) == world);
            let label = entity.map(|entity| entity.label).filter(|_| !here);
            if !here && !subject {
                return Err(two_worlds());
            }
            let nth = beside.iter().filter(|row| row.subject == subject).count() + 1;
            beside.push(Beside {
                name: format!("{}{nth}", if subject { 'S' } else { 'R' }),
                key: key.clone(),
                kind: row.kind,
                subject,
                here,
                text: label.unwrap_or(read.text),
                level: read.level,
            });
        }
        let mut conversations: Vec<&[u8]> = Vec::new();
        for turn in &turns {
            let conversation = &turn.key[..CONVERSATION_KEY_BYTES];
            if !conversations.contains(&conversation) {
                conversations.push(conversation);
            }
        }
        let (mut asked, mut others) = (Vec::new(), Vec::new());
        for conversation in conversations {
            let ordered = in_order(view, conversation, &turns).into_iter();
            let (about, rest): (Vec<Head>, _) = ordered.partition(|head| turns.contains(&head.key));
            let about = about.into_iter();
            let about = about.map(|head| Turn::read(view, head, true, most.rows));
            let about: Vec<Turn> = about.collect();
            // Every imported turn has a message: one that shows none is not given to a caller at this place.
            if about.iter().any(|turn| turn.messages.is_empty()) {
                let why =
                    "no message of a turn named is shown at this place: ask at its conversation's";
                return Err(Refusal::new(words::SOURCE_NOT_SHOWN, why));
            }
            asked.push(about);
            others = rest;
        }
        Ok(Handed {
            asked,
            others,
            cited,
            beside,
        })
    }

    /// The turns page by page, by the size of a page of any pass. A page holds turns of one conversation, so that
    /// nothing said in one is told to the readers of another; the rows beside the turns are on every page.
    fn pages(&mut self, most: PageSize) -> Vec<Vec<Turn>> {
        let beside: usize = self.beside.iter().map(|row| row.text.len()).sum();
        let left = PageSize {
            rows: most.rows.saturating_sub(self.beside.len()).max(1),
            bytes: most.bytes.saturating_sub(beside),
        };
        let mut pages = Vec::new();
        for turns in std::mem::take(&mut self.asked) {
            let lengths: Vec<usize> = turns.iter().map(Turn::length).collect();
            let mut turns = turns.into_iter();
            for page in pages_of(&lengths, left) {
                pages.push(turns.by_ref().take(page.len()).collect());
            }
        }
        pages
    }

    /// The rows an inner pass over one page is handed: its turns, the parts of them pointed at, the rows beside.
    fn rows_of(&self, page: &[Turn]) -> Vec<RowKey> {
        let turns = page.iter().map(|turn| &turn.head.key);
        let parts = page.iter().flat_map(Turn::parts).map(|part| &part.record);
        let cited = parts.filter(|record| self.cited.contains(record));
        let beside = self.beside.iter().map(|row| &row.key);
        turns.chain(cited).chain(beside).cloned().collect()
    }
}

fn is_subject(key: &RowKey, row: &Row) -> bool {
    key.table == TABLE_ENTITY && !row.kind.is_under(&PACK)
}

/// The turns that stand around the asked ones, the nearest first: up to one more page of them. One too long for what
/// is left is passed over.
fn around(view: &dyn View, mut others: Vec<Head>, asked: &[Turn], most: PageSize) -> Vec<Turn> {
    others.sort_by_key(|head| {
        asked
            .iter()
            .map(|turn| turn.head.nth.abs_diff(head.nth))
            .min()
    });
    let mut left = most.bytes;
    let mut near = Vec::new();
    for head in others.into_iter().take(most.rows) {
        let turn = Turn::read(view, head, false, most.rows);
        if turn.length() <= left {
            left -= turn.length();
            near.push(turn);
        }
    }
    near
}

/// The pass over an import: the rows, the pages, the one ask, the findings, the note.
pub(crate) fn pass(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    kinds: Kinds<'_>,
    rows: &[RowKey],
) -> Result<Answer, Refusal> {
    let most = PageSize::in_force(cx);
    let mut handed = Handed::read(view, core, rows, most)?;
    let mut pages = handed.pages(most);
    if pages.len() > 1 {
        // The whole pass is judged before its first page: none is sent where a later one would be refused.
        let turns = pages.iter().flatten().map(|turn| turn.level);
        let band = turns.chain(handed.beside.iter().map(|row| row.level)).max().unwrap_or(0);
        let band = band.max(crate::fence::floor_of(view, rows));
        crate::fence::route(core, crate::body::bind_in_force(cx).1, band)?;
        let asked = pages.iter().map(|page| handed.rows_of(page));
        let read = match read_in_pages(view, core, asked)? {
            Ok(read) => read,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        // Each page's note names every row that page was shown, so this one names the notes beside the rows.
        let elsewhere = handed.beside.iter().filter(|row| !row.here);
        let elsewhere: BTreeSet<&RowKey> = elsewhere.map(|row| &row.key).collect();
        let named = rows.iter().filter(|key| !elsewhere.contains(key));
        let sources: Vec<RowKey> = named.chain(&read.notes).cloned().collect();
        let notes = read
            .notes
            .iter()
            .filter_map(|note| read_one(view, core, note));
        let turns = pages.iter().flatten().map(|turn| turn.level);
        let beside = handed.beside.iter().map(|row| row.level);
        let level = turns
            .chain(beside)
            .chain(notes.map(|note| note.level))
            .max();
        let level = level.unwrap_or(0);
        return write_note(
            cx, view, core, kinds.note, &sources, level, read.text, read.found,
        );
    }
    let mut turns = pages.pop().unwrap_or_default();
    // At a wider place only the turns named are shown, and how many there are is not known.
    let inside = |turn: &Turn| cx.place.is_inside(&turn.head.place);
    let of_conversation = turns
        .iter()
        .all(inside)
        .then_some(turns.len() + handed.others.len());
    turns.extend(around(
        view,
        std::mem::take(&mut handed.others),
        &turns,
        most,
    ));
    turns.sort_by_key(|turn| turn.head.nth);
    let page = Page::of(turns, handed.cited, handed.beside, of_conversation);
    // The turns around the ones named are sent too: they are judged like the rows that were named.
    let sources = page.sources();
    crate::fence::refused_places(cx, view, &sources)?;
    let band = page.level().max(crate::fence::floor_of(view, rows.iter().chain(&sources)));
    let text = match ask(cx, core, band, true, page.request())? {
        Ok(text) => text,
        Err(held) => return Ok(Answer::waiting_on(held)),
    };
    let Some(answered) = Answered::read(&text) else {
        let why = "the model's answer is not the object it was asked for; it is not asked again";
        return Err(Refusal::new(words::ANSWER_UNUSABLE, why));
    };
    let (text, found) = page.state(cx, view, core, kinds.finding, &answered);
    write_note(
        cx,
        view,
        core,
        kinds.note,
        &sources,
        page.level(),
        text,
        found,
    )
}

/// One page as the model is shown it.
struct Page {
    turns: Vec<Turn>,
    cited: BTreeSet<RowKey>,
    beside: Vec<Beside>,
    /// How many turns the conversation has, shown here or not; `None` where that is not known.
    of_conversation: Option<usize>,
}

#[derive(Serialize)]
struct Request<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    turns_in_conversation: Option<usize>,
    turns: Vec<TurnShown<'a>>,
    subjects: Vec<BesideShown<'a>>,
    rows: Vec<BesideShown<'a>>,
}

/// A turn in the request. The pin of a part is spelt as it stands: its session and turn here, its message in the
/// message, its place and its source beside its words.
#[derive(Serialize)]
struct TurnShown<'a> {
    turn: String,
    session: Id,
    asked: bool,
    helper: bool,
    #[serde(flatten)]
    stated: &'a Stated,
    #[serde(skip_serializing_if = "Option::is_none")]
    tags: Option<&'static str>,
    messages: Vec<MessageShown<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    relations: Vec<Value>,
}

#[derive(Serialize)]
struct MessageShown<'a> {
    message: String,
    id: &'a Value,
    parts: Vec<PartShown<'a>>,
}

#[derive(Serialize)]
struct PartShown<'a> {
    #[serde(rename = "ref")]
    name: &'a str,
    part: u64,
    kind: &'a str,
    source: Source,
    #[serde(flatten)]
    tool: Option<ToolShown>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cited: bool,
    text: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    marks: Vec<Value>,
}

/// A tool's call with its results, or a result with its call and whether it is an error: `unknown` for what the
/// source left out, never a success.
#[derive(Serialize)]
#[serde(untagged)]
enum ToolShown {
    Call {
        call_id: Value,
        results: Value,
    },
    Result {
        call_id: Value,
        call: Value,
        is_error: Value,
    },
}

#[derive(Serialize)]
struct BesideShown<'a> {
    #[serde(rename = "ref")]
    name: &'a str,
    row: String,
    kind: &'a Name,
    text: &'a str,
}

fn known(value: &Value) -> Value {
    if value.is_null() {
        UNKNOWN.into()
    } else {
        value.clone()
    }
}

impl Page {
    fn of(
        mut turns: Vec<Turn>,
        cited: BTreeSet<RowKey>,
        beside: Vec<Beside>,
        of_conversation: Option<usize>,
    ) -> Page {
        let messages = turns.iter_mut().flat_map(|turn| &mut turn.messages);
        for (nth, part) in messages.flat_map(|message| &mut message.parts).enumerate() {
            part.name = format!("E{}", nth + 1);
        }
        Page {
            turns,
            cited,
            beside,
            of_conversation,
        }
    }

    fn parts(&self) -> impl Iterator<Item = (&Turn, &Part)> {
        self.turns
            .iter()
            .flat_map(|turn| turn.parts().map(move |part| (turn, part)))
    }

    /// The highest band of what is shown.
    fn level(&self) -> u8 {
        let turns = self.turns.iter().map(|turn| turn.level);
        turns
            .chain(self.beside.iter().map(|row| row.level))
            .max()
            .unwrap_or(0)
    }

    /// Every row the note is written from: each turn and message shown, the parts pointed at, and the rows beside
    /// them that are of their world.
    fn sources(&self) -> Vec<RowKey> {
        let turns = self.turns.iter().flat_map(|turn| {
            let messages = turn.messages.iter().map(|message| &message.key);
            std::iter::once(&turn.head.key).chain(messages)
        });
        let parts = self.parts().map(|(_, part)| &part.record);
        let cited = parts.filter(|record| self.cited.contains(record));
        let beside = self.beside.iter().filter(|row| row.here);
        turns
            .chain(cited)
            .chain(beside.map(|row| &row.key))
            .cloned()
            .collect()
    }

    fn request(&self) -> String {
        let turns = self
            .turns
            .iter()
            .map(|turn| self.turn_shown(turn))
            .collect();
        let beside = |subjects: bool| {
            let rows = self.beside.iter().filter(|row| row.subject == subjects);
            let shown = rows.map(|row| BesideShown {
                name: &row.name,
                row: key_text(&row.key),
                kind: &row.kind,
                text: &row.text,
            });
            shown.collect()
        };
        let request = Request {
            turns_in_conversation: self.of_conversation,
            turns,
            subjects: beside(true),
            rows: beside(false),
        };
        serde_json::to_string(&request).expect("plain data")
    }

    fn turn_shown<'a>(&'a self, turn: &'a Turn) -> TurnShown<'a> {
        let mut marked: BTreeMap<&RowKey, Vec<Value>> = BTreeMap::new();
        let mut relations = Vec::new();
        if let Some(marks) = &turn.marks {
            for mention in &marks.mentions {
                if let Some((part, words)) = turn.marked(marks, mention) {
                    let mark = json!({"label": mention.label, "words": words});
                    marked.entry(&part.record).or_default().push(mark);
                }
            }
            let words = |nth: usize| Some(turn.marked(marks, marks.mentions.get(nth)?)?.1);
            relations.extend(marks.relations.iter().flatten().filter_map(|relation| {
                let (head, tail) = (words(relation.head)?, words(relation.tail)?);
                Some(json!({"head": head, "label": relation.label, "tail": tail}))
            }));
        }
        let messages = turn.messages.iter().map(|message| MessageShown {
            message: hex(&message.key),
            id: &message.id,
            parts: message
                .parts
                .iter()
                .map(|part| PartShown {
                    name: &part.name,
                    part: part.pin.part,
                    kind: &part.pin.kind,
                    source: part.pin.source,
                    tool: self.tool_shown(part),
                    cited: self.cited.contains(&part.record),
                    text: part.words.as_deref(),
                    marks: marked.remove(&part.record).unwrap_or_default(),
                })
                .collect(),
        });
        TurnShown {
            turn: hex(&turn.head.key),
            session: turn.head.session,
            asked: turn.asked,
            helper: turn.head.helper,
            stated: &turn.head.stated,
            tags: turn.asked.then(|| turn.tags()),
            messages: messages.collect(),
            relations,
        }
    }

    fn tool_shown(&self, part: &Part) -> Option<ToolShown> {
        let id = &part.says["id"];
        let linked = |kind: &str| {
            let same = |other: &&Part| {
                let of = other.pin.kind == kind && other.pin.session == part.pin.session;
                of && !id.is_null() && other.says["id"] == *id
            };
            let names = self.parts().map(|(_, other)| other).filter(same);
            let names: Vec<&str> = names.map(|other| other.name.as_str()).collect();
            if names.is_empty() {
                UNKNOWN.into()
            } else {
                json!(names)
            }
        };
        match part.pin.kind.as_str() {
            "tool_call" => Some(ToolShown::Call {
                call_id: known(id),
                results: linked("tool_result"),
            }),
            "tool_result" => Some(ToolShown::Result {
                call_id: known(id),
                call: linked("tool_call"),
                is_error: known(&part.says["is_error"]),
            }),
            _ => None,
        }
    }

    /// What a finding can cite, by the name the request gives it: each part with words, and each row beside the turns
    /// that is of their world.
    fn evidence(&self) -> BTreeMap<&str, Evidence<'_>> {
        let parts = self.parts().filter_map(|(turn, part)| {
            let evidence = Evidence {
                key: &part.record,
                words: part.words.as_deref()?,
                part: Some((turn, part)),
            };
            Some((part.name.as_str(), evidence))
        });
        let beside = self.beside.iter().filter(|row| row.here).map(|row| {
            let evidence = Evidence {
                key: &row.key,
                words: &row.text,
                part: None,
            };
            (row.name.as_str(), evidence)
        });
        parts.chain(beside).collect()
    }

    /// States each finding of the answer as a claim. Answers the lines of the note, with a line for each claim that
    /// stands and one that says how many findings were left out, and what was found.
    fn state(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        kind: &KindDecl,
        answered: &Answered,
    ) -> (String, Found) {
        let proved = written_by(cx, core);
        // A model found it, also in a person's own act: no person stated it.
        let class = match proved.writer.class {
            WriterClass::Human => WriterClass::Agent,
            class => class,
        };
        let writer = WriteContext {
            writer: Writer {
                class,
                ..proved.writer
            },
            ..proved
        };
        let evidence = self.evidence();
        let mut text = answered.note.trim().to_string();
        let (mut found, mut left_out) = (Found::default(), 0);
        for stating in &answered.findings {
            let Some(finding) = Finding::of(stating, self, &evidence) else {
                left_out += 1;
                continue;
            };
            let new = finding.claim(self, &cx.place);
            let key = key_of(&new);
            if found.findings.contains(&key) {
                continue;
            }
            // The same finding from the same evidence stands already when a pass is asked again.
            if view.get(&key).is_none() {
                match core.memory().state_claim(view, kind, &writer, new) {
                    Ok((_, batch)) => found.batch = std::mem::take(&mut found.batch).and(batch),
                    Err(_) => {
                        left_out += 1;
                        continue;
                    }
                }
            }
            text.push_str(&finding.line(&key));
            found.findings.push(key);
        }
        if left_out > 0 {
            text.push_str(&format!(
                "\n- Left out: {left_out} of the findings given. A quote is not in what it names, a subject or a \
                 word was not offered, or the vault does not take the claim."
            ));
        }
        (text, found)
    }
}

/// The answer of the model.
#[derive(Deserialize)]
struct Answered {
    note: String,
    #[serde(default)]
    findings: Vec<Value>,
}

impl Answered {
    /// The object in the answer, which a model may set in a fence; `None` when there is none or its note is empty.
    fn read(text: &str) -> Option<Answered> {
        let object = text.get(text.find('{')?..=text.rfind('}')?)?;
        let answered: Answered = serde_json::from_str(object).ok()?;
        (!answered.note.trim().is_empty()).then_some(answered)
    }
}

/// A finding as the model states it. Whatever else it says of one is not read.
#[derive(Deserialize)]
struct Stating {
    about: String,
    word: String,
    finding: String,
    evidence: Vec<Quoted>,
}

#[derive(Deserialize)]
struct Quoted {
    from: String,
    quote: String,
}

/// What a finding can cite.
struct Evidence<'a> {
    key: &'a RowKey,
    words: &'a str,
    /// The part and the turn it is in; `None` for a row beside the turns.
    part: Option<(&'a Turn, &'a Part)>,
}

impl Evidence<'_> {
    /// The rows it is. A part is its turn, its message and the keeper's record, which holds its pin and its words.
    fn rows(&self) -> impl Iterator<Item = RowKey> {
        let of = self
            .part
            .map(|(_, part)| [&part.pin.turn, &part.pin.message]);
        of.into_iter().flatten().chain([self.key]).cloned()
    }

    fn kind(&self) -> &str {
        self.part.map_or("row", |(_, part)| &part.pin.kind)
    }
}

/// A finding that stands: it is about a subject that was offered, in a word that was, and every quote is in the one
/// part or row it names.
struct Finding<'a> {
    subject: &'a Beside,
    predicate: Name,
    value: String,
    cited: Vec<(&'a Evidence<'a>, String)>,
}

impl<'a> Finding<'a> {
    fn of(
        stating: &Value,
        page: &'a Page,
        evidence: &'a BTreeMap<&str, Evidence<'a>>,
    ) -> Option<Finding<'a>> {
        let stating = Stating::deserialize(stating).ok()?;
        let subject = page.beside.iter().find(|row| row.name == stating.about)?;
        let mut words = findings::ALL.into_iter();
        let predicate = words.find(|word| word.as_str() == stating.word)?;
        let value = stating
            .finding
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let cited = stating.evidence.into_iter().map(|Quoted { from, quote }| {
            let named = evidence.get(from.as_str())?;
            let holds = !quote.trim().is_empty() && named.words.contains(&quote);
            holds.then_some((named, quote))
        });
        let cited: Vec<_> = cited.collect::<Option<_>>()?;
        // A turn that only stands near supports a finding of this pass; the finding is not of that turn alone.
        let asked = |cited: &Evidence<'_>| cited.part.is_some_and(|(turn, _)| turn.asked);
        let stands = cited.iter().any(|(cited, _)| asked(cited));
        (stands && subject.subject && !value.is_empty()).then_some(Finding {
            subject,
            predicate,
            value,
            cited,
        })
    }

    /// The claim: what a tool gave back makes it a tool's word, whatever else it rests on. It is written from every
    /// part and row it cites and from nothing else, at the place of its turn. Its origin is the finding and its
    /// evidence, so the same finding from the same evidence is one claim.
    fn claim(&self, page: &Page, act: &Place) -> NewClaim {
        let parts = self.cited.iter().filter_map(|(cited, _)| cited.part);
        let of_a_tool = parts
            .clone()
            .any(|(_, part)| part.pin.source == Source::ToolOutput);
        let mut places = parts.map(|(turn, _)| turn.head.place);
        let place = places.next().filter(|place| place.is_inside(act));
        let sources: BTreeSet<RowKey> = self
            .cited
            .iter()
            .flat_map(|(cited, _)| cited.rows())
            .collect();
        let quotes = self.cited.iter().map(|(cited, quote)| (cited.key, quote));
        let quotes: BTreeSet<(&RowKey, &String)> = quotes.collect();
        let made_of = postcard::to_allocvec(&(&self.value, quotes)).expect("plain data");
        NewClaim {
            subject: EntityId(Id::from_stored(&self.subject.key.key).expect("an entity's key")),
            predicate: self.predicate.clone(),
            value: self.value.clone(),
            holds: Window::ALWAYS,
            place: place.unwrap_or(*act),
            source: if of_a_tool {
                Source::ToolOutput
            } else {
                Source::Imported
            },
            stake: Stake::Ordinary,
            level: page.level(),
            written_from: sources.into_iter().collect(),
            origin: Id::of(Purpose::new("dreamer.finding"), &[&made_of])
                .to_stored()
                .to_vec(),
        }
    }

    /// Its line in the note: what was found, the claim, and each quote with its kind and the row that holds it.
    fn line(&self, claim: &RowKey) -> String {
        let mut line = format!("\n- {} [{}]", self.value, key_text(claim));
        for (cited, quote) in &self.cited {
            let quote = Value::from(quote.as_str());
            line.push_str(&format!(
                "; {} {quote} [{}]",
                cited.kind(),
                key_text(cited.key)
            ));
        }
        line
    }
}

/// The key a claim takes: Memory makes its id from its subject, its word and its origin.
fn key_of(new: &NewClaim) -> RowKey {
    let subject = new.subject.0.to_stored();
    let predicate = new.predicate.as_str().as_bytes();
    claim_key(
        new.subject,
        ClaimId::of(&[&subject, predicate, &new.origin]),
    )
}

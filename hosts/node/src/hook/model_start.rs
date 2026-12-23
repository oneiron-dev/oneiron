//! THE MODEL VIEW OF A START (row start-names-vault-ids-once), which a start has unless it is asked for
//! full ids (row mcp-and-start-show-the-model-view): what it refers to is shown by the short number the
//! door gives for it, with its name where the opening first shows it and the number alone after that.
//!
//! A start goes on making its lines with full ids. The cursor, the receipts, the judge, the opening
//! it posts and every later read are made from those lines, and no number reaches them. Beside each
//! line it keeps where the line's own references stand ([`Mark`]): only the code that writes a line
//! can mark one, so an id inside a title, a quote or a kept text is no reference and is shown as it
//! was written. What is printed is made from the lines at emission alone, by an [`Opening`], in the
//! order they are printed.
//!
//! In every other view nothing is marked, and a line is printed as it was made, byte for byte.

use super::stream::Display;
use super::{Hook, READ_AGAIN, Told, cut_name, exchange, one_line, seat_name};
use crate::door;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// What names the people and the rooms, read as the seat at its own place: the Gate gives what this
/// seat may see there, and a name it does not give is not shown.
const NAME_READS: [&str; 2] = ["people.read", "scope.read_rooms"];

/// The most characters of a title a start prints. A mention is never cut, so a longer one names
/// nothing.
const NAME_MOST: usize = 200;

/// The fields of a call's arguments that hold an id. Any other (`words`, `tag`) may hold a person's
/// own words, so it is printed as it is, whatever it looks like.
const ID_FIELDS: [&str; 11] = [
    "entity", "fork", "heads", "note", "room", "turn", "after", "task", "asked", "asker", "about",
];

/// What the code that writes a line says of a reference in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// A thing named by a title the start has read already, or by nothing.
    Thing,
    /// A person or a room, whose name [`NAME_READS`] gives.
    Listed,
    /// A note whose title stands beside it on the line.
    Titled,
    /// No text of the line: the line shows the title of the note its call names.
    Stands,
    /// No text of the line: the place, before its call, for a name still due.
    Aside,
    /// No text of the line: the front of a line that is a call alone, for the names still due.
    Lead,
    /// A copyable call. Numbers stand alone in its JSON.
    Call,
}

struct Mark {
    form: Form,
    id: String,
}

impl Mark {
    /// What the line made with full ids holds there.
    fn text(&self) -> &str {
        match self.form {
            Form::Stands | Form::Aside | Form::Lead => "",
            _ => &self.id,
        }
    }
}

/// What one start in the model view keeps beside its lines.
struct Book {
    /// Stands around a mark while its line is made. It is drawn for this start alone, so no text
    /// read from the vault can hold it and pass for a mark.
    fence: String,
    marks: Vec<Mark>,
    /// Of each line with marks: where each stands in it (a byte) and which it is.
    lines: BTreeMap<String, Vec<(usize, usize)>>,
    /// By full id (of a whole Place: [`place_key`]) the number the door showed for it.
    aliases: BTreeMap<String, String>,
    /// By number what it names; empty for one the door gave to two things.
    owners: BTreeMap<String, String>,
    /// By full id the name this start may show.
    labels: BTreeMap<String, String>,
    /// Whether this start has asked for the names. It asks once.
    names_asked: bool,
}

thread_local! {
    /// The start of this process, when it is in the model view: a hook is one start, on one thread.
    static BOOK: RefCell<Option<Book>> = const { RefCell::new(None) };
}

fn read<T>(of: impl FnOnce(&Book) -> T) -> Option<T> {
    BOOK.with_borrow(|book| book.as_ref().map(of))
}

fn write<T>(to: impl FnOnce(&mut Book) -> T) -> Option<T> {
    BOOK.with_borrow_mut(|book| book.as_mut().map(to))
}

/// Opens the view a start is asked for.
pub(super) fn open(view: Option<&str>) {
    let book = (view == Some("model")).then(|| Book::new(door::fresh_name()));
    BOOK.with_borrow_mut(|open| *open = book);
}

/// What a call's params say of the view: nothing in the view with full ids.
pub(super) fn asked() -> &'static str {
    read(|_| ",\"id_view\":\"model\"").unwrap_or_default()
}

/// A reference in a line, in its place in the `format!` that makes it; [`line`] takes the line.
fn mark(form: Form, id: String) -> String {
    let named = !id.is_empty() && id != "-";
    let marked = named.then(|| {
        write(|book| {
            book.marks.push(Mark {
                form,
                id: id.clone(),
            });
            format!("{0}{1}{0}", book.fence, book.marks.len() - 1)
        })
    });
    marked.flatten().unwrap_or(match form {
        Form::Stands | Form::Aside | Form::Lead => String::new(),
        _ => id,
    })
}

/// A note, a turn, a task, an ask, a version: its title when the start has read one.
pub(super) fn thing(id: impl Into<String>) -> String {
    mark(Form::Thing, id.into())
}

pub(super) fn person(id: impl Into<String>) -> String {
    mark(Form::Listed, id.into())
}

pub(super) fn room(id: impl Into<String>) -> String {
    mark(Form::Listed, id.into())
}

/// A person whose name a read gave beside the id. The model view reads the names of its people
/// itself, and shows each where the opening first shows its person.
pub(super) fn person_named(id: &str, name: Option<&str>) -> String {
    match name.and_then(approved).filter(|_| read(|_| ()).is_none()) {
        Some(name) => format!("{name} ({id})"),
        None => person(id),
    }
}

/// A note with `title` beside it on the line.
pub(super) fn titled(id: impl Into<String>, title: &str) -> String {
    let form = match title.trim() {
        "" | "-" => Form::Thing,
        _ => Form::Titled,
    };
    mark(form, id.into())
}

/// Nothing in the line: it shows the title of the note its call names.
pub(super) fn stands(id: impl Into<String>) -> String {
    mark(Form::Stands, id.into())
}

/// Nothing in the line made with full ids: where the name of what its call names goes.
pub(super) fn aside(id: impl Into<String>) -> String {
    mark(Form::Aside, id.into())
}

/// A copyable call (`<verb> <args>`, `<verb> --place <place> <args>`).
pub(super) fn call(call: impl Into<String>) -> String {
    mark(Form::Call, call.into())
}

/// A call that is a line of its own: the read of something the start does not show.
pub(super) fn recovery(text: &str) -> String {
    let lead = mark(Form::Lead, text.to_owned());
    line(format!("{lead}{}", call(text)))
}

/// The line `marked` was made for, with full ids; where its marks stand is kept.
pub(super) fn line(marked: String) -> String {
    let kept = write(|book| {
        let (plain, marks) = book.unmarked(&marked);
        if !marks.is_empty() {
            book.lines.insert(plain.clone(), marks);
        }
        plain
    });
    kept.unwrap_or(marked)
}

/// `kept`, the beginning of the line `of`, going on with `more`: the marks of both stand.
pub(super) fn grown(of: &str, kept: &str, more: &str) -> String {
    let made = write(|book| {
        let (tail, added) = book.unmarked(more);
        let mut marks = book.lines.get(of).cloned().unwrap_or_default();
        marks.retain(|&(at, mark)| at + book.marks[mark].text().len() <= kept.len());
        marks.extend(added.into_iter().map(|(at, mark)| (kept.len() + at, mark)));
        let plain = format!("{kept}{tail}");
        book.lines.insert(plain.clone(), marks);
        plain
    });
    made.unwrap_or_else(|| format!("{kept}{more}"))
}

/// Takes the numbers and the names an answer of the door gives.
pub(super) fn heard(verb: &str, answer: &Value) {
    write(|book| {
        let (full, shown) = (
            &answer["result"]["output"],
            &answer["result"]["model_output"],
        );
        book.bind(full, shown);
        book.name(verb, full);
    });
}

/// How many reads of names a sessionless start tells with its recall, in the ONE request of that: none
/// in the view with full ids.
pub(super) fn name_reads() -> usize {
    read(|_| NAME_READS.len()).unwrap_or_default()
}

impl Hook {
    /// The params of the reads of names, each under its own of `told`.
    pub(super) fn name_params(&self, told: &[Told]) -> impl Iterator<Item = String> {
        let reads = NAME_READS.iter().zip(told);
        reads.map(move |(verb, told)| self.params(verb, "null", Some(told)))
    }

    /// Takes the `answers` to them, their numbers and names as every answer's are. A read refused, or
    /// not answered, names nothing: the start says no word of it and shows the bare id.
    pub(super) fn take_names(&self, told: &[Told], answers: Vec<Value>) {
        write(|book| book.names_asked |= !told.is_empty());
        for ((verb, told), answer) in NAME_READS.iter().zip(told).zip(answers) {
            let _ = self.answered_raw(verb, "null", told, answer);
        }
    }

    /// Before the first line is shown. A start that did not read the names with its recall (it names its
    /// session, or made none) reads them here, when the lines (or the calls of parts) `shown` refer to a
    /// person or a room that has no name or no number yet: ONE request, however many they are.
    pub(super) fn read_names<'a>(&self, shown: impl IntoIterator<Item = &'a str>) {
        if read(|book| !book.names_asked && book.lacking(shown)) == Some(true)
            && let Ok(told) = self.told(NAME_READS.len())
        {
            let params: Vec<_> = self.name_params(&told).collect();
            let answers = door::ask_calls(&self.door, &params).unwrap_or_default();
            self.take_names(&told, answers);
        }
        write(Book::settle);
    }
}

/// One opening as it is printed: the full ids of what it has named so far. A line is given to it in
/// the order it is printed, once what is shown has been chosen. A clone tries what would be shown.
#[derive(Clone, Default)]
pub(super) struct Opening(BTreeSet<String>);

impl Opening {
    pub(super) fn line(&mut self, plain: &str) -> String {
        read(|book| book.shown(plain, &mut self.0)).unwrap_or_else(|| plain.to_owned())
    }

    pub(super) fn lines(&mut self, plain: &[String]) -> Vec<String> {
        plain.iter().map(|line| self.line(line)).collect()
    }

    /// The bytes `plain` takes as it is printed here, each line's end counted.
    pub(super) fn bytes(&mut self, plain: &[String]) -> usize {
        self.lines(plain).iter().map(|line| line.len() + 1).sum()
    }

    /// The characters `plain` takes as it is printed here, each line's end counted.
    pub(super) fn chars(&mut self, plain: &[String]) -> usize {
        let shown = self.lines(plain);
        shown.iter().map(|line| line.chars().count() + 1).sum()
    }

    /// A part's name in a head and the call that reads it again: a name due to what the call alone
    /// names stands before the call.
    pub(super) fn part(&mut self, name: &str, call: &str) -> String {
        let shown = read(|book| {
            let mut shown = book.shown(name, &mut self.0);
            let due = book.due(call, &mut self.0);
            if !due.is_empty() {
                shown = format!("{shown}, {due}");
            }
            shown + &book.call(call)
        });
        shown.unwrap_or_else(|| format!("{name}{call}"))
    }

    /// A part's name cut to `most` characters, as [`cut_name`] cuts it.
    pub(super) fn cut(&mut self, name: &str, most: usize) -> String {
        read(|book| book.cut(name, most, &mut self.0)).unwrap_or_else(|| cut_name(name, most))
    }

    /// A call the line around it describes.
    pub(super) fn call(&self, call: &str) -> String {
        read(|book| book.call(call)).unwrap_or_else(|| call.to_owned())
    }
}

impl Book {
    fn new(fence: String) -> Self {
        Self {
            fence,
            marks: Vec::new(),
            lines: BTreeMap::new(),
            aliases: BTreeMap::new(),
            owners: BTreeMap::new(),
            labels: BTreeMap::new(),
            names_asked: false,
        }
    }

    /// The text `marked` stands for, and where each of its marks stands in it.
    fn unmarked(&self, marked: &str) -> (String, Vec<(usize, usize)>) {
        let (mut plain, mut marks) = (String::with_capacity(marked.len()), Vec::new());
        for (n, piece) in marked.split(self.fence.as_str()).enumerate() {
            match piece.parse::<usize>().ok().filter(|_| n % 2 == 1) {
                Some(mark) => {
                    marks.push((plain.len(), mark));
                    plain.push_str(self.marks[mark].text());
                }
                None => plain.push_str(piece),
            }
        }
        (plain, marks)
    }

    /// Binds each number to the full id at the same place of the same answer. Nothing else gives a
    /// number: no text is searched for one, and lists of two lengths say nothing of each other.
    fn bind(&mut self, full: &Value, shown: &Value) {
        match (full, shown) {
            (Value::Array(full), Value::Array(shown)) if full.len() == shown.len() => {
                for (full, shown) in full.iter().zip(shown) {
                    self.bind(full, shown);
                }
            }
            (Value::Object(full), Value::Object(shown)) => {
                for (field, full) in full {
                    if let Some(shown) = shown.get(field) {
                        self.bind(full, shown);
                    }
                }
            }
            // `spN` is a whole Place: it is never taken for the id of a room or of a world.
            (Value::Object(_), Value::String(number)) if letters(number) == Some("sp") => {
                if let Some(place) = place_key(full) {
                    self.number(place, number);
                }
            }
            (Value::String(id), Value::String(number))
                if id != number && letters(number).is_some_and(|l| l != "sp") =>
            {
                self.number(id.clone(), number);
            }
            _ => {}
        }
    }

    /// One number names one thing: one given to two is used for neither, and both keep their ids.
    fn number(&mut self, id: String, number: &str) {
        match self.owners.get(number) {
            Some(owner) if *owner == id => {}
            Some(owner) => {
                self.aliases.remove(owner);
                self.owners.insert(number.to_owned(), String::new());
            }
            None => {
                self.owners.insert(number.to_owned(), id.clone());
                self.aliases.entry(id).or_insert_with(|| number.to_owned());
            }
        }
    }

    /// Takes the names an answer gives: a person's label, a room's title, a note's title.
    fn name(&mut self, verb: &str, output: &Value) {
        match verb {
            "people.read" => {
                for person in output["labels"].as_array().into_iter().flatten() {
                    self.label(&person[0], &person[1]);
                }
            }
            "scope.read_rooms" => {
                for room in output.as_array().into_iter().flatten() {
                    self.label(&room["room"], &room["title"]);
                }
            }
            _ => self.titles(output),
        }
    }

    fn titles(&mut self, output: &Value) {
        match output {
            Value::Array(items) => items.iter().for_each(|item| self.titles(item)),
            Value::Object(fields) => {
                self.label(&output["note"], &output["title"]);
                fields.values().for_each(|field| self.titles(field));
            }
            _ => {}
        }
    }

    fn label(&mut self, id: &Value, name: &Value) {
        if let (Some(id), Some(name)) = (id.as_str(), name.as_str().and_then(approved)) {
            self.labels.entry(id.to_owned()).or_insert(name);
        }
    }

    /// Once every number is known: a name that reads as one of them would name another thing.
    fn settle(&mut self) {
        let used: BTreeSet<&str> = self.aliases.values().filter_map(|n| letters(n)).collect();
        self.labels.retain(|_, name| {
            let mut words = name.split(['(', ')']).map(str::trim);
            !words.any(|word| letters(word).is_some_and(|l| used.contains(l)))
        });
    }

    /// Whether `shown` refers to a person or a room with no name or no number yet.
    fn lacking<'a>(&self, shown: impl IntoIterator<Item = &'a str>) -> bool {
        let lacks = |id: &str| !self.aliases.contains_key(id) || !self.labels.contains_key(id);
        let in_call = |call: &str| {
            let mut held = held(call).into_iter();
            held.any(|h| ["room", "asked", "asker"].contains(&h.field.as_str()) && lacks(&h.id))
        };
        shown.into_iter().any(|text| match self.lines.get(text) {
            Some(marks) => marks.iter().any(|&(_, mark)| match &self.marks[mark] {
                Mark {
                    form: Form::Listed,
                    id,
                } => lacks(id),
                Mark {
                    form: Form::Call,
                    id,
                } => in_call(id),
                _ => false,
            }),
            None => text.starts_with(READ_AGAIN) && in_call(text),
        })
    }

    /// The text before each mark of the line `plain`, with the mark; the text after the last.
    fn pieces<'a>(&'a self, plain: &'a str) -> Vec<(&'a str, Option<&'a Mark>)> {
        let marks = self.lines.get(plain).map(Vec::as_slice).unwrap_or_default();
        let (mut pieces, mut from) = (Vec::with_capacity(marks.len() + 1), 0);
        for &(at, mark) in marks {
            let mark = &self.marks[mark];
            pieces.push((&plain[from..at], Some(mark)));
            from = at + mark.text().len();
        }
        pieces.push((&plain[from..], None));
        pieces
    }

    fn shown(&self, plain: &str, seen: &mut BTreeSet<String>) -> String {
        let mut shown = String::with_capacity(plain.len());
        for (text, mark) in self.pieces(plain) {
            shown.push_str(text);
            if let Some(mark) = mark {
                shown.push_str(&self.mark_shown(mark, seen));
            }
        }
        shown
    }

    fn mark_shown(&self, mark: &Mark, seen: &mut BTreeSet<String>) -> String {
        let id = &mark.id;
        match mark.form {
            Form::Thing | Form::Listed => {
                Display::model_mention(id, &self.aliases, &self.labels, seen)
            }
            // The title on the line is the name: neither this number nor a later one repeats it.
            Form::Titled => {
                seen.insert(id.clone());
                self.short(id).to_owned()
            }
            Form::Stands => {
                seen.insert(id.clone());
                String::new()
            }
            Form::Aside if self.names(id, seen) => {
                let named = Display::model_mention(id, &self.aliases, &self.labels, seen);
                format!(", {named}")
            }
            Form::Aside => String::new(),
            Form::Lead => match self.due(id, seen) {
                due if due.is_empty() => due,
                due => due + READ_AGAIN,
            },
            Form::Call => self.call(id),
        }
    }

    fn short<'a>(&'a self, id: &'a str) -> &'a str {
        self.aliases.get(id).map_or(id, String::as_str)
    }

    /// Whether a reference to `id` is the one that gives its name.
    fn names(&self, id: &str, seen: &BTreeSet<String>) -> bool {
        self.labels.contains_key(id) && !seen.contains(id)
    }

    /// The names due to what `call` refers to: they stand outside it, never in its JSON.
    fn due(&self, call: &str, seen: &mut BTreeSet<String>) -> String {
        let mut due = Vec::new();
        for held in held(call) {
            if self.names(&held.id, seen) {
                let named = Display::model_mention(&held.id, &self.aliases, &self.labels, seen);
                due.push(named);
            }
        }
        due.join(", ")
    }

    /// `call` with a number alone in place of each id (and of each whole Place) that has one. The
    /// rest of it is as it was made, so it is copied and run as it is printed.
    fn call(&self, call: &str) -> String {
        let (mut shown, mut from) = (String::with_capacity(call.len()), 0);
        for held in held(call) {
            let Some(number) = self.aliases.get(&held.id) else {
                continue;
            };
            // `held` borrows its text from `call`.
            let at = held.text.as_ptr() as usize - call.as_ptr() as usize;
            shown.push_str(&call[from..at]);
            shown.push_str(&json!(number).to_string());
            from = at + held.text.len();
        }
        shown.push_str(&call[from..]);
        shown
    }

    /// A part's name in at most `most` characters: with its names when they fit, else with bare
    /// numbers, else cut. A number is shown whole or not at all, and only what is shown is named.
    fn cut(&self, name: &str, most: usize, seen: &mut BTreeSet<String>) -> String {
        let mut named = seen.clone();
        let whole = self.shown(name, &mut named);
        if whole.chars().count() <= most {
            *seen = named;
            return whole;
        }
        let (mut cut, mut all) = (String::new(), String::new());
        let mut left = most.saturating_sub(3);
        for (text, mark) in self.pieces(name) {
            let number = mark.map_or("", |mark| self.short(mark.text()));
            all.push_str(text);
            all.push_str(number);
            let kept: String = text.chars().take(left).collect();
            left -= kept.chars().count();
            cut.push_str(&kept);
            match number.chars().count() {
                n if kept.len() == text.len() && n <= left => {
                    cut.push_str(number);
                    left -= n;
                }
                _ => left = 0,
            }
        }
        if all.chars().count() <= most {
            return all;
        }
        format!("{}...", cut.trim_end())
    }
}

/// The letters of a number the door gives (`pr` of `pr12`); none for a text of another shape.
fn letters(number: &str) -> Option<&str> {
    let letters = number.trim_end_matches(|c: char| c.is_ascii_digit());
    let short =
        (1..=8).contains(&letters.len()) && (1..=20).contains(&(number.len() - letters.len()));
    (short && letters.bytes().all(|b| b.is_ascii_lowercase())).then_some(letters)
}

/// A whole Place as the key of its number: its fields in one order, however they were written.
fn place_key(place: &Value) -> Option<String> {
    let fields = place.as_object().filter(|f| f.contains_key("world"))?;
    let ordered: BTreeMap<_, _> = fields.iter().collect();
    Some(json!(ordered).to_string())
}

/// A title or a label as a name a start may show: one line of at most [`NAME_MOST`] characters that
/// holds no private material, turns no text around it and is no key or id. `None` shows the bare id.
pub(super) fn approved(raw: &str) -> Option<String> {
    let name = one_line(seat_name(raw)?, NAME_MOST);
    let turns = |c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let mut runs = name.split(|c: char| !c.is_ascii_hexdigit());
    let safe = raw.trim().chars().count() <= NAME_MOST
        && !name.contains(turns)
        && !runs.any(|run| run.len() >= 32)
        && !exchange::sensitive(raw);
    safe.then_some(name)
}

/// An id (or a whole Place) in the JSON of a call: its text there, the field it stands in and what
/// it is.
struct Held<'a> {
    text: &'a str,
    field: String,
    id: String,
}

/// What a printed call's place and arguments refer to, in the order they stand.
fn held(call: &str) -> Vec<Held<'_>> {
    let call = call.strip_prefix(READ_AGAIN).unwrap_or(call);
    let given = call.split_once(' ').map_or("", |(_, given)| given);
    let given = given.strip_prefix("--place ").unwrap_or(given);
    let mut found = Vec::new();
    for part in serde_json::Deserializer::from_str(given).into_iter::<&RawValue>() {
        let Ok(part) = part else { break };
        hold(part, "", &mut found);
    }
    // An object's fields come by name.
    found.sort_by_key(|held| held.text.as_ptr() as usize);
    found
}

fn hold<'a>(part: &'a RawValue, field: &str, found: &mut Vec<Held<'a>>) {
    let text = part.get();
    if let Ok(fields) = serde_json::from_str::<BTreeMap<String, &'a RawValue>>(text) {
        let place = serde_json::from_str(text).ok().as_ref().and_then(place_key);
        match place {
            Some(id) => found.push(Held {
                text,
                field: field.to_owned(),
                id,
            }),
            None => fields
                .iter()
                .for_each(|(field, part)| hold(part, field, found)),
        }
    } else if let Ok(items) = serde_json::from_str::<Vec<&'a RawValue>>(text) {
        items.iter().for_each(|part| hold(part, field, found));
    } else if ID_FIELDS.contains(&field)
        && let Ok(id) = serde_json::from_str(text)
    {
        found.push(Held {
            text,
            field: field.to_owned(),
            id,
        });
    }
}

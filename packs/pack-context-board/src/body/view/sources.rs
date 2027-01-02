//! What the blocks of a view read. Every read is made as the reader of the frame, never under the board's own Grant
//! (`CoreCalls::read_as_viewer`), so a block shows nobody a row they may not read; a program runs in Code Mode, which
//! holds every call it makes to the same.

use super::super::Call;
use super::tasks::{self, Task};
use crate::forms::{CellValue, TypedRow, WhyOmitted};
use crate::outside::CODEMODE_VIEW;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::ViewRead;
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::definition::{self, CellTest, Program, Query, When};
use core_pack_api::rows::memory::{RecordBody, record_key};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, ServedLink};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// What the source of a block gave.
#[derive(Default)]
pub(crate) struct Read {
    /// The rows to draw, in order.
    pub rows: Vec<TypedRow>,
    /// Lines of text to draw, after them.
    pub text: Vec<String>,
    /// How many rows it holds for this reader, those it does not give among them.
    pub total: u64,
    /// Every row the answer was made from that this act is shown. A list of tasks is made from those it gives: of the
    /// others it says how many they are, and nothing they hold.
    pub behind: Vec<RowKey>,
    /// The answer itself, in the output form of its read. A list of tasks holds those the block keeps.
    pub output: Vec<u8>,
}

pub(crate) fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub(crate) fn asked(call: &Call<'_>, verb: &Name, args: Vec<u8>) -> Result<ViewRead, WhyOmitted> {
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    let read = call.core.read_as_viewer(verb, &frame.encode());
    read.map_err(|refusal| WhyOmitted::Refused(refusal.word))
}

/// Those of `rows` this act is shown, each once.
fn shown(call: &Call<'_>, rows: impl IntoIterator<Item = RowKey>) -> Vec<RowKey> {
    let rows: BTreeSet<RowKey> = rows.into_iter().collect();
    let mut rows: Vec<RowKey> = rows.into_iter().collect();
    rows.retain(|row| call.view.get(row).is_some());
    rows
}

/// The input of a read, from the source of each of its fields. A Setting, a file and an agent are of a job of a
/// pack's own, and stand in no view.
fn input(call: &Call<'_>, sources: &[ArgSource]) -> Result<Vec<u8>, WhyOmitted> {
    let mut input = Vec::new();
    for source in sources {
        match source {
            ArgSource::Literal(bytes) => input.extend_from_slice(bytes),
            ArgSource::Subject => input.extend(encoded(&call.cx.for_whom.id)),
            ArgSource::Place => input.extend(encoded(&call.cx.place)),
            ArgSource::FilePin(_)
            | ArgSource::Setting(_)
            | ArgSource::Agent(_)
            | ArgSource::FiringRow
            | ArgSource::FilePinRow { .. }
            | ArgSource::FiringMomentPlusSetting(_)
            | ArgSource::SettingU32(_) => {
                return Err(WhyOmitted::Unreadable);
            }
        }
    }
    Ok(input)
}

/// The words of a cell, as a filter names them.
fn words_of(value: &CellValue) -> String {
    match value {
        CellValue::Text(text) => text.clone(),
        CellValue::Int(number) => number.to_string(),
        CellValue::Flag(flag) => flag.to_string(),
        CellValue::At(moment) => moment.0.to_string(),
        CellValue::Row(row) => format!("{row:?}"),
        CellValue::Person(person) => person.short(),
        CellValue::Word(word) => word.as_str().to_owned(),
    }
}

fn cell<'r>(row: &'r TypedRow, label: &str) -> Option<&'r CellValue> {
    let mut cells = row.cells.iter();
    let found = cells.find(|cell| cell.label == label);
    found.map(|cell| &cell.value)
}

fn passes(row: &TypedRow, test: &CellTest) -> bool {
    cell(row, &test.cell).is_some_and(|value| test.is.contains(&words_of(value)))
}

/// Two cells in their order: numbers and moments as numbers, the rest by their words. A row without the cell comes
/// after all that have it, whichever way they stand.
fn order(a: Option<&CellValue>, b: Option<&CellValue>, descending: bool) -> Ordering {
    let number = |value: &CellValue| match value {
        CellValue::Int(number) => Some(*number),
        CellValue::At(moment) => i64::try_from(moment.0).ok(),
        _ => None,
    };
    let (Some(a), Some(b)) = (a, b) else {
        return a.is_none().cmp(&b.is_none());
    };
    let by = match (number(a), number(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => words_of(a).cmp(&words_of(b)),
    };
    if descending { by.reverse() } else { by }
}

/// Leaves in `rows` those that pass the tests of `query` and that this act is shown, in the order it asks for; how many
/// they are. `typed`: the row with the cells of one.
fn pick<T>(
    call: &Call<'_>,
    query: &Query,
    rows: &mut Vec<T>,
    typed: impl Fn(&T) -> &TypedRow,
) -> u64 {
    rows.retain(|row| query.filter.iter().all(|test| passes(typed(row), test)));
    // The row through the act's own view: one it does not give has no line.
    rows.retain(|row| call.view.get(&typed(row).key).is_some());
    for key in query.sort.iter().rev() {
        rows.sort_by(|a, b| {
            let [a, b] = [a, b].map(|row| cell(typed(row), &key.cell));
            order(a, b, key.descending)
        });
    }
    rows.len() as u64
}

/// The answer of a query: its rows, of those the block keeps, in the block's order, as many as it asks. `most`: the
/// rows of a block that says no number. A list of tasks is drawn cell by cell; of any other read the rows it names are,
/// each by its handle.
pub(crate) fn query(call: &Call<'_>, query: &Query, most: usize) -> Result<Read, WhyOmitted> {
    let most = query
        .rows
        .map_or(most, |rows| usize::try_from(rows).unwrap_or(usize::MAX));
    let args = input(call, &query.args)?;
    if query.read == tasks::LIST {
        return list(call, query, &args, most);
    }
    let ViewRead { output, links } = asked(call, &query.read, args)?;
    let behind = shown(call, links.into_iter().map(|link| link.row));
    let row = |key: &RowKey| TypedRow {
        key: key.clone(),
        cells: Vec::new(),
        verbs: Vec::new(),
        pinned: false,
    };
    let mut rows: Vec<TypedRow> = behind.iter().map(row).collect();
    let total = pick(call, query, &mut rows, |row| row);
    rows.truncate(most);
    Ok(Read {
        rows,
        text: Vec::new(),
        total,
        behind,
        output,
    })
}

/// [`query`] of a list of tasks. `args`: the input an author wrote, whose own number holds beside the block's.
fn list(call: &Call<'_>, query: &Query, args: &[u8], most: usize) -> Result<Read, WhyOmitted> {
    let ask = |input| asked(call, &query.read, input).map(|read| read.output);
    let mut list = tasks::whole(query, args, ask)?;
    let total = pick(call, query, &mut list.tasks, |task| &task.row);
    list.tasks.truncate(most.min(list.most));
    let behind = shown(call, list.tasks.iter().flat_map(Task::rows));
    let output = list.output(total);
    Ok(Read {
        rows: list.tasks.into_iter().map(Task::drawn).collect(),
        text: Vec::new(),
        total,
        behind,
        output,
    })
}

// ---------------------------------------------------------------------------------------------
// Programs: the forms of `codemode.view`, spelled again from its published names
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
struct CodeAsked {
    sources: Vec<CodeAskedSource>,
}

#[derive(Serialize)]
enum CodeAskedSource {
    #[allow(dead_code, reason = "the board asks its reads itself")]
    Question,
    Code(Code),
}

#[derive(Serialize)]
struct Code {
    handle: String,
    code: String,
    input: Vec<u8>,
    imports: Vec<Name>,
    source: CodeSource,
    language: Language,
}

#[derive(Serialize)]
enum CodeSource {
    Vault,
    #[allow(dead_code, reason = "a block of a view is never code from outside")]
    Outside,
    Record {
        record: Id,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    #[allow(dead_code, reason = "a program of a view is JavaScript")]
    Python,
    JavaScript,
}

#[derive(Deserialize)]
struct CodeViewed {
    sources: Vec<CodeAnswer>,
}

#[derive(Deserialize)]
struct CodeAnswer {
    #[serde(rename = "handle")]
    _handle: String,
    state: CodeState,
    links: Vec<ServedLink>,
}

#[derive(Deserialize)]
enum CodeState {
    Rows,
    Ran { state: RunState, output: Vec<u8> },
    Refused(Refusal),
}

#[derive(Deserialize)]
enum RunState {
    Running,
    Finished,
    Failed { word: Name },
    Cancelled,
    AwaitingReview,
    EndedOnHeld { _held: Option<Id> },
    Expired,
}

/// A comment is whitespace even when it contains `await` or another comment opener.
fn after_trivia(mut code: &str) -> &str {
    loop {
        code = code.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if let Some(line) = code.strip_prefix("//") {
            let end = line
                .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                .unwrap_or(line.len());
            code = &line[end..];
        } else if let Some(block) = code.strip_prefix("/*") {
            code = block.split_once("*/").map_or("", |(_, rest)| rest);
        } else {
            return code;
        }
    }
}

fn identifier(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

fn awaited_call(after: &str) -> Option<Name> {
    let mut code = after_trivia(after);
    let mut name = String::new();
    loop {
        let rest = code.trim_start_matches(|c| identifier(c) || c == '-');
        if rest.len() == code.len() {
            return None;
        }
        name.push_str(&code[..code.len() - rest.len()]);
        let next = after_trivia(rest);
        if let Some(rest) = next.strip_prefix('.') {
            name.push('.');
            code = after_trivia(rest);
        } else {
            if next.starts_with('(') && name.contains('.') {
                return Name::parse(&name).ok();
            }
            return None;
        }
    }
}

/// A slash can open a regex at `Start`. A control keyword makes the next `(` open a
/// statement header, but the same word after `.` is just a member name.
#[derive(PartialEq, Eq)]
enum JsPosition {
    Start,
    End,
    Control,
    Member,
}

/// Skip literal text, resuming at the code inside a template substitution, if any.
fn after_literal<'a>(
    code: &'a str,
    quote: char,
    templates: &mut Vec<usize>,
) -> (&'a str, JsPosition) {
    let mut chars = code.chars();
    let mut class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '\n' | '\r' | '\u{2028}' | '\u{2029}' if quote == '/' => break,
            '[' if quote == '/' => class = true,
            ']' if quote == '/' => class = false,
            '$' if quote == '`' && chars.as_str().starts_with('{') => {
                templates.push(0);
                chars.next();
                return (chars.as_str(), JsPosition::Start);
            }
            _ if c == quote && !class => break,
            _ => {}
        }
    }
    (chars.as_str(), JsPosition::End)
}

/// Collect dotted verb calls following the `await` token, not its spelling inside another
/// identifier, a comment or literal. The same scan serves inline code and stored programs.
fn awaited(mut code: &str) -> Vec<Name> {
    use JsPosition::{Control, End, Member, Start};

    let mut names = BTreeSet::new();
    let mut templates = Vec::new();
    let mut parens = Vec::new();
    let mut position = Start;
    loop {
        code = after_trivia(code);
        let Some(c) = code.chars().next() else {
            break;
        };
        if identifier(c) {
            let rest = code.trim_start_matches(identifier);
            let word = &code[..code.len() - rest.len()];
            if word == "await"
                && let Some(name) = awaited_call(rest)
            {
                names.insert(name);
            }
            position = match word {
                _ if position == Member => End,
                "if" | "while" | "for" | "with" => Control,
                "await" | "return" | "throw" | "case" | "yield" | "else" | "do" | "of" | "in"
                | "typeof" | "void" | "delete" | "new" | "instanceof" => Start,
                _ => End,
            };
            code = rest;
            continue;
        }
        code = &code[c.len_utf8()..];
        match c {
            '\'' | '"' | '`' | '/' if c != '/' || position == Start => {
                (code, position) = after_literal(code, c, &mut templates);
            }
            '+' | '-' if code.starts_with(c) => {
                // Prefix still expects an operand; postfix still ends the expression.
                code = &code[1..];
            }
            '(' => {
                parens.push(if position == Control { Start } else { End });
                position = Start;
            }
            ')' => position = parens.pop().unwrap_or(End),
            '{' => {
                if let Some(depth) = templates.last_mut() {
                    *depth += 1;
                }
                position = Start;
            }
            '}' if templates.last() == Some(&0) => {
                templates.pop();
                (code, position) = after_literal(code, '`', &mut templates);
            }
            '}' => {
                if let Some(depth) = templates.last_mut() {
                    *depth -= 1;
                }
                position = End;
            }
            ']' => position = End,
            '.' => position = Member,
            _ => position = Start,
        }
    }
    names.into_iter().collect()
}

#[test]
fn view_sources_skips_comments_after_await_when_collecting_imports() {
    let code = r#"
        await/* await wrong.block() */ tasks.list();
        await // await wrong.line()
            /* more */ notes.read();
        await /**/ tasks.list();
        const words = "await /* only text */ wrong.string()";
        const summary = `await wrong.text() ${await /* rows */ board.frame.peek()}`;
        await local();
    "#;
    let expected = ["board.frame.peek", "notes.read", "tasks.list"].map(Name::new);
    assert_eq!(awaited(code), expected);
}

#[test]
fn view_sources_handles_postfix_division_template_and_control_flow_regex() {
    for code in [
        "let done = 1; const part = done++ / 4; await tasks.list();",
        "let done = 1; const part = done-- / 4; await tasks.list();",
        "const s = `${/\"/.test(t)}`; await tasks.list();",
        "const s = `${x}${/\"/.test(t)}`; await tasks.list();",
        "const n = ++x + /\"/.test(t); await tasks.list();",
        "/unfinished\nawait tasks.list();",
        "/unfinished\rawait tasks.list();",
    ] {
        assert_eq!(awaited(code), [Name::new("tasks.list")], "{code}");
    }
    for code in [
        "if (ok) /\"/.test(t); await notes.read();",
        "if (ok) {} else /\"/.test(t); await notes.read();",
        "while (ok) /\"/.test(t); await notes.read();",
        "for (;;) /\"/.test(t); await notes.read();",
        "with (scope) /\"/.test(t); await notes.read();",
        "for (const x of /\"/.exec(t)) use(x); await notes.read();",
        "if /* check */ (test((x))) /\"/.test(t); await notes.read();",
    ] {
        assert_eq!(awaited(code), [Name::new("notes.read")], "{code}");
    }
    for code in [
        "const n = (a + b) / 2; await board.frame.peek();",
        "const n = obj.if(x) / 2; await board.frame.peek();",
        r#"const re = /\/await wrong.regex()[/"]/g;
           const s = "await wrong.string()"; // await wrong.line()
           /* await wrong.block() */ await board.frame.peek();"#,
    ] {
        assert_eq!(awaited(code), [Name::new("board.frame.peek")], "{code}");
    }
}

/// What a program said, by lines, and the rows it read. It is JavaScript of Code Mode, and ends by `finish(text)`.
pub(crate) fn program(
    call: &Call<'_>,
    handle: &str,
    program: &Program,
) -> Result<Read, WhyOmitted> {
    let (code, imports, source) = match program {
        Program::Inline(code) => (code.clone(), awaited(code), CodeSource::Vault),
        Program::Record(record) => {
            let row = call.core.memory().read_row(call.view, &record_key(*record));
            let body = row.and_then(|row| row.read::<RecordBody>());
            let body = body.ok_or(WhyOmitted::Unreadable)?;
            let source = CodeSource::Record { record: record.0 };
            (String::new(), awaited(&body.text), source)
        }
    };
    let code = Code {
        handle: handle.to_owned(),
        code,
        input: Vec::new(),
        imports,
        source,
        language: Language::JavaScript,
    };
    let sources = vec![CodeAskedSource::Code(code)];
    let ViewRead { output, mut links } =
        asked(call, &CODEMODE_VIEW, encoded(&CodeAsked { sources }))?;
    let viewed: CodeViewed = postcard::from_bytes(&output).map_err(|_| WhyOmitted::Unreadable)?;
    let mut answers = viewed.sources.into_iter();
    let answer = answers.next().ok_or(WhyOmitted::Unreadable)?;
    links.extend(answer.links);
    let output = match answer.state {
        CodeState::Ran {
            state: RunState::Finished,
            output,
        } => output,
        CodeState::Ran {
            state: RunState::Failed { word },
            ..
        } => return Err(WhyOmitted::Refused(word)),
        CodeState::Refused(refusal) => return Err(WhyOmitted::Refused(refusal.word)),
        CodeState::Rows
        | CodeState::Ran {
            state:
                RunState::Running
                | RunState::Cancelled
                | RunState::AwaitingReview
                | RunState::EndedOnHeld { .. }
                | RunState::Expired,
            ..
        } => return Err(WhyOmitted::Unreadable),
    };
    let text = String::from_utf8_lossy(&output);
    let text: Vec<String> = text.lines().map(str::to_owned).collect();
    Ok(Read {
        rows: Vec::new(),
        total: text.len() as u64,
        text,
        behind: shown(call, links.into_iter().map(|link| link.row)),
        output,
    })
}

/// True where a block that is shown `when` is shown now.
pub(crate) fn holds(call: &Call<'_>, when: &When, turn: u64, part: definition::Part) -> bool {
    match when {
        When::Query(asked) => query(call, asked, 1).is_ok_and(|read| read.total > 0),
        When::Program(asked) => {
            program(call, "when", asked).is_ok_and(|read| read.text == ["true"])
        }
        When::Always | When::Turn { .. } => when.by_turn(turn, part).unwrap_or(false),
    }
}

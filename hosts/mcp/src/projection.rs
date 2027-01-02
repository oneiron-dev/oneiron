//! The Gate lists every verb in force, including those this caller cannot use. Decide the surface
//! from that listing, never from a call: Code Mode is the seat's when the listing marks
//! `codemode.execute` granted (good defaults B5, 28 Dec 2026). Then `execute`, `resume` and `help`
//! are listed whatever else is: a `--tools` list only chooses the flat verbs listed beside them.
//! A seat without it (Code Mode not installed, or installed and not granted) gets `call` and
//! `help`, never an empty list.
use super::{
    CALL_SAYS, CallArguments, CallParams, Failed, Forms, MAX_EXPOSED_TOOLS, RECEIPT_FIELD,
    ReceiptMode, Replies, Server, VIEW_FIELD, VIEW_HELP, View, arguments_text, check_envelope,
    input_schema, not_here_says, refused_result, tools_of,
};
use host_node::code_mode_guide;
use host_node::code_mode_help::{self, Asked, Granted, Help};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PAIR: [(&str, &str); 2] = [
    ("execute", "codemode.execute"),
    ("resume", "codemode.resume"),
];

/// The server's own tools for discovering verbs and, without Code Mode, calling one.
pub(super) const HELP_TOOL: &str = code_mode_guide::HELP_TOOL;
pub(super) const CALL_TOOL: &str = "call";
const CODE_MODE_OFF: &str = "Code Mode is off. Use call(verb, args) with a dotted verb name.";
const CODE_MODE_HELP: &str = "Read this first: how to write a program for execute, and the verbs \
    your Grant gives it. With no field, the guide and then your branches, as at the start.";

enum Surface {
    CodeMode,
    Call,
    /// A `--tools` list: those granted verbs as flat tools, and Code Mode's tools beside them when
    /// the seat holds Code Mode.
    Scoped {
        code_mode: bool,
    },
}

/// Listing and invoking server tools must agree, even when a pack or grant changes.
fn surface(list: &[Value], replies: &Replies) -> Surface {
    let code_mode = code_mode_granted(list);
    if replies.has_exposed_tools() {
        Surface::Scoped { code_mode }
    } else if code_mode {
        Surface::CodeMode
    } else {
        Surface::Call
    }
}

pub(super) fn target(tool: &str) -> Option<&'static str> {
    PAIR.into_iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, verb)| verb)
}

/// Code Mode is the seat's: the listing marks `codemode.execute` granted. Installed and not granted
/// (or not installed at all) falls back to `call` and `help`.
fn code_mode_granted(list: &[Value]) -> bool {
    let (_, execute) = PAIR[0];
    list.iter()
        .any(|v| v["name"] == execute && v["granted"] == true)
}

/// Code Mode's tools: each of the pair the listing marks granted, and `help` beside `execute`.
fn code_mode_tools(list: &[Value], forms: &Forms) -> BTreeMap<String, Value> {
    let mut tools = BTreeMap::new();
    for (tool, name) in PAIR {
        if let Some(verb) = list
            .iter()
            .find(|v| v["name"] == name && v["granted"] == true)
        {
            tools.insert(tool.to_owned(), pair_tool(tool, verb, forms));
        }
    }
    if tools.contains_key("execute") {
        tools.insert(HELP_TOOL.to_owned(), help_tool(CODE_MODE_HELP));
    }
    tools
}

/// Only a positive grant can expose a verb. A pack selector matches a whole first segment;
/// a dotted selector names exactly one verb.
fn scoped_tools(
    list: &[Value],
    forms: &Forms,
    replies: &Replies,
) -> Result<BTreeMap<String, Value>, Failed> {
    replies
        .validate_exposed_tools()
        .map_err(|why| (-32602, why))?;
    let selected = |name: &str| {
        let pack = name.split_once('.').map(|(pack, _)| pack);
        replies
            .exposed_tools
            .iter()
            .any(|item| item == name || Some(item.as_str()) == pack)
    };
    let verbs: Vec<_> = list
        .iter()
        .filter(|v| v["granted"] == true && v["name"].as_str().is_some_and(selected))
        .take(MAX_EXPOSED_TOOLS + 1)
        .cloned()
        .collect();
    if verbs.len() > MAX_EXPOSED_TOOLS {
        return Err((
            -32602,
            format!(
                "--tools matches more than {MAX_EXPOSED_TOOLS} granted verbs; narrow the selection"
            ),
        ));
    }
    Ok(tools_of(&verbs, forms))
}

pub(super) fn tools(
    list: &[Value],
    forms: &Forms,
    replies: &Replies,
) -> Result<BTreeMap<String, Value>, Failed> {
    match surface(list, replies) {
        Surface::Scoped { code_mode } => {
            let mut tools = scoped_tools(list, forms, replies)?;
            // A flat tool's name is its verb's with `_` for each `.`, so none is `execute`, `resume` or `help`.
            if code_mode {
                tools.extend(code_mode_tools(list, forms));
            }
            Ok(tools)
        }
        Surface::Call => Ok(BTreeMap::from([
            (CALL_TOOL.to_owned(), call_tool()),
            (HELP_TOOL.to_owned(), help_tool(CODE_MODE_OFF)),
        ])),
        Surface::CodeMode => Ok(code_mode_tools(list, forms)),
    }
}

fn call_tool() -> Value {
    json!({
        "name": CALL_TOOL,
        "description": "Call one verb with your grants. Use help to find verbs and their inputs.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "verb": {"type": "string", "description": "a dotted verb name, e.g. notes.find",
                         "pattern": r"^[a-z0-9_-]+(\.[a-z0-9_-]+)+$"},
                "args": {
                    "description": "the verb's input matching its help input schema (object, string, or null)"
                },
                "place": {"type": "object", "description": "the place (default: the server's)"},
                "call": {"type": "string", "description": CALL_SAYS},
                VIEW_FIELD: View::schema(),
                RECEIPT_FIELD: ReceiptMode::schema(),
            },
            "required": ["verb"],
        },
        "annotations": {"readOnlyHint": false},
        "_meta": {"server": true},
    })
}

/// Check the surface only after the envelope and view read: even the listing goes to the door.
pub(super) fn require_call(list: &[Value], replies: &Replies) -> Result<(), Failed> {
    if !matches!(surface(list, replies), Surface::Call) {
        return Err((-32602, "no tool call in this projection".into()));
    }
    Ok(())
}

/// Resolve only the envelope. The original args, place, call name and view follow the same
/// path as a direct call; the Gate decides whether to admit it.
pub(super) fn dispatch(call: &CallParams) -> Result<(String, CallArguments), Failed> {
    let raw = call.arguments.as_deref().map_or("{}", |raw| raw.get());
    let text = arguments_text(raw);
    let bad = |e: serde_json::Error| (-32602, format!("the arguments of call do not read: {e}"));
    let fields: Value = serde_json::from_str(&text).map_err(bad)?;
    if let Some(fields) = fields.as_object() {
        check_envelope(CALL_TOOL, fields)?;
    }
    let mut arguments: CallArguments = serde_json::from_str(&text).map_err(bad)?;
    let verb = arguments
        .verb
        .take()
        .filter(|name| name.contains('.') && host_node::forms::form_name(name).is_some())
        .ok_or_else(|| {
            (
                -32602,
                "call requires a dotted verb name in verb".to_owned(),
            )
        })?;
    Ok((verb, arguments))
}

fn help_tool(intro: &str) -> Value {
    json!({
        "name": HELP_TOOL,
        "description": format!("{intro} With path, one verb (notes.find): its fields and how to \
            call it; or a branch (notes): the verbs under it. With search, the verbs that match \
            those words. The server's own tool: it reads and changes nothing."),
        "inputSchema": {
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "a dotted verb or branch of yours"},
                "search": {"type": "string", "description": "words to find verbs by, in any case"},
                "schema": {"type": "boolean",
                           "description": "with a verb's path: true gives its input's JSON Schema too"},
            },
        },
        "annotations": {"readOnlyHint": true},
        "_meta": {"server": true},
    })
}

fn pair_tool(tool: &str, verb: &Value, forms: &Forms) -> Value {
    let mut schema = input_schema(verb, forms).unwrap_or_else(|| json!({"type":"object"}));
    // Only a form known to lack a source field needs inline code in every call.
    let inline_only = schema
        .get("properties")
        .is_some_and(|fields| fields.get("source").is_none());
    let fields = &mut schema["properties"];
    fields["place"] = json!({"type":"object", "description":"the place (default: the server's)"});
    fields["call"] = json!({"type":"string", "description": CALL_SAYS});
    fields[VIEW_FIELD] = View::schema();
    fields[RECEIPT_FIELD] = ReceiptMode::schema();
    let purpose = if tool == "resume" {
        rename_run(&mut schema);
        "Resume a run by run_ref (the run id from the earlier answer). Its output is text, or a \
         list of bytes when it is not UTF-8."
            .to_owned()
    } else {
        // Project the MCP languages directly, regardless of the form's enum, oneOf or anyOf.
        fields["language"] = json!({"type": "string", "enum": ["javascript", "typescript"]});
        schema["required"] = if inline_only {
            json!(["code"])
        } else {
            json!([])
        };
        // The guide first: a harness that cuts a long description shows its beginning.
        code_mode_guide::first_call().join("\n")
            + "\nRun code with your own grants, or give a saved Skill or Record in source \
               instead of code. Saved programs import all granted verbs by default. For inline \
               code, source defaults to Vault and imports to the verbs in force whose dotted \
               names stand in the code: list them yourself when the code builds a name. input \
               and framed default to empty. input may be text too; output is text, or a list \
               of bytes when it is not UTF-8."
    };
    json!({
        "name": tool,
        "description": format!("{}{purpose}", not_here_says(verb)),
        "inputSchema": schema,
        "annotations": {"readOnlyHint": false},
        "_meta": {"verb": verb["name"], "power": verb["power"], "input": verb["input"]},
    })
}

fn rename_run(schema: &mut Value) {
    if let Some(fields) = schema["properties"].as_object_mut()
        && let Some(run) = fields.remove("run")
    {
        fields.insert("run_ref".into(), run);
    }
    // Indexing would write a null here, no JSON Schema, when the form was not walked.
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut)
        && let Some(run) = required.iter_mut().find(|field| **field == "run")
    {
        *run = json!("run_ref");
    }
}

/// The short tools take their walked fields directly. Accept the ordinary MCP verb
/// envelope too. Only these tools translate fields; direct calls retain their raw JSON.
pub(super) fn arguments(server: &Server, tool: &str, raw: String) -> Result<String, Failed> {
    if target(tool).is_none() {
        return Ok(raw);
    }
    let mut fields: Map<String, Value> =
        serde_json::from_str(&raw).map_err(|e| (-32602, e.to_string()))?;
    let place = fields.remove("place");
    let call = fields.remove("call");
    let view = fields.remove(VIEW_FIELD);
    let receipt = fields.remove(RECEIPT_FIELD);
    let mut args = own_fields(fields);
    // An input given as text is its bytes.
    if let Some(Value::String(text)) = args.get("input") {
        args["input"] = json!(text.as_bytes());
    }
    if tool == "resume"
        && let Some(fields) = args.as_object_mut()
        && let Some(run) = fields.remove("run_ref")
        && fields.insert("run".into(), run).is_some()
    {
        return Err((-32602, "give only one of run_ref and run".into()));
    }
    if tool == "execute"
        && let Some(fields) = args.as_object_mut()
    {
        // Inferring imports can ask the door for a listing before the ordinary call path.
        View::default().of_call(view.as_ref())?;
        ReceiptMode::of_call(receipt.as_ref())?;
        fill(server, fields)?;
    }
    Ok(
        json!({"args":args, "place":place, "call":call, VIEW_FIELD:view, RECEIPT_FIELD:receipt})
            .to_string(),
    )
}

/// A tool's fields as given directly, or in `args` as an ordinary verb's are: an object, or a text
/// that holds one, as some harnesses send it.
fn own_fields(mut fields: Map<String, Value>) -> Value {
    match fields.remove("args") {
        Some(Value::String(text)) => serde_json::from_str::<Map<String, Value>>(&text)
            .map_or(Value::String(text), Value::Object),
        Some(args) => args,
        None => Value::Object(fields),
    }
}

/// Supply code or name a saved program. Only inline code can be scanned for imports.
/// The form itself fills `language`.
fn fill(server: &Server, args: &mut Map<String, Value>) -> Result<(), Failed> {
    let saved = args
        .get("source")
        .is_some_and(|source| source.get("Skill").is_some() || source.get("Record").is_some());
    if saved {
        args.entry("code").or_insert_with(|| json!(""));
    }
    if !args.contains_key("imports") {
        let code = args.get("code").and_then(Value::as_str).unwrap_or_default();
        let imports = if saved && code.is_empty() {
            import_listing(server)?
                .iter()
                .filter(|v| v["granted"] == true)
                .filter_map(|v| v["name"].as_str())
                .map(str::to_owned)
                .collect()
        } else {
            let python = args.get("language").is_some_and(|l| l == "python");
            imports_of(server, &uncommented(code, python))?
        };
        args.insert("imports".into(), json!(imports));
    }
    for (field, left_out) in [
        ("input", json!([])),
        ("framed", json!([])),
        ("source", json!("Vault")),
    ] {
        args.entry(field).or_insert(left_out);
    }
    Ok(())
}

/// The characters of a dotted name. A verb's words may hold a hyphen.
fn in_a_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '$' | '-')
}

/// `code` with a space for each of its comments, which is what its language reads there. What only looks
/// like one, in a text or a regular expression (`"https://a.b"`), is kept.
fn uncommented(code: &str, python: bool) -> String {
    let mut kept = String::with_capacity(code.len());
    // Of each brace still open, whether it is a template's `${`: after its `}` the text goes on.
    let mut templates = Vec::new();
    // Only the outer `)` of a control condition starts a statement rather than ending a value.
    let mut conditions = Vec::new();
    let mut after_condition = false;
    let mut rest = code;
    while let Some(c) = rest.chars().next() {
        let comment = comment(rest, python);
        let len = comment.unwrap_or_else(|| match c {
            '"' if python && rest.starts_with("\"\"\"") => literal(rest, "\"\"\""),
            '\'' if python && rest.starts_with("'''") => literal(rest, "'''"),
            '"' | '\'' | '`' => literal(rest, &rest[..1]),
            '}' if templates.pop() == Some(true) => literal(rest, "`"),
            '/' if !python && (after_condition || !ends_in_a_value(&kept)) => literal(rest, "/"),
            _ => c.len_utf8(),
        });
        if !python && comment.is_none() && !c.is_whitespace() {
            if c == '(' {
                conditions.push(opens_condition(&kept));
            }
            after_condition = c == ')' && conditions.pop() == Some(true);
        }
        let piece = comment.map_or(&rest[..len], |_| " ");
        if piece.ends_with('{') {
            templates.push(piece.ends_with("${"));
        }
        kept += piece;
        rest = &rest[len..];
    }
    kept
}

/// The length of the comment `rest` opens with, if it opens with one.
fn comment(rest: &str, python: bool) -> Option<usize> {
    if rest.starts_with(if python { "#" } else { "//" }) {
        let line = rest.find(['\n', '\r', '\u{2028}', '\u{2029}']);
        return Some(line.unwrap_or(rest.len()));
    }
    let inside = rest.strip_prefix("/*").filter(|_| !python)?;
    Some(inside.find("*/").map_or(rest.len(), |at| at + "/**/".len()))
}

/// The length of the literal `rest` opens with: to the first `end` that no backslash escapes, or to the
/// `${` that breaks a template. Templates and Python triple-quoted strings can span lines, and a
/// backslash-CRLF line continuation (`\\\r\n`) keeps a single- or double-quoted string open across the break.
fn literal(rest: &str, end: &str) -> usize {
    let (mut before, mut in_brackets) = (' ', false);
    let mut after_escaped_cr = false;
    for (at, c) in rest.char_indices().skip(end.len()) {
        if after_escaped_cr {
            after_escaped_cr = false;
            if c == '\n' && end != "/" {
                before = ' ';
                continue;
            }
        }
        match (before, c) {
            ('\\', '\r') if end != "/" => {
                after_escaped_cr = true;
            }
            ('\\', _) => {}
            ('$', '{') if end == "`" => return at + 1,
            (_, '\n') if end != "`" && end.len() == 1 => return at,
            // A `/` in the brackets of a regular expression does not end it.
            (_, '[' | ']') if end == "/" => in_brackets = c == '[',
            _ if !in_brackets && rest[at..].starts_with(end) => return at + end.len(),
            _ => {}
        }
        // What a backslash escapes is no backslash of its own.
        before = if before == '\\' { ' ' } else { c };
    }
    rest.len()
}

/// A keyword before `(` opens a condition, and `for await` does as its `for` does. A method named `if`
/// or `#if` does not.
fn opens_condition(kept: &str) -> bool {
    let (before, word) = last_word(kept);
    match word {
        "if" | "while" | "for" | "with" => !before.ends_with(['.', '#']),
        "await" => last_word(before).1 == "for" && opens_condition(before),
        _ => false,
    }
}

/// The word `kept` ends in, after what stands before it. The space beside the word is in neither.
fn last_word(kept: &str) -> (&str, &str) {
    let kept = kept.trim_end();
    let before = kept.trim_end_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$'));
    (before.trim_end(), &kept[before.len()..])
}

/// Outside a control condition's closing `)`, a `/` after a value divides it rather than opening
/// a regular expression.
fn ends_in_a_value(kept: &str) -> bool {
    // A value may end in `++`, or in the `!` of TypeScript.
    let kept = kept.trim_end().trim_end_matches(['+', '!']);
    let word = kept.rsplit(|c| !in_a_name(c)).next().unwrap_or_default();
    match word {
        "" => kept.ends_with([')', ']', '"', '\'', '`']),
        // The words of JavaScript that a value follows.
        "await" | "case" | "delete" | "do" | "else" | "in" | "instanceof" | "new" | "of"
        | "return" | "throw" | "typeof" | "void" | "yield" => false,
        _ => true,
    }
}

/// A chain broken on either side of a member dot (`a.\n  notes. create`) is one name still.
/// Decide before joining: `1 .` and `1.0.` end in a member dot, but `1_000.` ends in a decimal point.
fn join_members(code: &str) -> String {
    let mut joined = String::with_capacity(code.len());
    let mut join_next = false;
    for part in code.split_whitespace() {
        if !joined.is_empty() && !join_next && !part.starts_with('.') {
            joined.push(' ');
        }
        joined.push_str(part);
        join_next = part
            .strip_suffix('.')
            .is_some_and(|left| !decimal_point(left));
    }
    joined
}

/// Only an integer written right up against the dot can take it as a decimal point.
fn decimal_point(left: &str) -> bool {
    let word = left
        .rsplit(|c| !in_a_name(c) || c == '-')
        .next()
        .unwrap_or_default();
    word.starts_with(|c: char| c.is_ascii_digit())
        && word.chars().all(|c| c.is_ascii_digit() || c == '_')
}

/// A run stops at a call of a verb it does not import, so a listing that cannot be read is told
/// here, before anything runs.
fn import_listing(server: &Server) -> Result<Vec<Value>, Failed> {
    server.verbs().map_err(|(number, why)| {
        let told = format!("imports were left out and cannot be filled, so list them: {why}");
        (number, told)
    })
}

/// The verbs in force whose dotted names stand in `code`, granted or not: the Gate judges each call.
fn imports_of(server: &Server, code: &str) -> Result<BTreeSet<String>, Failed> {
    if !code.contains('.') {
        return Ok(BTreeSet::new());
    }
    let list = import_listing(server)?;
    let in_force: BTreeSet<&str> = list.iter().filter_map(|v| v["name"].as_str()).collect();
    let code = join_members(code);
    // A leading dot makes a member of a value (`f().notes.create`), but three dots spread a name.
    let names = code
        .split(|c| !in_a_name(c))
        .map(|name| name.strip_prefix("...").unwrap_or(name));
    // Past a verb's own name (`notes.find.call`) the dots are the program's.
    let verb = |name| {
        std::iter::successors(Some(name), |name: &&str| Some(name.rsplit_once('.')?.0))
            .find(|name| in_force.contains(name))
    };
    Ok(names.filter_map(verb).map(str::to_owned).collect())
}

/// The short tools say a run's output as text where its bytes are UTF-8, else as the bytes they are.
pub(super) fn text_output(tool: &str, answer: &mut Value) {
    if target(tool).is_some()
        && let Some(output) = answer.pointer_mut("/result/output/output")
        && let Ok(bytes) = Vec::<u8>::deserialize(&*output)
        && let Ok(text) = String::from_utf8(bytes)
    {
        *output = Value::String(text);
    }
}

/// The short tools show the program's output or explain why there is none. The structured copy
/// keeps every field. An answer that tells no run stays whole in the text.
pub(super) fn run_text(tool: &str, args: Option<&str>, result: &mut Value) {
    if target(tool).is_none() {
        return;
    }
    let run = &result["structuredContent"]["output"];
    let state = &run["state"];
    let failed = state == "Expired" || state.get("Failed").is_some();
    let said = if state == "Finished" {
        Some(run_output(run).unwrap_or_else(|| {
            "(finished with no output; call finish(text) to return output)".to_owned()
        }))
    } else {
        unfinished(result, &asked_run(tool, args), failed)
    };
    if failed {
        result["isError"] = json!(true);
    }
    if let Some(said) = said {
        result["content"][0]["text"] = Value::String(said);
    }
}

fn run_output(run: &Value) -> Option<String> {
    match &run["output"] {
        Value::Null => None,
        Value::String(text) if text.is_empty() => None,
        Value::Array(bytes) if bytes.is_empty() => None,
        output => Some(plain(output)),
    }
}

/// A run that did not finish: its state, what that state holds, the run id `resume` takes and
/// any failure message. The Gate's hold or refusal of the call itself names no run: there it is
/// the one `asked` for, if any. A call the door gave no answer to is `unknown`: it may have run.
fn unfinished(result: &Value, asked: &Value, failed: bool) -> Option<String> {
    let copy = &result["structuredContent"];
    let run = &copy["output"];
    let error = &result["content"][0]["text"];
    let one = |name: &str, value: &Value| Map::from_iter([(name.to_owned(), value.clone())]);
    let (state, holds) = match &run["state"] {
        Value::String(state) => (state.as_str(), Map::new()),
        Value::Object(state) => {
            let (state, holds) = state.iter().next()?;
            (state.as_str(), holds.as_object()?.clone())
        }
        _ if copy["answer"] == "held" => ("held", one("held", &copy["held"])),
        _ if copy["error"]["code"].is_number() => ("refused", one("error", error)),
        _ if copy.get("error").is_some() => ("unknown", one("error", error)),
        _ => return None,
    };
    let id = match &run["run"] {
        Value::Null => asked,
        run => run,
    };
    let mut told = format!("state: {state}");
    let holds = holds.iter().map(|(name, value)| (name.as_str(), value));
    for (name, value) in holds.chain([("run", id)]) {
        if !value.is_null() {
            told += &format!("\n{name}: {}", plain(value));
        }
    }
    if failed && let Some(message) = run_output(run) {
        told += "\nerror: ";
        told += &message;
    }
    Some(told)
}

/// The run a call of `resume` names; null for any other call.
fn asked_run(tool: &str, args: Option<&str>) -> Value {
    let args = args.filter(|_| tool == "resume");
    let args: Option<Value> = args.and_then(|args| serde_json::from_str(args).ok());
    args.and_then(|args| args.get("run").cloned())
        .unwrap_or_default()
}

/// A text as it is; any other value (an output whose bytes are no text) as its JSON.
fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// What a call of `help` asks, by the tool's fields as given.
fn asked(call: &CallParams) -> Result<Asked, String> {
    let raw = call
        .arguments
        .as_deref()
        .map(|raw| arguments_text(raw.get()));
    let fields = raw.and_then(|raw| serde_json::from_str(&raw).ok());
    Asked::read(&own_fields(fields.unwrap_or_default()))
}

/// A nullable input is more useful to show filled in than as null.
fn example_type(schema: &Value) -> &str {
    if schema.is_null() || schema.get("const") == Some(&Value::Null) {
        return "null";
    }
    if schema.get("properties").is_some() {
        return "object";
    }
    match &schema["type"] {
        Value::Array(types) => types
            .iter()
            .filter_map(Value::as_str)
            .find(|&kind| kind != "null")
            .unwrap_or("null"),
        kind => kind.as_str().unwrap_or_default(),
    }
}

fn example_text(schema: &Value) -> &'static str {
    for field in ["format", "description"] {
        if let Some(text) = schema[field].as_str()
            && text
                .to_ascii_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| matches!(word, "id" | "identifier" | "uuid"))
        {
            return "<id>";
        }
    }
    "<text>"
}

/// Show just the required fields and one item of each list, stopping even on recursive forms.
fn example_args(schema: &Value, depth: usize) -> Value {
    if let Some(fixed) = schema["enum"].get(0).or_else(|| schema.get("const")) {
        return fixed.clone();
    }
    let descend = depth < 6;
    let child = |part: &Value| example_args(part, depth + 1);
    if descend
        && let Some(choices) = schema["oneOf"]
            .as_array()
            .or_else(|| schema["anyOf"].as_array())
        && let Some(first) = choices.first()
    {
        let choice = choices
            .iter()
            .find(|s| example_type(s) != "null")
            .unwrap_or(first);
        return child(choice);
    }
    match example_type(schema) {
        "object" => {
            let mut args = Map::new();
            if descend && let Some(required) = schema["required"].as_array() {
                for key in required.iter().filter_map(Value::as_str) {
                    args.insert(key.to_owned(), child(&schema["properties"][key]));
                }
            }
            Value::Object(args)
        }
        "array" if descend && !schema["items"].is_null() => {
            Value::Array(vec![child(&schema["items"])])
        }
        "array" => json!([]),
        "string" => json!(example_text(schema)),
        "integer" | "number" => json!(0),
        "boolean" => json!(false),
        _ => Value::Null,
    }
}

/// The Code Mode guide and its `await` examples do not apply to the dispatcher.
fn call_help(list: &[Value], forms: &Forms, asked: Asked) -> Result<String, String> {
    let mut names = BTreeSet::new();
    for verb in list.iter().filter(|v| v["granted"] == true) {
        let Some(name) = verb["name"].as_str() else {
            continue;
        };
        let matches = match &asked {
            Asked::Default => true,
            Asked::Search(words) => words.split_whitespace().all(|word| name.contains(word)),
            Asked::Path(path) | Asked::Schema(path) if path == name => {
                let schema = input_schema(verb, forms).ok_or_else(|| {
                    format!("help.refused: input schema for {name} is not available")
                })?;
                let args = example_args(&schema, 0);
                return Ok(format!(
                    "{CODE_MODE_OFF}\n{}{name} input: {schema}\n\
                     call: {{\"verb\": {}, \"args\": {args}, \"{VIEW_FIELD}\": {}}}",
                    not_here_says(verb),
                    json!(name),
                    json!(View::Model.word()),
                ));
            }
            Asked::Path(path) | Asked::Schema(path) => name
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('.')),
        };
        if matches {
            names.insert(name);
        }
    }
    if names.is_empty()
        && let Asked::Path(path) | Asked::Schema(path) = asked
    {
        return Err(format!("help.refused: no granted verb or branch {path:?}"));
    }
    let names = names.into_iter().collect::<Vec<_>>().join("\n");
    Ok(format!("{CODE_MODE_OFF}\nGranted verbs:\n{names}"))
}

impl Server {
    /// Read as the seat and at the same place as tools/list. An unavailable setting
    /// can cost the seat detail, never a grant or a tool schema.
    pub(super) fn setup(&self, replies: &Replies) -> String {
        let Ok(list) = self.verbs() else {
            return "The vault's door. Could not read the granted verbs; try tools/list.".into();
        };
        let help = self.help_of(&list);
        let mut setup = match surface(&list, replies) {
            Surface::Scoped { code_mode: false } => super::ordinary_tools(),
            Surface::Scoped { code_mode: true } => {
                super::ordinary_tools()
                    + " Beside the verbs listed, Code Mode's own tools are listed too: execute and \
                    resume take their input fields directly, and help reads the guide and every \
                    verb your Grant gives a program."
            }
            Surface::Call => format!(
                "The vault's door. {CODE_MODE_OFF} Use help to list or search your granted verbs. {VIEW_HELP}"
            ),
            Surface::CodeMode => format!(
                "The vault's door. Code Mode tools take their input fields directly, with optional \
                place, call and view. Calls use your key and remain subject to the Gate. {VIEW_HELP}"
            ),
        };
        if help.seat.holds("talk.turn.post") && help.seat.holds("notes.create") {
            setup += &super::lead_instructions();
        }
        if help.seat.holds("codemode.execute") {
            setup += "\n\n";
            setup += &help.guided();
        }
        setup
    }

    /// What `help` says of the verbs in `list`, by this server's forms and the setting as the seat reads it.
    fn help_of<'a>(&'a self, list: &'a [Value]) -> Help<'a, impl Fn() -> Option<Value> + 'a> {
        let detail = move || {
            let read = self.read_at("setting.read", json!("codemode.setup_detail"));
            read.ok()?.get_mut("value").map(Value::take)
        };
        Help {
            seat: Granted::of(list),
            forms: &self.forms,
            detail,
        }
    }

    /// The server's own tool [`HELP_TOOL`]: a view of the seat's verbs as the Gate gives them now.
    /// Where the list holds no such tool, the name is as any other.
    pub(super) fn help(&self, replies: &Replies, call: &CallParams) -> Result<Value, Failed> {
        let list = self.verbs()?;
        let answer = match surface(&list, replies) {
            Surface::Call => asked(call).and_then(|asked| call_help(&list, &self.forms, asked)),
            Surface::CodeMode | Surface::Scoped { code_mode: true } => {
                let help = self.help_of(&list);
                asked(call).and_then(|asked| help.said(asked))
            }
            Surface::Scoped { code_mode: false } => return self.call_tool(replies, call),
        };
        Ok(match answer {
            Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
            Err(why) => refused_result(
                &why,
                json!({"word": code_mode_help::REFUSED, "message": why}),
            ),
        })
    }
}

#[cfg(test)]
mod tests;

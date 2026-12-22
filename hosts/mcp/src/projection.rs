//! The Gate lists every verb in force, including those this caller cannot use. Decide
//! whether Code Mode is installed before looking at grants. Never infer it from a call.
use super::{
    CALL_SAYS, CallParams, Failed, Forms, Replies, Server, VIEW_FIELD, View, arguments_text,
    granted, input_schema, not_here_says, refused_result, tools_of,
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

/// The server's own tool beside a short `execute`: the guide to its programs, the seat's granted verbs, and the
/// fields of one.
pub(super) const HELP_TOOL: &str = code_mode_guide::HELP_TOOL;

/// Whether the seat may run programs. Its instructions then hold the guide, in either list.
fn may_run(seat: &Granted) -> bool {
    seat.holds("codemode.execute")
}

/// Whether the list holds [`HELP_TOOL`]: the short one of a seat that may run programs.
fn offers_help(seat: &Granted, full: bool) -> bool {
    !full && may_run(seat)
}

pub(super) fn target(tool: &str) -> Option<&'static str> {
    PAIR.into_iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, verb)| verb)
}

fn installed(list: &[Value]) -> bool {
    list.iter().any(|v| {
        v["name"]
            .as_str()
            .is_some_and(|n| n.starts_with("codemode."))
    })
}

pub(super) fn tools(list: &[Value], forms: &Forms, full: bool) -> BTreeMap<String, Value> {
    if !installed(list) {
        return tools_of(&granted(list), forms);
    }
    let visible = list.iter().filter(|v| v["granted"] == true);
    if full {
        return tools_of(&visible.cloned().collect::<Vec<_>>(), forms);
    }
    let mut tools: BTreeMap<_, _> = PAIR
        .into_iter()
        .filter_map(|(tool, name)| {
            let verb = visible.clone().find(|v| v["name"] == name)?;
            Some((tool.to_owned(), pair_tool(tool, verb, forms)))
        })
        .collect();
    if offers_help(&Granted::of(list), full) {
        tools.insert(HELP_TOOL.to_owned(), help_tool());
    }
    tools
}

fn help_tool() -> Value {
    json!({
        "name": HELP_TOOL,
        "description": "Read this first: how to write a program for execute, and the verbs your \
            Grant gives it. With no field, the guide and then all the verbs, as at the start. With \
            path, one verb (notes.find): its fields and how to call it; or a branch (notes): the \
            verbs under it. With search, the verbs whose names hold those words. The server's own \
            tool: it reads and changes nothing.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "a dotted verb or branch of yours"},
                "search": {"type": "string", "description": "words in verb names, in any case"},
            },
        },
        "annotations": {"readOnlyHint": true},
        "_meta": {"server": true},
    })
}

fn pair_tool(tool: &str, verb: &Value, forms: &Forms) -> Value {
    let mut schema = input_schema(verb, forms).unwrap_or_else(|| json!({"type":"object"}));
    let fields = &mut schema["properties"];
    fields["place"] = json!({"type":"object", "description":"the place (default: the server's)"});
    fields["call"] = json!({"type":"string", "description": CALL_SAYS});
    fields[VIEW_FIELD] = View::schema();
    let purpose = if tool == "resume" {
        rename_run(&mut schema);
        "Resume a run by run_ref (the run id from the earlier answer). Its output is text, or a \
         list of bytes when it is not UTF-8."
            .to_owned()
    } else {
        schema["required"] = json!(["code"]);
        // The guide first: a harness that cuts a long description shows its beginning.
        code_mode_guide::first_call().join("\n")
            + "\nRun code with your own grants. Only code is needed. Left out, input and framed are \
               empty, source is Vault, and imports are the verbs in force whose dotted names stand \
               in the code: list them yourself when the code builds a name. input may be text too; \
               output is text, or a list of bytes when it is not UTF-8."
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
        fill(server, fields)?;
    }
    Ok(json!({"args":args, "place":place, "call":call, VIEW_FIELD:view}).to_string())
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

/// Code alone is a whole call of `execute`: fill what is left out, and take what is given as given.
/// The form itself fills `language`.
fn fill(server: &Server, args: &mut Map<String, Value>) -> Result<(), Failed> {
    if !args.contains_key("imports") {
        let code = args.get("code").and_then(Value::as_str).unwrap_or_default();
        let python = args.get("language").is_some_and(|l| l == "python");
        let imports = imports_of(server, &uncommented(code, python))?;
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
/// `${` that breaks a template. Templates and Python triple-quoted strings can span lines.
fn literal(rest: &str, end: &str) -> usize {
    let (mut before, mut in_brackets) = (' ', false);
    for (at, c) in rest.char_indices().skip(end.len()) {
        match (before, c) {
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

/// The verbs in force whose dotted names stand in `code`, granted or not: the Gate judges each call.
/// A run stops at a call of a verb it does not import, so a listing that cannot be read is told here,
/// before anything runs.
fn imports_of(server: &Server, code: &str) -> Result<BTreeSet<String>, Failed> {
    if !code.contains('.') {
        return Ok(BTreeSet::new());
    }
    let list = server.verbs().map_err(|(number, why)| {
        let told = format!("imports were left out and cannot be filled, so list them: {why}");
        (number, told)
    })?;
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

/// The text of a short tool's reply is its run's own: a finished run's output and nothing else, and
/// what [`unfinished`] says of any other. The structured copy keeps every field. An answer that tells
/// no run stays whole in the text (a named call told again: the Gate keeps no output of a run): an
/// empty text would pass for a program that finished and said nothing.
pub(super) fn run_text(tool: &str, args: Option<&str>, result: &mut Value) {
    if target(tool).is_none() {
        return;
    }
    let run = &result["structuredContent"]["output"];
    let said = if run["state"] == "Finished" {
        Some(plain(&run["output"]))
    } else {
        unfinished(result, &asked_run(tool, args))
    };
    if let Some(said) = said {
        result["content"][0]["text"] = Value::String(said);
    }
}

/// A run that did not finish, a line for each thing told: its state, what that state holds (the word
/// of a failure, the act a hold waits on), and the run id `resume` takes. The Gate's hold or refusal
/// of the call itself names no run: there it is the one `asked` for, if any. A call the door gave no
/// answer to is `unknown`: it may have run.
fn unfinished(result: &Value, asked: &Value) -> Option<String> {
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
    let run = match &run["run"] {
        Value::Null => asked,
        run => run,
    };
    let mut told = format!("state: {state}");
    let holds = holds.iter().map(|(name, value)| (name.as_str(), value));
    for (name, value) in holds.chain([("run", run)]) {
        if !value.is_null() {
            told += &format!("\n{name}: {}", plain(value));
        }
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

/// The end of the instructions and what `help` says when asked nothing, one text so that the two cannot
/// drift: the guide for a seat that may run programs, then the seat's verbs. The guide names the tools of
/// the short list, so the full list says after it what its own are.
fn guided_view<D: Fn() -> Option<Value>>(help: &Help<'_, D>, full: bool) -> String {
    if !may_run(&help.seat) {
        return help.view();
    }
    if !full {
        return help.guided();
    }
    code_mode_guide::lines().join("\n")
        + "\nHere each verb is a tool of its own, and there is no tool `help`: run a program with \
           `codemode_execute`, its fields in `args` and each verb it calls in `imports`. The tool \
           list gives the fields of each verb.\n\n"
        + &help.view()
}

impl Server {
    /// Read as the seat and at the same place as tools/list. An unavailable setting
    /// can cost the seat detail, never a grant or a tool schema.
    pub(super) fn setup(&self, full: bool) -> String {
        let Ok(list) = self.verbs() else {
            return "The vault's door. Could not read the granted verbs; try tools/list.".into();
        };
        if !installed(&list) {
            return super::ordinary_tools() + &super::lead_instructions();
        }
        let help = self.help_of(&list);
        let mut setup = if full {
            super::ordinary_tools()
        } else {
            "The vault's door. Code Mode tools take their input fields directly, with optional \
             place, call and view. Calls use your key and remain subject to the Gate."
                .into()
        };
        if help.seat.holds("talk.turn.post") && help.seat.holds("notes.create") {
            setup += &super::lead_instructions();
        }
        setup + "\n\n" + &guided_view(&help, full)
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
        let full = replies.full;
        let list = self.verbs()?;
        let help = self.help_of(&list);
        if !offers_help(&help.seat, full) {
            return self.call_tool(replies, call);
        }
        Ok(match asked(call).and_then(|asked| help.said(asked)) {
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

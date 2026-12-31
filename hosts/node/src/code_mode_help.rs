//! What `help` says (rows mcp-execute-code-alone-and-a-verbs-tool, code-run-has-help-as-a-function and
//! p0-code-mode-help-three-tiers-ts-signatures), a step at a time: the Code Mode guide and a line for each branch of
//! the verbs a seat's Grant gives; a line for each verb of a branch, or of some words; one verb whole, with the types of
//! what it takes and answers. It is worded here alone, from the Gate's listing for the caller, so the two that say it
//! cannot drift: the MCP server's own tool, and the `help(...)` of a program ([`in_a_program`], which
//! [`crate::fenced_js`] hands on).

use crate::code_mode_guide;
use crate::forms::{Forms, form_name};
use core_base::register::Name;
use core_gate::core_body::part_a::pack::LIST_VERBS;
use core_gate::core_body::part_b::opening_request::REQUEST_OPENING;
use core_pack_api::runner::HelpFacts;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::BTreeMap;

mod refusals;
mod signature;
mod verb_lines;

/// The word of a `help` that is refused. What it says begins with it.
pub const REFUSED: Name = Name::new("help.refused");

/// The most bytes of `help` with nothing asked. Every start of the MCP server hands a seat as much.
const OVERVIEW: usize = 4_000;
/// The most characters of a branch's words there.
const BRANCH: usize = 48;
/// What stands above the branches: a reader of the list begins after its last words.
const HEAD: &str = "Use dotted verb names in imports. Granted verbs:";

/// What a call may bring, by the field of the listing that says so, and its mark at the end of a line.
const MARKS: [(&str, &str); 3] = [
    ("writes", " [writes]"),
    ("spends", " [spends]"),
    ("holds_on_silence", " [may hold]"),
];

/// Verbs by the first word of their names.
type Branches<'a> = BTreeMap<&'a str, Vec<(&'a str, &'a Value)>>;

/// The verbs this seat's Grant gives, by name. Every view `initialize` and `help` show is made of
/// one, and only [`Granted::of`] makes one from a listing, so no view can hold another verb.
pub struct Granted<'a>(BTreeMap<&'a str, &'a Value>);

impl<'a> Granted<'a> {
    pub fn of(list: &'a [Value]) -> Self {
        let named = |v: &'a Value| Some((v["name"].as_str()?, v));
        let given = list.iter().filter(|v| v["granted"] == true);
        Self(given.filter_map(named).collect())
    }

    pub fn holds(&self, verb: &str) -> bool {
        self.0.contains_key(verb)
    }

    fn only(&self, keep: impl Fn(&str, &Value) -> bool) -> Self {
        let kept = self.0.iter().filter(|(name, verb)| keep(name, verb));
        Self(kept.map(|(name, verb)| (*name, *verb)).collect())
    }

    fn branches(&self) -> Branches<'a> {
        let mut branches = Branches::new();
        for (name, verb) in &self.0 {
            let branch = name.split_once('.').map_or(*name, |(branch, _)| branch);
            branches.entry(branch).or_default().push((*name, *verb));
        }
        branches
    }

    /// The first word of each name, told to a seat that asks for what it does not hold.
    fn top_branches(&self) -> String {
        let tops: Vec<_> = self.branches().into_keys().collect();
        format!("your top branches are: {}", tops.join(", "))
    }
}

/// What `help` is asked: one verb or branch, or words to look for, or neither; never both.
pub enum Asked {
    Default,
    Path(String),
    /// A path, and beside the types of a verb the raw JSON Schema of its input.
    Schema(String),
    Search(String),
}

impl Asked {
    /// The fields of the tool. A field that is null is not given. One that is blank asks for nothing, but it is given:
    /// beside the other it is refused. `schema` asks for nothing by itself.
    pub fn read(given: &Value) -> Result<Asked, String> {
        let wrong = |field: &str, kind: &str, other: &Value| {
            let given = kind_of(other);
            format!("help.refused: {field} is {kind}; it was given {given}")
        };
        let text = |field: &str| match given.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.trim())),
            Some(other) => Err(wrong(field, "a text", other)),
        };
        let (path, search) = (text("path")?, text("search")?);
        let schema = match given.get("schema") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(schema)) => *schema,
            Some(other) => return Err(wrong("schema", "a boolean", other)),
        };
        match (path, search) {
            (None | Some(""), None) | (None, Some("")) => Ok(Asked::Default),
            (Some(path), None) if schema => Ok(Asked::Schema(path.to_owned())),
            (Some(path), None) => Ok(Asked::Path(path.to_owned())),
            (None, Some(words)) => Ok(Asked::Search(words.to_lowercase())),
            (Some(_), Some(_)) => Err("help.refused: give only one of path and search".into()),
        }
    }
}

/// The `help` of one seat: its verbs, the forms their fields are read off, and `detail`, which gives the value of
/// `codemode.setup_detail` in force for it. That is asked for only where the branches are listed; without it they are
/// listed alone.
pub struct Help<'a, D> {
    pub seat: Granted<'a>,
    pub forms: &'a Forms,
    pub detail: D,
}

impl<D: Fn() -> Option<Value>> Help<'_, D> {
    /// What `help` answers: its text, or why it is refused.
    pub fn said(&self, asked: Asked) -> Result<String, String> {
        match asked {
            Asked::Default => Ok(self.guided()),
            Asked::Path(path) => self.at_path(&path, false),
            Asked::Schema(path) => self.at_path(&path, true),
            Asked::Search(words) => Ok(self.found(&words)),
        }
    }

    /// The guide, then the seat's branches.
    pub fn guided(&self) -> String {
        guide() + &self.view()
    }

    /// The seat's branches, a line each, and under a branch the verbs of it that `codemode.setup_detail` names. Without
    /// those, the guide and this stay within [`OVERVIEW`].
    pub fn view(&self) -> String {
        let branches = self.seat.branches();
        let told = overview(
            &branches,
            OVERVIEW.saturating_sub(guide().len() + HEAD.len()),
        );
        let setting = (self.detail)();
        let levels = setting.as_ref().and_then(|value| value.get("Map"));
        let mut text = HEAD.to_owned();
        for (line, verbs) in told.iter().zip(branches.values()) {
            text += line;
            for (name, verb) in verbs {
                if let Some(detail) = levels.and_then(|levels| level(name, levels)) {
                    text += "\n";
                    text += &self.detailed(name, verb, detail);
                }
            }
        }
        if let more @ 1.. = branches.len() - told.len() {
            text +=
                &format!("\nand {more} more: help {{\"search\": \"<word>\"}} finds their verbs");
        }
        text
    }

    /// As much of a verb as `codemode.setup_detail` asks for.
    fn detailed(&self, name: &str, verb: &Value, detail: &str) -> String {
        if !matches!(detail, "lines" | "full") {
            return name.to_owned();
        }
        let line = format!("{} {}", headed(name, verb), self.outline(verb));
        match input_schema(verb, self.forms) {
            Some(schema) if detail == "full" => format!("{line} input: {schema}"),
            _ => line,
        }
    }

    /// A line for each verb: its name, what it does, the types of a call, and its marks.
    fn lines(&self, seat: &Granted) -> String {
        let line = |(name, verb): (&&str, &&Value)| {
            let (says, types) = (verb_lines::of_verb(name), self.outline(verb));
            format!("\n{name} {says} {types}{}", marks(verb, &MARKS))
        };
        seat.0.iter().map(line).collect()
    }

    fn outline(&self, verb: &Value) -> String {
        let form = |side| schema_of(verb, side, self.forms).unwrap_or_default();
        signature::outline(&form("input"), &form("output"))
    }

    /// One verb whole, the verbs under a branch, or what the word of a refusal means. A verb in force that the Grant
    /// does not give is refused in the words of one that does not exist.
    fn at_path(&self, path: &str, raw: bool) -> Result<String, String> {
        if let Some(verb) = self.seat.0.get(path) {
            return self.whole(path, verb, raw);
        }
        let under = self.seat.only(|name, _| {
            name.strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('.'))
        });
        if !under.0.is_empty() {
            return Ok(format!("Granted verbs under {path}:{}", self.lines(&under)));
        }
        if let Some(meaning) = refusals::meaning(path) {
            return Ok(format!(
                "{path} is the word of a refusal, not a verb. {meaning}"
            ));
        }
        let tops = self.seat.top_branches();
        Err(format!(
            "help.refused: no granted verb or branch {path:?}; {tops}"
        ))
    }

    /// The verbs that hold every one of `words`: in the name, in what the verb does, or in the names of the fields it
    /// takes and answers. What such a field holds in its turn is left out, or a word would find verbs that only carry
    /// it along.
    fn found(&self, words: &str) -> String {
        let found = self.seat.only(|name, verb| {
            let mut text = format!("{name} {}", verb_lines::of_verb(name));
            for side in ["input", "output"] {
                let Some(form) = verb[side].as_str().and_then(form_name) else {
                    continue;
                };
                // The type of a Rust form is at hand. The schema of a shape that a pack declares is made here.
                let schema = match self.forms.type_schema(&form) {
                    Some(schema) => Cow::Borrowed(schema),
                    None => Cow::Owned(self.forms.schema(&form).unwrap_or_default()),
                };
                for field in signature::fields(&schema) {
                    text += " ";
                    text += field;
                }
            }
            let text = text.to_lowercase();
            words.split_whitespace().all(|word| text.contains(word))
        });
        if found.0.is_empty() {
            let tops = self.seat.top_branches();
            return format!("No granted verb matches {words:?}; {tops}");
        }
        format!("Granted verbs that match {words:?}:{}", self.lines(&found))
    }

    /// Whether a verb runs here, what it does, the types of its input and output, and how a program calls it. The guest
    /// binds no name that holds a hyphen or a word of JavaScript's own (`mail.import`). A verb whose input form this
    /// server did not walk is refused: told without its fields, it would read as told whole.
    fn whole(&self, name: &str, verb: &Value, raw: bool) -> Result<String, String> {
        let schema = input_schema(verb, self.forms);
        if schema.is_none()
            && let Some(form) = verb.get("input").and_then(Value::as_str)
        {
            return Err(format!(
                "help.refused: input schema for {name} ({form}) is not available in this server's \
                 walked forms"
            ));
        }
        let schema = schema.unwrap_or_default();
        let output = schema_of(verb, "output", self.forms).unwrap_or_else(|| {
            let form = &verb["output"];
            json!({"description": format!("the form {form}, whose fields are not known here")})
        });
        let types = signature::declared(&[("Input", &schema), ("Output", &output)]);
        let (not_here, head) = (not_here_says(verb), headed(name, verb));
        let shown = if raw {
            format!(" input: {schema}")
        } else {
            String::new()
        };
        let input = signature::given(&schema);
        let fields = fields_named(&schema);
        let mut text = format!(
            "{not_here}{head}{shown}\n{types}In the code of execute: await {name}({input}). When a part of \
             the name is a JavaScript keyword or has a hyphen: await \
             globalThis.__callVerb(\"{name}\", {input}).{fields}"
        );
        if input == "input"
            && let Some(example) = signature::example(&schema)
        {
            text += &format!("\nAn input with only what it needs: {example}");
        }
        if !raw {
            text += &format!(
                "\nThe raw JSON Schema of its input: help {{\"path\": \"{name}\", \"schema\": true}}"
            );
        }
        Ok(text)
    }
}

fn guide() -> String {
    code_mode_guide::lines().join("\n") + "\n\n"
}

/// A line for each branch: its name, how many of its verbs the seat holds, and what they are for. The lines keep within
/// `room` bytes whatever a vault runs: their words are cut short first, then left out, and last of all whole branches.
fn overview(branches: &Branches, room: usize) -> Vec<String> {
    let lines = |most: usize| -> Vec<String> {
        let line = |(branch, verbs): (&&str, &Vec<(&str, &Value)>)| {
            let leaves: Vec<_> = verbs
                .iter()
                .filter_map(|(name, _)| Some(name.split_once('.')?.1))
                .collect();
            let count = verbs.len();
            match most {
                0 => format!("\n{branch} ({count})"),
                most => {
                    let says = verb_lines::of_branch(branch, &leaves);
                    format!("\n{branch} ({count}): {}", signature::cut(&says, most))
                }
            }
        };
        branches.iter().map(line).collect()
    };
    let fits = |lines: &Vec<String>| lines.iter().map(String::len).sum::<usize>() <= room;
    let whole = (0..=BRANCH).rev().map(lines).find(fits);
    whole.unwrap_or_else(|| {
        // Room for the line that says how many are left out.
        let mut left = room.saturating_sub(64);
        let mut names = lines(0);
        names.retain(|line| {
            let fits = line.len() <= left;
            left = if fits { left - line.len() } else { 0 };
            fits
        });
        names
    })
}

/// A verb's name, whether it writes, what it does, and its other marks.
fn headed(name: &str, verb: &Value) -> String {
    let action = if verb["writes"] == true {
        "writes"
    } else {
        "reads"
    };
    let says = verb_lines::of_verb(name);
    format!("{name} ({action}): {says}{}", marks(verb, &MARKS[1..]))
}

fn marks(verb: &Value, marks: &[(&str, &str)]) -> String {
    let marks = marks.iter().filter(|(field, _)| verb[*field] == true);
    marks.map(|(_, mark)| *mark).collect()
}

/// What a program's `help(asked)` says, or why it is refused, by the `facts` its run was handed ([`HelpFacts`]): the
/// text of the tool given the same fields. Anything but an object is a path, so `help("notes.find")` asks
/// `{"path": "notes.find"}`, and `help()` asks for nothing.
pub fn in_a_program(forms: &Forms, asked: Value, facts: &[u8]) -> Result<String, String> {
    let asked = match asked {
        Value::Null | Value::Object(_) => Asked::read(&asked),
        path => Asked::read(&json!({"path": path})),
    }?;
    let unread = "help.refused: this host cannot read the list of your verbs";
    let facts = HelpFacts::read(facts).ok_or(unread)?;
    let Some(Value::Array(mut verbs)) = forms.output(&LIST_VERBS, &facts.verbs) else {
        return Err(unread.into());
    };
    // The one verb the Gate marks by who asks for the list: it is granted to a person's own call, which the tool's is,
    // and a call inside a run is none. Like every verb of a person's own hand, no program may call it
    // (`gate.direct_only`).
    for verb in verbs.iter_mut().filter(|_| facts.direct) {
        if verb["name"] == REQUEST_OPENING.as_str() {
            verb["granted"] = json!(true);
        }
    }
    let detail = || serde_json::to_value(facts.detail.as_ref()?).ok();
    let seat = Granted::of(&verbs);
    Help {
        seat,
        forms,
        detail,
    }
    .said(asked)
}

/// A more specific branch wins. Match whole dotted segments, never arbitrary prefixes.
fn level<'a>(mut name: &str, levels: &'a Value) -> Option<&'a str> {
    loop {
        if let Some(entry) = levels.get(name) {
            return entry["Text"].as_str();
        }
        name = name.rsplit_once('.')?.0;
    }
}

/// What kind of JSON value `v` is, in a word, for an error that quotes no value.
pub fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// The schema of the input form of `verb` (one verb of a listing `pack.list_verbs` answered), read off the form's type in
/// `forms`; `None` when this program walked no such form.
pub fn input_schema(verb: &Value, forms: &Forms) -> Option<Value> {
    schema_of(verb, "input", forms)
}

/// The same of the form that `verb` names as its `side`: `input` or `output`.
fn schema_of(verb: &Value, side: &str, forms: &Forms) -> Option<Value> {
    let form = verb.get(side)?.as_str().and_then(form_name)?;
    forms.schema(&form)
}

/// Whether a form's schema is that of a form that takes nothing: a unit (null) or an object without fields (row
/// hole-mcp-no-args-empty-object). A map, or a form this program did not walk, takes something.
pub fn takes_nothing(schema: &Value) -> bool {
    match schema.get("type").and_then(Value::as_str) {
        Some("null") => true,
        Some("object") => {
            schema.get("additionalProperties").is_none()
                && schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_none_or(|fields| fields.is_empty())
        }
        _ => false,
    }
}

/// The first sentence of the description of a listed verb that does not run here (the listing's `not_here`; row
/// hole-verbs-listed-when-passed-on: ja-ocr's lead saw every talk_ tool vanish while talk stood under another
/// declaration, and could not tell a pack that waits from one that is missing). Empty for a verb that runs here.
pub fn not_here_says(verb: &Value) -> String {
    let Some(not_here) = verb.get("not_here").filter(|v| v.is_object()) else {
        return String::new();
    };
    let owner = verb.get("owner").and_then(Value::as_str).unwrap_or("-");
    let version = |field: &str| {
        let v = not_here.get(field)?;
        let part = |p: &str| v.get(p).and_then(Value::as_u64);
        Some(format!(
            " ({}.{}.{})",
            part("major")?,
            part("minor")?,
            part("patch")?
        ))
    };
    match not_here.get("waits_on").and_then(Value::as_str) {
        // The act is taken by whoever holds its Grant power, not by the Owner alone: every Owner holds it through the
        // Owner Grant, and an Owner may give it to anyone (a person or an agent).
        Some(act) => format!(
            "NOT AVAILABLE HERE YET: the pack {owner} is in force under another declaration{} than the one this program links{}, and waits on {act} by a holder of {} (every Owner, or anyone an Owner gave it to); until one takes it, a call is refused gate.not_available_here. ",
            version("in_force").unwrap_or_default(),
            version("linked").unwrap_or_default(),
            core_pack_api::act_power_name(act)
                .map_or_else(|| act.to_string(), |power| power.as_str().to_string()),
        ),
        None => format!(
            "NOT AVAILABLE HERE: no body of the pack {owner} that matches its declaration in force is on this machine; a call is refused gate.not_available_here. "
        ),
    }
}

/// The input form's fields by name, and which of them a call needs, for the tool's description: a harness (or an agent
/// that reads the description alone) knows every field to send, e.g. that a turn is read by its room AND its id.
pub fn fields_named(args: &Value) -> String {
    let Some(fields) = args
        .get("properties")
        .and_then(Value::as_object)
        .filter(|f| !f.is_empty())
    else {
        return String::new();
    };
    let names: Vec<&str> = fields.keys().map(String::as_str).collect();
    let required: Vec<&str> = args
        .get("required")
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let needed = match (required.len(), names.len()) {
        (0, _) => "none of them required".to_string(),
        (r, n) if r == n => format!("every one required ({})", required.join(", ")),
        _ => format!("required: {}", required.join(", ")),
    };
    format!(
        " Its args are an object of the fields {}; {needed}.",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::{
        BodyForm, ContentHash, Declaration, FieldDecl, FormDecl, FormShape, VerbDecl, Version,
    };

    /// The verbs of `packs` as the Gate lists them to a seat that holds each of them but `kept`.
    fn listed(packs: &[Declaration], kept: &[&str]) -> Vec<Value> {
        let verbs = packs.iter().flat_map(|pack| &pack.verbs);
        verbs
            .map(|verb| {
                let granted = !kept.contains(&verb.name.as_str());
                json!({"name": verb.name, "input": verb.input, "output": verb.output, "granted": granted})
            })
            .collect()
    }

    fn core_and_notes() -> [Declaration; 2] {
        let core = core_gate::tables::core_decl().unwrap();
        [core, pack_notes::declaration()]
    }

    fn help<'a>(list: &'a [Value], forms: &'a Forms) -> Help<'a, fn() -> Option<Value>> {
        Help {
            seat: Granted::of(list),
            forms,
            detail: || None,
        }
    }

    #[test]
    fn cm2_help_tier0_stays_under_4000_bytes_and_initialize_under_8000() {
        let forms = Forms::walked(&[]);
        let guided = |names: Vec<String>| {
            let verb = |name: &String| json!({"name": name, "granted": true});
            let list: Vec<Value> = names.iter().map(verb).collect();
            help(&list, &forms).guided()
        };
        let known = verb_lines::BRANCHES.iter().flat_map(|(branch, _, verbs)| {
            let name = move |(leaf, _): &(&str, &str)| format!("{branch}.{leaf}");
            verbs.iter().map(name)
        });
        let known: Vec<String> = known.collect();
        assert!(known.len() > 600, "a full catalogue: {}", known.len());

        // `initialize` says the same after words of the server's own, which hosts/mcp holds to the other half of its
        // 8,000 bytes.
        let told = guided(known);
        assert!(told.len() <= 4_000, "{} bytes: {told}", told.len());
        let (_, lines) = told.split_once(" Granted verbs:\n").unwrap();
        let lines: Vec<&str> = lines.lines().collect();
        assert_eq!(lines.len(), verb_lines::BRANCHES.len(), "{told}");
        assert!(lines.is_sorted(), "{told}");
        for (branch, says, verbs) in verb_lines::BRANCHES {
            let start = format!("{branch} ({}): ", verbs.len());
            let words = lines.iter().find_map(|line| line.strip_prefix(&*start));
            let words = words.unwrap_or_else(|| panic!("no {start:?}: {told}"));
            let words = words.trim_end_matches('…');
            assert!(!words.is_empty() && says.starts_with(words), "{words}");
        }

        let few = [
            "notes.find",
            "talk.turn.post",
            "notes.list",
            "later.box.read_new",
        ];
        let few = guided(few.map(str::to_owned).to_vec());
        let lines = "Granted verbs:\nlater (1): box.read_new\n\
                     notes (2): Markdown notes with history and citations\n\
                     talk (1): Rooms, threads, and turns";
        assert!(few.ends_with(lines), "{few}");
        for packs in [100, 1_000] {
            let many = guided((0..packs).map(|at| format!("pack{at}.read")).collect());
            assert!(many.len() <= 4_000, "{} bytes: {many}", many.len());
        }
    }

    /// The name of every field in `schema`, however deep.
    fn every_field(schema: &Value, names: &mut Vec<String>) {
        if let Some(fields) = schema["properties"].as_object() {
            names.extend(fields.keys().cloned());
        }
        match schema {
            Value::Object(parts) => parts.values().for_each(|part| every_field(part, names)),
            Value::Array(parts) => parts.iter().for_each(|part| every_field(part, names)),
            _ => {}
        }
    }

    #[test]
    fn cm2_help_tier2_shows_ts_input_output_and_distinguishes_empty_object_from_null() {
        let forms = Forms::walked(&[pack_notes::forms]);
        let list = listed(&core_and_notes(), &[]);
        let help = help(&list, &forms);
        let told = |asked: Value| help.said(Asked::read(&asked).unwrap()).unwrap();

        let find = told(json!({"path": "notes.find"}));
        for part in [
            "\ntype VaultId = string; // an id",
            "\ntype Input = {\n  count?: number | null; // ",
            "\n  words: string; // search words for the note title and text\n};\n",
            "\ntype Output = {\n  excerpt: string;\n  note: {\n    about: VaultId[];\n",
            "\n    status: \"Active\" | \"Sealed\" | \"Archived\";\n",
            "await notes.find(input).",
            "{ words: \"<text>\" }",
        ] {
            assert!(find.contains(part), "{part}: {find}");
        }
        for noise in ["notes.form.", "33 bytes", " input: {"] {
            assert!(!find.contains(noise), "{noise}: {find}");
        }
        // A type of several kinds, and one that stands inside itself.
        let set = told(json!({"path": "setting.set"}));
        for part in [
            "\ntype Value = unknown; // ",
            "\n  place:\n    | \"Vault\" | { Project: VaultId } | ",
            " | { List: Value[] }\n    | { Map: Record<string, Value> } | \"Absent\";\n",
        ] {
            assert!(set.contains(part), "{part}: {set}");
        }

        // No field of either form is lost on the way to its type.
        for verb in &list {
            let name = verb["name"].as_str().unwrap();
            let text = told(json!({"path": name}));
            let mut fields = Vec::new();
            for side in ["input", "output"] {
                every_field(&schema_of(verb, side, &forms).unwrap(), &mut fields);
            }
            for field in fields {
                let typed = [": ", "?: ", ":\n", "?:\n"].map(|mark| format!("{field}{mark}"));
                let typed = typed.iter().any(|field| text.contains(field));
                assert!(typed, "{field} of {name}: {text}");
            }
        }

        // The door reads `{}` as an object that needs no field, and refuses `null` there.
        for (verb, input) in [
            ("notes.kinds", "{}"),
            ("notes.list", "{}"),
            ("setting.list", "null"),
        ] {
            let text = told(json!({"path": verb}));
            let call = format!("await {verb}({input}).");
            assert!(text.contains(&call), "{call}: {text}");
        }

        let raw = told(json!({"path": "notes.find", "schema": true}));
        let schema = input_schema(&json!({"input": "notes.form.find_args"}), &forms).unwrap();
        let (_, shown) = raw.split_once(" input: ").unwrap();
        assert_eq!(shown.lines().next(), Some(&*schema.to_string()));
        assert!(raw.contains("\ntype Input = {\n"), "{raw}");
        for off in [json!(false), Value::Null] {
            assert_eq!(told(json!({"path": "notes.find", "schema": off})), find);
        }
        let wrong = Asked::read(&json!({"path": "notes.find", "schema": "true"})).err();
        let why = "help.refused: schema is a boolean; it was given a text";
        assert_eq!(wrong.as_deref(), Some(why));
    }

    /// A sandboxed pack brings no Rust form: `help` reads the shapes it declares, one that comes again among them.
    #[test]
    fn cm2_help_shows_and_finds_the_forms_a_sandboxed_pack_declares() {
        let [asked, square] = ["chess.asked", "chess.square"].map(Name::new);
        let record = |name: &Name, fields: [(&str, FormShape); 2]| {
            let field = |(name, shape): (&str, FormShape)| FieldDecl {
                name: name.into(),
                shape,
            };
            FormDecl {
                name: name.clone(),
                shape: FormShape::Record(fields.map(field).into()),
            }
        };
        let mut chess = Declaration::new(Name::new("chess"), Version::new(1, 0, 0));
        chess.body = BodyForm::Sandboxed {
            code: ContentHash::of(b"finish(input)"),
        };
        let verb = VerbDecl::read(Name::new("chess.move"), asked.clone(), asked.clone());
        chess.verbs.push(verb);
        let at = FormShape::Form(square.clone());
        chess.forms = vec![
            record(&asked, [("start", at.clone()), ("target", at)]),
            record(
                &square,
                [("file", FormShape::Text), ("rank", FormShape::U8)],
            ),
        ];
        let core = core_gate::tables::core_decl().unwrap();
        let forms = Forms::of(&core, std::slice::from_ref(&chess), &[]);
        let list = listed(&[chess], &[]);
        let help = help(&list, &forms);

        let told = help.said(Asked::Path("chess.move".to_owned())).unwrap();
        let record = "{ start: { file: string; rank: number }; target: chess_square }";
        for part in [
            "\ntype chess_square = { file: string; rank: number };\n",
            &format!("\ntype Input = {record};\ntype Output = {record};\n"),
        ] {
            assert!(told.contains(part), "{part}: {told}");
        }
        let found = help.said(Asked::Search("target".to_owned())).unwrap();
        assert!(found.contains("\nchess.move "), "{found}");
    }

    #[test]
    fn cm2_help_explains_refusal_words_and_searches_descriptions_and_fields() {
        let forms = Forms::walked(&[pack_notes::forms]);
        let kept = ["grant.give_role", "notes.archive", "notes.archived.view"];
        let list = listed(&core_and_notes(), &kept);
        let help = help(&list, &forms);
        let told = |path: &str| help.said(Asked::Path(path.to_owned()));

        for (word, says) in refusals::REFUSALS {
            let text = told(word).unwrap();
            assert_eq!(
                text,
                format!("{word} is the word of a refusal, not a verb. {says}")
            );
        }
        for word in ["gate.unknown_kind", "grant.missing_power"] {
            assert!(refusals::meaning(word).is_some(), "{word}");
        }
        // A verb that is not granted reads as one that is not there, and so does a name that only begins as a word does.
        let unknown = told("no.such").unwrap_err();
        assert!(unknown.starts_with("help.refused: no granted verb or branch"));
        for path in [
            "grant.give_role",
            "notes.archive",
            "gate",
            "gate.unknown",
            "gate.unknown_kind.x",
        ] {
            let why = told(path).unwrap_err();
            assert_eq!(why.replace(&format!("{path:?}"), "\"no.such\""), unknown);
        }
        // Were a word a verb's name too, a seat without that verb would be told of it here.
        for (word, _) in refusals::REFUSALS {
            let (branch, leaf) = word.split_once('.').unwrap();
            let mut verbs = verb_lines::BRANCHES
                .iter()
                .filter(|(name, ..)| *name == branch);
            let named = verbs.any(|(_, _, verbs)| verbs.iter().any(|(name, _)| *name == leaf));
            assert!(!named, "{word} is a verb");
        }

        let found = |words: &str| -> Vec<String> {
            let text = help.said(Asked::Search(words.to_owned())).unwrap();
            let lines = text.lines().skip(1);
            lines
                .map(|line| line.split(' ').next().unwrap().to_owned())
                .collect()
        };
        for (words, verb) in [
            ("notes.find", "notes.find"),
            // Of what it does, of its input's fields, of its output's, and of two of these at once.
            ("remember", "notes.create"),
            ("approved_only", "notes.list"),
            ("excerpt", "notes.find"),
            ("subject since", "notes.list"),
        ] {
            assert!(
                found(words).contains(&verb.to_owned()),
                "{words}: {:?}",
                found(words)
            );
        }
        for words in ["archive", "note", "role", "e"] {
            let found = found(words);
            assert!(
                kept.iter().all(|kept| !found.contains(&(*kept).to_owned())),
                "{words}: {found:?}"
            );
        }
        let none = help.said(Asked::Search("zebra".to_owned())).unwrap();
        assert!(none.starts_with("No granted verb matches \"zebra\"; your top branches are: "));
    }
}

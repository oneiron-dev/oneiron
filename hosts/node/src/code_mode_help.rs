//! What `help` says (rows mcp-execute-code-alone-and-a-verbs-tool and code-run-has-help-as-a-function): the Code Mode
//! guide and the verbs a seat's Grant gives, the verbs of a branch or of some words, or the fields of one verb. It is
//! worded here alone, from the Gate's listing for the caller, so the two that say it cannot drift: the MCP server's
//! own tool, and the `help(...)` of a program ([`in_a_program`], which [`crate::fenced_js`] hands on).

use crate::code_mode_guide;
use crate::forms::{Forms, form_name};
use core_base::register::Name;
use core_gate::core_body::part_a::pack::LIST_VERBS;
use core_gate::core_body::part_b::opening_request::REQUEST_OPENING;
use core_pack_api::runner::HelpFacts;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The word of a `help` that is refused. What it says begins with it.
pub const REFUSED: Name = Name::new("help.refused");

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

    fn only(&self, keep: impl Fn(&str) -> bool) -> Self {
        let kept = self.0.iter().filter(|(name, _)| keep(name));
        Self(kept.map(|(name, verb)| (*name, *verb)).collect())
    }

    /// The first word of each name, told to a seat that asks for what it does not hold.
    fn top_branches(&self) -> String {
        let tops = self.0.keys().filter_map(|name| name.split('.').next());
        let tops: Vec<_> = tops.collect::<BTreeSet<_>>().into_iter().collect();
        format!("your top branches are: {}", tops.join(", "))
    }
}

/// What `help` is asked: one verb or branch, or words to look for, or neither; never both.
pub enum Asked {
    Default,
    Path(String),
    Search(String),
}

impl Asked {
    /// The fields of the tool. A field that is null is not given. One that is blank asks for nothing, but it is given:
    /// beside the other it is refused.
    pub fn read(given: &Value) -> Result<Asked, String> {
        let text = |field: &str| match given.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.trim())),
            Some(other) => Err(format!(
                "help.refused: {field} is a text; it was given {}",
                kind_of(other)
            )),
        };
        match (text("path")?, text("search")?) {
            (None | Some(""), None) | (None, Some("")) => Ok(Asked::Default),
            (Some(path), None) => Ok(Asked::Path(path.to_owned())),
            (None, Some(words)) => Ok(Asked::Search(words.to_lowercase())),
            (Some(_), Some(_)) => Err("help.refused: give only one of path and search".into()),
        }
    }
}

/// The `help` of one seat: its verbs, the forms their fields are read off, and `detail`, which gives the value of
/// `codemode.setup_detail` in force for it. That is asked for only where a list is worded; without it a list shows
/// names alone.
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
            Asked::Path(path) => self.at_path(&path),
            Asked::Search(words) => Ok(self.found(&words)),
        }
    }

    /// The guide, then the seat's verbs.
    pub fn guided(&self) -> String {
        code_mode_guide::lines().join("\n") + "\n\n" + &self.view()
    }

    /// The seat's verbs as it is shown them by default.
    pub fn view(&self) -> String {
        "Code Mode: use dotted verb names in imports. In JavaScript or TypeScript, await the \
         verb with its input and return text with finish(text). Granted verbs:"
            .to_owned()
            + &self.lines(&self.seat)
    }

    /// A line a verb, with as much of each as `codemode.setup_detail` says.
    fn lines(&self, seat: &Granted) -> String {
        let setting = (self.detail)();
        let levels = setting.as_ref().and_then(|value| value.get("Map"));
        let mut lines = String::new();
        for (name, verb) in &seat.0 {
            let detail = levels.and_then(|levels| level(name, levels));
            lines.push('\n');
            lines += name;
            lines += &details(verb, detail, self.forms);
        }
        lines
    }

    /// One verb whole, or the verbs under a branch. A verb in force that the Grant does not give is
    /// refused in the words of one that does not exist.
    fn at_path(&self, path: &str) -> Result<String, String> {
        if let Some(verb) = self.seat.0.get(path) {
            return self.whole(path, verb);
        }
        let under = self.seat.only(|name| {
            name.strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('.'))
        });
        if under.0.is_empty() {
            let tops = self.seat.top_branches();
            return Err(format!(
                "help.refused: no granted verb or branch {path:?}; {tops}"
            ));
        }
        Ok(format!("Granted verbs under {path}:{}", self.lines(&under)))
    }

    /// The verbs whose names hold every one of `words`.
    fn found(&self, words: &str) -> String {
        let holds = |name: &str| words.split_whitespace().all(|word| name.contains(word));
        let found = self.seat.only(holds);
        if found.0.is_empty() {
            let tops = self.seat.top_branches();
            return format!("No granted verb matches {words:?}; {tops}");
        }
        format!("Granted verbs that match {words:?}:{}", self.lines(&found))
    }

    /// Whether a verb runs here, its forms and fields, and how a program calls it. The guest binds no
    /// name that holds a hyphen or a word of JavaScript's own (`mail.import`). A verb whose input form
    /// this server did not walk is refused: told without its fields, it would read as told whole.
    fn whole(&self, name: &str, verb: &Value) -> Result<String, String> {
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
        let not_here = not_here_says(verb);
        let forms = details(verb, Some("full"), self.forms);
        let input = if takes_nothing(&schema) {
            "null"
        } else {
            "input"
        };
        let fields = fields_named(&schema);
        Ok(format!(
            "{not_here}{name}{forms}\nIn the code of execute: await {name}({input}). When a part of \
             the name is a JavaScript keyword or has a hyphen: await \
             globalThis.__callVerb(\"{name}\", {input}).{fields}"
        ))
    }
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

fn details(verb: &Value, detail: Option<&str>, forms: &Forms) -> String {
    if !matches!(detail, Some("lines" | "full")) {
        return String::new();
    }
    let action = if verb["writes"] == true {
        "writes"
    } else {
        "reads"
    };
    let mut line = format!(" ({action}): {} -> {}", verb["input"], verb["output"]);
    if detail == Some("full")
        && let Some(schema) = input_schema(verb, forms)
    {
        line += &format!(" input: {schema}");
    }
    line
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
    verb.get("input")
        .and_then(Value::as_str)
        .and_then(form_name)
        .and_then(|form| forms.schema(&form))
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

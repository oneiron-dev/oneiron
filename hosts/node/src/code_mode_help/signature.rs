//! A form's JSON Schema ([`crate::forms::Forms::schema`]) as `help` tells it to a program: as TypeScript types, whole
//! ([`declared`]) or on one line ([`outline`]), and as a small input that fits it ([`example`]). The schema is the only
//! source: a field added to a form is in its type at the next build.

use serde_json::{Value, json};
use std::collections::BTreeMap;

/// What the schema of every id says of it. A type says `VaultId` instead, and tells once what that is.
const ID: &str =
    "an id: one binary of 33 bytes of a known rule, or its lowercase hex text of 66 characters";
const VAULT_ID: &str = "VaultId";
const VAULT_ID_TYPE: &str =
    "type VaultId = string; // an id: 66 hex characters, or a short one shown to you (tn17)\n";
/// Where a schema points at a form that it holds once and uses again.
const DEFINITION: &str = "#/$defs/";

/// The longest line of a type, where it can be broken.
const WIDTH: usize = 100;
/// The most characters of a comment, and of an example. The raw schema holds a comment whole.
const COMMENT: usize = 240;
/// A list of a fixed length up to this is written out item by item.
const TUPLE: usize = 4;
/// About how long the types of an input and an output are on one line, and the alternatives of one field there.
const INPUT: usize = 90;
const OUTPUT: usize = 60;
const FIELD: usize = 40;

/// What a schema says its value is.
enum Kind<'a> {
    Id,
    Text,
    Number,
    Bool,
    Null,
    Words(&'a [Value]),
    Union(&'a [Value]),
    /// A list, and its length where that is fixed.
    List(&'a Value, Option<usize>),
    Tuple(&'a [Value]),
    Object(Vec<Field<'a>>),
    /// An object whose fields may have any name.
    Record(&'a Value),
    /// A type that stands inside itself, where it comes again: its name.
    Again(&'a str),
    /// A form that a pack declares, where it comes again: its name among the schema's definitions.
    Defined(&'a str),
    Unknown,
}

struct Field<'a> {
    name: &'a str,
    needed: bool,
    schema: &'a Value,
}

fn kind(schema: &Value) -> Kind<'_> {
    let list = |part: &str| schema[part].as_array().map(Vec::as_slice);
    if let Some(parts) = list("anyOf").or_else(|| list("oneOf")) {
        return Kind::Union(parts);
    }
    if let Some(words) = list("enum") {
        return Kind::Words(words);
    }
    let says = schema["description"].as_str().unwrap_or_default();
    match schema["type"].as_str() {
        Some("string") if says.starts_with(ID) => Kind::Id,
        Some("string") => Kind::Text,
        Some("integer" | "number") => Kind::Number,
        Some("boolean") => Kind::Bool,
        Some("null") => Kind::Null,
        Some("array") => match list("prefixItems") {
            Some(items) => Kind::Tuple(items),
            None => {
                let fixed = schema["minItems"] == schema["maxItems"];
                let length = schema["minItems"].as_u64().filter(|_| fixed);
                let length = length.and_then(|length| usize::try_from(length).ok());
                Kind::List(&schema["items"], length)
            }
        },
        Some("object") => match schema.get("additionalProperties") {
            Some(value) if schema["properties"].is_null() => Kind::Record(value),
            _ => {
                let needed = list("required").unwrap_or_default();
                let fields = schema["properties"].as_object().into_iter().flatten();
                Kind::Object(
                    fields
                        .map(|(name, schema)| Field {
                            name,
                            needed: needed.iter().any(|needed| needed == name),
                            schema,
                        })
                        .collect(),
                )
            }
        },
        _ => {
            let defined = schema["$ref"].as_str();
            match defined.and_then(|at| at.strip_prefix(DEFINITION)) {
                Some(form) => Kind::Defined(form),
                None => again(says).map_or(Kind::Unknown, Kind::Again),
            }
        }
    }
}

impl Kind<'_> {
    /// The name of a type that holds no other.
    fn plain(&self) -> &'static str {
        match self {
            Kind::Id => VAULT_ID,
            Kind::Text => "string",
            Kind::Number => "number",
            Kind::Bool => "boolean",
            Kind::Null => "null",
            _ => "unknown",
        }
    }
}

impl Field<'_> {
    /// The field's name and what stands between it and its type.
    fn key(&self) -> String {
        key(self.name) + if self.needed { ": " } else { "?: " }
    }
}

/// A field's name as JavaScript writes it: in quotes only where it must be.
fn key(name: &str) -> String {
    let letter = |c: char| c.is_ascii_alphabetic() || c == '_' || c == '$';
    let bare = name.starts_with(letter) && name.chars().all(|c| letter(c) || c.is_ascii_digit());
    if bare {
        name.to_owned()
    } else {
        json!(name).to_string()
    }
}

/// The type that [`crate::shape`] names where it stands inside itself again.
fn again(says: &str) -> Option<&str> {
    says.strip_prefix("a ")?
        .strip_suffix(", as the one it stands inside")
}

/// What a schema says of its value beyond its type, on one line.
fn said(schema: &Value) -> Option<String> {
    let says = schema["description"].as_str()?;
    if again(says).is_some() {
        return None;
    }
    let says = says
        .strip_prefix(ID)
        .unwrap_or(says)
        .trim_start_matches(';');
    let says = says.split_whitespace().collect::<Vec<_>>().join(" ");
    (!says.is_empty()).then(|| cut(&says, COMMENT))
}

/// `text` whole, or its first words within `most` characters and a mark that more stood there.
pub(super) fn cut(text: &str, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else {
        return text.to_owned();
    };
    let kept = &text[..end];
    let kept = kept.rsplit_once(' ').map_or(kept, |(words, _)| words);
    format!("{}…", kept.trim_end_matches([',', ';', ':']))
}

/// `type <name> = <type>;` for each of `types`, below the same for each name those use and do not hold.
pub(super) fn declared(types: &[(&str, &Value)]) -> String {
    let mut names = Names {
        definitions: types.iter().map(|(_, schema)| &schema["$defs"]).collect(),
        types: BTreeMap::new(),
    };
    let types: String = types
        .iter()
        .map(|&(name, schema)| names.typed(schema, 0).line(&format!("type {name} = "), 0))
        .collect();
    names.types.into_values().chain([types]).collect()
}

/// A type as it is written, and what its schema says of the value in words.
struct Typed {
    text: String,
    says: Vec<String>,
}

impl Typed {
    /// The type after `start`, with its words behind it, or above it where it takes several lines.
    fn line(&self, start: &str, depth: usize) -> String {
        let pad = "  ".repeat(depth);
        let (text, says) = (&self.text, self.says.join("; "));
        let start = if text.starts_with('\n') {
            start.trim_end()
        } else {
            start
        };
        if says.is_empty() {
            format!("{pad}{start}{text};\n")
        } else if text.contains('\n') {
            format!("{pad}// {says}\n{pad}{start}{text};\n")
        } else {
            format!("{pad}{start}{text}; // {says}\n")
        }
    }
}

/// The names that types use and do not hold, each with the line that tells it.
struct Names<'a> {
    /// The definitions of each schema that is told.
    definitions: Vec<&'a Value>,
    types: BTreeMap<String, String>,
}

impl<'a> Names<'a> {
    /// The name of a form that a pack declares, told once: it may come again in what it holds itself.
    fn defined(&mut self, form: &'a str) -> String {
        let name = form.replace(['.', '-'], "_");
        if self.types.contains_key(&name) {
            return name;
        }
        self.types.insert(name.clone(), String::new());
        let mut definitions = self.definitions.iter();
        let schema = definitions.find_map(|definitions| definitions.get(form));
        let typed = self.typed(schema.unwrap_or(&Value::Null), 0);
        let line = typed.line(&format!("type {name} = "), 0);
        self.types.insert(name.clone(), line);
        name
    }

    fn typed(&mut self, schema: &'a Value, depth: usize) -> Typed {
        let mut says = Vec::from_iter(said(schema));
        let text = match kind(schema) {
            Kind::Words(words) => laid_out(words.iter().map(Value::to_string).collect(), depth),
            Kind::Union(parts) => self.union(parts, depth, &mut says),
            Kind::List(item, length) => {
                let one = self.typed(item, depth);
                add(&mut says, one.says);
                match length {
                    Some(length) if length <= TUPLE => {
                        format!("[{}]", vec![one.text; length].join(", "))
                    }
                    _ => {
                        add(
                            &mut says,
                            length.map(|length| format!("exactly {length} items")),
                        );
                        many(item, &one.text)
                    }
                }
            }
            Kind::Tuple(items) => {
                let items = items.iter().map(|item| {
                    let Typed { text, says } = self.typed(item, depth);
                    if says.is_empty() {
                        text
                    } else {
                        format!("{text} /* {} */", says.join("; "))
                    }
                });
                format!("[{}]", items.collect::<Vec<_>>().join(", "))
            }
            Kind::Object(fields) => self.object(&fields, depth),
            Kind::Record(value) => {
                let value = self.typed(value, depth);
                add(&mut says, value.says);
                format!("Record<string, {}>", value.text)
            }
            Kind::Again(name) => {
                let line =
                    format!("type {name} = unknown; // the {name} it stands inside, once more\n");
                self.types.insert(name.to_owned(), line);
                name.to_owned()
            }
            Kind::Defined(form) => self.defined(form),
            Kind::Id => {
                self.types
                    .insert(VAULT_ID.to_owned(), VAULT_ID_TYPE.to_owned());
                VAULT_ID.to_owned()
            }
            other => other.plain().to_owned(),
        };
        Typed { text, says }
    }

    /// One type, or null, reads as that type does; several stand deeper, for they may take lines of their own.
    fn union(&mut self, parts: &'a [Value], depth: usize, says: &mut Vec<String>) -> String {
        let parts = spread(parts, says);
        let several = parts.iter().filter(|part| !is_null(part)).count() > 1;
        let mut texts: Vec<String> = Vec::new();
        for part in parts {
            let one = self.typed(part, depth + usize::from(several));
            add(says, one.says);
            add(&mut texts, [one.text]);
        }
        if several {
            laid_out(texts, depth)
        } else {
            texts.join(" | ")
        }
    }

    fn object(&mut self, fields: &[Field<'a>], depth: usize) -> String {
        let fields: Vec<(String, Typed)> = fields
            .iter()
            .map(|field| (field.key(), self.typed(field.schema, depth + 1)))
            .collect();
        let flat: Vec<String> = fields
            .iter()
            .map(|(key, typed)| format!("{key}{}", typed.text))
            .collect();
        let flat = match flat.as_slice() {
            [] => "{}".to_owned(),
            flat => format!("{{ {} }}", flat.join("; ")),
        };
        if fits(&flat, depth) && fields.iter().all(|(_, typed)| typed.says.is_empty()) {
            return flat;
        }
        let lines: String = fields
            .iter()
            .map(|(key, typed)| typed.line(key, depth + 1))
            .collect();
        format!("{{\n{lines}{}}}", "  ".repeat(depth))
    }
}

/// The alternatives of a union, those of a union among them too.
fn spread<'a>(parts: &'a [Value], says: &mut Vec<String>) -> Vec<&'a Value> {
    let mut spread_out = Vec::new();
    for part in parts {
        if let Kind::Union(inner) = kind(part) {
            add(says, said(part));
            spread_out.extend(spread(inner, says));
        } else {
            spread_out.push(part);
        }
    }
    spread_out
}

fn is_null(schema: &Value) -> bool {
    matches!(kind(schema), Kind::Null)
}

/// Adds the texts that are not there yet.
fn add(texts: &mut Vec<String>, more: impl IntoIterator<Item = String>) {
    for text in more {
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
}

fn fits(text: &str, depth: usize) -> bool {
    !text.contains('\n') && 2 * depth + text.chars().count() <= WIDTH
}

/// Alternatives on one line, or on as many as they take.
fn laid_out(texts: Vec<String>, depth: usize) -> String {
    let flat = texts.join(" | ");
    if fits(&flat, depth) {
        return flat;
    }
    let mut lines: Vec<String> = Vec::new();
    for text in texts {
        match lines.last_mut() {
            Some(line) if fits(&format!("{line} | {text}"), depth + 2) => {
                line.push_str(" | ");
                line.push_str(&text);
            }
            _ => lines.push(text),
        }
    }
    let start = format!("\n{}| ", "  ".repeat(depth + 1));
    lines.iter().map(|line| start.clone() + line).collect()
}

/// A list of `item`, whose type is `text`.
fn many(item: &Value, text: &str) -> String {
    let union = matches!(kind(item), Kind::Union(_) | Kind::Words(_)) && text.contains(" | ");
    if union {
        format!("({text})[]")
    } else {
        format!("{text}[]")
    }
}

/// The two types of a verb on one line. The fields a call needs come first; what a field holds, and the fields there is
/// no room for, are `…`.
pub(super) fn outline(input: &Value, output: &Value) -> String {
    format!(
        "(input: {}) => {}",
        short(input, INPUT),
        short(output, OUTPUT)
    )
}

fn short(schema: &Value, room: usize) -> String {
    match kind(schema) {
        Kind::List(item, _) => many(item, &short(item, room)),
        Kind::Union([one, null]) if is_null(null) => format!("{} | null", short(one, room)),
        Kind::Object(mut fields) if !fields.is_empty() => {
            fields.sort_by_key(|field| !field.needed);
            let fields = fields.iter().map(|field| field.key() + &word(field.schema));
            format!("{{ {} }}", first(fields, "; ", room))
        }
        _ => word(schema),
    }
}

/// A type without what it holds.
fn word(schema: &Value) -> String {
    match kind(schema) {
        Kind::Words(words) => first(words.iter().map(Value::to_string), " | ", FIELD),
        Kind::Union(parts) => {
            let mut words = Vec::new();
            add(
                &mut words,
                parts.iter().filter(|part| !is_null(part)).map(word),
            );
            first(words.into_iter(), " | ", FIELD)
        }
        Kind::List(item, _) => many(item, &word(item)),
        Kind::Tuple(_) => "[…]".to_owned(),
        Kind::Defined(_) => "…".to_owned(),
        Kind::Object(fields) if fields.is_empty() => "{}".to_owned(),
        Kind::Object(_) => "{…}".to_owned(),
        Kind::Record(value) => format!("Record<string, {}>", word(value)),
        other => other.plain().to_owned(),
    }
}

/// The first of `texts`, at least one and no more than fit in `room`, and a mark where some are left out.
fn first(texts: impl Iterator<Item = String>, between: &str, room: usize) -> String {
    let mut all = String::new();
    for text in texts {
        if !all.is_empty() {
            all += between;
            if all.len() + text.len() > room {
                return all + "…";
            }
        }
        all += &text;
    }
    all
}

/// The names of a value's own fields, and of those of a list's items and of each alternative; not of what a field holds.
pub(super) fn fields(schema: &Value) -> Vec<&str> {
    match kind(schema) {
        Kind::Object(fields) => fields.iter().map(|field| field.name).collect(),
        Kind::List(item, _) => fields(item),
        Kind::Union(parts) => parts.iter().flat_map(fields).collect(),
        _ => Vec::new(),
    }
}

/// What a call hands over when it has nothing to say: `null`, or an object that needs no field. Any other form takes an
/// `input`.
pub(super) fn given(schema: &Value) -> &'static str {
    match kind(schema) {
        Kind::Null => "null",
        Kind::Object(fields) if !fields.iter().any(|field| field.needed) => "{}",
        _ => "input",
    }
}

/// A small input that fits: the schema's own example, or only what a call needs, with `<text>` and `<id>` where the
/// caller's words go. `None` where no short one can be told.
pub(super) fn example(schema: &Value) -> Option<String> {
    let text = literal(&sample(schema)?);
    (text.chars().count() <= COMMENT).then_some(text)
}

fn sample(schema: &Value) -> Option<Value> {
    if let Some(own) = schema["examples"].get(0) {
        return Some(own.clone());
    }
    Some(match kind(schema) {
        Kind::Id => json!("<id>"),
        // A made-up key or signature would not read.
        Kind::Text if said(schema).is_some_and(|says| says.contains("hex text")) => return None,
        Kind::Text => json!("<text>"),
        Kind::Number => json!(1),
        Kind::Bool => json!(true),
        Kind::Null => Value::Null,
        Kind::Words(words) => words.first()?.clone(),
        Kind::Union(parts) => parts
            .iter()
            .filter(|part| !is_null(part))
            .find_map(sample)?,
        Kind::List(item, None) => Value::from_iter(sample(item)),
        Kind::List(item, Some(length)) if length <= TUPLE => json!(vec![sample(item)?; length]),
        Kind::List(..) | Kind::Again(_) | Kind::Defined(_) => return None,
        Kind::Tuple(items) => items.iter().map(sample).collect::<Option<Value>>()?,
        Kind::Object(fields) => {
            let needed = fields.iter().filter(|field| field.needed);
            needed
                .map(|field| Some((field.name.to_owned(), sample(field.schema)?)))
                .collect::<Option<Value>>()?
        }
        Kind::Record(_) | Kind::Unknown => json!({}),
    })
}

/// A JSON value as a program writes it.
fn literal(value: &Value) -> String {
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            let fields = fields
                .iter()
                .map(|(name, value)| format!("{}: {}", key(name), literal(value)));
            format!("{{ {} }}", fields.collect::<Vec<_>>().join(", "))
        }
        Value::Array(items) => {
            let items = items.iter().map(literal);
            format!("[{}]", items.collect::<Vec<_>>().join(", "))
        }
        other => other.to_string(),
    }
}

//! Text forms at the door (the host's door, run 2, piece 2a): a verb's arguments typed as JSON reach the Gate as the
//! postcard bytes of the Rust form its declaration names, and a done call's output comes back as that form's JSON.
//!
//! The host walks the core's forms (`core_gate_bodies::forms::all`) and each linked pack's (`Opening::forms`) once at
//! open, over the FormWalker seam, and keeps for each form name the step from JSON text to bytes and back. A verb's
//! form names come from the declarations it was handed and from the core's. Text that is not the form is refused here
//! with the form's name, the field and serde's sentence WITHOUT the value ([`unquoted`]), and never reaches the Gate.
//! A verb this host has no form line for keeps the plain reading by shape ([`crate::door::plain_bytes`]); a call can
//! always give `args_raw`, in hex.
//!
//! A row's body is postcard bytes inside the core and between machines. In the door's text answer, the body of every
//! row the output holds is written in its kind's open form ([`Forms::open_body`], Replica's [`OpenForms`] seam): a
//! kind of Memory's shapes (a record, an entity, a claim, the core's or a handed pack's) is read as that shape's body.
//! A body whose kind declares no open form, or that does not read whole as it, stays as it is; `output_raw` keeps
//! every byte.

use core_base::register::Name;
use core_pack_api::Declaration;
use core_pack_api::forms::FormWalker;
use core_replica::copies::OpenForms;
use core_rows::memory::{ClaimBody, EntityBody, RecordBody};
use core_rows::store::{KindDecl, Shape};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The word of a line whose arguments are not the verb's form: nothing reaches the Gate.
pub const DOOR_FRAME: &str = "host.door_frame";

/// One pack's list of its forms, as a host is handed it: the pack's `forms::<Forms>`.
pub type WalkForms = fn(&mut Forms);

/// A form's name from its text, when the text is a name.
pub fn form_name(text: &str) -> Option<Name> {
    Name::parse(text).ok()
}

/// The steps of one typed form.
#[derive(Clone)]
struct Typed {
    to_bytes: fn(Value) -> Result<Vec<u8>, String>,
    to_text: fn(&[u8]) -> Result<Value, String>,
    /// The form's fields as a JSON Schema, read off its type ([`crate::shape::schema`]).
    schema: fn() -> Value,
    /// That schema, read once: a refused call and the check for fields the form does not have read it.
    read: std::sync::Arc<std::sync::OnceLock<Value>>,
}

impl Typed {
    fn fields(&self) -> &Value {
        self.read.get_or_init(self.schema)
    }
}

/// Every form this host reads, by name, and the input and output form of every verb it knows.
#[derive(Clone, Default)]
pub struct Forms {
    typed: BTreeMap<Name, Typed>,
    bytes: BTreeSet<Name>,
    verbs: BTreeMap<Name, (Name, Name)>,
    /// The open form of each kind of row this host reads, by the kind's name.
    kinds: BTreeMap<Name, OpenBody>,
}

/// The step from a row's body to the JSON of its kind's open form.
type OpenBody = fn(&[u8]) -> Option<Value>;

/// The body read WHOLE as a `T`: the bytes are the one form of that value, never a prefix of a longer body.
fn open_whole<T: Serialize + DeserializeOwned>(body: &[u8]) -> Option<Value> {
    let typed: T = postcard::from_bytes(body).ok()?;
    if postcard::to_allocvec(&typed).ok()? != body {
        return None;
    }
    serde_json::to_value(&typed).ok()
}

/// The open form a kind declares: a kind of Memory's shapes is written as that shape's body; a plain table declares
/// none here.
fn open_form_of(kind: &KindDecl) -> Option<OpenBody> {
    match kind.shape {
        Shape::Record => Some(open_whole::<RecordBody>),
        Shape::Entity { .. } => Some(open_whole::<EntityBody>),
        Shape::Claim => Some(open_whole::<ClaimBody>),
        Shape::Table => None,
    }
}

/// The public spelling exists only at typed input, before the call is signed.
/// Reads, grants and stored rows still name the wire's one declared key.
fn canonical_setting_key(verb: &Name, args: &mut Value) {
    use core_gate::core_body::part_a::setting::{READ, SET};

    let key = if verb == &READ {
        Some(args)
    } else if verb == &SET {
        args.get_mut("key")
    } else {
        None
    };
    if let Some(Value::String(key)) = key
        && key == "models.responses_store"
    {
        *key = "wire_responses.store_at_provider".into();
    }
}

fn text_to_bytes<T: Serialize + DeserializeOwned>(value: Value) -> Result<Vec<u8>, String> {
    let typed: T = serde_json::from_value(value).map_err(|e| e.to_string())?;
    postcard::to_allocvec(&typed).map_err(|e| e.to_string())
}

fn bytes_to_text<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<Value, String> {
    let typed: T = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
    serde_json::to_value(&typed).map_err(|e| e.to_string())
}

impl FormWalker for Forms {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        self.typed.insert(
            name,
            Typed {
                to_bytes: text_to_bytes::<T>,
                to_text: bytes_to_text::<T>,
                schema: crate::shape::schema::<T>,
                read: Default::default(),
            },
        );
    }
    fn bytes(&mut self, name: Name) {
        self.bytes.insert(name);
    }
}

/// Why a verb's arguments do not reach the Gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotTheForm {
    pub verb: Name,
    pub form: Name,
    pub why: String,
    /// The place that failed (the path of fields to it; empty: the form itself) and what the form wants there: the
    /// JSON Schema of the place ([`crate::wants`]), the rendering tools/list shows. `None`: the form is bytes.
    pub wants: Option<(String, Value)>,
}

impl std::fmt::Display for NotTheForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{DOOR_FRAME}: the arguments of {} are not its form {}: {}",
            self.verb, self.form, self.why
        )?;
        if let Some((at, wants)) = &self.wants {
            let at = if at.is_empty() {
                String::new()
            } else {
                format!(" at {at}")
            };
            write!(
                f,
                "; the form wants{at} (each field with its kind; a field not named in required may be left out): {wants}"
            )?;
        }
        Ok(())
    }
}

/// One verb's typed call binding projected from the verb table and the walked forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcFormBinding {
    pub verb: Name,
    pub input: Name,
    pub output: Name,
    pub input_schema: Value,
    pub output_schema: Value,
}

impl Forms {
    /// The core's forms and the forms of the packs `walks` lists, each walked once, with the verbs of the core's
    /// declaration and of `compiled`.
    pub fn of(core: &Declaration, compiled: &[Declaration], walks: &[WalkForms]) -> Forms {
        let mut forms = Forms::walked(walks);
        for verb in core
            .verbs
            .iter()
            .chain(compiled.iter().flat_map(|d| &d.verbs))
        {
            forms
                .verbs
                .insert(verb.name.clone(), (verb.input.clone(), verb.output.clone()));
        }
        for kind in core
            .kinds
            .iter()
            .chain(compiled.iter().flat_map(|d| &d.kinds))
        {
            if let Some(open) = open_form_of(kind) {
                forms.kinds.insert(kind.name.clone(), open);
            }
        }
        forms
    }

    /// The core's forms and the forms of the packs `walks` lists, each walked once, with no verb and no kind: what a
    /// program that only names forms needs (the door over MCP, for [`Forms::schema`]).
    pub fn walked(walks: &[WalkForms]) -> Forms {
        let mut forms = Forms::default();
        core_gate_bodies::forms::all(&mut forms);
        for walk in walks {
            walk(&mut forms);
        }
        forms
    }

    /// The JSON Schema of the form `form` as the door reads it from JSON text: the fields of its type, each with its
    /// type, and which are required; a form that is bytes is their hex text or a list of numbers. `None`: this host
    /// walked no such form.
    pub fn schema(&self, form: &Name) -> Option<Value> {
        if self.bytes.contains(form) {
            return Some(
                serde_json::json!({"anyOf": [{"type": "string", "description": "the bytes as hex text"}, {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 255}}]}),
            );
        }
        self.typed.get(form).map(|typed| typed.fields().clone())
    }

    /// A row's body as the JSON of its kind's open form; `None` when the kind declares none here or the body does not
    /// read whole as it (the emptied body of an erase).
    pub fn open_body(&self, kind: &Name, body: &[u8]) -> Option<Value> {
        (self.kinds.get(kind)?)(body)
    }

    /// Every row inside `value` (an object of a row's fields: its kind, place, stamp and body, and its readers where
    /// the answer writes them) with its body written in its kind's open form, where it has one.
    fn open_rows(&self, value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(|item| self.open_rows(item)),
            Value::Object(fields) => match self.opened(fields) {
                Some(open) => {
                    fields.insert("body".into(), open);
                }
                None => fields.values_mut().for_each(|field| self.open_rows(field)),
            },
            _ => {}
        }
    }

    /// The open form of the body of `fields` when they are a row's.
    fn opened(&self, fields: &Map<String, Value>) -> Option<Value> {
        let parts = if fields.contains_key("readers") { 5 } else { 4 };
        if fields.len() != parts || !fields.contains_key("place") || !fields.contains_key("stamp") {
            return None;
        }
        let kind = Name::parse(fields.get("kind")?.as_str()?).ok()?;
        let body: Vec<u8> = fields
            .get("body")?
            .as_array()?
            .iter()
            .map(|n| n.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect::<Option<_>>()?;
        self.open_body(&kind, &body)
    }

    /// The input and output form of `verb`, when this host knows the verb.
    pub fn of_verb(&self, verb: &Name) -> Option<&(Name, Name)> {
        self.verbs.get(verb)
    }

    /// The bytes of `verb`'s arguments written as JSON `text`. `from_input` names the field the caller filled from its
    /// standard input as a text: when the form takes bytes there, the text's bytes are taken. `None`: this host has no
    /// form line for the verb, and the text is read by its shape alone.
    pub fn args(
        &self,
        verb: &Name,
        text: &str,
        from_input: Option<&str>,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        let (form, _) = self.verbs.get(verb)?;
        if self.bytes.contains(form) {
            return Some(raw_bytes(text).map_err(|why| NotTheForm {
                verb: verb.clone(),
                form: form.clone(),
                why,
                wants: None,
            }));
        }
        let typed = self.typed.get(form)?;
        let refused = |why: String, at: (String, Value)| NotTheForm {
            verb: verb.clone(),
            form: form.clone(),
            why,
            wants: Some(at),
        };
        let mut value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(e) => {
                return Some(Err(refused(
                    e.to_string(),
                    (String::new(), typed.fields().clone()),
                )));
            }
        };
        canonical_setting_key(verb, &mut value);
        let taken = match (typed.to_bytes)(value.clone()) {
            Ok(bytes) => Ok(bytes),
            Err(first) => {
                let said = unquoted(&first, &value);
                let at = crate::wants::place(&first, &said, &value, typed.fields());
                let first = refused(said, at);
                match as_bytes_field(value.clone(), from_input) {
                    Some(value) => (typed.to_bytes)(value).map_err(|_| first),
                    None => Err(first),
                }
            }
        };
        // A field the form does not have would be dropped unread: the call is refused by its name, with the fields
        // the form takes there.
        Some(
            taken.and_then(|bytes| match crate::wants::stray(&value, typed.fields()) {
                None => Ok(bytes),
                Some((at, name, fields)) => {
                    let within = if at.is_empty() {
                        String::new()
                    } else {
                        format!(" in {at}")
                    };
                    let expected = fields
                        .iter()
                        .map(|f| format!("`{f}`"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let shown = crate::wants::place(
                        &format!("unknown field `{name}`"),
                        "",
                        &value,
                        typed.fields(),
                    );
                    Err(refused(
                        format!("unknown field `{name}`{within}, expected one of {expected}"),
                        shown,
                    ))
                }
            }),
        )
    }

    /// A done call's output as the JSON of `verb`'s output form, when this host reads that form; each row it holds
    /// with its body in its kind's open form.
    pub fn output(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        let (_, form) = self.verbs.get(verb)?;
        if self.bytes.contains(form) {
            return Some(Value::String(core_base::hex::encode(bytes)));
        }
        let mut value = (self.typed.get(form)?.to_text)(bytes).ok()?;
        self.open_rows(&mut value);
        Some(value)
    }

    /// Typed call bindings from the verb table and the walked forms, in ascending verb name.
    /// Emitted only when both forms were walked as typed forms and neither form is bytes.
    pub fn rpc_bindings(&self) -> Vec<RpcFormBinding> {
        self.verbs
            .keys()
            .filter_map(|verb| self.rpc_binding(verb))
            .collect()
    }

    /// The projected binding of `verb`, or `None` when [`Self::rpc_bindings`] would not emit it.
    pub fn rpc_binding(&self, verb: &Name) -> Option<RpcFormBinding> {
        let (input, output) = self.verbs.get(verb)?;
        if self.bytes.contains(input) || self.bytes.contains(output) {
            return None;
        }
        let input_form = self.typed.get(input)?;
        let output_form = self.typed.get(output)?;
        Some(RpcFormBinding {
            verb: verb.clone(),
            input: input.clone(),
            output: output.clone(),
            input_schema: input_form.fields().clone(),
            output_schema: output_form.fields().clone(),
        })
    }

    /// Postcard bytes of `args` as `verb`'s typed input. `None`: that verb does not project.
    /// A refused conversion or a stray field is `Some(Err)`. No bytes-field convenience.
    pub fn rpc_request_bytes(
        &self,
        verb: &Name,
        mut args: Value,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        let binding = self.rpc_binding(verb)?;
        let typed = self.typed.get(&binding.input)?;
        canonical_setting_key(verb, &mut args);
        let schema = typed.fields();
        let taken = match (typed.to_bytes)(args.clone()) {
            Ok(bytes) => Ok(bytes),
            Err(first) => {
                let why = unquoted(&first, &args);
                let at = crate::wants::place(&first, &why, &args, schema);
                Err(refused_form(verb, &binding.input, why, at))
            }
        };
        Some(stray_or_bytes(verb, &binding.input, &args, schema, taken))
    }

    /// JSON of `verb`'s typed output for `bytes`, rows opened as [`Forms::output`] opens them.
    /// `None`: the verb does not project, or the bytes are not that form. No hex fallback.
    pub fn rpc_result_value(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        let binding = self.rpc_binding(verb)?;
        let mut value = (self.typed.get(&binding.output)?.to_text)(bytes).ok()?;
        self.open_rows(&mut value);
        Some(value)
    }
}

/// A conversion or stray-field refusal, naming the verb and the input form.
fn refused_form(verb: &Name, form: &Name, why: String, at: (String, Value)) -> NotTheForm {
    NotTheForm {
        verb: verb.clone(),
        form: form.clone(),
        why,
        wants: Some(at),
    }
}

/// The converted bytes, or the stray-field refusal [`Forms::args`] uses.
fn stray_or_bytes(
    verb: &Name,
    form: &Name,
    args: &Value,
    schema: &Value,
    taken: Result<Vec<u8>, NotTheForm>,
) -> Result<Vec<u8>, NotTheForm> {
    taken.and_then(|bytes| match crate::wants::stray(args, schema) {
        None => Ok(bytes),
        Some((at, name, fields)) => {
            let within = if at.is_empty() {
                String::new()
            } else {
                format!(" in {at}")
            };
            let expected = fields
                .iter()
                .map(|field| format!("`{field}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let why = format!("unknown field `{name}`{within}, expected one of {expected}");
            let shown = crate::wants::place(&format!("unknown field `{name}`"), "", args, schema);
            Err(refused_form(verb, form, why, shown))
        }
    })
}

impl OpenForms for Forms {
    fn open_form(&self, kind: &Name, body: &[u8]) -> Option<String> {
        self.open_body(kind, body).map(|open| open.to_string())
    }
}

/// The object `value` with the text of its field `field` turned into the list of its bytes; `None` when there is no
/// such text field.
fn as_bytes_field(mut value: Value, field: Option<&str>) -> Option<Value> {
    let slot = value.as_object_mut()?.get_mut(field?)?;
    let text = slot.as_str()?;
    *slot = Value::Array(text.bytes().map(Value::from).collect());
    Some(value)
}

/// The arguments of a form that is bytes taken as they come: their hex text, or a list of numbers.
fn raw_bytes(text: &str) -> Result<Vec<u8>, String> {
    match serde_json::from_str::<Value>(text).map_err(|e| e.to_string())? {
        Value::String(hex) => core_base::hex::decode_vec_any_case(&hex)
            .ok_or_else(|| "the text is not hex".to_string()),
        list @ Value::Array(_) => serde_json::from_value::<Vec<u8>>(list.clone())
            .map_err(|e| unquoted(&e.to_string(), &list)),
        other => Err(format!(
            "a run of bytes is written as hex text or a list of numbers, not as a {}",
            kind(&shown(&other))
        )),
    }
}

/// A value as serde's sentences show it: its kind, and for a text, a number and a boolean its content after it.
fn shown(value: &Value) -> String {
    use serde::de::Unexpected;
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => Unexpected::Bool(*b).to_string(),
        Value::Number(n) => n
            .as_u64()
            .map(Unexpected::Unsigned)
            .or_else(|| n.as_i64().map(Unexpected::Signed))
            .or_else(|| n.as_f64().map(Unexpected::Float))
            .map_or_else(|| "number".to_string(), |n| n.to_string()),
        Value::String(text) => Unexpected::Str(text).to_string(),
        Value::Array(_) => Unexpected::Seq.to_string(),
        Value::Object(_) => Unexpected::Map.to_string(),
    }
}

/// The kind alone of what [`shown`] gave: its words before the content.
fn kind(shown: &str) -> &str {
    shown
        .split(['`', '"'])
        .next()
        .unwrap_or_default()
        .trim_end()
}

/// Every value `value` holds, itself last, each with the path of fields to it (`bindings[0].name`).
fn held<'a>(value: &'a Value, path: String, all: &mut Vec<(String, &'a Value)>) {
    match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(at, item)| held(item, format!("{path}[{at}]"), all)),
        Value::Object(fields) => fields.iter().for_each(|(name, field)| {
            held(
                field,
                if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                },
                all,
            )
        }),
        _ => {}
    }
    all.push((path, value));
}

/// Serde's `sentence` for an `input` that is not a form, WITHOUT a word of what the input's fields hold: a field of a
/// custody verb holds a credential, and a diagnostic is logged and read by an agent (ARCH-0069: a credential is named
/// by its handle; the typed reveal, never an error, lifts its value).
///
/// Of serde's own sentence about a value (a wrong type, a wrong value, an unknown variant) the kind of the value and
/// what the form expects stay, and the field is named when one value alone of the input is shown that way. Serde's
/// sentence about a field's name or a length stays whole. Any other sentence (a form's own check) stays only when
/// no text the input holds stands in it.
pub fn unquoted(sentence: &str, input: &Value) -> String {
    let mut all = Vec::new();
    held(input, String::new(), &mut all);
    for head in ["invalid type: ", "invalid value: ", "unknown variant "] {
        let Some(rest) = sentence.strip_prefix(head) else {
            continue;
        };
        let quoted = |value: &Value| {
            if head.starts_with("unknown") {
                value.as_str().map(|variant| format!("`{variant}`"))
            } else {
                Some(shown(value))
            }
        };
        let mut fits: Vec<(&str, String)> = all
            .iter()
            .filter_map(|(path, value)| Some((path.as_str(), quoted(value)?)))
            .filter(|(_, quoted)| {
                rest.strip_prefix(quoted.as_str())
                    .is_some_and(|after| after.starts_with(", "))
            })
            .collect();
        // The longest is the one serde wrote: a shorter one that fits too is the start of it.
        let Some(longest) = fits.iter().map(|(_, quoted)| quoted.len()).max() else {
            break;
        };
        fits.retain(|(_, quoted)| quoted.len() == longest);
        let kind = kind(&fits[0].1);
        let said = format!(
            "{}{kind}{}",
            if kind.is_empty() {
                head.trim_end()
            } else {
                head
            },
            &rest[longest..]
        );
        return match fits.as_slice() {
            [(field, _)] if !field.is_empty() => format!("the field {field}: {said}"),
            _ => said,
        };
    }
    let of_names = [
        "unknown field `",
        "missing field `",
        "duplicate field `",
        "invalid length ",
    ]
    .iter()
    .any(|head| sentence.starts_with(head));
    let quotes = |text: &str| {
        let escaped = format!("{text:?}");
        !text.is_empty()
            && (sentence.contains(text) || sentence.contains(&escaped[1..escaped.len() - 1]))
    };
    if of_names
        || !all
            .iter()
            .filter_map(|(_, value)| value.as_str())
            .any(quotes)
    {
        sentence.to_string()
    } else {
        "a value is not what the form takes there".to_string()
    }
}

#[cfg(test)]
mod response_setting_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn forms() -> Forms {
        let core = core_gate::tables::core_decl().expect("the core's declaration");
        Forms::of(&core, &[], &[])
    }

    /// Every verb of the core names forms the host reads: none falls back to the reading by shape.
    #[test]
    fn every_core_verb_has_its_forms_at_the_door() {
        let forms = forms();
        let core = core_gate::tables::core_decl().expect("the core's declaration");
        let unread: Vec<&Name> = core
            .verbs
            .iter()
            .flat_map(|v| [&v.input, &v.output])
            .filter(|f| !forms.typed.contains_key(*f) && !forms.bytes.contains(*f))
            .collect();
        assert!(
            unread.is_empty(),
            "forms of core verbs the door does not read: {unread:?}"
        );
    }

    /// Row hole-doc-replace: `memory.edit_document` takes the splice as it always did or the whole text replaced at a
    /// pin; its schema shows both forms' fields, the replace and the pin with what they do, and requires what both
    /// share; a splice short of a field is refused by that field's name; JSON goes to bytes and back as it came.
    #[test]
    fn the_edit_of_a_document_takes_a_splice_or_a_whole_replace() {
        use core_gate_bodies::core_body::part_a::memory_edit::DocumentEditForm;
        use core_rows::document::{OpId, Version};
        use core_rows::memory::{EntityId, Source};
        use serde_json::json;
        let forms = forms();
        let schema = forms
            .schema(&Name::new("memory.document_edit"))
            .expect("the form of memory.edit_document");
        let fields: Vec<&String> = schema["properties"]
            .as_object()
            .expect("its fields")
            .keys()
            .collect();
        for field in [
            "entity",
            "offset",
            "remove",
            "insert",
            "replace",
            "at",
            "source",
            "written_from",
        ] {
            assert!(fields.iter().any(|f| *f == field), "{field} in {fields:?}");
        }
        assert_eq!(
            schema["required"],
            json!(["entity", "source", "written_from"]),
            "{schema}"
        );
        assert!(
            schema["properties"]["replace"]
                .to_string()
                .contains("the whole new text"),
            "{schema}"
        );
        assert!(
            schema["properties"]["at"].to_string().contains("the pin"),
            "{schema}"
        );
        let verb = Name::new("memory.edit_document");
        let entity = EntityId::of(&[b"note".as_slice(), b"edit-form"]);
        let pin = OpId::of(&[b"op".as_slice()]);
        let e = serde_json::to_value(entity).unwrap();
        let bytes = |v: Value| {
            forms
                .args(&verb, &v.to_string(), None)
                .expect("a verb of the core")
                .map_err(|e| e.to_string())
        };
        let replace = bytes(json!({"entity": e, "replace": "whole", "at": pin, "source": "Observed", "written_from": []})).expect("the replace form");
        assert_eq!(
            postcard::from_bytes::<DocumentEditForm>(&replace).unwrap(),
            DocumentEditForm::replace(
                entity,
                "whole".into(),
                Some(Version::of([pin])),
                Source::Observed,
                Vec::new()
            )
        );
        let splice = bytes(json!({"entity": e, "offset": 0, "remove": 4, "insert": "x", "source": "Observed", "written_from": []})).expect("the splice form");
        assert_eq!(
            postcard::from_bytes::<DocumentEditForm>(&splice).unwrap(),
            DocumentEditForm::splice(entity, 0, 4, "x".into(), Source::Observed, Vec::new())
        );
        let short = bytes(
            json!({"entity": e, "offset": 0, "insert": "x", "source": "Observed", "written_from": []}),
        );
        assert!(
            short
                .as_ref()
                .is_err_and(|e| e.contains("missing field `remove`")),
            "{short:?}"
        );
        let neither = bytes(json!({"entity": e, "source": "Observed", "written_from": []}));
        assert!(
            neither
                .as_ref()
                .is_err_and(|e| e.contains("neither a splice")),
            "{neither:?}"
        );
        let both = bytes(
            json!({"entity": e, "replace": "whole", "offset": 2, "remove": 1, "insert": "", "source": "Observed", "written_from": []}),
        );
        assert!(
            both.as_ref().is_err_and(|e| e.contains("leave out offset")),
            "{both:?}"
        );
        let quiet = bytes(
            json!({"entity": e, "replace": "whole", "offset": 0, "remove": 0, "insert": "", "at": null, "source": "Observed", "written_from": []}),
        );
        assert_eq!(
            postcard::from_bytes::<DocumentEditForm>(
                &quiet.expect("an empty splice beside a replace")
            )
            .unwrap(),
            DocumentEditForm::replace(entity, "whole".into(), None, Source::Observed, Vec::new())
        );
    }

    /// Row hole-doc-read-inline: `memory.read_document_at` takes `offset` and `count`, or `tail`, beside `document` and
    /// `at`, none of them required but `document`, each saying what it does; with none the bytes are the old form's.
    #[test]
    fn the_read_of_a_document_takes_a_slice() {
        use core_gate_bodies::core_body::part_a::memory::DocumentAt;
        use core_gate_bodies::core_body::part_a::memory_read::{DocumentReadForm, Slice};
        use core_rows::document::{DocumentId, OpId, Version};
        use core_rows::memory::EntityId;
        use serde_json::json;
        let forms = forms();
        let schema = forms
            .schema(&Name::new("memory.document_at"))
            .expect("the form of memory.read_document_at");
        let fields: Vec<&String> = schema["properties"]
            .as_object()
            .expect("its fields")
            .keys()
            .collect();
        for field in ["document", "at", "offset", "count", "tail"] {
            assert!(fields.iter().any(|f| *f == field), "{field} in {fields:?}");
        }
        assert_eq!(schema["required"], json!(["document"]), "{schema}");
        assert_eq!(
            schema["properties"]["offset"]["anyOf"][0]["type"], "integer",
            "{schema}"
        );
        assert!(
            schema["properties"]["tail"]
                .to_string()
                .contains("the last"),
            "{schema}"
        );
        let verb = Name::new("memory.read_document_at");
        let document = DocumentId::head(EntityId::of(&[b"note".as_slice(), b"read-form"]));
        let pin = OpId::of(&[b"op".as_slice()]);
        let d = serde_json::to_value(document).unwrap();
        let bytes = |v: Value| {
            forms
                .args(&verb, &v.to_string(), None)
                .expect("a verb of the core")
                .map_err(|e| e.to_string())
        };
        let whole = bytes(json!({"document": d, "at": pin})).expect("the old form");
        assert_eq!(
            whole,
            postcard::to_allocvec(&DocumentAt {
                document,
                at: Some(Version::of([pin]))
            })
            .unwrap(),
            "no slice: the old form's bytes"
        );
        let slice = bytes(json!({"document": d, "at": null, "offset": 3000, "count": 3000}))
            .expect("a slice");
        assert_eq!(
            postcard::from_bytes::<DocumentReadForm>(&slice)
                .unwrap()
                .slice,
            Slice {
                offset: Some(3000),
                count: Some(3000),
                tail: None
            }
        );
        let tail = bytes(json!({"document": d, "tail": 500})).expect("a tail");
        assert_eq!(
            postcard::from_bytes::<DocumentReadForm>(&tail)
                .unwrap()
                .slice,
            Slice {
                offset: None,
                count: None,
                tail: Some(500)
            }
        );
    }

    /// Every form of the core has its schema, read off its type; the form of a note's source in Memory's write has its
    /// fields, and all of them are read in well under a second.
    #[test]
    fn every_core_form_has_the_schema_of_its_type() {
        let forms = forms();
        let started = std::time::Instant::now();
        let schemas: Vec<(&Name, Value)> = forms
            .typed
            .keys()
            .map(|name| (name, forms.schema(name).expect("a walked form")))
            .collect();
        let with_fields = schemas
            .iter()
            .filter(|(_, s)| s.get("properties").is_some())
            .count();
        println!(
            "core forms: {} schemas, {with_fields} with fields, in {:?}",
            schemas.len(),
            started.elapsed()
        );
        assert!(
            with_fields > 20,
            "the core's argument forms are structs with fields: {with_fields}"
        );
        let give = forms.schema(&Name::new("grant.give")).expect("grant.give");
        let names: Vec<&String> = give["properties"]
            .as_object()
            .expect("the fields of grant.give")
            .keys()
            .collect();
        assert!(
            names.iter().any(|n| *n == "holder")
                && names.iter().any(|n| *n == "powers")
                && names.iter().any(|n| *n == "reach"),
            "{names:?}"
        );
        assert!(
            give["required"]
                .as_array()
                .is_some_and(|r| r.iter().any(|n| n == "holder")),
            "{give}"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "reading every core form's schema took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_text_field_from_the_input_is_taken_as_bytes_where_the_form_takes_bytes() {
        let forms = forms();
        let put = Name::new("secret.put");
        let text = r#"{"bindings":[],"placement":"BearerHeader","paid":false,"value":"abc"}"#;
        let bytes = forms
            .args(&put, text, Some("value"))
            .expect("a form line")
            .expect("the form");
        let read: core_gate::core_body::part_b::secret::PutArgs =
            postcard::from_bytes(&bytes).expect("the Rust form");
        assert_eq!(read.value, b"abc");
        let refused = forms
            .args(&put, text, None)
            .expect("a form line")
            .expect_err("a text is not bytes unless it came from the input");
        assert_eq!(refused.form, Name::new("secret.put_args"));
        assert_eq!(
            refused.why,
            "the field value: invalid type: string, expected a sequence"
        );
    }

    /// Serde's sentence keeps the kind, what the form expects and the field, and no word a field holds.
    #[test]
    fn a_sentence_names_the_field_and_never_what_it_holds() {
        let input =
            serde_json::json!({"a": "kept, expected shown", "b": ["kept", 300], "c": "Kept"});
        let said = |sentence: &str| unquoted(sentence, &input);
        assert_eq!(
            said(r#"invalid type: string "kept, expected shown", expected a sequence"#),
            "the field a: invalid type: string, expected a sequence"
        );
        assert_eq!(
            said("invalid value: integer `300`, expected u8"),
            "the field b[1]: invalid value: integer, expected u8"
        );
        assert_eq!(
            said("unknown variant `Kept`, expected `One` or `Two`"),
            "the field c: unknown variant, expected `One` or `Two`"
        );
        assert_eq!(
            said("invalid type: map, expected a string"),
            "invalid type: map, expected a string"
        );
        assert_eq!(said("missing field `value`"), "missing field `value`");
        assert_eq!(
            said("a setting value nests at most 8 levels"),
            "a setting value nests at most 8 levels"
        );
        assert_eq!(
            said("the handle Kept is not one"),
            "a value is not what the form takes there"
        );
        assert_eq!(
            raw_bytes(r#""not hex""#),
            Err("the text is not hex".to_string())
        );
        assert_eq!(
            raw_bytes("[1, 300]"),
            Err("the field [1]: invalid value: integer, expected u8".to_string())
        );
    }
}

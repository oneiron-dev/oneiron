//! Text forms at the door (the host's door, run 2, piece 2a): a verb's arguments typed as JSON reach the Gate as the
//! postcard bytes of a compiled verb's walked Rust form or as UTF-8 JSON for a sandboxed verb.
//! A done call's output comes back as that form's JSON.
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
//!
//! A host may hand in the short references a model is shown for ids and places ([`Forms::with_model_ids`],
//! [`Forms::with_model_places`]). A call may then write them where its form holds an id or a place, and
//! [`Forms::model_output`] shows them in an answer; [`Forms::output`] and all bytes stay whole ([`model_ids`]).

use core_base::Id;
use core_base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::{BodyForm, Declaration};
use core_replica::copies::OpenForms;
use core_rows::memory::{ClaimBody, EdgeBody, EntityBody, RecordBody, TABLE_EDGE};
use core_rows::scope::Place;
use core_rows::store::{KindDecl, Shape};
use model_ids::ModelIds;
use serde::Serialize;
use serde::de::{Deserialize, DeserializeOwned};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock, RwLock};

mod declared;
mod field_help;
mod model_ids;
mod setting_help;
mod unit_help;
mod view_sources;

pub use field_help::{FIELD_DOCS, FormFieldDocs};
pub use unit_help::{FormUnits, UNITS};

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
    to_bytes: fn(&Value) -> Result<Vec<u8>, String>,
    to_text: fn(&[u8]) -> Result<Value, String>,
    /// Writes out the short references in a call's JSON ([`ModelIds::write_out`]).
    write_out: fn(&ModelIds, &mut Value) -> Result<Option<model_ids::Unknown>, String>,
    /// The JSON of the form's bytes as a model reads it ([`ModelIds::write`]).
    to_model: fn(&[u8], &ModelIds) -> Option<Value>,
    /// The form's fields as a JSON Schema, read off its type ([`crate::shape::schema`]).
    schema: fn() -> Value,
    /// That schema, read once: a refused call and the check for fields the form does not have read it.
    read: Arc<OnceLock<Value>>,
    inspect_rows: fn(&Value) -> bool,
    may_contain_rows: Arc<OnceLock<bool>>,
}

impl Typed {
    fn fields(&self) -> &Value {
        self.read.get_or_init(self.schema)
    }

    fn may_contain_rows(&self) -> bool {
        *self
            .may_contain_rows
            .get_or_init(|| (self.inspect_rows)(self.fields()))
    }

    /// The bytes of `value`, whose short references are written out in it first.
    fn take(&self, model: &ModelIds, value: &Value) -> Result<Vec<u8>, NotTaken> {
        // Only the encoder sees expanded map keys. Diagnostics must use the
        // caller's field paths, never the whole id behind a short key.
        let mut expanded = Cow::Borrowed(value);
        let unknown = if model.is_empty() {
            None
        } else {
            (self.write_out)(model, expanded.to_mut()).map_err(|why| NotTaken {
                why,
                at: (String::new(), self.fields().clone()),
                unknown: false,
            })?
        };
        (self.to_bytes)(&expanded).map_err(|first| {
            let (why, unknown) = said(&first, value, unknown);
            let at = crate::wants::place(&first, &why, value, self.fields());
            NotTaken { why, at, unknown }
        })
    }
}

/// The schema probe stops a tuple at the first value that rejects its stand-in. In
/// `Shown.grants` the Grant does so, leaving `{}` for the state. Ask that field's
/// actual second type separately, without changing the schema published at the door.
fn shown_may_contain_rows(schema: &Value) -> bool {
    use core_gate_bodies::core_body::part_b::grant::Shown;

    fn pairs<S: DeserializeOwned>(
        schema: &Value,
        _: fn(&Shown) -> &Vec<(core_grant::Grant, S)>,
    ) -> bool {
        schema
            .pointer("/items/prefixItems/0")
            .is_none_or(may_contain_rows)
            || may_contain_rows(&crate::shape::schema::<S>())
    }

    let Some(fields) = schema.get("properties").and_then(Value::as_object) else {
        return true;
    };
    fields.iter().any(|(field, schema)| match field.as_str() {
        "grants" => pairs(schema, |shown| &shown.grants),
        _ => may_contain_rows(schema),
    })
}

/// Read only the shapes emitted by `shape::schema`. Its `properties` are the fields of a
/// struct, not an open map. Optional fields can disappear when the value is written.
/// Unknown, dynamic and recursive shapes must still go through `open_rows`.
fn may_contain_rows(schema: &Value) -> bool {
    for choice in ["anyOf", "oneOf"] {
        if let Some(variants) = schema.get(choice).and_then(Value::as_array) {
            return variants.is_empty() || variants.iter().any(may_contain_rows);
        }
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("string" | "null" | "boolean" | "number" | "integer") => false,
        Some("array") => {
            if let Some(items) = schema.get("prefixItems").and_then(Value::as_array) {
                // A fixed tuple, including the (Grant, GrantState) pairs in grant.show.
                schema.get("maxItems").and_then(Value::as_u64) != Some(items.len() as u64)
                    || items.iter().any(may_contain_rows)
            } else {
                schema.get("items").is_none_or(may_contain_rows)
            }
        }
        Some("object") => {
            let properties = schema.get("properties").and_then(Value::as_object);
            if let Some(extra) = schema.get("additionalProperties")
                && extra != false
            {
                // A homogeneous integer map (Grant.line_maxima) can neither be a row
                // nor hold one. Otherwise leave maps with dynamic keys to the walker.
                return properties.is_some() || extra.get("type").is_none_or(|t| t != "integer");
            }
            let Some(fields) = properties else {
                return true;
            };
            ["kind", "place", "stamp", "body"]
                .iter()
                .all(|name| fields.contains_key(*name))
                || fields.values().any(may_contain_rows)
        }
        _ => true,
    }
}

/// Why a value is not a typed form's: the sentence, the place that failed with what the form wants there, and whether
/// it is a short reference that nobody knows.
struct NotTaken {
    why: String,
    at: (String, Value),
    unknown: bool,
}

/// The door's sentence for serde's `sentence` about `value`, and whether it names a short reference that nobody
/// knows: `unknown`, when the sentence is about it.
fn said(sentence: &str, value: &Value, unknown: Option<model_ids::Unknown>) -> (String, bool) {
    match unknown.filter(|unknown| unknown.explains(sentence)) {
        Some(unknown) => (unknown.to_string(), true),
        None => (unquoted(sentence, value), false),
    }
}

/// Every form this host reads, by name, and the input and output form of every verb it knows.
#[derive(Clone, Default)]
pub struct Forms {
    typed: BTreeMap<Name, Typed>,
    bytes: BTreeSet<Name>,
    verbs: BTreeMap<Name, (Name, Name)>,
    declared: Arc<RwLock<declared::Registry>>,
    /// The open form of each kind of row this host reads, by the kind's name.
    kinds: BTreeMap<Name, OpenBody>,
    /// The short references this host's models are shown; none unless the host hands them in.
    model: ModelIds,
}

/// The step from a row's body to the JSON of its kind's open form: whole, and as a model reads it.
#[derive(Clone, Copy)]
struct OpenBody {
    whole: fn(&[u8]) -> Option<Value>,
    to_model: fn(&[u8], &ModelIds) -> Option<Value>,
}

impl OpenBody {
    fn of<T: Serialize + DeserializeOwned>() -> OpenBody {
        OpenBody {
            whole: |body| serde_json::to_value(read_whole::<T>(body)?).ok(),
            to_model: |body, model| model.write(&read_whole::<T>(body)?).ok(),
        }
    }
}

/// The body read WHOLE as a `T`: the bytes are the one form of that value, never a prefix of a longer body.
fn read_whole<T: Serialize + DeserializeOwned>(body: &[u8]) -> Option<T> {
    let (typed, rest): (T, &[u8]) = postcard::take_from_bytes(body).ok()?;
    if !rest.is_empty() {
        return None;
    }
    (postcard::to_allocvec(&typed).ok()? == body).then_some(typed)
}

/// The open form a kind declares: a kind of Memory's shapes is written as that shape's body; a plain table declares
/// none here.
fn open_form_of(kind: &KindDecl) -> Option<OpenBody> {
    match kind.shape {
        Shape::Record => Some(OpenBody::of::<RecordBody>()),
        Shape::Entity { .. } => Some(OpenBody::of::<EntityBody>()),
        Shape::Claim => Some(OpenBody::of::<ClaimBody>()),
        Shape::Table if kind.table == TABLE_EDGE => Some(OpenBody::of::<EdgeBody>()),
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

fn text_to_bytes<T: Serialize + DeserializeOwned>(value: &Value) -> Result<Vec<u8>, String> {
    let typed = T::deserialize(value).map_err(|e| e.to_string())?;
    postcard::to_allocvec(&typed).map_err(|e| e.to_string())
}

fn bytes_to_text<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<Value, String> {
    let typed: T = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
    serde_json::to_value(&typed).map_err(|e| e.to_string())
}

fn bytes_to_model<T: Serialize + DeserializeOwned>(
    bytes: &[u8],
    model: &ModelIds,
) -> Option<Value> {
    model.write(&postcard::from_bytes::<T>(bytes).ok()?).ok()
}

impl FormWalker for Forms {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        self.typed.insert(
            name,
            Typed {
                to_bytes: text_to_bytes::<T>,
                to_text: bytes_to_text::<T>,
                write_out: ModelIds::write_out::<T>,
                to_model: bytes_to_model::<T>,
                schema: crate::shape::schema::<T>,
                read: Default::default(),
                inspect_rows: if std::any::TypeId::of::<T>()
                    == std::any::TypeId::of::<core_gate_bodies::core_body::part_b::grant::Shown>()
                {
                    shown_may_contain_rows
                } else {
                    may_contain_rows
                },
                may_contain_rows: Default::default(),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wire {
    Postcard,
    Json,
}

fn json_body(body: BodyForm) -> bool {
    matches!(body, BodyForm::Sandboxed { .. } | BodyForm::Wasm { .. })
}

struct RpcForms<'a> {
    input: &'a Name,
    output: &'a Name,
    input_form: &'a Typed,
    output_form: &'a Typed,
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
        for decl in std::iter::once(core).chain(compiled) {
            if !json_body(decl.body) {
                for verb in &decl.verbs {
                    forms
                        .verbs
                        .insert(verb.name.clone(), (verb.input.clone(), verb.output.clone()));
                }
            }
            forms.register_declaration(decl);
            for kind in &decl.kinds {
                if let Some(open) = open_form_of(kind) {
                    forms.kinds.insert(kind.name.clone(), open);
                }
            }
        }
        forms
    }

    /// Publish a pack's declared shapes and its sandboxed verbs to every clone.
    /// A compiled verb still needs its walked codec: its wire is not JSON.
    pub fn register_declaration(&self, decl: &Declaration) {
        if decl.forms.is_empty() && !json_body(decl.body) {
            return;
        }
        let mut registry = self.declared.write().unwrap();
        for form in &decl.forms {
            if !self.typed.contains_key(&form.name) && !self.bytes.contains(&form.name) {
                registry
                    .shapes
                    .insert(form.name.clone(), form.shape.clone());
            }
        }
        if json_body(decl.body) {
            for verb in &decl.verbs {
                if !self.verbs.contains_key(&verb.name) {
                    registry
                        .verbs
                        .insert(verb.name.clone(), (verb.input.clone(), verb.output.clone()));
                }
            }
        }
    }

    // Walking a Rust form can call other verbs. Drop the registry lock first.
    fn verb_forms(&self, verb: &Name) -> Option<(Cow<'_, (Name, Name)>, Wire)> {
        if let Some(pair) = self.verbs.get(verb) {
            return Some((Cow::Borrowed(pair), Wire::Postcard));
        }
        self.declared
            .read()
            .unwrap()
            .verbs
            .get(verb)
            .cloned()
            .map(|pair| (Cow::Owned(pair), Wire::Json))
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

    /// These forms with the short references a model is shown for ids: `long` gives the id a reference stands for,
    /// `short` the reference of an id. [`Forms::args`] and [`Forms::rpc_request_bytes`] then take a reference
    /// wherever the form's type holds an [`Id`], and [`Forms::model_output`] shows it there. A whole id is taken as
    /// before and never looked up; an id with no reference is shown whole.
    pub fn with_model_ids(
        mut self,
        long: Arc<dyn Fn(&str) -> Option<Id> + Send + Sync>,
        short: Arc<dyn Fn(Id) -> Option<String> + Send + Sync>,
    ) -> Self {
        self.model.ids = Some((long, short));
        self
    }

    /// These forms with the short references a model is shown for whole places, `sp` and a number: taken and shown
    /// where the form's type holds a [`Place`], and nowhere else. A place with no reference is shown as its object,
    /// with the references of its ids ([`Forms::with_model_ids`]).
    pub fn with_model_places(
        mut self,
        long: Arc<dyn Fn(&str) -> Option<Place> + Send + Sync>,
        short: Arc<dyn Fn(Place) -> Option<String> + Send + Sync>,
    ) -> Self {
        self.model.places = Some((long, short));
        self
    }

    /// The JSON Schema of the form `form` as the door reads it from JSON text: the fields of its type, each with its
    /// type, and which are required; a form that is bytes is their hex text or a list of numbers. `None`: this host
    /// knows no such form. Setting's two writes also name the keys about claims and show one
    /// whole call ([`setting_help`]). Numbers say their units ([`unit_help`]) and selected fields
    /// say what to give them ([`field_help`]).
    pub fn schema(&self, form: &Name) -> Option<Value> {
        if self.bytes.contains(form) {
            return Some(
                serde_json::json!({"anyOf": [{"type": "string", "description": "the bytes as hex text"}, {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 255}}]}),
            );
        }
        let Some(fields) = self.type_schema(form) else {
            return self.declared.read().unwrap().schema(form);
        };
        let mut fields = setting_help::annotated(form, fields.clone());
        // Field notes append to an existing description, including a numeric unit.
        unit_help::HELP.annotate(form, &mut fields);
        field_help::HELP.annotate(form, &mut fields);
        Some(view_sources::annotated(form, fields))
    }

    /// The name of every form this host walked, typed or bytes.
    pub fn names(&self) -> impl Iterator<Item = &Name> {
        self.typed.keys().chain(&self.bytes)
    }

    /// [`Forms::schema`] as the type of the form `form` alone gives it, without what is said beside it there. `None`:
    /// this host walked no such form, or it is bytes.
    pub fn type_schema(&self, form: &Name) -> Option<&Value> {
        self.typed.get(form).map(Typed::fields)
    }

    /// A row's body as the JSON of its kind's open form; `None` when the kind declares none here or the body does not
    /// read whole as it (the emptied body of an erase).
    pub fn open_body(&self, kind: &Name, body: &[u8]) -> Option<Value> {
        (self.kinds.get(kind)?.whole)(body)
    }

    /// [`Forms::open_body`] as a model reads it.
    fn open_body_for_model(&self, kind: &Name, body: &[u8]) -> Option<Value> {
        (self.kinds.get(kind)?.to_model)(body, &self.model)
    }

    /// Every row inside `value` (an object of a row's fields: its kind, place, stamp and body, and its readers where
    /// the answer writes them) with its body written in its kind's open form as `open` gives it, where it has one.
    fn open_rows(&self, value: &mut Value, open: fn(&Forms, &Name, &[u8]) -> Option<Value>) {
        if self.kinds.is_empty() {
            return;
        }
        match value {
            Value::Array(items) => {
                for item in items.iter_mut() {
                    if matches!(item, Value::Array(_) | Value::Object(_)) {
                        self.open_rows(item, open);
                    }
                }
            }
            Value::Object(fields) => match self.opened(fields, open) {
                Some(open) => {
                    fields.insert("body".into(), open);
                }
                None => {
                    for field in fields.values_mut() {
                        if matches!(field, Value::Array(_) | Value::Object(_)) {
                            self.open_rows(field, open);
                        }
                    }
                }
            },
            _ => {}
        }
    }

    /// The open form of the body of `fields` when they are a row's.
    fn opened(
        &self,
        fields: &Map<String, Value>,
        open: fn(&Forms, &Name, &[u8]) -> Option<Value>,
    ) -> Option<Value> {
        let parts = if fields.contains_key("readers") { 5 } else { 4 };
        if fields.len() != parts || !fields.contains_key("place") || !fields.contains_key("stamp") {
            return None;
        }
        let kind = Name::parse(fields.get("kind")?.as_str()?).ok()?;
        if !self.kinds.contains_key(&kind) {
            return None;
        }
        let items = fields.get("body")?.as_array()?;
        let mut body = Vec::with_capacity(items.len());
        for n in items {
            body.push(u8::try_from(n.as_u64()?).ok()?);
        }
        open(self, &kind, &body)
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
        self.args_in_view(verb, text, from_input, false)
    }

    /// [`Forms::args`] with the model view requested by the caller.
    pub fn model_args(
        &self,
        verb: &Name,
        text: &str,
        from_input: Option<&str>,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        self.args_in_view(verb, text, from_input, true)
    }

    pub(crate) fn args_in_view(
        &self,
        verb: &Name,
        text: &str,
        from_input: Option<&str>,
        model: bool,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        let (pair, wire) = self.verb_forms(verb)?;
        let form = &pair.0;
        if self.bytes.contains(form) {
            return Some(raw_bytes(text).map_err(|why| NotTheForm {
                verb: verb.clone(),
                form: form.clone(),
                why,
                wants: None,
            }));
        }
        let Some(typed) = self.typed.get(form) else {
            return self.declared_args(verb, form, text, from_input);
        };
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
        if let Err(refused) = self.questions_written_out(verb, &mut value, model) {
            return Some(Err(refused));
        }
        if model
            && verb.as_str() == "codemode.execute"
            && let Some(fields) = value.as_object_mut()
        {
            fields.entry("model_ids").or_insert(Value::Bool(true));
        }
        let taken = typed
            .take(&self.model, &value)
            .or_else(|first| {
                if from_input.is_none() {
                    return Err(first);
                }
                match as_bytes_field(value.clone(), from_input) {
                    Some(value) => typed
                        .take(&self.model, &value)
                        .map_err(|again| if again.unknown { again } else { first }),
                    None => Err(first),
                }
            })
            .map_err(|not| refused(not.why, not.at));
        // A field the form does not have would be dropped unread: the call is refused by its name, with the fields
        // the form takes there.
        let bytes = stray_or_bytes(verb, form, &value, typed.fields(), taken);
        Some(match wire {
            Wire::Postcard => bytes,
            Wire::Json => bytes.and_then(|postcard| typed_wire_json(verb, form, typed, &postcard)),
        })
    }

    fn declared_args(
        &self,
        verb: &Name,
        form: &Name,
        text: &str,
        from_input: Option<&str>,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        let registry = self.declared.read().unwrap();
        let value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(err) => return registry.args(verb, form, Err(err)),
        };
        let first = registry.args(verb, form, Ok(value.clone()))?;
        let Err(err) = first else {
            return Some(first);
        };
        Some(
            as_bytes_field(value, from_input)
                .and_then(|converted| registry.args(verb, form, Ok(converted)))
                .and_then(Result::ok)
                .ok_or(err),
        )
    }

    /// A done call's output as the JSON of `verb`'s output form, when this host reads that form; each row it holds
    /// with its body in its kind's open form.
    pub fn output(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        self.output_in_view(verb, bytes, false)
    }

    /// [`Forms::output`] as a model reads it: each id and each whole place that has a short reference
    /// ([`Forms::with_model_ids`], [`Forms::with_model_places`]) shown as that reference, in the bodies of opened
    /// rows too. All else, words that spell an id or a reference among it, is what [`Forms::output`] gives.
    pub fn model_output(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        self.output_in_view(verb, bytes, !self.model.is_empty())
    }

    fn output_in_view(&self, verb: &Name, bytes: &[u8], model: bool) -> Option<Value> {
        let (pair, wire) = self.verb_forms(verb)?;
        let form = &pair.1;
        if self.bytes.contains(form) {
            return Some(Value::String(core_base::hex::encode(bytes)));
        }
        if let Some(typed) = self.typed.get(form) {
            return match wire {
                Wire::Postcard => self.typed_output(verb, typed, bytes, model),
                Wire::Json => self.sandboxed_typed_output(verb, form, typed, bytes, model),
            };
        }
        self.declared.read().unwrap().output(verb, form, bytes)
    }

    fn sandboxed_typed_output(
        &self,
        verb: &Name,
        form: &Name,
        typed: &Typed,
        bytes: &[u8],
        model: bool,
    ) -> Option<Value> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let taken = typed
            .take(&ModelIds::default(), &value)
            .map_err(|not| refused_form(verb, form, not.why, not.at));
        let postcard = stray_or_bytes(verb, form, &value, typed.fields(), taken).ok()?;
        self.typed_output(verb, typed, &postcard, model)
    }

    fn typed_output(&self, verb: &Name, typed: &Typed, bytes: &[u8], model: bool) -> Option<Value> {
        let mut value = if model {
            (typed.to_model)(bytes, &self.model)?
        } else {
            (typed.to_text)(bytes).ok()?
        };
        let sources = view_sources::has_sources(verb);
        if sources {
            let shown = if model {
                Forms::model_output
            } else {
                Forms::output
            };
            self.show_sources(verb, &mut value, shown);
        }
        if sources || typed.may_contain_rows() {
            let open = if model {
                Forms::open_body_for_model
            } else {
                Forms::open_body
            };
            self.open_rows(&mut value, open);
        }
        Some(value)
    }

    pub(crate) fn typed_model_output(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        let (pair, _) = self.verb_forms(verb)?;
        if self.bytes.contains(&pair.1) {
            return None;
        }
        self.model_output(verb, bytes)
    }

    /// The place a call is made at, read from the JSON beside the call's arguments as a place inside a form is read:
    /// the object, or the short reference of it or of its ids.
    pub(crate) fn outer_place(&self, mut value: Value) -> Result<Place, String> {
        let unknown = self.model.write_out::<Place>(&mut value)?;
        Place::deserialize(&value).map_err(|e| said(&e.to_string(), &value, unknown).0)
    }

    /// Every verb with two typed forms, walked or declared, in ascending verb name.
    pub fn rpc_bindings(&self) -> Vec<RpcFormBinding> {
        let extra: Vec<_> = self
            .declared
            .read()
            .unwrap()
            .verbs
            .keys()
            .cloned()
            .collect();
        let mut bindings: Vec<_> = self
            .verbs
            .keys()
            .chain(&extra)
            .filter_map(|verb| self.rpc_binding(verb))
            .collect();
        if !extra.is_empty() {
            bindings.sort_unstable_by(|a, b| a.verb.cmp(&b.verb));
        }
        bindings
    }

    fn sandbox_rpc(&self, verb: &Name) -> Option<(Name, Name)> {
        let registry = self.declared.read().unwrap();
        let pair = registry.verbs.get(verb)?;
        let known = |form: &Name| {
            !self.bytes.contains(form)
                && (self.typed.contains_key(form) || registry.shapes.contains_key(form))
        };
        (known(&pair.0) && known(&pair.1)).then(|| pair.clone())
    }

    /// The same eligibility rule for discovery and calls. Only discovery owns schemas.
    fn rpc_forms(&self, verb: &Name) -> Option<RpcForms<'_>> {
        let (input, output) = self.verbs.get(verb)?;
        if self.bytes.contains(input) || self.bytes.contains(output) {
            return None;
        }
        Some(RpcForms {
            input,
            output,
            input_form: self.typed.get(input)?,
            output_form: self.typed.get(output)?,
        })
    }

    /// The projected binding of `verb`, or `None` when [`Self::rpc_bindings`] would not emit it.
    pub fn rpc_binding(&self, verb: &Name) -> Option<RpcFormBinding> {
        let Some(binding) = self.rpc_forms(verb) else {
            let (input, output) = self.sandbox_rpc(verb)?;
            return Some(RpcFormBinding {
                verb: verb.clone(),
                input_schema: self.schema(&input)?,
                output_schema: self.schema(&output)?,
                input,
                output,
            });
        };
        Some(RpcFormBinding {
            verb: verb.clone(),
            input: binding.input.clone(),
            output: binding.output.clone(),
            input_schema: binding.input_form.fields().clone(),
            output_schema: binding.output_form.fields().clone(),
        })
    }

    /// Wire bytes of `args` as `verb`'s typed input. `None`: that verb does not project.
    /// A refused conversion or a stray field is `Some(Err)`. No bytes-field convenience.
    pub fn rpc_request_bytes(
        &self,
        verb: &Name,
        mut args: Value,
    ) -> Option<Result<Vec<u8>, NotTheForm>> {
        let input;
        let (form, typed, wire) = if let Some(binding) = self.rpc_forms(verb) {
            (binding.input, binding.input_form, Wire::Postcard)
        } else {
            input = self.sandbox_rpc(verb)?.0;
            let Some(typed) = self.typed.get(&input) else {
                return self.declared.read().unwrap().args(verb, &input, Ok(args));
            };
            (&input, typed, Wire::Json)
        };
        canonical_setting_key(verb, &mut args);
        if let Err(refused) = self.questions_written_out(verb, &mut args, false) {
            return Some(Err(refused));
        }
        let schema = typed.fields();
        let taken = typed
            .take(&self.model, &args)
            .map_err(|not| refused_form(verb, form, not.why, not.at));
        let bytes = stray_or_bytes(verb, form, &args, schema, taken);
        Some(match wire {
            Wire::Postcard => bytes,
            Wire::Json => bytes.and_then(|postcard| typed_wire_json(verb, form, typed, &postcard)),
        })
    }

    /// JSON of `verb`'s typed output for `bytes`, rows opened as [`Forms::output`] opens them.
    /// `None`: the verb does not project, or the bytes are not that form. No hex fallback.
    pub fn rpc_result_value(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        if let Some(binding) = self.rpc_forms(verb) {
            return self.typed_output(verb, binding.output_form, bytes, false);
        }
        self.sandbox_rpc(verb)?;
        self.output(verb, bytes)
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

/// Re-encode validated postcard bytes of a walked form as canonical UTF-8 JSON for a sandboxed guest.
fn typed_wire_json(
    verb: &Name,
    form: &Name,
    typed: &Typed,
    postcard: &[u8],
) -> Result<Vec<u8>, NotTheForm> {
    let canonical = (typed.to_text)(postcard)
        .map_err(|why| refused_form(verb, form, why, (String::new(), typed.fields().clone())))?;
    serde_json::to_vec(&canonical).map_err(|e| {
        refused_form(
            verb,
            form,
            e.to_string(),
            (String::new(), typed.fields().clone()),
        )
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
        let wrote = |quoted: &str| {
            rest.strip_prefix(quoted)
                .is_some_and(|after| after.starts_with(", "))
        };
        let mut fits: Vec<(&str, String)> = all
            .iter()
            .filter_map(|(path, value)| Some((path.as_str(), quoted(value)?)))
            .filter(|(_, quoted)| wrote(quoted))
            .collect();
        if fits.is_empty() && !head.starts_with("unknown") {
            // No value is shown so: it is a map's key that the form refused, and it stands at its map.
            fits = all
                .iter()
                .filter_map(|(path, value)| Some((path.as_str(), value.as_object()?)))
                .flat_map(|(path, fields)| fields.keys().map(move |key| (path, key)))
                .map(|(path, key)| (path, serde::de::Unexpected::Str(key).to_string()))
                .filter(|(_, quoted)| wrote(quoted))
                .collect();
        }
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
    use serde_json::json;

    fn forms() -> Forms {
        Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[])
    }

    #[test]
    fn up4_fix_hold_sandboxed_verb_with_walked_forms_uses_json_wire_not_postcard() {
        use core_pack_api::{ContentHash, VerbDecl, Version};

        #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
        struct WalkedRecord {
            id: Id,
            data: Vec<u8>,
        }

        const UNIT_IN: Name = Name::new("example.walked_unit");
        const COUNT_OUT: Name = Name::new("example.walked_u64");
        const RECORD_FORM: Name = Name::new("example.walked_record");
        const SANDBOX_PING: Name = Name::new("example.sandbox_ping");
        const SANDBOX_ECHO: Name = Name::new("example.sandbox_echo");
        const COMPILED_PING: Name = Name::new("example.compiled_ping");

        let target = Id::from_stored(&[1; 33]).unwrap();
        let mut compiled = Declaration::new(Name::new("compiled"), Version::new(1, 0, 0));
        compiled.body = BodyForm::Compiled;
        compiled
            .verbs
            .push(VerbDecl::read(COMPILED_PING, UNIT_IN, COUNT_OUT));

        let core = core_gate::tables::core_decl().unwrap();
        let forms = Forms::of(
            &core,
            &[compiled],
            &[|w| {
                w.form::<()>(UNIT_IN);
                w.form::<u64>(COUNT_OUT);
                w.form::<WalkedRecord>(RECORD_FORM);
            }],
        )
        .with_model_ids(
            Arc::new(move |text| (text == "m1").then_some(target)),
            Arc::new(move |id| (id == target).then(|| "m1".to_string())),
        );

        let mut sandboxed = Declaration::new(Name::new("sandboxed"), Version::new(1, 0, 0));
        sandboxed.body = BodyForm::Sandboxed {
            code: ContentHash::of(b"finish(42)"),
        };
        sandboxed
            .verbs
            .push(VerbDecl::read(SANDBOX_PING, UNIT_IN, COUNT_OUT));
        sandboxed
            .verbs
            .push(VerbDecl::read(SANDBOX_ECHO, RECORD_FORM, RECORD_FORM));
        forms.register_declaration(&sandboxed);

        // Sandboxed unit input encodes to UTF-8 JSON "null", never 0-byte postcard.
        assert_eq!(
            forms.args(&SANDBOX_PING, "null", None),
            Some(Ok(b"null".to_vec()))
        );
        assert_eq!(
            forms.rpc_request_bytes(&SANDBOX_PING, Value::Null),
            Some(Ok(b"null".to_vec()))
        );
        assert!(forms.args(&SANDBOX_PING, "123", None).unwrap().is_err());

        // Sandboxed u64 output parses UTF-8 JSON "42" as 42, never postcard byte '4' (52).
        assert_eq!(forms.output(&SANDBOX_PING, b"42"), Some(json!(42)));
        assert_eq!(forms.model_output(&SANDBOX_PING, b"42"), Some(json!(42)));
        assert_eq!(
            forms.rpc_result_value(&SANDBOX_PING, b"42"),
            Some(json!(42))
        );
        for bad in [b"".as_slice(), b"not json", b"\"42\""] {
            assert_eq!(forms.output(&SANDBOX_PING, bad), None);
            assert_eq!(forms.model_output(&SANDBOX_PING, bad), None);
            assert_eq!(forms.rpc_result_value(&SANDBOX_PING, bad), None);
        }

        // Sandboxed walked struct: short model IDs expand to canonical full-ID UTF-8 JSON,
        // from_input converts bytes fields, stray fields are refused, and model_output projects short IDs.
        let full_json = json!({"id": target, "data": [1, 2]});
        let short_json = json!({"id": "m1", "data": [1, 2]});
        let args_wire = forms
            .args(&SANDBOX_ECHO, &short_json.to_string(), None)
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&args_wire).unwrap(),
            full_json
        );
        let model_args_wire = forms
            .model_args(&SANDBOX_ECHO, &short_json.to_string(), None)
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&model_args_wire).unwrap(),
            full_json
        );
        let rpc_wire = forms
            .rpc_request_bytes(&SANDBOX_ECHO, short_json.clone())
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&rpc_wire).unwrap(),
            full_json
        );

        let from_stdin_wire = forms
            .args(
                &SANDBOX_ECHO,
                &json!({"id": "m1", "data": "hi"}).to_string(),
                Some("data"),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&from_stdin_wire).unwrap(),
            json!({"id": target, "data": [104, 105]})
        );

        let stray = json!({"id": target, "data": [], "extra": 1});
        let stray_err = forms
            .args(&SANDBOX_ECHO, &stray.to_string(), None)
            .unwrap()
            .unwrap_err();
        assert!(
            stray_err.why.contains("unknown field `extra`"),
            "{stray_err}"
        );
        let rpc_stray_err = forms
            .rpc_request_bytes(&SANDBOX_ECHO, stray.clone())
            .unwrap()
            .unwrap_err();
        assert!(
            rpc_stray_err.why.contains("unknown field `extra`"),
            "{rpc_stray_err}"
        );

        assert_eq!(
            forms.output(&SANDBOX_ECHO, &args_wire),
            Some(full_json.clone())
        );
        assert_eq!(
            forms.rpc_result_value(&SANDBOX_ECHO, &args_wire),
            Some(full_json)
        );
        assert_eq!(
            forms.model_output(&SANDBOX_ECHO, &args_wire),
            Some(short_json.clone())
        );

        // Invalid guest outputs (stray field, unexpanded short ref, raw postcard) return None.
        let stray_bytes = serde_json::to_vec(&stray).unwrap();
        let short_bytes = serde_json::to_vec(&short_json).unwrap();
        let raw_postcard = postcard::to_allocvec(&WalkedRecord {
            id: target,
            data: vec![1, 2],
        })
        .unwrap();
        for bad in [&stray_bytes, &short_bytes, &raw_postcard] {
            assert_eq!(forms.output(&SANDBOX_ECHO, bad), None);
            assert_eq!(forms.model_output(&SANDBOX_ECHO, bad), None);
            assert_eq!(forms.rpc_result_value(&SANDBOX_ECHO, bad), None);
        }

        // Compiled verbs using the exact same walked forms stay binary postcard.
        assert_eq!(
            forms.args(&COMPILED_PING, "null", None),
            Some(Ok(Vec::new()))
        );
        assert_eq!(
            forms.rpc_request_bytes(&COMPILED_PING, Value::Null),
            Some(Ok(Vec::new()))
        );
        let postcard_42 = postcard::to_allocvec(&42u64).unwrap();
        assert_eq!(forms.output(&COMPILED_PING, &postcard_42), Some(json!(42)));
        assert_eq!(
            forms.rpc_result_value(&COMPILED_PING, &postcard_42),
            Some(json!(42))
        );
        assert_eq!(forms.output(&COMPILED_PING, b"42"), Some(json!(52)));
    }

    #[test]
    fn up4_fix_hold_declared_map_with_bare_oneof_keys_accepts_plain_keys_and_publishes_schema() {
        use core_pack_api::{ContentHash, FieldDecl, FormDecl, FormShape as S, VerbDecl, Version};

        const TALLY: Name = Name::new("example.tally");
        const MIXED: Name = Name::new("example.mixed_tally");
        const COLOR: Name = Name::new("example.color");
        const COUNTS: Name = Name::new("example.counts");
        const MIXED_KEY: Name = Name::new("example.mixed_key");
        const MIXED_MAP: Name = Name::new("example.mixed_map");
        let field = |name: &str, shape| FieldDecl {
            name: name.into(),
            shape,
        };
        let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
        pack.body = BodyForm::Sandboxed {
            code: ContentHash::of(b"finish(JSON.parse(input))"),
        };
        pack.verbs.push(VerbDecl::read(TALLY, COUNTS, COUNTS));
        pack.verbs.push(VerbDecl::read(MIXED, MIXED_MAP, MIXED_MAP));
        pack.forms = vec![
            FormDecl {
                name: COLOR,
                shape: S::OneOf(vec![field("Red", S::Nothing), field("Blue", S::Nothing)]),
            },
            FormDecl {
                name: COUNTS,
                shape: S::Map {
                    key: Box::new(S::Form(COLOR)),
                    value: Box::new(S::U32),
                },
            },
            FormDecl {
                name: MIXED_KEY,
                shape: S::OneOf(vec![field("Red", S::Nothing), field("Custom", S::U32)]),
            },
            FormDecl {
                name: MIXED_MAP,
                shape: S::Map {
                    key: Box::new(S::Form(MIXED_KEY)),
                    value: Box::new(S::U32),
                },
            },
        ];

        let core = core_gate::tables::core_decl().unwrap();
        let forms = Forms::of(&core, &[pack], &[]);

        let schema = forms.schema(&COUNTS).unwrap();
        assert_eq!(schema["propertyNames"]["enum"], json!(["Red", "Blue"]));
        assert_eq!(schema["additionalProperties"]["type"], json!("integer"));

        let good = json!({"Red": 1, "Blue": 2});
        let bytes = serde_json::to_vec(&good).unwrap();
        assert_eq!(
            forms.args(&TALLY, &good.to_string(), None),
            Some(Ok(bytes.clone()))
        );
        assert_eq!(
            forms.rpc_request_bytes(&TALLY, good.clone()),
            Some(Ok(bytes.clone()))
        );
        assert_eq!(forms.output(&TALLY, &bytes), Some(good.clone()));
        assert_eq!(forms.rpc_result_value(&TALLY, &bytes), Some(good));

        for bad in [r#"{"Green":1}"#, r#"{"\"Red\"":1}"#] {
            let err = forms.args(&TALLY, bad, None).unwrap().unwrap_err();
            assert_eq!((err.verb, err.form), (TALLY, COUNTS));
            assert_eq!(forms.output(&TALLY, bad.as_bytes()), None);
        }

        // Mixed OneOf key: bare cases accept plain keys, non-bare cases accept JSON objects,
        // double-quoted bare cases are still refused, and schema omits propertyNames.
        assert!(
            forms
                .schema(&MIXED_MAP)
                .unwrap()
                .get("propertyNames")
                .is_none()
        );
        let mixed_good = json!({"Red": 1, "{\"Custom\":7}": 2});
        let mixed_bytes = serde_json::to_vec(&mixed_good).unwrap();
        assert_eq!(
            forms.args(&MIXED, &mixed_good.to_string(), None),
            Some(Ok(mixed_bytes.clone()))
        );
        assert_eq!(forms.output(&MIXED, &mixed_bytes), Some(mixed_good));
        for bad in [r#"{"Green":1}"#, r#"{"\"Red\"":1}"#] {
            assert!(forms.args(&MIXED, bad, None).unwrap().is_err());
            assert_eq!(forms.output(&MIXED, bad.as_bytes()), None);
        }
    }

    #[test]
    fn up4_fix_hold_declared_bytes_field_honors_from_input_and_rejects_without() {
        use core_pack_api::{ContentHash, FieldDecl, FormDecl, FormShape as S, VerbDecl, Version};

        const UPLOAD: Name = Name::new("example.upload");
        const PAYLOAD: Name = Name::new("example.payload");
        let field = |name: &str, shape| FieldDecl {
            name: name.into(),
            shape,
        };
        let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
        pack.body = BodyForm::Sandboxed {
            code: ContentHash::of(b"finish(null)"),
        };
        pack.verbs.push(VerbDecl::read(UPLOAD, PAYLOAD, PAYLOAD));
        pack.forms = vec![FormDecl {
            name: PAYLOAD,
            shape: S::Record(vec![
                field("data", S::Bytes),
                field("label", S::Optional(Box::new(S::Text))),
            ]),
        }];

        let core = core_gate::tables::core_decl().unwrap();
        let forms = Forms::of(&core, &[pack], &[]);

        let converted = forms
            .args(&UPLOAD, r#"{"data":"hi"}"#, Some("data"))
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&converted).unwrap(),
            json!({"data": [104, 105]})
        );
        let model_converted = forms
            .model_args(&UPLOAD, r#"{"data":"hi"}"#, Some("data"))
            .unwrap()
            .unwrap();
        assert_eq!(model_converted, converted);

        let refused = forms
            .args(&UPLOAD, r#"{"data":"hi"}"#, None)
            .unwrap()
            .unwrap_err();
        assert_eq!((&refused.verb, &refused.form), (&UPLOAD, &PAYLOAD));
        assert!(
            refused.why.contains("expected an array"),
            "unexpected refusal: {refused}"
        );

        let wrong_field = forms
            .args(&UPLOAD, r#"{"data":"hi","label":"note"}"#, Some("label"))
            .unwrap()
            .unwrap_err();
        assert!(
            wrong_field.why.contains("expected an array"),
            "unexpected refusal: {wrong_field}"
        );

        let text_from_stdin = forms
            .args(
                &UPLOAD,
                r#"{"data":[104,105],"label":"note"}"#,
                Some("label"),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&text_from_stdin).unwrap(),
            json!({"data": [104, 105], "label": "note"})
        );
    }

    #[test]
    fn up4_declared_form_shapes_produce_schemas_validate_json_and_roundtrip() {
        use core_pack_api::{ContentHash, FieldDecl, FormDecl, FormShape as S, VerbDecl, Version};

        const ECHO: Name = Name::new("example.echo");
        const FORM: Name = Name::new("example.message");
        const CHOICE: Name = Name::new("example.choice");
        let field = |name: &str, shape| FieldDecl {
            name: name.into(),
            shape,
        };
        let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
        pack.body = BodyForm::Sandboxed {
            code: ContentHash::of(b"finish(JSON.parse(input))"),
        };
        pack.verbs.push(VerbDecl::read(ECHO, FORM, FORM));
        pack.forms = vec![
            FormDecl {
                name: FORM,
                shape: S::Record(vec![
                    field("pair", S::Tuple(vec![S::U8, S::Bool])),
                    field(
                        "items",
                        S::Map {
                            key: Box::new(S::Text),
                            value: Box::new(S::List(Box::new(S::Form(CHOICE)))),
                        },
                    ),
                    field("next", S::Optional(Box::new(S::Form(FORM)))),
                ]),
            },
            FormDecl {
                name: CHOICE,
                shape: S::OneOf(vec![field("Empty", S::Nothing), field("Data", S::Bytes)]),
            },
        ];
        let core = core_gate::tables::core_decl().unwrap();
        let forms = Forms::of(&core, std::slice::from_ref(&pack), &[]);
        let schema = forms.schema(&FORM).unwrap();
        assert_eq!(schema["required"], json!(["pair", "items"]));
        assert_eq!(
            schema["properties"]["pair"]["prefixItems"][0]["maximum"],
            255
        );
        let choices = &schema["properties"]["items"]["additionalProperties"]["items"]["oneOf"];
        assert_eq!(choices[0]["enum"], json!(["Empty"]));
        let binding = forms.rpc_binding(&ECHO).unwrap();
        assert_eq!(binding.input_schema, schema);
        assert!(forms.rpc_bindings().contains(&binding));

        let call = json!({"pair":[255,true], "items":{"a":["Empty", {"Data":[0,255]}]}});
        let bytes = serde_json::to_vec(&call).unwrap();
        let pretty = serde_json::to_string_pretty(&call).unwrap();
        assert_eq!(forms.args(&ECHO, &pretty, None), Some(Ok(bytes.clone())));
        assert_eq!(
            forms.model_args(&ECHO, &pretty, None),
            Some(Ok(bytes.clone()))
        );
        assert_eq!(
            forms.rpc_request_bytes(&ECHO, call.clone()),
            Some(Ok(bytes.clone()))
        );
        assert_eq!(forms.output(&ECHO, &bytes), Some(call.clone()));
        assert_eq!(forms.model_output(&ECHO, &bytes), Some(call.clone()));
        assert_eq!(forms.rpc_result_value(&ECHO, &bytes), Some(call.clone()));
        assert!(forms.output(&ECHO, b"not json").is_none());
        for bad in [
            json!({"items":{}}),
            json!({"pair":[-1,true], "items":{}}),
            json!({"pair":[0,1], "items":{}}),
            json!({"pair":[0,true], "items":{"a":[{"Data":[256]}]}}),
            json!({"pair":[0,true], "items":{}, "next":{"pair":[1,false],"items":{},"extra":1}}),
        ] {
            let not = forms
                .args(&ECHO, &bad.to_string(), None)
                .unwrap()
                .unwrap_err();
            assert_eq!((not.verb, not.form), (ECHO, FORM));
        }
        for reference in [FORM, Name::new("example.missing")] {
            pack.forms[0].shape = S::Form(reference);
            forms.register_declaration(&pack);
            assert!(forms.schema(&FORM).is_some());
            assert!(forms.args(&ECHO, "null", None).unwrap().is_err());
        }
    }

    #[test]
    fn up4_model_args_preserves_explicit_model_ids_false_and_defaults_when_omitted() {
        use core_pack_api::{FormDecl, FormShape, VerbDecl, Version};

        #[derive(serde::Serialize, serde::Deserialize)]
        struct Execute {
            #[serde(default)]
            model_ids: bool,
        }
        const EXECUTE: Name = Name::new("codemode.execute");
        const INPUT: Name = Name::new("codemode.input");
        let mut pack = Declaration::new(Name::new("codemode"), Version::new(1, 0, 0));
        pack.body = BodyForm::Compiled;
        pack.verbs.push(VerbDecl::read(EXECUTE, INPUT, INPUT));
        // A declared shape cannot replace the walked Rust form.
        pack.forms.push(FormDecl {
            name: INPUT,
            shape: FormShape::Text,
        });
        let forms = Forms::of(&pack, &[], &[|forms| forms.form::<Execute>(INPUT)]);
        let flag = |text| {
            let bytes = forms.model_args(&EXECUTE, text, None).unwrap().unwrap();
            postcard::from_bytes::<Execute>(&bytes).unwrap().model_ids
        };
        assert!(!flag(r#"{"model_ids":false}"#));
        assert!(flag("{}"));
    }

    #[test]
    fn the_row_walk_is_reserved_for_rows_and_open_shapes() {
        use core_gate_bodies::core_body::part_a::{memory, pack};
        use core_gate_bodies::core_body::part_b::grant;
        use core_rows::store::Row;

        let mut forms = forms();
        pack_notes::forms(&mut forms);
        for verb in [pack::LIST_VERBS, grant::SHOW] {
            let output = forms.rpc_forms(&verb).unwrap().output_form;
            assert!(!output.may_contain_rows(), "{verb}: {}", output.fields());
        }
        let notes = &forms.typed[&pack_notes::forms::names::NOTES];
        assert!(!notes.may_contain_rows(), "{}", notes.fields());
        for verb in [memory::READ_BY_KIND, memory::READ_ROW] {
            let output = forms.rpc_forms(&verb).unwrap().output_form;
            assert!(output.may_contain_rows(), "{verb}");
        }
        for schema in [
            crate::shape::schema::<Row>(),
            crate::shape::schema::<memory::SeenRow>(),
            crate::shape::schema::<Value>(),
            crate::shape::schema::<BTreeMap<String, Value>>(),
            json!({"type":"array", "items":true}),
            json!({"type":"object", "additionalProperties":true}),
        ] {
            assert!(may_contain_rows(&schema), "{schema}");
        }
    }

    #[test]
    fn rpc_conversion_does_not_load_the_opposite_schema() {
        use core_gate_bodies::core_body::part_a::pack::LIST_VERBS;
        use core_gate_bodies::core_body::part_b::grant::SHOW;
        let forms = forms();
        forms
            .rpc_request_bytes(&SHOW, Value::Null)
            .unwrap()
            .unwrap();
        assert!(
            forms
                .rpc_forms(&SHOW)
                .unwrap()
                .output_form
                .read
                .get()
                .is_none()
        );
        forms.rpc_result_value(&LIST_VERBS, &[0]).unwrap();
        assert!(
            forms
                .rpc_forms(&LIST_VERBS)
                .unwrap()
                .input_form
                .read
                .get()
                .is_none()
        );
    }

    #[test]
    fn all_three_outputs_match_the_full_walk_with_and_without_rows() {
        use core_gate_bodies::core_body::part_a::memory::{READ_BY_KIND, SeenRow};
        use core_gate_bodies::core_body::part_b::grant::{SHOW, Shown};
        use core_grant::{Giver, Grant, GrantId, GrantKind, GrantState, Holder, Reach};
        use core_rows::memory::{EntityId, Writer, WriterClass, edge_key};
        use core_rows::store::Row;
        use proofs_host::models::{encode, id, stamp};

        let forms = forms().with_model_ids(
            Arc::new(|_| None),
            Arc::new(|key| (key == id("writer")).then(|| "p1".to_string())),
        );
        let place = Place::whole_world(id("world"));
        let edge = EdgeBody {
            from: EntityId(id("from")),
            to: EntityId(id("to")),
            relation: Name::new("home.links"),
            weight: 1.0,
            level: 0,
            writer: Writer {
                id: id("writer"),
                class: WriterClass::Human,
            },
        };
        let row = Row::new(TABLE_EDGE, place, stamp("edge"), encode(&edge));
        let seen = vec![SeenRow {
            key: edge_key(edge.from, edge.to, &edge.relation),
            version: row.version(),
            row,
        }];
        let grant = Grant::new(
            GrantId(id("grant")),
            Holder::person(id("writer")),
            None,
            [core_grant::powers::READ].into(),
            Reach::At(place),
            Giver::Root,
            None,
            GrantKind::Ordinary,
        );
        let shown = Shown {
            grants: vec![(grant, GrantState::Standing)],
            ends: vec![],
            openings: vec![],
        };
        for (verb, bytes) in [(READ_BY_KIND, encode(&seen)), (SHOW, encode(&shown))] {
            let typed = forms.rpc_forms(&verb).unwrap().output_form;
            let mut plain = (typed.to_text)(&bytes).unwrap();
            let mut short = (typed.to_model)(&bytes, &forms.model).unwrap();
            forms.open_rows(&mut plain, Forms::open_body);
            forms.open_rows(&mut short, Forms::open_body_for_model);
            if verb == READ_BY_KIND {
                assert_eq!(plain[0]["row"]["body"], json!(edge));
            }
            assert_ne!(plain, short);
            let json = |value| serde_json::to_vec(&value).unwrap();
            let expected = json(plain);
            assert_eq!(json(forms.output(&verb, &bytes).unwrap()), expected);
            assert_eq!(
                json(forms.rpc_result_value(&verb, &bytes).unwrap()),
                expected
            );
            assert_eq!(
                json(forms.model_output(&verb, &bytes).unwrap()),
                json(short)
            );
        }
    }

    #[test]
    fn oauth_forms_have_the_same_json_on_both_doors() {
        use core_base::fingerprint::Purpose;
        use core_gate::core_body::part_b::oauth::*;
        let forms = forms();
        let person = Id::of(Purpose::new("test.person"), &[b"p"]);
        let project = Id::of(Purpose::new("test.project"), &[b"g"]);
        let selection = json!({"person":person, "projects":[project], "length":"30d"});
        let mut approval = selection.clone();
        approval["request"] = json!("request");
        for (verb, args) in [
            (LIST, Value::Null),
            (APPROVE, approval),
            (DENY, json!({"request":"request"})),
            (
                UPDATE,
                json!({"connection":"c","projects":[project],"length":"7d"}),
            ),
            (REVOKE, json!({"connection":"c"})),
            (ROTATE, json!({"connection":"c"})),
            (CODE, selection.clone()),
        ] {
            let bytes = forms
                .rpc_request_bytes(&verb, args.clone())
                .unwrap()
                .unwrap_or_else(|e| panic!("{verb}: {e}"));
            let unix = forms
                .args(&verb, &args.to_string(), None)
                .unwrap()
                .unwrap_or_else(|e| panic!("{verb}: {e}"));
            assert_eq!(bytes, unix);
            if [DENY, UPDATE, REVOKE, ROTATE].contains(&verb) {
                assert_eq!(forms.rpc_result_value(&verb, &[]), Some(Value::Null));
            }
        }
        let mut bad = selection;
        bad["length"] = json!("forever");
        assert!(forms.rpc_request_bytes(&CODE, bad).unwrap().is_err());
        let code = Issued {
            code: "shown-once".into(),
            ends_at: 1_800_000_000_000,
        };
        assert_eq!(
            forms.rpc_result_value(&CODE, &postcard::to_allocvec(&code).unwrap()),
            Some(json!({"code":"shown-once","ends_at":1_800_000_000_000u64}))
        );
        let link = postcard::to_allocvec(&"c").unwrap();
        assert_eq!(
            forms.rpc_result_value(&APPROVE, &link),
            Some(json!({"connection":"c"}))
        );
        let empty = postcard::to_allocvec(&(
            None::<String>,
            Vec::<()>::new(),
            Vec::<()>::new(),
            vec![project],
        ))
        .unwrap();
        assert_eq!(
            forms.rpc_result_value(&LIST, &empty),
            Some(json!({
                "endpoint":null,"connections":[],"requests":[],"locked":[project]
            }))
        );
    }

    /// Every verb of the core names forms the host reads, and each has the schema of its type.
    #[test]
    fn every_core_verb_has_its_forms_at_the_door() {
        let forms = forms();
        let core = core_gate::tables::core_decl().unwrap();
        let named = core
            .verbs
            .iter()
            .flat_map(|verb| [&verb.input, &verb.output]);
        let unread: Vec<&Name> = named
            .filter(|form| !forms.typed.contains_key(*form) && !forms.bytes.contains(*form))
            .collect();
        assert!(unread.is_empty(), "{unread:?}");
        assert!(forms.typed.keys().all(|name| forms.schema(name).is_some()));
        let give = forms.schema(&Name::new("grant.give")).unwrap();
        assert!(
            ["holder", "powers", "reach"]
                .iter()
                .all(|field| give["properties"].get(field).is_some()),
            "{give}"
        );
        assert!(
            give["required"]
                .as_array()
                .unwrap()
                .contains(&json!("holder")),
            "{give}"
        );
    }

    /// The place beside a call is read as a place inside a form is: its reference, its object with the references of its
    /// ids, or its object.
    #[test]
    fn the_place_beside_a_call_takes_what_a_place_inside_a_form_takes() {
        let world = Id::from_stored(&[1; 33]).unwrap();
        let place = Place::whole_world(world);
        let bound = forms().with_model_ids(
            Arc::new(move |text| (text == "m1").then_some(world)),
            Arc::new(|_| None),
        );
        let bound = bound.with_model_places(
            Arc::new(move |text| (text == "sp1").then_some(place)),
            Arc::new(|_| None),
        );
        let whole = json!(place);
        let mut of_ids = whole.clone();
        of_ids["world"] = json!("m1");
        let mut unknown = of_ids.clone();
        unknown["facet"] = json!({"One": "m2"});
        let no_place = "invalid type: string, expected struct Place";
        for (forms, written, read) in [
            (&bound, json!("sp1"), Ok(place)),
            (&bound, of_ids, Ok(place)),
            (&bound, whole.clone(), Ok(place)),
            (&forms(), whole, Ok(place)),
            (&bound, json!("sp2"), Err("unknown reference `sp2`")),
            (&bound, json!("m1"), Err(no_place)),
            (&forms(), json!("sp1"), Err(no_place)),
            (
                &bound,
                unknown,
                Err("the field facet.One: unknown reference `m2`"),
            ),
        ] {
            assert_eq!(forms.outer_place(written), read.map_err(str::to_owned));
        }
    }

    /// `memory.edit_document` takes a splice, or the whole text at a pin, and tells which it was short of.
    #[test]
    fn the_edit_of_a_document_takes_a_splice_or_a_whole_replace() {
        use core_gate_bodies::core_body::part_a::memory_edit::DocumentEditForm;
        use core_rows::document::{OpId, Version};
        use core_rows::memory::{EntityId, Source::Observed};
        let forms = forms();
        let (entity, pin) = (EntityId::of(&[b"note"]), OpId::of(&[b"op"]));
        let edit = |more: Value| {
            let mut call = json!({"entity": entity, "source": "Observed", "written_from": []});
            call.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let bytes = forms
                .args(&Name::new("memory.edit_document"), &call.to_string(), None)
                .unwrap();
            bytes
                .map(|bytes| postcard::from_bytes::<DocumentEditForm>(&bytes).unwrap())
                .map_err(|refused| refused.to_string())
        };
        let replace = |at| {
            Ok(DocumentEditForm::replace(
                entity,
                "whole".into(),
                at,
                Observed,
                Vec::new(),
            ))
        };
        assert_eq!(
            edit(json!({"replace": "whole", "at": pin})),
            replace(Some(Version::of([pin])))
        );
        assert_eq!(
            edit(json!({"replace": "whole", "offset": 0, "remove": 0, "insert": "", "at": null})),
            replace(None)
        );
        let splice = DocumentEditForm::splice(entity, 0, 4, "x".into(), Observed, Vec::new());
        assert_eq!(
            edit(json!({"offset": 0, "remove": 4, "insert": "x"})),
            Ok(splice)
        );
        for (more, why) in [
            (
                json!({"offset": 0, "insert": "x"}),
                "missing field `remove`",
            ),
            (json!({}), "neither a splice"),
            (
                json!({"replace": "whole", "offset": 2, "remove": 1, "insert": ""}),
                "leave out offset",
            ),
        ] {
            assert!(edit(more).unwrap_err().contains(why), "{why}");
        }
        let schema = forms.schema(&Name::new("memory.document_edit")).unwrap();
        assert_eq!(
            schema["required"],
            json!(["entity", "source", "written_from"])
        );
        for (field, says) in [
            ("replace", "the whole new text"),
            ("at", "the pin"),
            ("offset", ""),
            ("remove", ""),
            ("insert", ""),
        ] {
            assert!(
                schema["properties"][field].to_string().contains(says)
                    && !schema["properties"][field].is_null(),
                "{field}"
            );
        }
    }

    /// A value read from the input stands for bytes where the form takes bytes, and a text of the call does not.
    #[test]
    fn a_text_field_from_the_input_is_taken_as_bytes_where_the_form_takes_bytes() {
        let (forms, put) = (forms(), Name::new("secret.put"));
        let text = r#"{"bindings":[],"placement":"BearerHeader","paid":false,"value":"abc"}"#;
        let bytes = forms.args(&put, text, Some("value")).unwrap().unwrap();
        let read: core_gate::core_body::part_b::secret::PutArgs =
            postcard::from_bytes(&bytes).unwrap();
        assert_eq!(read.value, b"abc");
        let refused = forms.args(&put, text, None).unwrap().unwrap_err();
        assert_eq!(refused.form, Name::new("secret.put_args"));
        assert_eq!(
            refused.why,
            "the field value: invalid type: string, expected a sequence"
        );
    }

    /// Serde's sentence keeps the kind, what the form expects and the field, and no word that a field or a key holds.
    #[test]
    fn a_sentence_names_the_field_and_never_what_it_holds() {
        let input = json!({"a": "kept, expected shown", "b": ["kept", 300], "c": "Kept", "by": {"to": "by"}});
        for (sentence, said) in [
            (
                r#"invalid type: string "kept, expected shown", expected a sequence"#,
                "the field a: invalid type: string, expected a sequence",
            ),
            (
                "invalid value: integer `300`, expected u8",
                "the field b[1]: invalid value: integer, expected u8",
            ),
            (
                "unknown variant `Kept`, expected `One` or `Two`",
                "the field c: unknown variant, expected `One` or `Two`",
            ),
            (
                "invalid type: string \"by\", expected u8",
                "the field by.to: invalid type: string, expected u8",
            ),
            (
                "invalid type: map, expected a string",
                "invalid type: map, expected a string",
            ),
            ("missing field `value`", "missing field `value`"),
            (
                "a setting value nests at most 8 levels",
                "a setting value nests at most 8 levels",
            ),
            (
                "the handle Kept is not one",
                "a value is not what the form takes there",
            ),
        ] {
            assert_eq!(unquoted(sentence, &input), said);
        }
        let call = json!({"by": {"a private word": 1}});
        let form = serde_json::from_value::<BTreeMap<String, BTreeMap<Id, u8>>>(call.clone());
        let said = unquoted(&form.unwrap_err().to_string(), &call);
        assert!(
            said.starts_with("the field by: invalid value: string, expected an id: ")
                && !said.contains("private"),
            "{said}"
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

    /// Row gpu-stop-graceful-and-force: a caller names the kind of a GPU job's stop in JSON, and the form's schema shows
    /// both kinds and needs neither. The JSON of before the kinds gives the bytes of before them. A kind that is neither
    /// of the two is refused here: it is never taken for a graceful stop.
    #[test]
    fn a_gpu_stop_names_its_kind_at_the_door() {
        use pack_gpu_jobs::forms::{CancelArgs, CancelRequest, StopKind, names};
        use pack_gpu_jobs::{verbs, words};
        use serde_json::json;
        let core = core_gate::tables::core_decl().expect("the core's declaration");
        let forms = Forms::of(
            &core,
            &[pack_gpu_jobs::declaration()],
            &[pack_gpu_jobs::forms],
        );
        let schema = forms.schema(&names::CANCEL_ARGS).expect("a walked form");
        assert_eq!(schema["required"], json!(["order", "why"]));
        let kind = &schema["properties"]["kind"]["anyOf"][0]["enum"];
        assert_eq!(*kind, json!(["graceful", "force"]));

        let order = Id::from_stored(&[1; 33]).expect("an id of the first rule");
        let read = |args: Value| {
            let bytes = forms.args(&verbs::ORDER_CANCEL, &args.to_string(), None);
            bytes.expect("the door has its form")
        };
        let old = CancelArgs {
            order,
            why: words::STOPPED,
            key: None,
        };
        assert_eq!(
            read(json!({"order": order, "why": words::STOPPED})),
            Ok(postcard::to_allocvec(&old).unwrap())
        );
        for (kind, text) in [(StopKind::Graceful, "graceful"), (StopKind::Force, "force")] {
            let named = CancelRequest {
                order,
                why: words::STOPPED,
                key: None,
                kind: Some(kind),
            };
            assert_eq!(
                read(json!({"order": order, "why": words::STOPPED, "kind": text})),
                Ok(postcard::to_allocvec(&named).unwrap())
            );
        }
        let refused = read(json!({"order": order, "why": words::STOPPED, "kind": "hard"}));
        assert!(refused.is_err(), "{refused:?}");
    }

    #[test]
    fn memory_edge_forms_allow_omitted_weight_and_open_edge_body() {
        use core_gate_bodies::core_body::part_a::memory::{
            PUT_EDGE, PutEdgeInput, SET_EDGE_WEIGHT, SetEdgeWeightInput,
        };
        use core_rows::memory::{EntityId, Writer, WriterClass, edge_key};
        use serde_json::json;

        let forms = forms();
        let schema = forms
            .schema(&Name::new("memory.new_edge"))
            .expect("memory.new_edge schema");
        let required = schema["required"].as_array().expect("required list");
        assert!(
            !required.contains(&json!("weight")),
            "weight is optional in memory.new_edge: {schema}"
        );

        let a = EntityId::of(&[b"a"]);
        let b = EntityId::of(&[b"b"]);
        let rel = Name::new("home.links");
        let omitted = json!({
            "from": a,
            "to": b,
            "relation": rel,
            "level": 0,
            "written_from": []
        });
        let omitted_bytes = forms
            .args(&PUT_EDGE, &omitted.to_string(), None)
            .expect("known verb")
            .expect("omitted weight decodes");
        let expected_omitted = PutEdgeInput {
            from: a,
            to: b,
            relation: rel.clone(),
            weight: None,
            level: 0,
            written_from: Vec::new(),
        };
        assert_eq!(
            omitted_bytes,
            postcard::to_allocvec(&expected_omitted).unwrap()
        );

        let key = edge_key(a, b, &rel);
        let reweight = json!({"key": key, "weight": 3.5});
        let reweight_bytes = forms
            .args(&SET_EDGE_WEIGHT, &reweight.to_string(), None)
            .expect("known verb")
            .expect("set_edge_weight decodes");
        let expected_reweight = SetEdgeWeightInput { key, weight: 3.5 };
        assert_eq!(
            reweight_bytes,
            postcard::to_allocvec(&expected_reweight).unwrap()
        );

        let body = EdgeBody {
            from: a,
            to: b,
            relation: rel,
            weight: 1.0,
            level: 0,
            writer: Writer {
                id: a.0,
                class: WriterClass::Human,
            },
        };
        let opened = forms
            .open_body(&TABLE_EDGE, &postcard::to_allocvec(&body).unwrap())
            .expect("memory.edge opens as EdgeBody JSON");
        assert_eq!(opened["weight"], json!(1.0));
    }
}

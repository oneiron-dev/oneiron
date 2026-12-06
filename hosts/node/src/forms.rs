//! Text forms at the door (the host's door, run 2, piece 2a): a verb's arguments typed as JSON reach the Gate as the
//! postcard bytes of the Rust form its declaration names, and a done call's output comes back as that form's JSON.
//!
//! The host walks the core's forms (`core_gate_bodies::forms::all`) and each linked pack's (`Opening::forms`) once at
//! open, over the FormWalker seam, and keeps for each form name the step from JSON text to bytes and back. A verb's
//! form names come from the declarations it was handed and from the core's. Text that is not the form is refused here
//! with the form's name and serde's sentence, and never reaches the Gate. A verb this host has no form line for keeps
//! the plain reading by shape ([`crate::door::plain_bytes`]); a call can always give `args_raw`, in hex.

use core_base::register::Name;
use core_pack_api::Declaration;
use core_pack_api::forms::FormWalker;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The word of a line whose arguments are not the verb's form: nothing reaches the Gate.
pub const DOOR_FRAME: &str = "host.door_frame";

/// One pack's list of its forms, as a host is handed it: the pack's `forms::<Forms>`.
pub type WalkForms = fn(&mut Forms);

/// The steps of one typed form.
#[derive(Clone, Copy)]
struct Typed {
    to_bytes: fn(Value) -> Result<Vec<u8>, String>,
    to_text: fn(&[u8]) -> Result<Value, String>,
}

/// Every form this host reads, by name, and the input and output form of every verb it knows.
#[derive(Clone, Default)]
pub struct Forms {
    typed: BTreeMap<Name, Typed>,
    bytes: BTreeSet<Name>,
    verbs: BTreeMap<Name, (Name, Name)>,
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
        self.typed.insert(name, Typed { to_bytes: text_to_bytes::<T>, to_text: bytes_to_text::<T> });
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
}

impl std::fmt::Display for NotTheForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{DOOR_FRAME}: the arguments of {} are not its form {}: {}", self.verb, self.form, self.why)
    }
}

impl Forms {
    /// The core's forms and the forms of the packs `walks` lists, each walked once, with the verbs of the core's
    /// declaration and of `compiled`.
    pub fn of(core: &Declaration, compiled: &[Declaration], walks: &[WalkForms]) -> Forms {
        let mut forms = Forms::default();
        core_gate_bodies::forms::all(&mut forms);
        for walk in walks {
            walk(&mut forms);
        }
        for verb in core.verbs.iter().chain(compiled.iter().flat_map(|d| &d.verbs)) {
            forms.verbs.insert(verb.name.clone(), (verb.input.clone(), verb.output.clone()));
        }
        forms
    }

    /// The input and output form of `verb`, when this host knows the verb.
    pub fn of_verb(&self, verb: &Name) -> Option<&(Name, Name)> {
        self.verbs.get(verb)
    }

    /// The bytes of `verb`'s arguments written as JSON `text`. `from_input` names the field the caller filled from its
    /// standard input as a text: when the form takes bytes there, the text's bytes are taken. `None`: this host has no
    /// form line for the verb, and the text is read by its shape alone.
    pub fn args(&self, verb: &Name, text: &str, from_input: Option<&str>) -> Option<Result<Vec<u8>, NotTheForm>> {
        let (form, _) = self.verbs.get(verb)?;
        let refused = |why: String| NotTheForm { verb: verb.clone(), form: form.clone(), why };
        if self.bytes.contains(form) {
            return Some(raw_bytes(text).map_err(refused));
        }
        let typed = self.typed.get(form)?;
        let value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(e) => return Some(Err(refused(e.to_string()))),
        };
        Some(match (typed.to_bytes)(value.clone()) {
            Ok(bytes) => Ok(bytes),
            Err(first) => match as_bytes_field(value, from_input) {
                Some(value) => (typed.to_bytes)(value).map_err(|_| refused(first)),
                None => Err(refused(first)),
            },
        })
    }

    /// A done call's output as the JSON of `verb`'s output form, when this host reads that form.
    pub fn output(&self, verb: &Name, bytes: &[u8]) -> Option<Value> {
        let (_, form) = self.verbs.get(verb)?;
        if self.bytes.contains(form) {
            return Some(Value::String(core_base::hex::encode(bytes)));
        }
        (self.typed.get(form)?.to_text)(bytes).ok()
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
        Value::String(hex) => core_base::hex::decode_vec_any_case(&hex).ok_or_else(|| format!("the text {hex} is not hex")),
        list @ Value::Array(_) => serde_json::from_value::<Vec<u8>>(list).map_err(|e| e.to_string()),
        other => Err(format!("a run of bytes is written as hex text or a list of numbers, not {other}")),
    }
}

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
        let unread: Vec<&Name> = core.verbs.iter().flat_map(|v| [&v.input, &v.output]).filter(|f| !forms.typed.contains_key(*f) && !forms.bytes.contains(*f)).collect();
        assert!(unread.is_empty(), "forms of core verbs the door does not read: {unread:?}");
    }

    #[test]
    fn a_text_field_from_the_input_is_taken_as_bytes_where_the_form_takes_bytes() {
        let forms = forms();
        let put = Name::new("secret.put");
        let text = r#"{"bindings":[],"placement":"BearerHeader","paid":false,"value":"abc"}"#;
        let bytes = forms.args(&put, text, Some("value")).expect("a form line").expect("the form");
        let read: core_gate::core_body::part_b::secret::PutArgs = postcard::from_bytes(&bytes).expect("the Rust form");
        assert_eq!(read.value, b"abc");
        let refused = forms.args(&put, text, None).expect("a form line").expect_err("a text is not bytes unless it came from the input");
        assert_eq!(refused.form, Name::new("secret.put_args"));
    }
}

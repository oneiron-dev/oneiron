//! What to give a field, for tools that show the served schema. The words go on the field itself,
//! even when it is optional. The type the door reads stays as it was.

use super::{Forms, form_name};
use core_base::register::Name;
use serde_json::Value;

mod table;
pub use table::FIELD_DOCS;

/// A form name and the words for each field. Paths follow [`super::FormUnits`]; the empty path
/// names the form itself.
pub type FormFieldDocs = (&'static str, &'static [(&'static str, &'static str)]);

pub(super) fn annotated(form: &Name, mut schema: Value) -> Value {
    if let Ok(row) = FIELD_DOCS.binary_search_by_key(&form.as_str(), |(form, _)| *form) {
        for (field, doc) in FIELD_DOCS[row].1 {
            say(&mut schema, field, doc);
        }
    }
    schema
}

/// Say `doc` at every match and count them. Only a named field or tuple position consumes a path
/// component: options, choices, lists and maps can all stand between two names.
fn say(schema: &mut Value, field: &str, doc: &str) -> usize {
    let Value::Object(words) = schema else {
        return 0;
    };
    if field.is_empty() {
        if let Some(Value::String(existing)) = words.get_mut("description") {
            existing.push_str("; ");
            existing.push_str(doc);
        } else {
            words.insert("description".into(), Value::from(doc));
        }
        return 1;
    }
    let (name, rest) = field.split_once('.').unwrap_or((field, ""));
    let named = |node: Option<&mut Value>| node.map_or(0, |node| say(node, rest, doc));
    words
        .iter_mut()
        .map(|(word, within)| match (word.as_str(), within) {
            ("properties", Value::Object(fields)) => named(fields.get_mut(name)),
            ("prefixItems", Value::Array(places)) => {
                named(name.parse::<usize>().ok().and_then(|at| places.get_mut(at)))
            }
            ("anyOf" | "oneOf", Value::Array(kinds)) => {
                kinds.iter_mut().map(|kind| say(kind, field, doc)).sum()
            }
            ("items" | "additionalProperties", within) => say(within, field, doc),
            _ => 0,
        })
        .sum()
}

impl Forms {
    /// The form and field of each note that reaches no node, including forms not walked here.
    pub fn dead_field_docs(&self, docs: &[FormFieldDocs]) -> Vec<String> {
        let mut dead = Vec::new();
        for (form, notes) in docs {
            let mut schema = form_name(form)
                .and_then(|form| self.type_schema(&form))
                .cloned()
                .unwrap_or_default();
            for (field, doc) in *notes {
                if say(&mut schema, field, doc) == 0 {
                    dead.push(format!("{form} {field}"));
                }
            }
        }
        dead.sort_unstable();
        dead
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pack_talk::forms::names::POST_ARGS;

    #[test]
    fn field_help_annotates_nested_fields_and_preserves_unit_and_setting_help() {
        let forms = Forms::walked(&[pack_talk::forms]);
        let post = forms.schema(&POST_ARGS).unwrap();
        let head = &post["properties"]["placing"]["properties"]["head"];
        assert!(head["anyOf"].is_array());
        assert!(head["description"].as_str().unwrap().contains("turn id"));

        let quote =
            &post["properties"]["parts"]["items"]["properties"]["quote"]["anyOf"][0]["properties"];
        assert!(
            quote["message"]["description"]
                .as_str()
                .unwrap()
                .contains("message id")
        );
        assert_eq!(
            quote["start"]["description"],
            "in characters; first Unicode scalar to quote (zero-based)"
        );

        let setting = forms.schema(&Name::new("setting.slot_value")).unwrap();
        assert!(
            setting["description"]
                .as_str()
                .unwrap()
                .contains("memory.claim_admission")
        );
    }

    #[test]
    fn dead_field_docs_reports_unknown_form_and_missing_field() {
        let forms = Forms::walked(&[pack_talk::forms]);
        let live: FormFieldDocs = (
            "talk.form.post_args",
            &[
                ("", "post"),
                ("parts.quote.message", "source"),
                ("placing.head", "parent"),
            ],
        );
        assert!(forms.dead_field_docs(&[live]).is_empty());
        let stale: [FormFieldDocs; 2] = [
            ("talk.form.unknown_args", &[("placing.head", "parent")]),
            (
                "talk.form.post_args",
                &[("placing.parent", "parent"), ("parts.quote.id", "source")],
            ),
        ];
        assert_eq!(
            forms.dead_field_docs(&stale),
            [
                "talk.form.post_args parts.quote.id",
                "talk.form.post_args placing.parent",
                "talk.form.unknown_args placing.head",
            ]
        );
    }
}

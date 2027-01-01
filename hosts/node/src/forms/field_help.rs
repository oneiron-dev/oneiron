//! Serve descriptions and audit stale paths with the same traversal of the linked schemas.
use super::{Forms, form_name};
use core_base::register::Name;
use serde_json::Value;

mod table;
pub use table::FIELD_DOCS;

/// A form name and descriptions by field. Paths follow [`super::FormUnits`].
/// An empty path describes the form itself.
pub type FormFieldDocs = (&'static str, &'static [(&'static str, &'static str)]);

pub(super) struct Notes<'a> {
    pub table: &'a [FormFieldDocs],
    pub say: fn(&mut Value, &str, &str) -> usize,
}

impl Notes<'_> {
    pub(super) fn annotate(&self, form: &Name, schema: &mut Value) {
        if let Ok(row) = self
            .table
            .binary_search_by_key(&form.as_str(), |(name, _)| *name)
        {
            for (field, doc) in self.table[row].1 {
                (self.say)(schema, field, doc);
            }
        }
    }

    pub(super) fn unmatched(&self, forms: &Forms) -> Vec<String> {
        let mut dead = Vec::new();
        for (form, notes) in self.table {
            let mut schema = form_name(form)
                .and_then(|name| forms.type_schema(&name))
                .cloned()
                .unwrap_or_default();
            for (field, doc) in *notes {
                if (self.say)(&mut schema, field, doc) == 0 {
                    dead.push(format!("{form} {field}"));
                }
            }
        }
        dead
    }
}

/// Only a named field or tuple position consumes a path component. Choices,
/// arrays and maps can intervene between any two components.
pub(super) fn visit(
    schema: &mut Value,
    field: &str,
    apply: &impl Fn(&mut Value) -> usize,
) -> usize {
    let Some(words) = schema.as_object_mut() else {
        return 0;
    };
    let (name, rest) = field.split_once('.').unwrap_or((field, ""));
    let named = |node: Option<&mut Value>| match node {
        Some(node) if rest.is_empty() => apply(node),
        Some(node) => visit(node, rest, apply),
        None => 0,
    };
    words
        .iter_mut()
        .map(|(word, within)| match (word.as_str(), within) {
            ("properties", Value::Object(fields)) => named(fields.get_mut(name)),
            ("prefixItems", Value::Array(places)) => {
                named(name.parse::<usize>().ok().and_then(|at| places.get_mut(at)))
            }
            ("anyOf" | "oneOf", Value::Array(kinds)) => {
                kinds.iter_mut().map(|kind| visit(kind, field, apply)).sum()
            }
            ("items" | "additionalProperties", within) => visit(within, field, apply),
            _ => 0,
        })
        .sum()
}

pub(super) const HELP: Notes<'static> = Notes {
    table: FIELD_DOCS,
    say,
};

fn say(schema: &mut Value, field: &str, doc: &str) -> usize {
    let append = |node: &mut Value| {
        let Some(words) = node.as_object_mut() else {
            return 0;
        };
        if let Some(Value::String(existing)) = words.get_mut("description") {
            existing.push_str("; ");
            existing.push_str(doc);
        } else {
            words.insert("description".into(), Value::from(doc));
        }
        1
    };
    if field.is_empty() {
        append(schema)
    } else {
        visit(schema, field, &append)
    }
}

impl Forms {
    /// The form and field of each note that reaches no node, including forms not walked here.
    pub fn dead_field_docs(&self, docs: &[FormFieldDocs]) -> Vec<String> {
        let mut dead = Notes { table: docs, say }.unmatched(self);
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

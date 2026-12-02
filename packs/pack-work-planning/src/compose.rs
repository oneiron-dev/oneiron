// PORTED FROM crates/oneiron/src/task_verb/compose.rs @ fc850abbb26
//! The pure parts of the old task-brief composer: a brief drafted by a local model from a one-line ask and the
//! rows the asker named. What the model is told and the schema its reply answers to, the cut of a long row, the
//! lines kept, the text the model reads, and the brief a draft describes, every slot the model does not draft set
//! here. The model's call, the reads of the rows and the stamp are the body's; the bounds of the old composer
//! (a one-line ask of 2,000 bytes, 16 rows to read, 8,000 bytes of one row) are the keys `plan.cut.line_bytes_max`,
//! `plan.cut.read_first_max` and `plan.cut.brief_bytes_max`, handed in.

use crate::forms::tasks::Brief;
use serde::{Deserialize, Serialize};

/// What the model is told. The schema it answers to travels beside it.
pub const COMPOSE_INSTRUCTION: &str = "You draft a task brief from a one-line request and the context rows the requester named. Answer with one JSON object that matches the schema, and nothing else. objective: the task in one line. need: why the work is wanted, apart from how to do it. type: the id of the task type that fits best, from the list; root when none fits. notes: the constraints the request or the rows state, one per line; none when they state none. question: one yes-or-no question that asks whether the work is done. yes_if_all: the lines that must all hold for a yes, at least one. no_if_any: the lines any one of which means no. Use only what the request and the rows say.";

/// When the task asks its owners, the old composer's three triggers (a block, a widened scope, a spend over).
pub const ASK_WHEN: [&str; 3] = ["blocked", "scope_widen", "spend_over"];

/// The model's reply, as [`draft_schema`] states it. A field the schema does not name is refused.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BriefDraft {
    pub objective: String,
    pub need: String,
    #[serde(rename = "type")]
    pub type_node: String,
    #[serde(default)]
    pub notes: Vec<String>,
    pub question: String,
    pub yes_if_all: Vec<String>,
    #[serde(default)]
    pub no_if_any: Vec<String>,
}

/// One text slot of the schema: a string, at least `minLength` bytes long, or one of `enum`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TextSlot<'a> {
    #[serde(rename = "type")]
    pub form: &'static str,
    #[serde(rename = "minLength", skip_serializing_if = "Option::is_none")]
    pub min_length: Option<u32>,
    #[serde(rename = "enum", skip_serializing_if = "Option::is_none")]
    pub one_of: Option<&'a [String]>,
}

/// One list slot of the schema: an array of text, at least `minItems` long.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListSlot {
    #[serde(rename = "type")]
    pub form: &'static str,
    #[serde(rename = "minItems", skip_serializing_if = "Option::is_none")]
    pub min_items: Option<u32>,
    pub items: TextSlot<'static>,
}

/// The slots of the reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DraftSlots<'a> {
    pub objective: TextSlot<'a>,
    pub need: TextSlot<'a>,
    #[serde(rename = "type")]
    pub type_node: TextSlot<'a>,
    pub notes: ListSlot,
    pub question: TextSlot<'a>,
    pub yes_if_all: ListSlot,
    pub no_if_any: ListSlot,
}

/// The reply's JSON schema as a value; the body writes it out with the model's request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DraftSchema<'a> {
    #[serde(rename = "type")]
    pub form: &'static str,
    #[serde(rename = "additionalProperties")]
    pub additional_properties: bool,
    pub required: [&'static str; 7],
    pub properties: DraftSlots<'a>,
}

/// The reply schema: the model's text slots, and the task type as one of `type_nodes`, the live nodes of the tree
/// in force.
pub fn draft_schema(type_nodes: &[String]) -> DraftSchema<'_> {
    const TEXT: TextSlot<'static> = TextSlot { form: "string", min_length: None, one_of: None };
    const FILLED: TextSlot<'static> = TextSlot { min_length: Some(1), ..TEXT };
    let list = |min_items, items| ListSlot { form: "array", min_items, items };
    DraftSchema {
        form: "object",
        additional_properties: false,
        required: ["objective", "need", "type", "notes", "question", "yes_if_all", "no_if_any"],
        properties: DraftSlots {
            objective: FILLED,
            need: FILLED,
            type_node: TextSlot { one_of: Some(type_nodes), ..TEXT },
            notes: list(None, TEXT),
            question: FILLED,
            yes_if_all: list(Some(1), FILLED),
            no_if_any: list(None, TEXT),
        },
    }
}

/// `text` cut to at most `limit` bytes at a character boundary.
pub fn cut(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `lines` trimmed, blank ones dropped.
pub fn kept_lines(lines: Vec<String>) -> Vec<String> {
    lines.into_iter().map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()).collect()
}

/// What the model reads: the request, the live task types (id and name, in the tree's order) and the rows.
pub fn draft_input(one_liner: &str, live_types: &[(String, String)], lens: &str) -> String {
    let mut input = format!("Request: {one_liner}\n\nTask types (id: name):\n");
    for (id, name) in live_types {
        input.push_str(&format!("- {id}: {name}\n"));
    }
    input.push_str("\nContext rows:\n");
    input.push_str(if lens.is_empty() { "(none)\n" } else { lens });
    input
}

/// A draft that does not fit a brief: the model's answer did not fit the call, so nothing stands in for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnfitDraft {
    TypeNotLive,
    Blank,
    NoDoneCriterion,
}

impl UnfitDraft {
    /// The old refusal's words, after "the local model's brief draft does not fit a task brief: ".
    pub fn why(self) -> &'static str {
        match self {
            Self::TypeNotLive => "its type is not a live node of the tree in force",
            Self::Blank => "its objective, need or question is blank",
            Self::NoDoneCriterion => "it names no done criterion",
        }
    }
}

/// The brief a draft describes, with what the tasks pack's brief has no slot for beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftedBrief {
    /// The live node the model chose, as it stands in the list handed in.
    pub type_node: String,
    pub brief: Brief,
    /// The yes-or-no question that asks whether the work is done.
    pub question: String,
    /// The lines any one of which means no.
    pub no_if_any: Vec<String>,
}

/// The brief `draft` describes (old `brief_from_draft`): its type must be one of `live_types` (trimmed), its
/// objective, need and question not blank, and one done line at least, checked in that order. The engine sets
/// every slot the model does not draft: nothing to read first, and the three triggers of [`ASK_WHEN`].
pub fn brief_from_draft(draft: BriefDraft, live_types: &[String]) -> Result<DraftedBrief, UnfitDraft> {
    let type_node = live_types.iter().find(|node| node.as_str() == draft.type_node.trim()).ok_or(UnfitDraft::TypeNotLive)?.clone();
    let (objective, need, question) = (draft.objective.trim().to_owned(), draft.need.trim().to_owned(), draft.question.trim().to_owned());
    let done_means = kept_lines(draft.yes_if_all);
    if objective.is_empty() || need.is_empty() || question.is_empty() {
        return Err(UnfitDraft::Blank);
    }
    if done_means.is_empty() {
        return Err(UnfitDraft::NoDoneCriterion);
    }
    let brief = Brief { objective, intent: need, limits: kept_lines(draft.notes), read_first: Vec::new(), done_means, ask_when: Vec::from(ASK_WHEN.map(str::to_owned)) };
    Ok(DraftedBrief { type_node, brief, question, no_if_any: kept_lines(draft.no_if_any) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn draft() -> BriefDraft {
        BriefDraft {
            objective: "  Compare two caches ".into(),
            need: "the build is slow".into(),
            type_node: " research ".into(),
            notes: vec![" read only ".into(), "   ".into()],
            question: "Is the comparison written?".into(),
            yes_if_all: vec!["both measured".into(), "".into()],
            no_if_any: vec![" ".into(), "a cache was changed".into()],
        }
    }

    #[test]
    fn a_draft_becomes_a_brief_with_the_slots_the_model_does_not_draft_set_and_blank_lines_dropped() {
        let types = vec!["root".to_owned(), "research".to_owned()];
        let made = brief_from_draft(draft(), &types).expect("fits");
        assert_eq!(made.type_node, "research");
        assert_eq!(made.brief, Brief {
            objective: "Compare two caches".into(),
            intent: "the build is slow".into(),
            limits: vec!["read only".into()],
            read_first: vec![],
            done_means: vec!["both measured".into()],
            ask_when: vec!["blocked".into(), "scope_widen".into(), "spend_over".into()],
        });
        assert_eq!((made.question.as_str(), made.no_if_any), ("Is the comparison written?", vec!["a cache was changed".to_owned()]));
    }

    #[test]
    fn a_draft_with_a_dead_type_then_a_blank_slot_then_no_done_line_is_refused_in_that_order() {
        let types = vec!["root".to_owned()];
        let blank = BriefDraft { need: " ".into(), yes_if_all: vec![], ..draft() };
        assert_eq!(brief_from_draft(blank.clone(), &types), Err(UnfitDraft::TypeNotLive), "the type is checked first");
        let live = BriefDraft { type_node: "root".into(), ..blank };
        assert_eq!(brief_from_draft(live.clone(), &types), Err(UnfitDraft::Blank));
        assert_eq!(brief_from_draft(BriefDraft { need: "n".into(), yes_if_all: vec!["  ".into()], ..live }, &types), Err(UnfitDraft::NoDoneCriterion), "a done line of blanks is no done line");
    }

    #[test]
    fn the_model_reads_the_request_the_live_types_and_none_for_no_rows() {
        let types = vec![("root".to_owned(), "Any work".to_owned())];
        assert_eq!(draft_input("fix it", &types, ""), "Request: fix it\n\nTask types (id: name):\n- root: Any work\n\nContext rows:\n(none)\n");
        assert!(draft_input("fix it", &[], "row one\n").ends_with("\nContext rows:\nrow one\n"));
    }

    #[test]
    fn the_schema_requires_every_slot_names_the_live_types_and_one_done_line() {
        let types = vec!["root".to_owned()];
        let schema = draft_schema(&types);
        assert_eq!((schema.form, schema.additional_properties, schema.required.len()), ("object", false, 7));
        assert_eq!(schema.properties.type_node.one_of, Some(&types[..]));
        assert_eq!((schema.properties.yes_if_all.min_items, schema.properties.yes_if_all.items.min_length), (Some(1), Some(1)));
        assert_eq!((schema.properties.notes.min_items, schema.properties.objective.min_length), (None, Some(1)));
    }

    proptest! {
        /// A cut is the longest prefix of at most `limit` bytes that ends on a character boundary.
        #[test]
        fn a_cut_is_the_longest_prefix_on_a_character_boundary(text in "\\PC{0,40}", limit in 0usize..120) {
            let kept = cut(&text, limit);
            prop_assert!(text.starts_with(kept) && kept.len() <= limit);
            prop_assert!(kept.len() == text.len() || text[kept.len()..].chars().next().is_some_and(|c| kept.len() + c.len_utf8() > limit));
        }
    }
}

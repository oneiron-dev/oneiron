//! A header suggests an answer; the fresh, whole turn must still prove the same
//! relation and be addressed to the reader. Arrivals can skip the header entirely.
use super::{ANSWER_TO, addressed_to, begins_as_answer};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Use the message's actual ask, never the thread root or an id from the prose.
/// Requests and older, unlinked answers still use the first-line convention.
pub(super) fn candidate(t: &Value, me: &Value) -> bool {
    let row = &t["row"];
    if t["end"] != "Complete" || row["author"].is_null() || row["author"] == *me {
        return false;
    }
    let link = &t["answered"];
    if link.is_null() {
        return row["answers"].is_null() && begins_as_answer(t);
    }
    link["author"] == *me
        && link["message"] == row["answers"]
        && link["turn"].is_string()
        && t["messages"][0]["text"].is_string()
}

/// Keep the first discovery of each reply before reversing for display. Two
/// writers (or one writer twice) may answer the same message.
pub(super) fn distinct(ids: &mut Vec<Value>) {
    let mut seen = BTreeSet::new();
    ids.retain(|id| id.as_str().is_some_and(|s| seen.insert(s.to_owned())));
}

/// A read batch also contains ranked matches, and may be in a different order.
/// Only take answers we discovered, in reverse discovery order (late arrivals first).
pub(super) fn select(ids: &[Value], whole: &[Value], me: &Value) -> Vec<Value> {
    let by_turn: BTreeMap<_, _> = whole
        .iter()
        .filter_map(|t| Some((t["turn"].as_str()?, t)))
        .collect();
    ids.iter()
        .rev()
        .filter_map(|id| by_turn.get(id.as_str()?).copied())
        .filter(|t| addressed_to(t, me) && candidate(t, me))
        .cloned()
        .collect()
}

pub(super) fn subject<'a>(t: &'a Value, text: &'a str) -> (&'a str, &'a str) {
    if let Some(id) = t["answered"]["turn"].as_str() {
        return ("ask", id);
    }
    let first = text.lines().next().unwrap_or_default();
    let rest = first.strip_prefix(ANSWER_TO).unwrap_or(first);
    let (what, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    (what, rest.split(' ').next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_opening_at_the_saved_cursor_can_end_between_reads() {
        use super::super::{OPENED, Reach, answers_until};
        let me = json!("lead");
        let cursor = json!("opening");
        let mut page = [json!({
            "turn":cursor, "row":{"author":me}, "end":"Incomplete",
            "messages":[{"text":OPENED}]
        })];
        assert_eq!(answers_until(&page, &me, Some(&cursor)).1, Reach::Through);
        page[0]["end"] = json!("Complete");
        assert_eq!(answers_until(&page, &me, Some(&cursor)).1, Reach::Ended);
    }

    #[test]
    fn off_page_arrivals_need_the_same_proof_and_keep_discovery_order() {
        let me = json!("lead");
        let read = |id: &str| {
            json!({
                "turn":id, "end":"Complete", "messages":[{"text":"Use blue"}],
                "row":{"answers":"m", "author":"writer", "addressed_to":[me]},
                "answered":{"message":"m", "turn":"ask", "author":me}
            })
        };
        let mut batch = vec![read("late"), read("new"), read("old"), read("ranked")];
        // An arrival can also have been found by the ordinary header walk.
        let mut ids = vec![json!("new"), json!("old"), json!("late"), json!("new")];
        for (path, value) in [
            ("/end", json!("Incomplete")),
            ("/row/author", me.clone()),
            ("/row/addressed_to", json!(["other"])),
            ("/answered/author", json!("other")),
            ("/answered/message", json!("different")),
            ("/answered", Value::Null),
        ] {
            let mut turn = read(path);
            *turn.pointer_mut(path).unwrap() = value;
            batch.push(turn);
            ids.push(json!(path));
        }
        distinct(&mut ids);
        let shown = select(&ids, &batch, &me);
        assert_eq!(shown, [read("late"), read("old"), read("new")]);
    }
}

//! The marks that stand on a turn a start shows, and who put each, as the room's read gives them
//! with the turn (`reactions`).

use super::{one_line, text_of, view};
use serde_json::{Value, json};

/// The most marks of a turn, and the most people of a mark, a line names; it counts the rest.
const NAMED: usize = 8;

/// What the line of the turn `t` says of its marks, those on its messages among them, each mark
/// once: `, marked "👍" by <who>, <who>; "🎉" by <who>`. Nothing when none stands: such a line is
/// what it was before there were marks. It goes before the line's text, which begins at the line's
/// first `: ` and which a cut ends with `...`.
pub(super) fn of(t: &Value) -> String {
    let messages = t["messages"].as_array().into_iter().flatten();
    let stand = std::iter::once(t)
        .chain(messages)
        .filter_map(|on| on["reactions"].as_array())
        .flatten();
    let mut marks: Vec<(&str, Vec<&Value>)> = Vec::new();
    for seen in stand {
        let mark = seen["mark"].as_str().unwrap_or_default();
        let at = marks.iter().position(|(held, _)| *held == mark);
        let at = at.unwrap_or_else(|| {
            marks.push((mark, Vec::new()));
            marks.len() - 1
        });
        for put in seen["by"].as_array().into_iter().flatten() {
            let by = &mut marks[at].1;
            if !by.iter().any(|held| held["reactor"] == put["reactor"]) {
                by.push(put);
            }
        }
    }
    if marks.is_empty() {
        return String::new();
    }
    let said = named(&marks, "; ", |(mark, by)| {
        let mark = json!(one_line(mark, 64));
        format!("{mark} by {}", named(by, ", ", |put| who(put)))
    });
    format!(", marked {said}").replace(": ", ":")
}

/// The first [`NAMED`] of `all`, each as `say` says it, and the count of the rest.
fn named<T>(all: &[T], between: &str, say: impl Fn(&T) -> String) -> String {
    let said: Vec<String> = all.iter().take(NAMED).map(say).collect();
    let said = said.join(between);
    match all.len().saturating_sub(NAMED) {
        0 => said,
        rest => format!("{said} and {rest} more"),
    }
}

/// Who put a mark: a person as a start shows one, or the address at the platform it was put on.
fn who(put: &Value) -> String {
    let reactor = &put["reactor"];
    if let Some(person) = reactor["Person"].as_str() {
        return view::person_named(person, put["name"].as_str());
    }
    let outside = &reactor["Outside"];
    let address = outside["address"].as_str().and_then(view::approved);
    let platform = one_line(&text_of(&outside["platform"]), 64);
    format!("{} on {platform}", address.as_deref().unwrap_or("somebody"))
}

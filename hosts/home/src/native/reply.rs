use pack_model_routing::forms::{Finish, Part, SlotAnswer};

/// Borrow the sole text of a whole Chat reply, preserving its exact bytes.
pub(crate) fn whole<'a>(answer: &'a SlotAnswer, wire: &str) -> Option<&'a str> {
    let SlotAnswer::Served { parts, terminal } = answer else {
        return None;
    };
    if terminal.finish != Finish::Stop || terminal.partial.is_some() {
        return None;
    }
    let echo = terminal.model_answered.as_deref();
    if wire.trim().is_empty() || echo.is_some_and(|id| id != wire) {
        return None;
    }

    let mut content = parts
        .iter()
        .filter(|part| !matches!(part, Part::Reasoning { .. }));
    match (content.next(), content.next()) {
        (Some(Part::Text { text, .. }), None) if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

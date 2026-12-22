use super::*;

/// Read only the held act the indexed ask names. A missing one leaves an ordinary
/// ask visible without its details. A hand-over never consults the held table.
pub(super) fn open_ask(
    read: &ReadState,
    judged: &Judged,
    open: core_checkin::OpenAsk,
    owner: bool,
    direct: bool,
) -> Option<part_b::checkin::OpenAskSeen> {
    if open.handover {
        return handover::seen(read, judged, open);
    }
    let (row, _) = core_checkin::read_ask(&read.snapshot, open.id).ok()?;
    if core_checkin::ask::opening::is_opening(&row) {
        return opening::seen(read, judged, &row, open, direct);
    }
    let id = crate::types::HeldId(open.held_act);
    let mut ask = part_b::checkin::OpenAskSeen::from(open);
    if let Some((key, row)) = crate::budget::review_of(&read.snapshot, ask.ask).ok()? {
        ask.verb = Some(crate::budget::EVENT);
        ask.place = Some(row.act.place);
        ask.named.push(part_b::checkin::NamedRowShown {
            key,
            shown: None,
            through: None,
        });
        return owner.then_some(ask);
    }
    if crate::meter::is_quote_hold(&read.snapshot, &id) {
        if !owner || !direct {
            return None;
        }
        let (held, _) = super::read_held(&read.snapshot, &id)?;
        if held.ask != ask.ask {
            return None;
        }
        let quote = crate::meter::quote_preview(read, &held, &row)?;
        show_held(&mut ask, &held);
        ask.quote = Some(quote);
        return Some(ask);
    }
    if let Some((held, _)) = super::read_held(&read.snapshot, &id)
        && held.ask == ask.ask
    {
        show_held(&mut ask, &held);
    }
    Some(ask)
}

pub(super) fn show_held(ask: &mut part_b::checkin::OpenAskSeen, held: &super::HeldAct) {
    use part_b::checkin::NamedRowShown;

    ask.verb = Some(held.verb.clone());
    ask.place = Some(held.place);
    // Need ADEF-NEW-6: a held admission inside a person's act shows what its yes admits.
    if held.verb == core_pack_api::ADMIT_AGENT_OF_ACT {
        ask.admits = part_b::args(&held.verb, &held.input).ok();
    }
    let origin = &held.origin;
    ask.named.extend(
        origin
            .named_rows()
            .into_iter()
            .map(|(key, shown)| NamedRowShown {
                key,
                shown,
                through: None,
            }),
    );
    // A row of the called pack's nameable kind shows its key and that pack only (need MR-11).
    if let Some((pack, rows)) = origin.callee_rows() {
        ask.named.extend(rows.iter().map(|(key, _)| NamedRowShown {
            key: key.clone(),
            shown: None,
            through: Some(pack.clone()),
        }));
    }
    if let Some((key, shown)) = origin.run_bound().and_then(|b| b.subject.as_ref())
        && !ask.named.iter().any(|n| n.key == *key)
    {
        ask.named.push(NamedRowShown {
            key: key.clone(),
            shown: *shown,
            through: None,
        });
    }
}

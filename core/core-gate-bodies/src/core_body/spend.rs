//! Issuer-local receipt facts. The scope index is in commit order; receipt order
//! is deliberately only a presentation order.
#[path = "spend_totals.rs"]
mod totals;
use super::super::words;
use super::*;
use core_rows::store::RowKey;

const METER: Name = Name::new("gate.meter");
// Same stored form as meter::history: entry, direct limits and subtree limits.
type Fact = (SpendEntry, Vec<(Group, u64)>, Vec<(Id, u64)>);

fn bad() -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "invalid spend request")
}
fn unreadable() -> Refusal {
    Refusal::new(
        core_line::words::ROW_UNREADABLE,
        "cannot read spend evidence",
    )
}
fn exact<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    let (value, []) = postcard::take_from_bytes(bytes).map_err(|_| bad())? else {
        return Err(bad());
    };
    Ok(value)
}
pub(super) fn ask(input: &[u8]) -> Result<SpendAsk, Refusal> {
    let frame: core_pack_api::ActInput = exact(input)?;
    let a: SpendAsk = exact(&frame.args)?;
    if a.from >= a.to || !(1..=500).contains(&a.size) {
        return Err(bad());
    }
    Ok(a)
}

struct Reader<'a> {
    person: Option<Id>, // None only for a reader of the whole line (an Owner, or a holder of `line.billing` there)
    cx: &'a ActContext,
    facts: &'a CoreFacts<'a>,
}

impl Reader<'_> {
    fn mine(&self, id: Id) -> bool {
        self.facts
            .folded
            .grant
            .grant(&core_grant::GrantId(id))
            .is_some_and(|(g, _)| {
                g.holder == self.cx.actor
                    || matches!(g.giver, core_grant::Giver::Person(p) if self.person == Some(p.0))
            })
    }
    fn narrow(&self, (entry, limits, trees): &mut Fact) -> Result<(), Refusal> {
        let Some(person) = self.person else {
            return Ok(());
        };
        entry.under.retain(|id| self.mine(*id));
        if person == entry.person {
            entry.parents.clear();
        } else {
            let root = entry
                .parents
                .iter()
                .position(|id| *id == person)
                .ok_or_else(unreadable)?;
            entry.parents.truncate(root + 1);
        }
        limits.retain(|(group, _)| matches!(group, Group::Person(p) if *p == person));
        // A subtree cap counts spend outside this reader's visible history and
        // may be looser than a descendant's own person cap.
        trees.clear();
        Ok(())
    }
    fn history(
        &self,
        view: &dyn View,
        line_place: &Place,
        ask: &SpendAsk,
    ) -> Result<Vec<Fact>, Refusal> {
        if self.person.is_some() && ask.under.is_some_and(|id| !self.mine(id)) {
            return Ok(Vec::new());
        }
        let narrow_place = self.person.is_some()
            && self.cx.place.is_inside(line_place)
            && !line_place.is_inside(&self.cx.place);
        let partial = ask.under.is_some() || narrow_place;
        let prefix = output(&(b's', ask.line, ask.from, ask.to, self.person, ask.under));
        let mut history = Vec::new();
        for (_, index) in view.scan(&METER, &prefix) {
            if narrow_place && !index.place.is_inside(&self.cx.place) {
                continue;
            }
            let mut fact = evidence(view, ask, &index)?;
            self.narrow(&mut fact)?;
            // A filtered or place-narrowed receipt basis cannot establish a
            // shared or whole-person balance (admission counts across every
            // Grant and sub-place).
            if partial {
                fact.1.clear();
                fact.2.clear();
            }
            history.push(fact);
        }
        Ok(history)
    }
}

fn evidence(
    view: &dyn View,
    ask: &SpendAsk,
    index: &core_rows::store::Row,
) -> Result<Fact, Refusal> {
    let receipt: ReceiptId = index.read_in_form().map_err(|_| unreadable())?;
    let key = RowKey::new(METER, [&b"t"[..], &receipt.0.to_stored()].concat());
    let row = view.get(&key).ok_or_else(unreadable)?;
    let mut fact: Fact = row.read_in_form().map_err(|_| unreadable())?;
    let e = &mut fact.0;
    if (e.line, e.from, e.until, e.receipt.0, e.place)
        != (ask.line, ask.from, ask.to, index.stamp.basis, index.place)
        || row.place != index.place
        || row.stamp != index.stamp
        || e.receipt != receipt
        || ask.under.is_some_and(|id| !e.under.contains(&id))
    {
        return Err(unreadable());
    }
    // The issuer stamps the whole batch and its receipt together. A travelling
    // row can move that stamp past the clock supplied with the draft.
    e.at = row.stamp.when;
    Ok(fact)
}

fn cursor(e: &SpendEntry) -> ReceiptsCursor {
    ReceiptsCursor {
        at: e.at,
        receipt: e.receipt,
    }
}

// Admission counts the whole line, including other periods and unmetered charges.
fn line_remaining(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    id: &LineId,
    line: LineRow,
) -> Result<Option<u64>, Refusal> {
    let cap = core_line::cap_in_force(view, &facts.tables.keys, &line)?;
    let core_line::Cap::AtMost(limit) = cap else {
        return Ok(None);
    };
    let seen = with_count(view, id, line)?;
    let used = totals::add(seen.spent, seen.held)?;
    Ok(Some(limit.saturating_sub(used)))
}

pub(super) fn page(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    line: LineRow,
    ask: SpendAsk,
) -> Result<SpendPage, Refusal> {
    let actor = super::super::person_of(cx)?;
    if cx.actor != cx.for_whom || facts.called_by.is_some() {
        return Err(bad());
    }
    // The whole line (every person's spend, and its balance) is read by a holder of `line.billing` at the line's
    // place: every Owner, and anyone an Owner gave it to (the Deputy role holds it by default). Anyone else reads the
    // receipts of their own spend under their own Grants.
    let owner = core_grant::is_owner(actor, &facts.folded.grant, &facts.folded.people)
        || crate::core_body::caller_holds_power(
            cx,
            view,
            facts,
            &core_decls::grant::powers::BILLING,
            &core_grant::Reach::At(line.place),
        );
    let reader = Reader {
        person: (!owner).then_some(actor.0),
        cx,
        facts,
    };
    let history = reader.history(view, &line.place, &ask)?;
    let after = ask.after;
    if after.is_some_and(|key| !history.iter().any(|(e, ..)| cursor(e) == key)) {
        return Err(bad());
    }
    // A Grant filter selects receipts, not a separate line cap. Only a reader of
    // the whole line (an Owner, or a holder of `line.billing` at the line's
    // place) reads the line's actual balance, and only after a visible match.
    let remaining = if owner && !history.is_empty() {
        line_remaining(view, facts, &ask.line, line)?
    } else {
        None
    };
    let totals = totals::sum(&history, remaining)?;
    let mut entries: Vec<_> = history
        .into_iter()
        .map(|f| f.0)
        .filter(|e| after.is_none_or(|key| cursor(e) > key))
        .collect();
    entries.sort_unstable_by_key(cursor);
    let more = entries.len() > ask.size as usize;
    entries.truncate(ask.size as usize);
    let next = entries.last().filter(|_| more).map(cursor);
    Ok(SpendPage {
        entries,
        next,
        totals,
    })
}

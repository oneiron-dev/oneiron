//! The host pins the already authenticated policy snapshot by the restriction's
//! row and version. Read the M1 postcard here, at booking, never at settlement or
//! display time. Core neither imports a pack nor interprets policy prose.
use super::*;
use core_pack_api::SigningAct;

#[derive(Serialize, Deserialize)]
pub(super) struct Booking {
    pub under: Vec<Id>,
    pub policy: Id,
    pub revision: u64,
    pub label: String,
    pub from: Moment,
    pub until: Moment,
}

// The pinned M1 Entry has both a positional postcard (the quote) and a
// named stored form (a signed limit in the vault). They carry the same fields.
#[derive(Serialize, Deserialize)]
struct LineKey {
    provider: String,
    payer: Id,
    class: UnitClass,
    unit: Name,
}

#[derive(Serialize, Deserialize)]
struct Scope {
    line: LineKey,
    place: Place,
    account: Option<String>,
    person: Option<Id>,
    tree: Option<Id>,
    project: Option<String>,
    purpose: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum Kind {
    #[serde(rename = "AlertAfterCredits")]
    Alert,
    Pause,
    Authority,
    Ceiling,
}

#[derive(Serialize, Deserialize)]
struct Window {
    label: String,
    from: Moment,
    until: Moment,
    cap: u64,
}

#[derive(Serialize, Deserialize)]
struct Tariff {
    quantum_ms: u64,
    units: u64,
}

#[derive(Serialize, Deserialize)]
struct Limit {
    scope: Scope,
    aliases: Vec<String>,
    owner: Id,
    kind: Kind,
    from: Moment,
    until: Moment,
    zone: String,
    windows: Vec<Window>,
    cap: u64,
    max_price: Option<Tariff>,
    slots: Option<u32>,
    permission: Id,
}

#[derive(Serialize, Deserialize)]
struct Change {
    source: String,
    place: Place,
    revision: u64,
    replaces: Option<Id>,
    words: String,
    spoken_at: Moment,
    limits: Vec<Limit>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    signed: SigningAct,
    change: Change,
}

impl Limit {
    fn selects(&self, q: &Quote) -> bool {
        let s = &self.scope;
        s.account.as_ref().is_none_or(|a| a == &q.account)
            && s.person.is_none_or(|p| p == q.person)
            && s.tree
                .is_none_or(|p| p == q.person || q.parents.contains(&p))
    }
    fn covers(&self, m: &Meter) -> bool {
        let key = &self.scope.line;
        let q = &m.quote;
        let unit = &q.request.hold.unit;
        (key.provider == q.provider || self.aliases.contains(&q.provider))
            && key.payer == m.payer
            && key.class == unit.class
            && key.unit == unit.name
            && m.place.is_inside(&self.scope.place)
    }
    fn window_at(&self, at: Moment) -> Option<&Window> {
        self.windows
            .iter()
            .filter(|w| w.from <= at && at < w.until)
            .min_by_key(|w| w.cap)
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    history: Vec<Entry>,
}

fn entries(bytes: &[u8]) -> Option<Vec<Entry>> {
    if let Ok((entry, [])) = postcard::take_from_bytes::<Entry>(bytes) {
        return Some(vec![entry]);
    }
    if let Ok(entry) = core_rows::form::decode::<Entry>(bytes) {
        return Some(vec![entry]);
    }
    if let Ok(snapshot) = core_rows::form::decode::<Snapshot>(bytes) {
        return Some(snapshot.history);
    }
    // A trusted snapshot is a single vector of entries.
    let (entries, []) = postcard::take_from_bytes::<Vec<Entry>>(bytes).ok()? else {
        return None;
    };
    Some(entries)
}

// Prefer the applicable signed window to an unwindowed effective interval.
// If the quote pins several such limits, use the tightest in the matched scope.
type Rank = (bool, bool, bool, bool, u64);

fn pick(entry: &Entry, limit: &Limit, m: &Meter) -> Option<(Rank, Booking)> {
    // The issuer has already selected and pinned the policy. Prefer limits
    // matching this quote and bounding kind, then signed windows, then tightest cap.
    let bounds = matches!(limit.kind, Kind::Authority | Kind::Ceiling);
    let window = limit.window_at(m.reserved);
    let (label, from, until, cap) = match window {
        Some(w) => (&w.label, w.from, w.until, w.cap),
        None if limit.from <= m.reserved && m.reserved < limit.until => {
            (&entry.change.source, limit.from, limit.until, limit.cap)
        }
        None => return None,
    };
    let booking = Booking {
        under: vec![],
        policy: entry.signed.act,
        revision: entry.change.revision,
        label: label.clone(),
        from,
        until,
    };
    let rank = (
        !limit.selects(&m.quote),
        !limit.covers(m),
        !bounds,
        window.is_none(),
        cap,
    );
    Some((rank, booking))
}

/// True when `newer` in the same append-only table carries a strictly higher revision
/// replacing the same `(source, place)` policy document as `older`.
pub(super) fn supersedes(view: &dyn View, older: &RowKey, newer: &RowKey) -> bool {
    let (Some(old_row), Some(new_row)) = (view.get(older), view.get(newer)) else {
        return false;
    };
    let (Some(old_entries), Some(new_entries)) = (entries(&old_row.body), entries(&new_row.body))
    else {
        return false;
    };
    let (Some(old), Some(new)) = (old_entries.last(), new_entries.last()) else {
        return false;
    };
    old.change.source == new.change.source
        && old.change.place == new.change.place
        && new.change.revision > old.change.revision
}

fn signed(bytes: &[u8], m: &Meter) -> Option<(Rank, Booking)> {
    let entries = entries(bytes)?;
    let mut sources = std::collections::BTreeSet::new();
    entries
        .iter()
        .rev()
        .filter(|e| sources.insert((&e.change.source, e.change.place)))
        .flat_map(|e| e.change.limits.iter().filter_map(move |l| pick(e, l, m)))
        .min_by_key(|c| c.0)
}

impl Meter {
    pub(super) fn book(
        &self,
        gate: &Gate,
        view: &dyn View,
        under: Vec<Id>,
    ) -> Result<Booking, Refusal> {
        let mut seen = std::collections::BTreeSet::new();
        // A provider and an account may pin separate snapshots. Compare their
        // windows together, exactly as for limits stored on the same row.
        let choice = self
            .quote
            .restrictions
            .iter()
            .filter(|r| r.row.table != core_setting::TABLE_VALUE && seen.insert(&r.row))
            .filter_map(|r| view.get(&r.row))
            .filter_map(|r| signed(&r.body, self))
            .min_by_key(|c| c.0);
        let mut booked = match choice {
            Some((_, b)) => b,
            None => self.issuer_period(gate, view)?,
        };
        booked.under = under;
        Ok(booked)
    }

    // M3 can pin a signed Line setting instead of an M1 policy. Freeze its
    // source and interval too; a later renewal must not move this exposure.
    fn issuer_period(&self, gate: &Gate, view: &dyn View) -> Result<Booking, Refusal> {
        let pins = &self.quote.restrictions;
        let setting = pins
            .iter()
            .find(|r| r.row.table == core_setting::TABLE_VALUE);
        let source = setting.or(pins.first()).and_then(|r| view.get(&r.row));
        let policy = source
            .as_ref()
            .map_or(self.admission.receipt.0, |r| r.stamp.basis);
        let (label, from, until) = match setting {
            Some(pin) => {
                let window = limits::parse_window(gate, view, self.admission.lease.line, &pin.row)?;
                (window.key, window.from, window.until)
            }
            None => (
                source.map_or(TABLE, |r| r.kind),
                Moment(0),
                Moment(u64::MAX),
            ),
        };
        Ok(Booking {
            under: vec![],
            policy,
            revision: 0,
            label: label.as_str().to_owned(),
            from,
            until,
        })
    }
}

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

/// Extracts the highest revision from a stored `budget.limits` entry or snapshot row.
pub(super) fn entry_revision(bytes: &[u8]) -> Option<u64> {
    entries(bytes)?.into_iter().map(|e| e.change.revision).max()
}

/// Evaluates remaining room and shortfall against the current `budget.limits` snapshot and
/// optional Line cap, matching `pack_budget_presets::policy::show_amount` without importing the pack.
#[allow(clippy::too_many_arguments)]
pub(super) fn policy_room_and_shortfall(
    snapshot_bytes: &[u8],
    quote: &Quote,
    place: Place,
    payer: Id,
    at: Moment,
    line_cap: Option<u64>,
    active_uses: &[crate::host::named::ActiveUse],
    project: Option<&str>,
    purpose: Option<&str>,
) -> (Option<u64>, Option<u64>) {
    let amount = quote.request.hold.amount;
    let unit = &quote.request.hold.unit;
    let all = entries(snapshot_bytes).unwrap_or_default();
    let mut sources = std::collections::BTreeSet::new();
    let mut heads: Vec<Entry> = all
        .into_iter()
        .rev()
        .filter(|e| sources.insert((e.change.source.clone(), e.change.place)))
        .collect();
    heads.reverse();
    let mut aliases: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for limit in heads.iter().flat_map(|e| &e.change.limits) {
        let canonical = limit.scope.line.provider.clone();
        aliases.insert(canonical.clone(), canonical.clone());
        for alias in &limit.aliases {
            aliases.insert(alias.clone(), canonical.clone());
        }
    }
    let canon = |provider: &str| -> String {
        aliases
            .get(provider)
            .cloned()
            .unwrap_or_else(|| provider.to_string())
    };
    let req_provider = canon(&quote.provider);
    let same_line = |u: &crate::host::named::ActiveUse| {
        canon(&u.line.provider) == req_provider
            && u.line.payer == payer
            && u.line.class == unit.class
            && u.line.unit == unit.name
    };
    let mut seen_keys = std::collections::BTreeSet::new();
    let uses: Vec<&crate::host::named::ActiveUse> = active_uses
        .iter()
        .filter(|u| same_line(u) && seen_keys.insert(u.key))
        .collect();
    let mut room: Option<u64> = line_cap.map(|cap| {
        let used = uses.iter().fold(0u64, |sum, u| {
            sum.saturating_add(u.held).saturating_add(u.spent)
        });
        cap.saturating_sub(used)
    });
    let mut authorized = false;
    let mut paused = false;
    for limit in heads
        .iter()
        .flat_map(|e| &e.change.limits)
        .filter(|l| matches!(l.kind, Kind::Authority | Kind::Ceiling | Kind::Pause))
    {
        if !(limit.from <= at && at < limit.until) {
            continue;
        }
        let s = &limit.scope;
        let covers_req = canon(&s.line.provider) == req_provider
            && s.line.payer == payer
            && s.line.class == unit.class
            && s.line.unit == unit.name
            && place.is_inside(&s.place)
            && s.account.as_ref().is_none_or(|a| a == &quote.account)
            && s.person.is_none_or(|p| p == quote.person)
            && s.tree
                .is_none_or(|t| t == quote.person || quote.parents.contains(&t))
            && s.project.as_deref().is_none_or(|p| Some(p) == project)
            && s.purpose.as_deref().is_none_or(|p| Some(p) == purpose);
        if !covers_req {
            continue;
        }
        if matches!(limit.kind, Kind::Pause) {
            paused = true;
            continue;
        }
        if matches!(limit.kind, Kind::Authority) {
            authorized = true;
        }
        let scoped = |from: Moment, until: Moment| -> u64 {
            uses.iter()
                .filter(|u| {
                    u.at >= from
                        && u.at < until
                        && u.place.is_inside(&s.place)
                        && s.account
                            .as_ref()
                            .is_none_or(|a| u.account.as_ref() == Some(a))
                        && s.person.is_none_or(|p| u.person == Some(p))
                        && s.tree
                            .is_none_or(|t| u.tree == Some(t) || u.ancestors.contains(&t))
                        && s.project
                            .as_deref()
                            .is_none_or(|p| u.project.as_deref() == Some(p))
                        && s.purpose
                            .as_deref()
                            .is_none_or(|p| u.purpose.as_deref() == Some(p))
                })
                .fold(0u64, |sum, u| {
                    sum.saturating_add(u.held).saturating_add(u.spent)
                })
        };
        let left = limit.cap.saturating_sub(scoped(limit.from, limit.until));
        room = Some(room.map_or(left, |r| r.min(left)));
        for w in &limit.windows {
            if w.from <= at && at < w.until {
                let w_left = w.cap.saturating_sub(scoped(w.from, w.until));
                room = Some(room.map_or(w_left, |r| r.min(w_left)));
            }
        }
    }
    if paused || (unit.class == UnitClass::Cash && !authorized) {
        room = Some(0);
    }
    let shortfall = room.map(|r| amount.saturating_sub(r));
    (room, shortfall)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::named::{ActiveUse, Line as NamedLine};
    use core_base::fingerprint::Purpose;
    use core_decls::grant::Holder;
    use core_line::{HoldRequest, Unit};
    use core_people::PersonId;
    use proofs_harness::{claim, hold};

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.meter.period"), &[tag.as_bytes()])
    }

    fn test_quote(class: UnitClass, unit_name: Name, amount: u64) -> Quote {
        Quote {
            request: IssuerRequest {
                issuer: MachineId(test_id("machine")),
                generation: 1,
                hold: HoldRequest {
                    line: LineId(test_id("line")),
                    amount,
                    unit: Unit::new(class, unit_name),
                    held_for: HeldFor::Act(test_id("act")),
                },
            },
            effect: test_id("effect"),
            client: MachineId(test_id("machine")),
            person: test_id("person"),
            provider: "prov-a".into(),
            account: "acct-a".into(),
            parents: vec![],
            mode: Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
        }
    }

    fn test_limit(
        class: UnitClass,
        unit_name: Name,
        place: Place,
        kind: Kind,
        cap: u64,
        project: Option<&str>,
        purpose: Option<&str>,
    ) -> Limit {
        Limit {
            scope: Scope {
                line: LineKey {
                    provider: "prov-a".into(),
                    payer: test_id("payer"),
                    class,
                    unit: unit_name,
                },
                place,
                account: None,
                person: None,
                tree: None,
                project: project.map(str::to_owned),
                purpose: purpose.map(str::to_owned),
            },
            aliases: vec![],
            owner: test_id("payer"),
            kind,
            from: Moment(10),
            until: Moment(1_000),
            zone: "UTC".into(),
            windows: vec![],
            cap,
            max_price: None,
            slots: None,
            permission: test_id("perm"),
        }
    }

    fn encode_snapshot(place: Place, limits: Vec<Limit>) -> Vec<u8> {
        let entry = Entry {
            signed: SigningAct {
                act: test_id("sign-act"),
                at: Moment(10),
                who: Holder::person(PersonId(test_id("payer"))),
            },
            change: Change {
                source: "policy-1".into(),
                place,
                revision: 1,
                replaces: None,
                words: "test policy".into(),
                spoken_at: Moment(10),
                limits,
            },
        };
        postcard::to_allocvec(&Snapshot {
            history: vec![entry],
        })
        .unwrap()
    }

    fn active_use(
        tag: &str,
        class: UnitClass,
        unit_name: Name,
        place: Place,
        held: u64,
        project: Option<&str>,
        purpose: Option<&str>,
    ) -> ActiveUse {
        ActiveUse {
            key: test_id(tag),
            line: NamedLine {
                provider: "prov-a".into(),
                payer: test_id("payer"),
                class,
                unit: unit_name,
                cap: None,
            },
            place,
            account: Some("acct-a".into()),
            person: Some(test_id("person")),
            tree: Some(test_id("person")),
            project: project.map(str::to_owned),
            purpose: purpose.map(str::to_owned),
            ancestors: vec![],
            at: Moment(100),
            held,
            spent: 0,
            occupies_slot: true,
        }
    }

    #[test]
    fn policy_room_and_shortfall_handles_pause_cash_authority_and_project_purpose() {
        let place = Place::whole_world(test_id("world"));
        let payer = test_id("payer");
        let unit = Name::new("test.unit");
        let at = Moment(100);

        // (a) Active matching Kind::Pause yields room=Some(0), shortfall=Some(amount)
        // even alongside a generous Authority and line_cap.
        let cash_q = test_quote(UnitClass::Cash, unit.clone(), 12);
        let pause_bytes = encode_snapshot(
            place,
            vec![
                test_limit(
                    UnitClass::Cash,
                    unit.clone(),
                    place,
                    Kind::Authority,
                    500,
                    None,
                    None,
                ),
                test_limit(
                    UnitClass::Cash,
                    unit.clone(),
                    place,
                    Kind::Pause,
                    500,
                    None,
                    None,
                ),
            ],
        );
        assert_eq!(
            policy_room_and_shortfall(
                &pause_bytes,
                &cash_q,
                place,
                payer,
                at,
                Some(500),
                &[],
                None,
                None
            ),
            (Some(0), Some(12))
        );

        // (b) UnitClass::Cash with Kind::Ceiling only (no Kind::Authority) yields room=Some(0),
        // shortfall=Some(amount); adding Kind::Authority authorizes it under the tighter cap.
        let ceil_only = encode_snapshot(
            place,
            vec![test_limit(
                UnitClass::Cash,
                unit.clone(),
                place,
                Kind::Ceiling,
                100,
                None,
                None,
            )],
        );
        assert_eq!(
            policy_room_and_shortfall(
                &ceil_only,
                &cash_q,
                place,
                payer,
                at,
                Some(500),
                &[],
                None,
                None
            ),
            (Some(0), Some(12))
        );
        let auth_and_ceil = encode_snapshot(
            place,
            vec![
                test_limit(
                    UnitClass::Cash,
                    unit.clone(),
                    place,
                    Kind::Authority,
                    100,
                    None,
                    None,
                ),
                test_limit(
                    UnitClass::Cash,
                    unit.clone(),
                    place,
                    Kind::Ceiling,
                    25,
                    None,
                    None,
                ),
            ],
        );
        assert_eq!(
            policy_room_and_shortfall(
                &auth_and_ceil,
                &cash_q,
                place,
                payer,
                at,
                None,
                &[],
                None,
                None
            ),
            (Some(25), Some(0))
        );

        // (c) project- and purpose-scoped limits/pauses do not apply to None or mismatched tags,
        // and apply with scoped usage counting when matched.
        let credit_q = test_quote(UnitClass::Credit, unit.clone(), 7);
        let scoped_bytes = encode_snapshot(
            place,
            vec![
                test_limit(
                    UnitClass::Credit,
                    unit.clone(),
                    place,
                    Kind::Ceiling,
                    40,
                    None,
                    None,
                ),
                test_limit(
                    UnitClass::Credit,
                    unit.clone(),
                    place,
                    Kind::Ceiling,
                    10,
                    Some("alpha"),
                    None,
                ),
                test_limit(
                    UnitClass::Credit,
                    unit.clone(),
                    place,
                    Kind::Ceiling,
                    8,
                    None,
                    Some("review"),
                ),
                test_limit(
                    UnitClass::Credit,
                    unit.clone(),
                    place,
                    Kind::Pause,
                    0,
                    Some("paused-proj"),
                    None,
                ),
                test_limit(
                    UnitClass::Credit,
                    unit.clone(),
                    place,
                    Kind::Pause,
                    0,
                    None,
                    Some("paused-purpose"),
                ),
            ],
        );
        let uses = vec![
            active_use(
                "u-alpha",
                UnitClass::Credit,
                unit.clone(),
                place,
                6,
                Some("alpha"),
                Some("other"),
            ),
            active_use(
                "u-beta",
                UnitClass::Credit,
                unit.clone(),
                place,
                5,
                Some("beta"),
                Some("review"),
            ),
        ];
        // Unscoped request sees only the unscoped cap (40 - 11 = 29).
        assert_eq!(
            policy_room_and_shortfall(
                &scoped_bytes,
                &credit_q,
                place,
                payer,
                at,
                None,
                &uses,
                None,
                None
            ),
            (Some(29), Some(0))
        );
        // Mismatched project/purpose also sees only unscoped cap (29).
        assert_eq!(
            policy_room_and_shortfall(
                &scoped_bytes,
                &credit_q,
                place,
                payer,
                at,
                None,
                &uses,
                Some("gamma"),
                Some("draft"),
            ),
            (Some(29), Some(0))
        );
        // Matched project="alpha" applies cap 10 counting ONLY u-alpha (6), leaving room=4, shortfall=3.
        assert_eq!(
            policy_room_and_shortfall(
                &scoped_bytes,
                &credit_q,
                place,
                payer,
                at,
                None,
                &uses,
                Some("alpha"),
                None,
            ),
            (Some(4), Some(3))
        );
        // Matched purpose="review" applies cap 8 counting ONLY u-beta (5), leaving room=3, shortfall=4.
        assert_eq!(
            policy_room_and_shortfall(
                &scoped_bytes,
                &credit_q,
                place,
                payer,
                at,
                None,
                &uses,
                None,
                Some("review"),
            ),
            (Some(3), Some(4))
        );
        // Matched project="paused-proj" or purpose="paused-purpose" pauses -> room=0, shortfall=7.
        assert_eq!(
            policy_room_and_shortfall(
                &scoped_bytes,
                &credit_q,
                place,
                payer,
                at,
                None,
                &uses,
                Some("paused-proj"),
                None,
            ),
            (Some(0), Some(7))
        );
        assert_eq!(
            policy_room_and_shortfall(
                &scoped_bytes,
                &credit_q,
                place,
                payer,
                at,
                None,
                &uses,
                None,
                Some("paused-purpose"),
            ),
            (Some(0), Some(7))
        );
    }

    #[test]
    fn policy_room_and_shortfall_proptest_laws() {
        use proofs_harness::proptest::prelude::any;
        let place = Place::whole_world(test_id("prop-world"));
        let payer = test_id("payer");
        let unit = Name::new("test.prop");
        let at = Moment(100);
        let cases = (
            0u64..1_000,
            0u64..1_000,
            0u64..1_000,
            0u64..500,
            0u64..500,
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        );
        let result = hold(
            "policy_room_and_shortfall laws",
            cases,
            |(
                amount,
                base_cap,
                proj_cap,
                used_proj,
                used_other,
                paused,
                has_auth,
                is_cash,
                req_proj,
            )| {
                let class = if is_cash {
                    UnitClass::Cash
                } else {
                    UnitClass::Credit
                };
                let quote = test_quote(class, unit.clone(), amount);
                let mut limits = vec![test_limit(
                    class,
                    unit.clone(),
                    place,
                    if has_auth {
                        Kind::Authority
                    } else {
                        Kind::Ceiling
                    },
                    base_cap,
                    None,
                    None,
                )];
                limits.push(test_limit(
                    class,
                    unit.clone(),
                    place,
                    Kind::Ceiling,
                    proj_cap,
                    Some("proj-a"),
                    None,
                ));
                if paused {
                    limits.push(test_limit(
                        class,
                        unit.clone(),
                        place,
                        Kind::Pause,
                        999,
                        None,
                        None,
                    ));
                }
                let bytes = encode_snapshot(place, limits);
                let uses = vec![
                    active_use(
                        "p",
                        class,
                        unit.clone(),
                        place,
                        used_proj,
                        Some("proj-a"),
                        None,
                    ),
                    active_use(
                        "o",
                        class,
                        unit.clone(),
                        place,
                        used_other,
                        Some("proj-b"),
                        None,
                    ),
                ];
                let proj = req_proj.then_some("proj-a");
                let (room, shortfall) = policy_room_and_shortfall(
                    &bytes, &quote, place, payer, at, None, &uses, proj, None,
                );
                let expected_room = if paused || (is_cash && !has_auth) {
                    0
                } else {
                    let base_left = base_cap.saturating_sub(used_proj.saturating_add(used_other));
                    if req_proj {
                        base_left.min(proj_cap.saturating_sub(used_proj))
                    } else {
                        base_left
                    }
                };
                claim(
                    room == Some(expected_room),
                    "exact room under pause/authority/project scope",
                )?;
                claim(
                    shortfall == Some(amount.saturating_sub(expected_room)),
                    "exact shortfall",
                )?;
                Ok(())
            },
        );
        assert!(result.is_ok(), "{result:?}");
    }
}

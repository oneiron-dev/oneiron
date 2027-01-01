//! Signed provider limits on a sanitised copy. This computes a view; it never reserves room.
//! A trusted snapshot can be persisted as postcard. For an untrusted copy, replay the changes
//! in order through [`import`] with independent evidence, starting from an empty snapshot.

use core_pack_api::{
    SigningAct,
    base::{Id, register::Name},
    rows::scope::{Moment, Place},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class {
    Cash,
    Credit,
    ComputeSeconds,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineKey {
    pub provider: String,
    pub payer: Id,
    pub class: Class,
    pub unit: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub line: LineKey,
    pub place: Place,
    pub account: Option<String>,
    pub person: Option<Id>,
    pub tree: Option<Id>,
    pub project: Option<String>,
    pub purpose: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    AlertAfterCredits,
    Pause,
    Authority,
    Ceiling,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub label: String,
    pub from: Moment,
    pub until: Moment,
    pub cap: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tariff {
    pub quantum_ms: u64,
    pub units: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub scope: Scope,
    pub aliases: Vec<String>,
    pub owner: Id,
    pub kind: Kind,
    pub from: Moment,
    pub until: Moment,
    pub zone: String,
    pub windows: Vec<Window>,
    pub cap: u64,
    pub max_price: Option<Tariff>,
    pub slots: Option<u32>,
    pub permission: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub source: String,
    pub place: Place,
    pub revision: u64,
    pub replaces: Option<Id>,
    pub words: String,
    pub spoken_at: Moment,
    pub limits: Vec<Limit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub signed: SigningAct,
    pub change: Change,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub history: Vec<Entry>,
}

/// Evidence from the issuer, independent of the document and of the policy decision.
/// Authenticate only direct policy signatures over these exact bytes. Resolve the Owner
/// roster at that act, not at the time the copy happens to be read.
pub trait Acts {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct>;
    fn owners_at(&self, act: Id) -> Vec<Id>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Unauthenticated,
    Invalid,
    Conflict,
    Widening,
    WrongUnit,
    Overflow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    pub key: Id,
    pub scope: Scope,
    pub ancestors: Vec<Id>,
    pub at: Moment,
    pub held: u64,
    pub spent: u64,
    pub occupied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub scope: Scope,
    pub ancestors: Vec<Id>,
    pub at: Moment,
    pub line_cap: Option<u64>,
    pub duration_ms: u64,
    pub price: Tariff,
    pub usage: Vec<Use>,
}

/// The scope, time of evaluation and complete issuer facts shared by both kinds of quote.
#[derive(Clone, Copy, Debug)]
pub struct QueryContext<'a> {
    pub scope: &'a Scope,
    pub ancestors: &'a [Id],
    pub at: Moment,
    pub line_cap: Option<u64>,
    pub usage: &'a [Use],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub scope: Scope,
    pub effective: Vec<Entry>,
    pub quote: u64,
    pub room: Option<u64>,
    pub slots_left: Option<u32>,
    pub allowed: bool,
}

fn current(snapshot: &Snapshot) -> Vec<&Entry> {
    let mut seen = BTreeSet::new();
    let mut entries: Vec<_> = snapshot
        .history
        .iter()
        .rev()
        .filter(|e| seen.insert((&e.change.source, e.change.place)))
        .collect();
    entries.reverse();
    entries
}

fn limits<'a>(entries: &[&'a Entry]) -> impl Iterator<Item = &'a Limit> {
    entries.iter().flat_map(|e| &e.change.limits)
}

fn present(text: &str) -> bool {
    !text.trim().is_empty()
}

fn selects<T: Eq>(selector: &Option<T>, value: &Option<T>) -> bool {
    selector.is_none() || selector == value
}

impl Scope {
    fn valid(&self) -> bool {
        present(&self.line.provider)
            && [&self.account, &self.project, &self.purpose]
                .into_iter()
                .flatten()
                .all(|s| present(s))
    }

    fn covers(&self, other: &Scope, ancestors: &[Id]) -> bool {
        self.line == other.line
            && other.place.is_inside(&self.place)
            && selects(&self.account, &other.account)
            && selects(&self.person, &other.person)
            && selects(&self.project, &other.project)
            && selects(&self.purpose, &other.purpose)
            && self
                .tree
                .is_none_or(|t| other.tree == Some(t) || ancestors.contains(&t))
    }
}

impl Limit {
    fn bounds(&self) -> bool {
        matches!(self.kind, Kind::Authority | Kind::Ceiling)
    }

    fn spellings(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.scope.line.provider.as_str())
            .chain(self.aliases.iter().map(String::as_str))
    }

    fn valid(&self, place: &Place) -> bool {
        self.scope.valid()
            && self.scope.place.is_inside(place)
            && present(&self.zone)
            && self.from < self.until
            && self.aliases.iter().all(|a| present(a))
            && self.max_price.as_ref().is_none_or(|p| p.quantum_ms != 0)
            && self.windows.iter().all(|w| {
                present(&w.label)
                    && self.from <= w.from
                    && w.from < w.until
                    && w.until <= self.until
            })
    }
}

type Providers<'a> = BTreeMap<&'a str, &'a str>;

fn providers<'a>(rules: impl Iterator<Item = &'a Limit>) -> Result<Providers<'a>, Error> {
    let mut names = BTreeMap::new();
    for rule in rules {
        let provider = rule.scope.line.provider.as_str();
        for name in rule.spellings() {
            if names.insert(name, provider).is_some_and(|p| p != provider) {
                return Err(Error::Invalid);
            }
        }
    }
    Ok(names)
}

impl Tariff {
    fn quote(&self, ms: u64) -> Result<u64, Error> {
        if self.quantum_ms == 0 {
            return Err(Error::Invalid);
        }
        ms.div_ceil(self.quantum_ms)
            .checked_mul(self.units)
            .ok_or(Error::Overflow)
    }

    fn within(&self, maximum: &Tariff) -> Result<bool, Error> {
        let cost = self
            .units
            .checked_mul(maximum.quantum_ms)
            .ok_or(Error::Overflow)?;
        let cap = maximum
            .units
            .checked_mul(self.quantum_ms)
            .ok_or(Error::Overflow)?;
        Ok(cost <= cap)
    }
}

fn same_unit(a: &Limit, b: &Limit) -> bool {
    let (a, b) = (&a.scope.line, &b.scope.line);
    a.payer == b.payer && a.class == b.class && a.unit == b.unit
}

// Cancel equal units within a group, without regard to document order. A remainder
// on just one side is a deletion or an addition; on both sides it is a substitution.
fn substituted(old: &[&Limit], mut remaining: Vec<&Limit>) -> bool {
    let mut missing = false;
    for before in old {
        if let Some(i) = remaining.iter().position(|after| same_unit(before, after)) {
            remaining.swap_remove(i);
        } else {
            missing = true;
        }
    }
    missing && !remaining.is_empty()
}

fn swapped_within<'a, K: Eq + std::hash::Hash>(
    old: &'a [Limit],
    new: &'a [Limit],
    key: impl Fn(&'a Limit) -> K,
) -> bool {
    let mut groups: std::collections::HashMap<K, (Vec<_>, Vec<_>)> =
        std::collections::HashMap::new();
    for rule in old {
        groups.entry(key(rule)).or_default().0.push(rule);
    }
    for rule in new {
        groups.entry(key(rule)).or_default().1.push(rule);
    }
    groups.into_values().any(|(a, b)| substituted(&a, b))
}

fn check_units(old: &[Limit], new: &[Limit]) -> Result<(), Error> {
    // Check the document as well as individual lines of it: swapping two accounts'
    // currencies preserves the overall set, but changes both accounts' units.
    if swapped_within(old, new, |_| ())
        || swapped_within(old, new, |l| &l.scope.line.provider)
        || swapped_within(old, new, |l| (&l.scope.line.provider, &l.scope.account))
        || swapped_within(old, new, |l| {
            let s = &l.scope;
            (
                &s.line.provider,
                s.place,
                &s.account,
                s.person,
                s.tree,
                &s.project,
                &s.purpose,
                std::mem::discriminant(&l.kind),
            )
        })
    {
        return Err(Error::WrongUnit);
    }
    Ok(())
}

fn windows_kept(old: &[Window], new: &[Window]) -> bool {
    // For each label and interval, pair the smallest caps first (including duplicates).
    fn sorted(windows: &[Window]) -> Vec<(&str, Moment, Moment, u64)> {
        let mut caps: Vec<_> = windows
            .iter()
            .map(|w| (w.label.as_str(), w.from, w.until, w.cap))
            .collect();
        caps.sort_unstable();
        caps
    }
    let mut after = sorted(new).into_iter();
    sorted(old).into_iter().all(|(label, from, until, cap)| {
        after
            .find(|w| (w.0, w.1, w.2) == (label, from, until))
            .is_some_and(|w| w.3 <= cap)
    })
}

fn same_rule(old: &Limit, new: &Limit) -> bool {
    old.kind == new.kind
        && old.scope == new.scope
        && old.owner == new.owner
        && old.permission == new.permission
        && old.zone == new.zone
        && old.from == new.from
        && old.until == new.until
        && old.spellings().collect::<BTreeSet<_>>() == new.spellings().collect()
}

fn no_higher(old: &Limit, new: &Limit) -> Result<bool, Error> {
    let price_ok = match (&old.max_price, &new.max_price) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(cap), Some(price)) => price.within(cap)?,
    };
    let slots_ok = old
        .slots
        .is_none_or(|cap| new.slots.is_some_and(|n| n <= cap));
    Ok(price_ok && slots_ok && new.cap <= old.cap && windows_kept(&old.windows, &new.windows))
}

// An earlier choice may need to move. Follow alternating old/new edges to a free
// entry, then reverse the path. Each step records the old limit and its former slot.
fn assign(
    start: usize,
    candidates: &[Vec<usize>],
    taken: &mut [Option<usize>],
) -> Result<(), Error> {
    let mut via = vec![None; taken.len()];
    let mut pending = vec![(start, None)];
    while let Some((old, former)) = pending.pop() {
        for &slot in &candidates[old] {
            if via[slot].is_some() {
                continue;
            }
            via[slot] = Some((old, former));
            let Some(other) = taken[slot] else {
                reassign(slot, &via, taken);
                return Ok(());
            };
            pending.push((other, Some(slot)));
        }
    }
    Err(Error::Widening)
}

fn reassign(mut slot: usize, via: &[Option<(usize, Option<usize>)>], taken: &mut [Option<usize>]) {
    while let Some((old, former)) = via[slot] {
        taken[slot] = Some(old);
        let Some(previous) = former else { break };
        slot = previous;
    }
}

fn match_kept(old: &[Limit], new: &[Limit]) -> Result<Vec<Option<usize>>, Error> {
    // Finish checked comparisons before issuing any Widening decision.
    let mut candidates = vec![Vec::new(); old.len()];
    for (i, before) in old.iter().enumerate() {
        for (j, after) in new.iter().enumerate() {
            if same_rule(before, after) && no_higher(before, after)? {
                candidates[i].push(j);
            }
        }
    }
    let mut taken = vec![None; new.len()];
    for i in 0..old.len() {
        assign(i, &candidates, &mut taken)?;
    }
    Ok(taken)
}

fn addition(rule: &Limit, bounds: &[&Limit]) -> bool {
    match rule.kind {
        Kind::AlertAfterCredits | Kind::Pause => true,
        Kind::Authority => false,
        Kind::Ceiling => bounds.iter().any(|outer| {
            outer.scope.covers(&rule.scope, &[])
                && outer.from <= rule.from
                && rule.until <= outer.until
        }),
    }
}

fn tightening(heads: &[&Entry], old: &[Limit], new: &[Limit]) -> Result<(), Error> {
    let matches = match_kept(old, new)?;
    let bounds: Vec<_> = limits(heads).filter(|l| l.bounds()).collect();
    let names = providers(limits(heads))?;
    let mut changed = false;
    for (rule, prior) in new.iter().zip(matches) {
        let provider = &rule.scope.line.provider;
        if bounds.iter().any(|l| l.scope.line.provider == *provider)
            && rule.spellings().any(|s| !names.contains_key(s))
        {
            return Err(Error::Widening);
        }
        match prior {
            Some(i) => changed |= !no_higher(rule, &old[i])?,
            None if addition(rule, &bounds) => changed = true,
            None => return Err(Error::Widening),
        }
    }
    if changed {
        Ok(())
    } else {
        Err(Error::Widening)
    }
}

fn check_replacement(heads: &[&Entry], change: &Change, owner: bool) -> Result<(), Error> {
    let previous = heads
        .iter()
        .find(|e| e.change.place == change.place && e.change.source == change.source);
    let revision = previous
        .map_or(0, |e| e.change.revision)
        .checked_add(1)
        .ok_or(Error::Overflow)?;
    if change.revision != revision || change.replaces != previous.map(|e| e.signed.act) {
        return Err(Error::Conflict);
    }
    if !present(&change.source)
        || !present(&change.words)
        || !change.limits.iter().all(|l| l.valid(&change.place))
    {
        return Err(Error::Invalid);
    }
    let other = heads
        .iter()
        .filter(|e| Some(e.signed.act) != change.replaces);
    providers(other.flat_map(|e| &e.change.limits).chain(&change.limits))?;
    let old = previous.map_or(&[][..], |e| e.change.limits.as_slice());
    check_units(old, &change.limits)?;
    if !owner {
        tightening(heads, old, &change.limits)?;
    }
    Ok(())
}

/// Authenticate even a replay. No failed check, including on an old act, mutates the copy.
pub fn import(
    snapshot: &mut Snapshot,
    acts: &dyn Acts,
    act: Id,
    payload: &[u8],
) -> Result<Entry, Error> {
    let Validated { entry, append_at } = validate(snapshot, acts, act, payload)?;
    if append_at.is_some() {
        snapshot.history.push(entry.clone());
    }
    Ok(entry)
}

/// A replay returns its original entry without scheduling a second append.
pub(super) struct Validated {
    pub entry: Entry,
    pub append_at: Option<usize>,
}

pub(super) fn validate(
    snapshot: &Snapshot,
    acts: &dyn Acts,
    act: Id,
    payload: &[u8],
) -> Result<Validated, Error> {
    let signed = acts
        .authenticate(act, payload)
        .filter(|s| s.act == act)
        .ok_or(Error::Unauthenticated)?;
    let person = signed.who.person_id().ok_or(Error::Unauthenticated)?;
    let change: Change = postcard::from_bytes(payload).map_err(|_| Error::Invalid)?;
    if postcard::to_allocvec(&change).map_err(|_| Error::Invalid)? != payload {
        return Err(Error::Invalid);
    }
    let entry = Entry { signed, change };
    if let Some(prior) = snapshot.history.iter().find(|e| e.signed.act == act) {
        if prior != &entry {
            return Err(Error::Unauthenticated);
        }
        return Ok(Validated { entry, append_at: None });
    }
    check_replacement(
        &current(snapshot),
        &entry.change,
        acts.owners_at(act).contains(&person),
    )?;
    Ok(Validated { entry, append_at: Some(snapshot.history.len()) })
}

fn canonical(mut scope: Scope, names: &Providers) -> Result<Scope, Error> {
    if !scope.valid() {
        return Err(Error::Invalid);
    }
    if let Some(&provider) = names.get(scope.line.provider.as_str())
        && provider != scope.line.provider
    {
        scope.line.provider = provider.to_owned();
    }
    Ok(scope)
}

fn facts(usage: &[Use], names: &Providers, line: &LineKey) -> Result<Vec<Use>, Error> {
    use std::collections::btree_map::Entry;
    let mut unique = BTreeMap::new();
    for mut item in usage.iter().cloned() {
        item.scope = canonical(item.scope, names)?;
        match unique.entry(item.key) {
            Entry::Occupied(seen) if seen.get() != &item => return Err(Error::Conflict),
            Entry::Occupied(_) => (),
            Entry::Vacant(slot) => {
                slot.insert(item);
            }
        }
    }
    Ok(unique
        .into_values()
        .filter(|u| u.scope.line == *line)
        .collect())
}

fn effective(heads: &[&Entry], scope: &Scope, query: &QueryContext<'_>) -> Vec<Entry> {
    let applies = |rule: &Limit| {
        (rule.from..rule.until).contains(&query.at) && rule.scope.covers(scope, query.ancestors)
    };
    heads.iter()
        .copied()
        .filter(|entry| entry.change.limits.iter().any(applies))
        .cloned()
        .map(|mut entry| {
            entry.change.limits.retain(applies);
            entry
        })
        .collect()
}

fn remaining<'a>(cap: u64, mut usage: impl Iterator<Item = &'a Use>) -> Result<u64, Error> {
    let used = usage.try_fold(0u64, |sum, u| {
        sum.checked_add(u.held)
            .and_then(|n| n.checked_add(u.spent))
            .ok_or(Error::Overflow)
    })?;
    Ok(cap.saturating_sub(used))
}

fn intersect<T: Ord + Copy>(room: &mut Option<T>, left: T) {
    *room = Some(room.map_or(left, |n| n.min(left)));
}

enum Charge<'a> {
    Duration { ms: u64, price: &'a Tariff },
    Amount(u64),
}

impl Charge<'_> {
    fn quote(&self) -> Result<u64, Error> {
        match self {
            Self::Duration { ms, price } => price.quote(*ms),
            Self::Amount(amount) => Ok(*amount),
        }
    }

    fn within(&self, maximum: &Tariff) -> Result<bool, Error> {
        match self {
            Self::Duration { price, .. } => price.within(maximum),
            Self::Amount(_) => Ok(false),
        }
    }
}

#[derive(Default)]
struct Bounds {
    room: Option<u64>,
    slots: Option<u32>,
    priced_out: bool,
    authorized: bool,
}

impl Bounds {
    fn apply(
        &mut self,
        rule: &Limit,
        at: Moment,
        charge: &Charge<'_>,
        facts: &[Use],
    ) -> Result<(), Error> {
        self.authorized = true;
        if let Some(maximum) = &rule.max_price {
            self.priced_out |= !charge.within(maximum)?;
        }
        let scoped = facts
            .iter()
            .filter(|u| rule.scope.covers(&u.scope, &u.ancestors));
        // Occupancy is live, even if the operation started in an earlier billing period.
        if let Some(slots) = rule.slots {
            let left = scoped
                .clone()
                .filter(|u| u.occupied)
                .fold(slots, |n, _| n.saturating_sub(1));
            intersect(&mut self.slots, left);
        }
        let period = |from, until, cap| {
            remaining(
                cap,
                scoped.clone().filter(|u| (from..until).contains(&u.at)),
            )
        };
        intersect(&mut self.room, period(rule.from, rule.until, rule.cap)?);
        for w in &rule.windows {
            if (w.from..w.until).contains(&at) {
                intersect(&mut self.room, period(w.from, w.until, w.cap)?);
            }
        }
        Ok(())
    }
}

/// Show current matching limits in import order. The caller supplies complete issuer
/// facts and the tariff in the line's unit (one unit per 1000 ms for subscription seconds).
pub fn show(snapshot: &Snapshot, query: &Query) -> Result<Shown, Error> {
    let context = QueryContext {
        scope: &query.scope,
        ancestors: &query.ancestors,
        at: query.at,
        line_cap: query.line_cap,
        usage: &query.usage,
    };
    let charge = Charge::Duration {
        ms: query.duration_ms,
        price: &query.price,
    };
    evaluate(snapshot, &context, charge)
}

/// Check a trusted, already bounded amount in the scope's Line unit. An amount has no
/// time rate, so a matching price ceiling denies it and remains in the effective limits.
pub fn show_amount(
    snapshot: &Snapshot,
    query: &QueryContext<'_>,
    amount: u64,
) -> Result<Shown, Error> {
    evaluate(snapshot, query, Charge::Amount(amount))
}

fn evaluate(
    snapshot: &Snapshot,
    query: &QueryContext<'_>,
    charge: Charge<'_>,
) -> Result<Shown, Error> {
    let heads = current(snapshot);
    let names = providers(limits(&heads))?;
    let scope = canonical(query.scope.clone(), &names)?;
    let facts = facts(query.usage, &names, &scope.line)?;
    let quote = charge.quote()?;
    let effective = effective(&heads, &scope, query);
    let mut bounds = Bounds::default();
    if let Some(cap) = query.line_cap {
        bounds.room = Some(remaining(cap, facts.iter())?);
    }
    for rule in effective
        .iter()
        .flat_map(|e| &e.change.limits)
        .filter(|l| l.bounds())
    {
        bounds.apply(rule, query.at, &charge, &facts)?;
    }
    let permitted = scope.line.class != Class::Cash || bounds.authorized;
    let room = if permitted { bounds.room } else { Some(0) };
    let allowed = permitted
        && !bounds.priced_out
        && bounds.slots != Some(0)
        && room.is_none_or(|n| quote <= n);
    Ok(Shown {
        scope,
        effective,
        quote,
        room,
        slots_left: bounds.slots,
        allowed,
    })
}

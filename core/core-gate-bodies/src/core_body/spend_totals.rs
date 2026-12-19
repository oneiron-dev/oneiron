use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn overflow() -> Refusal {
    Refusal::new(core_line::words::COUNT_OVERFLOW, "spend total does not fit")
}
fn add(n: u64, amount: u64) -> Result<u64, Refusal> {
    n.checked_add(amount).ok_or_else(overflow)
}

impl SpendTotal {
    fn empty(e: &SpendEntry, group: Group) -> Self {
        Self {
            group,
            unit: e.unit.clone(),
            period: e.period.clone(),
            from: e.from,
            until: e.until,
            actual: 0,
            exposure: 0,
            slots: 0,
            returned: 0,
            remaining: None,
            cash: Some(0),
            suspended: false,
        }
    }
    fn include(&mut self, e: &SpendEntry, last: bool) -> Result<(), Refusal> {
        self.actual = add(self.actual, e.charged)?;
        self.returned = add(self.returned, e.returned)?;
        self.cash = self.cash.zip(e.cash).map(|(a, b)| add(a, b)).transpose()?;
        if last {
            self.exposure = add(self.exposure, e.exposure)?;
            self.slots = self
                .slots
                .checked_add(u32::from(e.occupied))
                .ok_or_else(overflow)?;
            self.suspended |= e.suspended;
        }
        Ok(())
    }
}

// The answer's order of a period's totals, kept here so the public Group stays as
// declared: the dimensions in Group's order, then ascending by string or Id.
#[derive(PartialEq, Eq, Clone)]
struct Dimension(Group);
impl Dimension {
    fn key(&self) -> (u8, &str, &str, Option<&Id>) {
        match &self.0 {
            Group::Line => (0, "", "", None),
            Group::Provider(provider) => (1, provider, "", None),
            Group::Account { provider, account } => (2, provider, account, None),
            Group::Person(person) => (3, "", "", Some(person)),
            Group::Job(order) => (4, "", "", Some(order)),
        }
    }
}
impl Ord for Dimension {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}
impl PartialOrd for Dimension {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn groups(e: &SpendEntry) -> impl Iterator<Item = Dimension> {
    let job = match e.operation {
        SpendOperation::Job { order, .. } => Some(Group::Job(order)),
        _ => None,
    };
    [
        Group::Line,
        Group::Provider(e.provider.clone()),
        Group::Account {
            provider: e.provider.clone(),
            account: e.account.clone(),
        },
        Group::Person(e.person),
    ]
    .into_iter()
    .chain(job)
    .map(Dimension)
}

// A restriction is provider local, even when the displayed dimension (person,
// for example) spans providers. Measure each such pool once, not once per limit.
#[derive(PartialOrd, Ord, PartialEq, Eq, Clone)]
enum Pool {
    Provider(String),
    Account(String, String),
    Person(String, Id),
    Tree(String, Id),
}

fn pool_of(provider: &str, group: &Group) -> Option<Pool> {
    match group {
        Group::Provider(p) => Some(Pool::Provider(p.clone())),
        Group::Account { provider, account } => {
            Some(Pool::Account(provider.clone(), account.clone()))
        }
        Group::Person(p) => Some(Pool::Person(provider.to_owned(), *p)),
        Group::Line | Group::Job(_) => None,
    }
}

#[derive(Default)]
struct Period {
    totals: BTreeMap<Dimension, SpendTotal>,
    used: BTreeMap<Pool, u64>,
    caps: BTreeMap<Pool, u64>,
    person_pools: BTreeMap<Id, BTreeSet<Pool>>,
}
impl Period {
    fn record_caps(&mut self, (e, direct, trees): &Fact) {
        let caps = direct
            .iter()
            .filter_map(|(g, n)| Some((pool_of(&e.provider, g)?, *n)))
            .chain(
                trees
                    .iter()
                    .map(|(root, n)| (Pool::Tree(e.provider.clone(), *root), *n)),
            );
        for (pool, n) in caps {
            let cap = self.caps.entry(pool).or_insert(n);
            *cap = (*cap).min(n);
        }
    }
    fn record_used(&mut self, e: &SpendEntry, amount: u64) -> Result<(), Refusal> {
        let mut pools = BTreeSet::from([
            Pool::Provider(e.provider.clone()),
            Pool::Account(e.provider.clone(), e.account.clone()),
            Pool::Person(e.provider.clone(), e.person),
        ]);
        let my_pools = self.person_pools.entry(e.person).or_default();
        my_pools.insert(Pool::Person(e.provider.clone(), e.person));
        for root in e.parents.iter().chain([&e.person]) {
            let tree = Pool::Tree(e.provider.clone(), *root);
            my_pools.insert(tree.clone());
            pools.insert(tree);
        }
        for pool in pools {
            let used = self.used.entry(pool).or_default();
            *used = add(*used, amount)?;
        }
        Ok(())
    }
    fn include(&mut self, fact: &Fact, last: bool) -> Result<(), Refusal> {
        let e = &fact.0;
        self.record_caps(fact);
        let amount = add(e.charged, if last { e.exposure } else { 0 })?;
        self.record_used(e, amount)?;
        for group in groups(e) {
            self.totals
                .entry(group.clone())
                .or_insert_with(|| SpendTotal::empty(e, group.0))
                .include(e, last)?;
        }
        Ok(())
    }
    fn left(&self, pool: &Pool) -> Option<u64> {
        let cap = *self.caps.get(pool)?;
        Some(cap.saturating_sub(self.used.get(pool).copied().unwrap_or(0)))
    }
    // A line cap, a provider cap and an account cap are separate pools.
    // A tighter cap in another dimension does not change this one's balance.
    fn remaining(&self, t: &SpendTotal, cap: core_line::Cap) -> Result<Option<u64>, Refusal> {
        Ok(match &t.group {
            // Line counts also contain other periods and unrelated legacy charges.
            Group::Line => match cap {
                core_line::Cap::AtMost(limit) => {
                    Some(limit.saturating_sub(add(t.actual, t.exposure)?))
                }
                core_line::Cap::Uncapped => None,
            },
            Group::Provider(provider) => self.left(&Pool::Provider(provider.clone())),
            Group::Account { provider, account } => {
                self.left(&Pool::Account(provider.clone(), account.clone()))
            }
            Group::Person(person) => self
                .person_pools
                .get(person)
                .into_iter()
                .flatten()
                .filter_map(|pool| self.left(pool))
                .min(),
            Group::Job(_) => None,
        })
    }
    fn finish(self, cap: core_line::Cap) -> Result<Vec<SpendTotal>, Refusal> {
        let mut totals = Vec::new();
        for total in self.totals.values() {
            let mut total = total.clone();
            total.remaining = self.remaining(&total, cap)?;
            totals.push(total);
        }
        Ok(totals)
    }
}

pub(super) fn sum(history: &[Fact], cap: core_line::Cap) -> Result<Vec<SpendTotal>, Refusal> {
    let mut periods = BTreeMap::<_, Period>::new();
    let mut seen = BTreeSet::new();
    for fact in history.iter().rev() {
        let e = &fact.0;
        let last = seen.insert((e.line, e.generation, e.hold, e.take, e.effect));
        periods
            .entry((&e.unit, &e.period, e.from, e.until))
            .or_default()
            .include(fact, last)?;
    }
    let mut totals = Vec::new();
    for period in periods.into_values() {
        totals.extend(period.finish(cap)?);
    }
    Ok(totals)
}

//! `gpu.pool.read`: the picture of the pool, dated. Every age is made at the read and none is kept.

use super::book::{Book, all};
use super::*;
use crate::fleet::card::{self, BookingSeen, CardSeen};
use std::collections::BTreeMap;

/// The units one booker has of one grant. `None`: bookers this reader is not shown, together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Booked {
    pub booker: Option<Id>,
    pub held: u64,
    pub used: u64,
}

/// One grant of an account, as last read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub period: Period,
    pub unit: Name,
    pub granted: u64,
    pub balance: u64,
    pub cash: Cash,
    pub read_at: Moment,
    pub age_ms: u64,
    /// Too old, or of a period that is over: it starts nothing.
    pub stale: bool,
    pub bookers: Vec<Booked>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeSeen {
    pub key: String,
    pub kind: Name,
    pub since: Moment,
    /// Who booked it here. `None`: a runtime the pool did not ask for.
    pub booker: Option<Id>,
    /// When the provider last showed it. `None`: its assignment is newer than the last reading.
    pub seen_at: Option<Moment>,
    pub letting_go: bool,
}

/// What asks for one kind came to at one account: the counts, and the newest of each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindSeen {
    pub kind: Name,
    pub assigned: u64,
    pub refused: u64,
    pub assignments: Vec<Assignment>,
    pub refusals: Vec<Refused>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub account: Account,
    pub permitted: bool,
    /// Why nothing is asked there now. Empty: it is open.
    pub closed: Vec<Closed>,
    pub asked_at: Option<Moment>,
    pub refused_rounds: u64,
    pub pending: Option<Intent>,
    /// One entry a period, the last one first. No total is made of two.
    pub grants: Vec<Grant>,
    pub slots_used: u64,
    pub slots: Option<u32>,
    pub runtimes: Vec<RuntimeSeen>,
    pub kinds: Vec<KindSeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    pub at: Moment,
    pub carrier: Option<Id>,
    /// The round that waits for the carrier.
    pub due: Option<Due>,
    pub round: Round,
    /// In the refill order; an account that is no longer permitted comes last, while something is open there.
    pub accounts: Vec<AccountSeen>,
    pub wants: Vec<WantSeen>,
    /// The runtimes attached now, in the order they came: whose turn a job or a lane may take there.
    pub cards: Vec<CardSeen>,
    /// The jobs booked on them, the first one first: every one that stands, and the newest of those that are over.
    pub bookings: Vec<BookingSeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantSeen {
    pub id: Id,
    pub want: Want,
    /// A runtime of it ended: the watch asks for it again from here on.
    pub rests_until: Option<Moment>,
}

/// What one reader is shown. The Owner and the carrier see every booker; anyone else sees the bookings inside the
/// place of the call, and the rest only as units and slots that are taken.
struct Reader<'a> {
    whole: bool,
    place: &'a Place,
    history: usize,
}

impl Reader<'_> {
    fn sees(&self, choice: &Choice) -> bool {
        self.whole || choice.place.is_inside(self.place)
    }
}

pub(super) fn read(c: &Call) -> Result<Answer, Refusal> {
    let PoolAsk { history } = c.args()?;
    let book = Book::load(c)?;
    let carrier = book.carrier.map(|(machine, _)| machine);
    let carries = carrier.is_some_and(|machine| c.cx.actor == Holder::machine(machine));
    let reader = Reader {
        whole: !c.core.called_by_a_body() && (carries || c.cx.actor_is_owner(&c.core.owners()?)),
        place: &c.cx.place,
        history: history as usize,
    };
    let mut assigned: Vec<Assignment> = all(c, &ASSIGNMENT)?;
    assigned.sort_by_key(|one| std::cmp::Reverse(one.at));
    let mut refused: Vec<Refused> = all(c, &REFUSAL)?;
    refused.sort_by_key(|one| std::cmp::Reverse(one.at));

    let permitted: Vec<&Account> = book.permitted.iter().map(|(account, _)| account).collect();
    let left = book
        .gates
        .values()
        .filter(|gate| !permitted.contains(&&gate.account))
        .filter(|gate| gate.pending.is_some() || !gate.live.is_empty() || !gate.owed.is_empty());
    let accounts = permitted
        .iter()
        .filter_map(|account| book.gates.get(*account));
    let accounts = accounts
        .chain(left)
        .map(|gate| account_seen(&book, &reader, gate, &assigned, &refused))
        .collect();
    let mine = |place: &Place| reader.whole || place.is_inside(reader.place);
    let wants = book.wants.iter().filter(|open| mine(&open.place));
    let (cards, bookings) = card::seen(c, mine, reader.history)?;
    Ok(answer(&Pool {
        at: book.now,
        carrier,
        due: book.due,
        round: book.round.clone(),
        accounts,
        wants: wants
            .map(|open| WantSeen {
                id: open.id,
                want: open.want.clone(),
                rests_until: book.rests_until(open.id),
            })
            .collect(),
        cards,
        bookings,
    }))
}

fn account_seen(
    book: &Book,
    reader: &Reader,
    gate: &Gate,
    assigned: &[Assignment],
    refused: &[Refused],
) -> AccountSeen {
    let account = &gate.account;
    let here = |intent: &Intent| intent.choice.account == *account;
    let assigned: Vec<&Assignment> = assigned.iter().filter(|a| here(&a.intent)).collect();
    let refused: Vec<&Refused> = refused.iter().filter(|r| here(&r.intent)).collect();
    let mut periods: Vec<&Observation> = book.seen.get(account).into_iter().flatten().collect();
    periods.sort_by_key(|one| std::cmp::Reverse(one.reading.period.from));
    let grants = periods
        .iter()
        .map(|one| grant(book, reader, gate, &one.reading, &assigned));
    AccountSeen {
        account: account.clone(),
        permitted: book.permitted.iter().any(|(other, _)| other == account),
        closed: book.closed(account),
        asked_at: gate.asked_at,
        refused_rounds: gate.refused.len() as u64,
        pending: gate
            .pending
            .clone()
            .filter(|intent| reader.sees(&intent.choice)),
        grants: grants.collect(),
        slots_used: book.occupied(gate) as u64,
        slots: book.newest(account).map(|one| one.reading.slots),
        runtimes: runtimes(book, reader, gate),
        kinds: kinds(reader, &assigned, &refused),
    }
}

/// The bookings of this one period beside its last reading.
fn grant(
    book: &Book,
    reader: &Reader,
    gate: &Gate,
    reading: &Reading,
    assigned: &[&Assignment],
) -> Grant {
    let mut bookers: BTreeMap<Option<Id>, (u64, u64)> = BTreeMap::new();
    let settled = assigned.iter().map(|a| (&a.intent.choice, a.charged));
    let pending = gate.pending.iter().map(|intent| (&intent.choice, None));
    for (choice, charged) in settled.chain(pending) {
        if choice.period.from != reading.period.from {
            continue;
        }
        let who = reader.sees(choice).then_some(choice.booker);
        let units = bookers.entry(who).or_default();
        match charged {
            Some(used) => units.1 = units.1.saturating_add(used),
            None => units.0 = units.0.saturating_add(choice.amount),
        }
    }
    Grant {
        period: reading.period,
        unit: reading.unit.clone(),
        granted: reading.granted,
        balance: reading.balance,
        cash: reading.cash,
        read_at: reading.at,
        age_ms: book.now.0.saturating_sub(reading.at.0),
        stale: book.is_stale(reading),
        bookers: bookers
            .into_iter()
            .map(|(booker, (held, used))| Booked { booker, held, used })
            .collect(),
    }
}

fn runtimes(book: &Book, reader: &Reader, gate: &Gate) -> Vec<RuntimeSeen> {
    let reading = book.newest(&gate.account).map(|one| &one.reading);
    let shown = reading.map_or(&[][..], |reading| &reading.runtimes);
    let ours: Vec<&Assignment> = book.attached(gate).collect();
    let mut out = Vec::new();
    for assignment in ours.iter().filter(|a| reader.sees(&a.intent.choice)) {
        let seen = shown
            .iter()
            .any(|runtime| runtime.key == assignment.runtime);
        out.push(RuntimeSeen {
            key: assignment.runtime.clone(),
            kind: assignment.intent.choice.kind.clone(),
            since: assignment.at,
            booker: Some(assignment.intent.choice.booker),
            seen_at: reading.filter(|_| seen).map(|reading| reading.at),
            letting_go: assignment.letting_go,
        });
    }
    let strangers = shown.iter().filter(|runtime| {
        reader.whole
            && ours
                .iter()
                .all(|assignment| assignment.runtime != runtime.key)
    });
    out.extend(strangers.map(|runtime| RuntimeSeen {
        key: runtime.key.clone(),
        kind: runtime.kind.clone(),
        since: runtime.since,
        booker: None,
        seen_at: reading.map(|reading| reading.at),
        letting_go: reading.is_some_and(|reading| reading.letting_go.contains(&runtime.key)),
    }));
    out
}

fn kinds(reader: &Reader, assigned: &[&Assignment], refused: &[&Refused]) -> Vec<KindSeen> {
    let mut kinds: BTreeMap<&Name, KindSeen> = BTreeMap::new();
    let empty = |kind: &Name| KindSeen {
        kind: kind.clone(),
        assigned: 0,
        refused: 0,
        assignments: Vec::new(),
        refusals: Vec::new(),
    };
    for one in assigned {
        let choice = &one.intent.choice;
        let seen = kinds
            .entry(&choice.kind)
            .or_insert_with(|| empty(&choice.kind));
        seen.assigned += 1;
        if reader.sees(choice) && seen.assignments.len() < reader.history {
            seen.assignments.push((*one).clone());
        }
    }
    for one in refused {
        let choice = &one.intent.choice;
        let seen = kinds
            .entry(&choice.kind)
            .or_insert_with(|| empty(&choice.kind));
        seen.refused += u64::from(matches!(one.no, No::Refused { .. }));
        if reader.sees(choice) && seen.refusals.len() < reader.history {
            seen.refusals.push((*one).clone());
        }
    }
    kinds.into_values().collect()
}

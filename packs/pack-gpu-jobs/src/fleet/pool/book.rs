//! The pool as one act reads it, and the few ways it may move. A verb loads the book, moves it once and saves what
//! changed. Past the load nothing here reads a row, a Setting or a clock.

use super::*;
use crate::quote::credit;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The gate and refill Settings in force.
#[derive(Clone, Debug)]
pub(super) struct Rules {
    pub quantum_ms: u64,
    pub ask_gap_ms: u64,
    pub early_gap_ms: u64,
    pub refused_rounds: u64,
    pub full_ms: u64,
    pub stale_ms: u64,
    pub rates: BTreeMap<String, u64>,
}

impl Rules {
    fn read(c: &Call) -> Rules {
        let rates = c.setting(&RATES).and_then(Value::as_map);
        let rate = |(kind, units): (&String, &Value)| {
            Some((kind.clone(), u64::try_from(units.as_int()?).ok()?))
        };
        Rules {
            quantum_ms: c.setting_int(&QUANTUM_MS, defaults::QUANTUM_MS),
            ask_gap_ms: c.setting_int(&ASK_GAP_MS, defaults::ASK_GAP_MS),
            early_gap_ms: c.setting_int(&EARLY_GAP_MS, defaults::EARLY_GAP_MS),
            refused_rounds: c.setting_int(&REFUSED_ROUNDS, defaults::REFUSED_ROUNDS),
            full_ms: c.setting_int(&FULL_MS, defaults::FULL_MS),
            stale_ms: c.setting_int(&READING_STALE_MS, defaults::READING_STALE_MS),
            rates: rates.into_iter().flatten().filter_map(rate).collect(),
        }
    }

    /// What a quantum of the kind costs at the account; none while no rate says it.
    fn units(&self, account: &Account, kind: &Name) -> Option<u64> {
        let rate = self.rates.get(&format!("{}/{kind}", account.provider));
        rate.copied().filter(|n| *n > 0 && self.quantum_ms > 0)
    }
}

/// The accounts the allowlist names, each with the lines that may pay there, in the refill order.
pub(in super::super) fn permitted(c: &Call) -> Vec<(Account, Vec<Id>)> {
    let texts = |value: &Value| -> Vec<String> {
        let list = value.as_list().unwrap_or_default();
        list.iter()
            .filter_map(|v| v.as_text().map(str::to_owned))
            .collect()
    };
    let order = c.setting(&REFILL_ORDER).map(texts).unwrap_or_default();
    let entries = c.setting(&ACCOUNTS).and_then(Value::as_map);
    let mut accounts: Vec<(Account, Vec<Id>)> = entries
        .into_iter()
        .flatten()
        .filter_map(|(text, lines)| {
            let lines = texts(lines);
            Some((
                Account::parse(text)?,
                lines.iter().filter_map(|l| id_of(l)).collect(),
            ))
        })
        .collect();
    accounts.sort_by_cached_key(|(account, _)| {
        let text = account.text();
        let rank = order.iter().position(|named| *named == text);
        (rank.unwrap_or(order.len()), text)
    });
    accounts
}

/// Whether some account may be asked for it, at a rate that is known.
pub(in super::super) fn has_a_price(c: &Call, ask: &Ask) -> bool {
    let rules = Rules::read(c);
    permitted(c).iter().any(|(account, _)| {
        let named = ask.account.as_ref().is_none_or(|name| name == account);
        let priced = |kind: &Name| rules.units(account, kind).is_some();
        named && ask.kinds.iter().any(priced)
    })
}

/// A want that was neither dropped nor has run out.
#[derive(Clone, Debug)]
pub(super) struct Open {
    pub id: Id,
    pub place: Place,
    pub want: Want,
    /// The last intent started for it.
    pub started: Option<Id>,
}

impl Open {
    /// Whether an ask may still be made for it: a want that is not kept has one.
    fn takes_an_ask(&self) -> bool {
        self.want.ask.kept || self.started.is_none()
    }
}

/// The want, while an ask may be made for it.
pub(super) fn open_want(c: &Call, id: Id) -> Result<Option<Open>, Refusal> {
    let key = RowKey::by_id(WANT, id);
    let Some(row) = c.view.get(&key) else {
        return Ok(None);
    };
    let want: Want = decode(&row)?;
    let stands = !want.dropped && c.cx.at < want.ask.until;
    let open = Open {
        id,
        place: row.place,
        want,
        started: stored(c, &RowKey::by_id(STARTED, id))?,
    };
    Ok(Some(open).filter(|open| stands && open.takes_an_ask()))
}

#[derive(Clone, Debug)]
pub(super) struct Book {
    pub now: Moment,
    pub rules: Rules,
    /// The registered machine, in the generation it is enrolled under now.
    pub carrier: Option<(Id, Generation)>,
    pub permitted: Vec<(Account, Vec<Id>)>,
    pub allowed_by: Vec<Id>,
    pub gates: BTreeMap<Account, Gate>,
    pub seen: BTreeMap<Account, Vec<Observation>>,
    /// The assignments the gates name: attached, or over and not settled.
    pub held: BTreeMap<Id, Assignment>,
    /// Oldest first.
    pub wants: Vec<Open>,
    /// The round that waits for its carrier.
    pub due: Option<Due>,
    pub round: Round,
    /// The refusals this act learned.
    pub refusals: Vec<Refused>,
}

/// Every row of one of the pool's tables.
pub(in super::super) fn all<T: Serialize + DeserializeOwned>(
    c: &Call,
    table: &Name,
) -> Result<Vec<T>, Refusal> {
    let rows = c.view.scan(table, &[]);
    rows.iter().map(|(_, row)| decode(row)).collect()
}

impl Book {
    pub fn load(c: &Call) -> Result<Book, Refusal> {
        let permitted = permitted(c);
        let mut gates = BTreeMap::new();
        for (account, _) in &permitted {
            gates.insert(account.clone(), Gate::new(account.clone()));
        }
        for gate in all::<Gate>(c, &ACCOUNT)? {
            gates.insert(gate.account.clone(), gate);
        }
        let mut seen: BTreeMap<Account, Vec<Observation>> = BTreeMap::new();
        for one in all::<Observation>(c, &OBSERVATION)? {
            seen.entry(one.reading.account.clone())
                .or_default()
                .push(one);
        }
        let mut held = BTreeMap::new();
        for id in gates.values().flat_map(|g| g.live.iter().chain(&g.owed)) {
            if let Some(assignment) = stored(c, &RowKey::by_id(ASSIGNMENT, *id))? {
                held.insert(*id, assignment);
            }
        }
        let mut wants = Vec::new();
        for (key, _) in c.view.scan(&WANT, &[]) {
            if let Some(id) = Id::from_stored(&key) {
                wants.extend(open_want(c, id)?);
            }
        }
        wants.sort_by_key(|open| (open.want.at, open.id));
        let origin = c.core.setting_origin(&ACCOUNTS);
        let round: Round = stored(c, &round_key())?.unwrap_or_default();
        let due: Option<Due> = stored(c, &due_key())?;
        Ok(Book {
            now: c.cx.at,
            rules: Rules::read(c),
            carrier: registered(c),
            permitted,
            allowed_by: origin.map_or_else(
                |_| Vec::new(),
                |origin| origin.acts.iter().map(|act| act.act).collect(),
            ),
            gates,
            seen,
            held,
            wants,
            due: due.filter(|due| due.round > round.taken),
            round,
            refusals: Vec::new(),
        })
    }

    pub fn save(&self, c: &Call, mut batch: Batch) -> Result<Batch, Refusal> {
        // An account has its row from its first reading on, so every later act finds it.
        for gate in self
            .gates
            .values()
            .filter(|g| self.seen.contains_key(&g.account))
        {
            batch = put(c, batch, account_key(&gate.account), gate)?;
        }
        for one in self.seen.values().flatten() {
            batch = put(c, batch, observation_key(&one.reading), one)?;
        }
        for (id, assignment) in &self.held {
            batch = put(c, batch, RowKey::by_id(ASSIGNMENT, *id), assignment)?;
        }
        for refused in &self.refusals {
            let key = RowKey::by_id(REFUSAL, refused.intent.id);
            batch = put(c, batch, key, refused)?;
        }
        put(c, batch, round_key(), &self.round)
    }

    /// The last reading of the account, whatever period it is of and however old it is.
    pub fn newest(&self, account: &Account) -> Option<&Observation> {
        self.seen.get(account)?.iter().max_by_key(|o| o.reading.at)
    }

    pub fn is_stale(&self, reading: &Reading) -> bool {
        let age = self.now.0.checked_sub(reading.at.0);
        age.is_none_or(|age| age > self.rules.stale_ms) || !reading.period.holds(self.now)
    }

    /// The one reading an ask may rest on: the last one, of the period that runs now, not stale, made by the carrier
    /// as it is enrolled now, and no older than the last runtime that came or went.
    pub fn current(&self, account: &Account) -> Option<&Observation> {
        let changed = self.gates.get(account).and_then(|gate| gate.changed_at);
        self.newest(account).filter(|one| {
            Some((one.stamp.machine, Generation::of(&one.stamp))) == self.carrier
                && !self.is_stale(&one.reading)
                && changed.is_none_or(|at| at <= one.reading.at)
        })
    }

    pub fn attached<'a>(&'a self, gate: &'a Gate) -> impl Iterator<Item = &'a Assignment> {
        gate.live.iter().filter_map(|id| self.held.get(id))
    }

    /// Every runtime that holds a slot at the account: one the provider shows, one it was asked to let go and has not
    /// confirmed gone, and one of ours whose end nobody has told.
    fn runtimes<'a>(&'a self, gate: &'a Gate) -> BTreeSet<&'a str> {
        let shown = self.newest(&gate.account).map(|one| &one.reading);
        let of = |reading: &'a Reading| {
            let attached = reading.runtimes.iter().map(|runtime| runtime.key.as_str());
            attached.chain(reading.letting_go.iter().map(String::as_str))
        };
        let ours = self.attached(gate).map(|a| a.runtime.as_str());
        shown.into_iter().flat_map(of).chain(ours).collect()
    }

    /// The slots taken; an ask whose outcome is open may have taken one.
    pub fn occupied(&self, gate: &Gate) -> usize {
        self.runtimes(gate).len() + usize::from(gate.pending.is_some())
    }

    /// Everything that stands between the account and an ask now. Empty: it is open.
    pub fn closed(&self, account: &Account) -> Vec<Closed> {
        let mut why = Vec::new();
        let paid = |(other, lines): &(Account, Vec<Id>)| other == account && !lines.is_empty();
        if !self.permitted.iter().any(paid) {
            why.push(Closed::NotPermitted);
        }
        let Some(gate) = self.gates.get(account) else {
            return why;
        };
        if gate.pending.is_some() {
            why.push(Closed::Unconfirmed);
        }
        let after = |from: Option<Moment>, ms: u64| {
            from.map(|at| Moment(at.0.saturating_add(ms)))
                .filter(|until| self.now < *until)
        };
        if let Some(open_at) = after(gate.asked_at, self.rules.ask_gap_ms) {
            why.push(Closed::AskedAt { open_at });
        }
        if gate.refused.len() as u64 >= self.rules.refused_rounds {
            why.push(Closed::Stopped);
        }
        if let Some(until) = after(gate.full_at, self.rules.full_ms) {
            why.push(Closed::Full { until });
        }
        match self.current(account).map(|one| &one.reading) {
            None => why.push(Closed::NoReading),
            Some(reading) => {
                if reading.cash != Cash::Impossible {
                    why.push(Closed::CashPossible);
                }
                if self.occupied(gate) >= reading.slots as usize {
                    why.push(Closed::NoSlot);
                }
            }
        }
        why
    }

    /// The units of the running period that nothing has spoken for. The balance says what was used up to the reading;
    /// an open ask and an attached runtime count whole beside it.
    fn free(&self, gate: &Gate, reading: &Reading) -> Option<u64> {
        let period = format!("{}-{}", reading.period.from.0, reading.period.until.0);
        let scope = credit::Scope {
            project: &gate.account.provider,
            account: &gate.account.name,
            period: &period,
            unit: reading.unit.as_str(),
        };
        let attached = self.attached(gate).map(|a| &a.intent);
        let open: Vec<(String, u64)> = attached
            .chain(&gate.pending)
            .map(|intent| (intent.id.to_hex(), intent.choice.amount))
            .collect();
        let entries: Vec<credit::Entry> = open
            .iter()
            .map(|(effect, bound)| credit::Entry {
                scope,
                effect,
                charge: credit::Charge::Held {
                    kind: credit::Kind::Own,
                    bound: *bound,
                    vcpus: 1,
                },
            })
            .collect();
        let snapshot = credit::Snapshot {
            scope,
            as_of: reading.at,
            through: reading.at,
            ends_at: reading.period.until,
            credit: reading.balance,
            vcpu_cap: reading.slots,
        };
        let policy = credit::Policy {
            max_age_ms: self.rules.stale_ms,
            margin_ms: 0,
            max_span_ms: u64::MAX,
            floor: 0,
        };
        let said = credit::statement(&snapshot, &entries, policy, self.now).ok()?;
        u64::try_from(said.free).ok()
    }

    /// An ask may be made for the want, and nobody holds or awaits a runtime for it.
    fn is_unserved(&self, open: &Open) -> bool {
        open.takes_an_ask()
            && self.gates.values().all(|gate| {
                let attached = self.attached(gate).map(|a| &a.intent);
                attached
                    .chain(&gate.pending)
                    .all(|intent| intent.choice.want != open.id)
            })
    }

    /// The ask for `open` at this account, when the account is open: of `first`, then of the kinds not refused since
    /// the last assignment, then of all of them again, the first that has a rate and that the period can pay whole.
    fn choice(
        &self,
        (account, lines): &(Account, Vec<Id>),
        open: &Open,
        cause: Cause,
        first: Option<&Name>,
    ) -> Option<Choice> {
        let ask = &open.want.ask;
        let named = cause == Cause::Direct && ask.account.is_some();
        let passes = |why: &Closed| named && *why == Closed::Stopped;
        if !self.closed(account).iter().all(passes) {
            return None;
        }
        let gate = self.gates.get(account)?;
        let reading = &self.current(account)?.reading;
        // A run that outlasted the period would draw on two grants.
        if self.now.0.checked_add(ask.run_ms)? > reading.period.until.0 {
            return None;
        }
        let free = self.free(gate, reading)?;
        let not_refused = ask.kinds.iter().filter(|kind| !gate.refused.contains(kind));
        let mut kinds = first.into_iter().chain(not_refused).chain(&ask.kinds);
        let (kind, units, amount) = kinds.find_map(|kind| {
            let units = self.rules.units(account, kind)?;
            let quanta = ask.run_ms.div_ceil(self.rules.quantum_ms);
            let amount = quanta.checked_mul(units)?;
            (amount <= free).then(|| (kind.clone(), units, amount))
        })?;
        Some(Choice {
            account: account.clone(),
            number: gate.asks + 1,
            lines: lines.clone(),
            cause,
            want: open.id,
            booker: open.want.booker,
            place: open.place,
            kind,
            period: reading.period,
            unit: reading.unit.clone(),
            quantum_ms: self.rules.quantum_ms,
            units,
            run_ms: ask.run_ms,
            amount,
        })
    }

    /// When the watch may ask for the want again, after a runtime of it ended.
    pub fn rests_until(&self, want: Id) -> Option<Moment> {
        let over = self.gates.values().flat_map(|gate| &gate.over);
        let until = over
            .filter(|over| over.want == want)
            .map(|over| Moment(over.at.0.saturating_add(self.rules.ask_gap_ms)));
        until.filter(|until| self.now < *until).max()
    }

    /// Every ask the pool would make now, the first one first: an early round, then a person's own ask, then, inside
    /// a round, the refill. The carrier may take a later one when the signed limits do not cover the one before it.
    pub fn choices(&self) -> Vec<Choice> {
        let early_gap = |at: Moment| self.now.0 >= at.0.saturating_add(self.rules.early_gap_ms);
        let early_open = self.round.early_at.is_none_or(early_gap);
        let early = self.permitted.iter().flat_map(|at| {
            let over = self.gates.get(&at.0).into_iter().flat_map(|g| &g.over);
            over.filter_map(move |over| {
                let open = self.wants.iter().find(|open| open.id == over.want)?;
                let period = self.current(&at.0)?.reading.period;
                let stands = early_open
                    && over.early
                    && period.from == over.period.from
                    && self.rests_until(over.want).is_some()
                    && self.is_unserved(open);
                stands
                    .then(|| self.choice(at, open, Cause::Early, Some(&over.kind)))
                    .flatten()
            })
        });
        let of = |kept: bool, cause: Cause| {
            let wants = self
                .wants
                .iter()
                .filter(move |open| open.want.ask.kept == kept && self.is_unserved(open));
            wants.flat_map(move |open| {
                let named = &open.want.ask.account;
                let there = self
                    .permitted
                    .iter()
                    .filter(move |at| named.as_ref().is_none_or(|name| *name == at.0));
                there.filter_map(move |at| self.choice(at, open, cause, None))
            })
        };
        let refill = of(true, Cause::Watch)
            .filter(|choice| self.round.open.is_some() && self.rests_until(choice.want).is_none());
        early
            .chain(of(false, Cause::Direct))
            .chain(refill)
            .collect()
    }

    /// The carrier's report: the round it takes up, then each account it read.
    pub fn report(
        &mut self,
        stamp: Stamp,
        round: Option<u64>,
        readings: Vec<Reading>,
    ) -> Result<(), Refusal> {
        let in_order = self.round.reported.as_ref().is_none_or(|last| {
            stamp.at >= last.at && (stamp.machine != last.machine || stamp.follows(last))
        });
        if stamp.at > self.now || !in_order {
            return Err(refuse(
                OLD_SAMPLE,
                "a report from the future or out of order",
            ));
        }
        if let Some(round) = round {
            let by = (stamp.machine, Generation::of(&stamp));
            let theirs = |due: Due| due.round == round && (due.machine, due.generation) == by;
            if !self.due.take().is_some_and(theirs) {
                return Err(refuse(
                    NO_SUCH_ROUND,
                    "no such round waits for this carrier",
                ));
            }
            self.round.taken = round;
        }
        self.round.open = round;
        for reading in readings {
            self.take(&stamp, reading)?;
        }
        self.round.reported = Some(stamp);
        Ok(())
    }

    fn take(&mut self, stamp: &Stamp, mut reading: Reading) -> Result<(), Refusal> {
        let account = reading.account.clone();
        let permitted = self.permitted.iter().any(|(other, _)| *other == account);
        let ours = |gate: &&Gate| permitted || gate.pending.is_some() || !gate.live.is_empty();
        let Some(mut gate) = self.gates.get(&account).filter(ours).cloned() else {
            return Err(refuse(
                NOT_PERMITTED,
                "a reading of an account the pool has no part in",
            ));
        };
        let last = self.newest(&account).map(|one| one.reading.at);
        if reading.at > stamp.at
            || !reading.period.holds(reading.at)
            || last.is_some_and(|at| reading.at < at)
        {
            return Err(refuse(
                OLD_SAMPLE,
                "a reading outside its report or its period, or older than the last",
            ));
        }
        let ended = std::mem::take(&mut reading.ended);
        for id in gate.live.clone() {
            let Some(held) = self.held.get_mut(&id) else {
                continue;
            };
            held.letting_go |= reading.letting_go.contains(&held.runtime);
            // An end from before the runtime came, or from after the reading, proves nothing: it stays held.
            let end = ended
                .iter()
                .find(|end| end.key == held.runtime && (held.at..=reading.at).contains(&end.at));
            let Some(end) = end else { continue };
            held.ended = Some(end.clone());
            gate.live.retain(|other| *other != id);
            gate.owed.push(id);
            gate.full_at = None;
            gate.changed_at = gate.changed_at.max(Some(end.at));
            let choice = &held.intent.choice;
            let one_quantum = self.rules.units(&account, &choice.kind);
            let has_units = one_quantum.is_some_and(|units| reading.balance >= units);
            let kept = |open: &Open| open.id == choice.want && open.want.ask.kept;
            if self.wants.iter().any(kept) {
                gate.over.push(Over {
                    want: choice.want,
                    kind: choice.kind.clone(),
                    period: choice.period,
                    at: end.at,
                    early: end.why.is_a_loss() && !held.letting_go && has_units,
                });
            }
        }
        let gap = self.rules.ask_gap_ms;
        let now = self.now;
        gate.over
            .retain(|over| now.0 < over.at.0.saturating_add(gap));
        let periods = self.seen.entry(account.clone()).or_default();
        periods.retain(|one| one.reading.period.from != reading.period.from);
        periods.push(Observation {
            stamp: stamp.clone(),
            reading,
        });
        self.gates.insert(account, gate);
        Ok(())
    }

    /// The intent `id`, while its outcome is open.
    pub fn pending(&self, id: Id) -> Option<&Intent> {
        let mut open = self.gates.values().filter_map(|gate| gate.pending.as_ref());
        open.find(|intent| intent.id == id)
    }

    /// Takes the account's gate for the choice. It answers the intent and the reading it rests on.
    pub fn claim(
        &mut self,
        id: Id,
        machine: Id,
        line: Id,
        choice: Choice,
    ) -> Result<(Intent, RowKey), Refusal> {
        let stands = choice.lines.contains(&line) && self.choices().contains(&choice);
        let now = self.now;
        let rests_on = self
            .current(&choice.account)
            .map(|one| observation_key(&one.reading));
        let gate = self.gates.get_mut(&choice.account);
        let (true, Some(rests_on), Some(gate)) = (stands, rests_on, gate) else {
            return Err(refuse(NOT_OPEN, "the pool would not make this ask now"));
        };
        if choice.cause == Cause::Early {
            self.round.early_at = Some(now);
            for over in gate.over.iter_mut().filter(|over| over.want == choice.want) {
                over.early = false;
            }
        }
        self.round.open = None;
        let intent = Intent {
            id,
            machine,
            line,
            allowed_by: self.allowed_by.clone(),
            at: now,
            choice,
        };
        gate.asks = intent.choice.number;
        gate.asked_at = Some(now);
        gate.pending = Some(intent.clone());
        Ok((intent, rests_on))
    }

    /// What became of the one intent a gate waits for.
    pub fn told(&mut self, told: Told) -> Result<(), Refusal> {
        let waits =
            |gate: &&Gate| matches!(&gate.pending, Some(intent) if intent.id == told.intent);
        let found = self.gates.values().find(waits).cloned();
        let Some((mut gate, intent)) =
            found.and_then(|mut gate| gate.pending.take().map(|intent| (gate, intent)))
        else {
            return Err(refuse(NO_SUCH_INTENT, "no gate waits for this intent"));
        };
        let at = told.at;
        if !(intent.at..=self.now).contains(&at) {
            return Err(refuse(
                OLD_SAMPLE,
                "a word from before its ask or from the future",
            ));
        }
        let no = match told.answered {
            Answered::Assigned { runtime } => {
                if runtime.is_empty() || self.attached(&gate).any(|a| a.runtime == runtime) {
                    return Err(refuse(RUNTIME_TAKEN, "another intent holds this runtime"));
                }
                gate.refused.clear();
                gate.full_at = None;
                gate.changed_at = gate.changed_at.max(Some(at));
                gate.live.push(intent.id);
                let assignment = Assignment {
                    runtime,
                    at,
                    letting_go: false,
                    ended: None,
                    charged: None,
                    intent,
                };
                self.held.insert(assignment.intent.id, assignment);
                self.gates.insert(gate.account.clone(), gate);
                return Ok(());
            }
            Answered::Refused { status, .. }
                if status == TOO_MANY_HELD && !self.runtimes(&gate).is_empty() =>
            {
                gate.full_at = Some(at);
                No::Full
            }
            Answered::Refused { status, why } => {
                gate.refused.push(intent.choice.kind.clone());
                No::Refused { status, why }
            }
            Answered::NotTaken => No::NotTaken,
            Answered::NotSent => No::NotSent,
        };
        // Units were held for every ask that was started, and for no other.
        if no != No::NotSent {
            gate.owed.push(intent.id);
        }
        self.refusals.push(Refused { intent, at, no });
        self.gates.insert(gate.account.clone(), gate);
        Ok(())
    }

    /// The issuer closed the hold of an intent that is over.
    pub fn settled(&mut self, settled: Settled) -> Result<(), Refusal> {
        let owes = |gate: &&mut Gate| gate.owed.contains(&settled.intent);
        let Some(gate) = self.gates.values_mut().find(owes) else {
            return Err(refuse(NO_SUCH_INTENT, "no gate owes this intent's hold"));
        };
        gate.owed.retain(|id| *id != settled.intent);
        if let Some(assignment) = self.held.get_mut(&settled.intent) {
            assignment.charged = Some(settled.charged);
        }
        Ok(())
    }
}

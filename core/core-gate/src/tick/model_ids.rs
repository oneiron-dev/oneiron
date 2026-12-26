//! The short numbers a model writes in place of full ids: who gives them, and when (rows home-issues-vault-ids-at-tick
//! and short-numbers-given-in-the-commit-that-owes-them).
//!
//! One machine gives them: the one that made the vault, until it hands its home over ([`Issuers`]). There a commit
//! that puts a row naming something with no number gives the number itself ([`given_or_owed`]): the row and its number
//! land together or not at all, so a refused commit takes none, and no second commit follows. Any other machine gives
//! nothing, owes nothing and waits for nothing: it writes the full id until the number arrives, and the pass over the
//! rows that stood begins there on the day the home is handed to it.
//!
//! The tick gives what no commit could ([`give`]): to a row a commit left a marker for, and, in one pass, to the rows
//! that stood before. That is upkeep: it comes after what is due, out of what that left of the budget, and a line at
//! the door goes first; the tick's report says `more` while some are left, and no other tick is asked for. Each number
//! is one commit, planned on the store as the commit before it left it. That commit clears the marker, or keeps the
//! place the pass came to.
//!
//! What is owed is given or found to be nothing, and is never dropped ([`Next`]). While the numbers of a hand-over come
//! in, the next one of a prefix may be one that cannot be told yet: a token is here and its high water is not. The
//! commit then leaves a marker, a marker that stands stays, and the pass owes one for the row it goes past. That holds
//! no other row up and asks for no other tick; the first tick after the missing rows came gives the number.

use super::{CoreCommit, PURPOSE_TICK, Pass, land};
use crate::Gate;
use crate::kinds::{self, WORK_MODEL_IDS, model_numbers};
use crate::open::overlay::Overlay;
use crate::types::ReceiptEnd;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_machine::{MachineId, MachinePart};
use core_memory::index::{decode_row_key, encode_row_key};
use core_replica::copies::HomeState;
use core_replica::copies::rows::{HandOverRecord, TABLE_HOME_HANDOVER};
use core_rows::memory::Holder;
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Marker, Op, Row, RowKey, Stamp, View, Want};
use core_store::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The machines that gave this vault's numbers, in turn, by the fold and by the records of the hand-overs, each of
/// them proved by the signed words of both machines before it stands here.
///
/// The machine that made the vault is the first. Only a hand-over that was adopted moves the numbers on: the old home
/// froze, both machines signed that the next one held every row that travels (the numbers and their high waters are
/// among them), and the next one took the home. A home that was only picked, a copy brought back from an image and a
/// machine nobody reaches move nothing.
pub(crate) struct Issuers {
    /// Those before `now`, each with the moment it froze.
    before: Vec<(MachineId, Moment)>,
    pub now: MachineId,
    /// `now` froze for a hand-over that is not decided yet: until it is, nobody gives a number.
    frozen: bool,
    /// Tells this term of `now` from its others: the decided hand-overs that name it.
    term: Id,
}

impl Issuers {
    /// `None` in a vault with no root, and where a record of a hand-over does not read: then nobody is known to give.
    pub fn of(view: &dyn View, machines: &MachinePart) -> Option<Issuers> {
        let first = machines.first_machine()?;
        let records = view.scan(&TABLE_HOME_HANDOVER, b"").into_iter();
        let records: Option<Vec<_>> = records.map(|(_, row)| row.read_in_form().ok()).collect();
        Some(Issuers::after(first, &records?))
    }

    /// From the machine that made the vault along the hand-overs that were adopted, each later than the one before.
    fn after(first: MachineId, records: &[HandOverRecord]) -> Issuers {
        let (mut before, mut now) = (Vec::<(MachineId, Moment)>::new(), first);
        loop {
            let since = before.last().map(|(_, froze)| *froze);
            let adopted = records.iter().filter(|h| h.state == HomeState::HomeIsB);
            let its_own = adopted.filter(|h| h.from == now && Some(h.at) > since);
            let Some(next) = its_own.min_by_key(|h| h.at) else {
                break;
            };
            before.push((now, next.at));
            now = next.to;
        }
        let mut term = now.0.to_stored().to_vec();
        let mut frozen = false;
        for h in records.iter().filter(|h| h.from == now || h.to == now) {
            match h.state {
                HomeState::HomeIsA | HomeState::HomeIsB => term.extend(h.id.to_stored()),
                HomeState::SealedNotYetAdopted => frozen |= h.from == now,
                _ => {}
            }
        }
        Issuers {
            before,
            now,
            frozen,
            term: Id::of(PURPOSE_TICK, &[b"a term of the numbers", &term]),
        }
    }

    /// True when the machine `stamp` names gave the numbers then: the last one at any moment, one before it up to the
    /// moment it froze, by its own clock.
    pub fn wrote(&self, stamp: &Stamp) -> bool {
        let in_its_term = |(machine, froze): &(MachineId, Moment)| {
            machine.0 == stamp.machine && stamp.when <= *froze
        };
        self.now.0 == stamp.machine || self.before.iter().any(in_its_term)
    }
}

/// The term in which this copy gives the numbers, when it does by the hand-overs in `view`.
fn term_here(gate: &Gate, view: &dyn View) -> Option<Id> {
    let (here, machines) = (MachineId(gate.machine), &gate.folded.machine);
    let issuers = Issuers::of(view, machines)?;
    let gives = issuers.now == here && !issuers.frozen && machines.is_in(&here) && gate.copy.joined;
    gives.then_some(issuers.term)
}

/// What a stored row names: a thing, under the prefix of its number, or the row's own place as a whole.
enum Named<'t> {
    Thing(&'t str, Id),
    Place,
}

/// What the row of `kind` at `key` and `place` names that has no number in `view`. Only the pairs are read, never a
/// high water. A receipt and a number name nothing of their own, and of the rows that stay on this machine only a
/// thing does: the rest are its bookkeeping.
fn unnumbered<'t>(
    gate: &'t Gate,
    view: &dyn View,
    kind: &Name,
    key: &RowKey,
    place: Place,
) -> Vec<Named<'t>> {
    let stays = || gate.tables.kinds.get(kind).is_some_and(|k| !k.travels());
    if kinds::is_receipt_kind(kind)
        || model_numbers::tables().contains(&key.table)
        || (Gate::model_subject(&gate.tables, kind, key).is_none() && stays())
    {
        return Vec::new();
    }
    let things = Gate::model_subjects(&gate.tables, kind, key, place).into_iter();
    let things = things.filter(|(_, id)| Gate::model_id(view, *id).is_none());
    let whole = Gate::model_place(view, place).is_none();
    things
        .map(|(prefix, id)| Named::Thing(prefix, id))
        .chain(whole.then_some(Named::Place))
        .collect()
}

/// What a commit on `before` adds for the numbers, on the machine that gives them: the numbers of what the rows it puts
/// name, those of `arrived` and those of `batch`. The numbers are planned on the rows as the commit leaves them: what
/// two of them name is numbered once, and a pair stands where the row does and is read by those who read it.
///
/// Which machine gives them is told by the vault as it stood before the commit. So the one that roots it gives none and
/// owes none, and the pass over the older rows meets what it put.
///
/// A row waits for the tick, and the commit owes it a marker, where
/// - the commit is an arrival's. Its receipt stays on this machine and is never signed, so no other copy could be shown
///   that a number given in it counts (`receive::model_ids`).
/// - the commit is a refusal's or a drop's, which gives no number.
/// - the commit offers the home to another machine: the numbers go with the home.
/// - its next number cannot be told yet ([`Next::Deferred`]).
pub(crate) fn given_or_owed(
    gate: &Gate,
    before: &Snapshot,
    batch: &Batch,
    arrived: &[Op],
    end: ReceiptEnd,
) -> Batch {
    if term_here(gate, before).is_none() {
        return Batch::new();
    }
    let lacks = |kind: &Name, key: &RowKey, place: Place| {
        !unnumbered(gate, before, kind, key, place).is_empty()
    };
    let came = arrived.iter().filter_map(|op| match op {
        Op::Put { key, row } if lacks(&row.kind, key, row.place) => Some(key),
        _ => None,
    });
    let made = batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) if lacks(&d.kind, &d.key, d.place) => Some(&d.key),
        _ => None,
    });
    let rows: Vec<&RowKey> = came.chain(made).collect();
    let owe = |owed: Batch, key: &RowKey| owed.owe(WORK_MODEL_IDS, encode_row_key(key));
    let waits = matches!(
        end,
        ReceiptEnd::Received | ReceiptEnd::Refused | ReceiptEnd::Dropped
    );
    if rows.is_empty() || waits {
        return rows.into_iter().fold(Batch::new(), owe);
    }
    let mut after = Overlay::keeping(model_numbers::LONG_BY_NAMED, before);
    after.lay(arrived);
    after.take_in(batch.clone());
    if term_here(gate, &after).is_none() {
        return rows.into_iter().fold(Batch::new(), owe);
    }
    let mut numbers = Batch::new();
    // Each key once, as the last number given leaves it: a high water rises with every one of its prefix.
    let mut puts = BTreeMap::new();
    for key in rows {
        let Some(row) = after.get(key) else {
            continue;
        };
        loop {
            let (batch, last) = match next(gate, &after, key, &row) {
                Next::Planned { batch, last } => (batch, last),
                Next::Deferred => {
                    numbers = owe(numbers, key);
                    break;
                }
                Next::Done => break,
            };
            let batch = after.take_in(batch);
            numbers.expects.extend(batch.expects);
            puts.extend(batch.wants.into_iter().filter_map(|want| match want {
                Want::Put(d) => Some((d.key.clone(), d)),
                _ => None,
            }));
            if last {
                break;
            }
        }
    }
    puts.into_values().fold(numbers, Batch::put)
}

/// Where the pair of a thing stands and who reads it: as the thing's own row does.
fn beside(view: &dyn View, key: &RowKey, row: &Row) -> (Place, Option<Readers>) {
    let held = core_memory::is_held(view, key).then(|| {
        let holders = core_memory::holders_of(view, key).into_iter();
        Readers::named(holders.flat_map(|h| h.named).filter_map(|h| match h {
            Holder::Person(person) => Some(person),
            Holder::Power(_) => None,
        }))
    });
    (
        row.place,
        Readers::meet_fields(row.readers.as_ref(), held.as_ref()),
    )
}

/// The batch that numbers what the row at `key` names, where the rows in `view` allow it. A world stands at its whole
/// self and a facet at the whole of the facet. A project or a room stands where its own row does, and where that row
/// is not here, no wider than the row that names it.
fn plan(view: &dyn View, named: &Named<'_>, key: &RowKey, row: &Row) -> Option<Batch> {
    let Named::Thing(prefix, id) = *named else {
        return Gate::number_place(view, row.place);
    };
    let world = Place::whole_world(row.place.world);
    let facet = row.place.facet;
    let (place, readers) = match prefix {
        "wd" => (world, None),
        "fc" => (Place { facet, ..world }, None),
        _ => {
            let own = match prefix {
                "pj" => core_memory::entity_key(core_memory::EntityId(id)),
                "rm" => RowKey::by_id(core_scope::TABLE_ROOM, id),
                _ => key.clone(),
            };
            match view.get(&own) {
                Some(row) => beside(view, &own, &row),
                None => beside(view, key, row),
            }
        }
    };
    let batch = Gate::number_subject(view, prefix, id, place)?;
    Some(model_numbers::read_by(batch, readers))
}

/// What the numbers owe one row now.
enum Next {
    /// Nothing, for good: all it names has a number, or a delete or an erase keeps the row out.
    Done,
    /// It names something with no number, and the rows held here allow none now. The row stays owed: until the missing
    /// rows came, or for good where a number was given twice and is another's.
    Deferred,
    /// The batch that gives its next number. `last`: with it, all the row names has one.
    Planned { batch: Batch, last: bool },
}

/// What the row at `key` is owed on the rows in `view`. Of the things it names, the first that can be numbered now is.
/// One that cannot holds no other up, and is never counted as numbered.
fn next(gate: &Gate, view: &dyn View, key: &RowKey, row: &Row) -> Next {
    let named = unnumbered(gate, view, &row.kind, key, row.place);
    let kept_out = || core_memory::admit_way_in(view, key, core_memory::WayIn::Arrival).is_err();
    if named.is_empty() || kept_out() {
        return Next::Done;
    }
    let last = named.len() == 1;
    let planned = named.iter().find_map(|named| plan(view, named, key, row));
    planned.map_or(Next::Deferred, |batch| Next::Planned { batch, last })
}

/// Lands one commit of the numbers. False when it was refused: its marker, or the pass, stands for the next tick.
fn landed(gate: &mut Gate, pass: &mut Pass<'_>, commit: CoreCommit) -> bool {
    match land(gate, commit, pass.times) {
        Ok(done) => {
            pass.landed(done);
            true
        }
        Err(refusal) => {
            pass.refuse(refusal);
            false
        }
    }
}

/// Clears `markers` in one commit: nothing is left to number for them here.
fn clear(gate: &mut Gate, pass: &mut Pass<'_>, markers: Vec<Marker>) {
    if markers.is_empty() || !pass.take() {
        return;
    }
    let commit = CoreCommit::new(gate, WORK_MODEL_IDS, b"nothing left to number");
    let commit = markers.into_iter().fold(commit, CoreCommit::clear);
    landed(gate, pass, commit);
}

/// Step 2, on a machine that handed the numbers on: its markers go, for the pass of the next home covers their rows.
pub(super) fn drop_owed(gate: &mut Gate, pass: &mut Pass<'_>) {
    let issuers = Issuers::of(&gate.store.snapshot(), &gate.folded.machine);
    if issuers.is_some_and(|issuers| issuers.now != MachineId(gate.machine)) {
        let markers = gate.store.markers(&WORK_MODEL_IDS);
        clear(gate, pass, markers);
    }
}

/// Step 7, on the machine that gives the numbers: the rows its commits left owed, then the rows that stood before.
pub(super) fn give(gate: &mut Gate, pass: &mut Pass<'_>) {
    let Some(term) = term_here(gate, &gate.store.snapshot()) else {
        return;
    };
    let mut idle = Vec::new();
    for marker in gate.store.markers(&WORK_MODEL_IDS) {
        let key = decode_row_key(&marker.key);
        loop {
            let view = gate.store.snapshot();
            let row = key.as_ref().and_then(|key| Some((key, view.get(key)?)));
            let next = row.map_or(Next::Done, |(key, row)| next(gate, &view, key, &row));
            let (batch, last) = match next {
                Next::Planned { batch, last } => (batch, last),
                // The marker stands, and the next tick asks again.
                Next::Deferred => break,
                Next::Done => {
                    idle.push(marker);
                    break;
                }
            };
            if !pass.take() {
                return;
            }
            let mut commit = CoreCommit::new(gate, WORK_MODEL_IDS, &marker.key).batch(batch);
            if last {
                commit = commit.clear(marker.clone());
            }
            if !landed(gate, pass, commit) || last {
                break;
            }
        }
    }
    clear(gate, pass, idle);
    give_to_older_rows(gate, pass, term);
}

/// How far the pass over the older rows came in one term. It is a fact of this machine's own store.
#[derive(Serialize, Deserialize)]
struct Older {
    term: Id,
    /// The last row it passed.
    through: Option<RowKey>,
    /// It passed them all: in this term it never begins again.
    whole: bool,
}

fn older_key() -> RowKey {
    RowKey::new(kinds::TABLE_LOCAL, b"numbers_of_older_rows")
}

/// True for a row this module alone writes: of the numbers, or of how far the pass over the older rows came. Such a row
/// tells a reader of the feed nothing, whichever commit put it.
pub(super) fn keeps_numbers(key: &RowKey) -> bool {
    model_numbers::tables().contains(&key.table) || *key == older_key()
}

fn older(view: &dyn View, term: Id) -> Older {
    let kept = view
        .get(&older_key())
        .and_then(|row| row.read_in_form::<Older>().ok());
    kept.filter(|kept| kept.term == term).unwrap_or(Older {
        term,
        through: None,
        whole: false,
    })
}

/// How many rows that lack no number one commit of the pass goes over.
const ROWS_AT_ONCE: usize = 4096;

/// The first row past the one at `after`, in the order of `tables` and of their keys.
fn row_past(
    view: &dyn View,
    tables: &BTreeSet<Name>,
    after: Option<&RowKey>,
) -> Option<(RowKey, Row)> {
    let not_before = |table: &&Name| after.is_none_or(|after| **table >= after.table);
    tables.iter().filter(not_before).find_map(|table| {
        let mut from = Vec::new();
        if let Some(after) = after.filter(|after| after.table == *table) {
            from.extend(&after.key);
            from.push(0);
        }
        let (key, row) = view.scan_range(table, &from, None, 1).pop()?;
        Some((RowKey::new(table.clone(), key), row))
    })
}

/// The one pass of a term over the rows that no marker names: those of an old vault, of a copy the numbers were handed
/// to, and of the time a hand-over that was called off lasted. Each commit keeps the place it came to, so a pass cut
/// short goes on from there. A row it can give no number yet does not stop it: that row is owed a marker, and is met
/// again by it.
fn give_to_older_rows(gate: &mut Gate, pass: &mut Pass<'_>, term: Id) {
    let kinds = gate.tables.kinds.iter();
    let tables: BTreeSet<Name> = kinds.map(|kind| kind.what.table.clone()).collect();
    loop {
        let view = gate.store.snapshot();
        let from = older(&view, term);
        if from.whole || !pass.take() {
            return;
        }
        let past = |after: Option<&RowKey>| row_past(&view, &tables, after);
        let first = past(from.through.as_ref());
        let mut rows = std::iter::successors(first, |(key, _)| past(Some(key)));
        let (mut through, mut writes, mut given) = (from.through, Batch::new(), false);
        for (key, row) in rows.by_ref().take(ROWS_AT_ONCE) {
            let last = match next(gate, &view, &key, &row) {
                Next::Done => true,
                // The commit that goes past the row owes its marker.
                Next::Deferred => {
                    writes = writes.owe(WORK_MODEL_IDS, encode_row_key(&key));
                    true
                }
                Next::Planned { batch, last } => {
                    writes = writes.and(batch);
                    given = true;
                    last
                }
            };
            // A row with another number to come is met again.
            if last {
                through = Some(key);
            }
            if given {
                break;
            }
        }
        let whole = !given && rows.next().is_none();
        let subject = through.as_ref().map(encode_row_key).unwrap_or_default();
        let came_to = Older {
            term,
            through,
            whole,
        };
        let place = crate::open::vault_place();
        let kept = Draft::in_form(older_key(), kinds::KIND_LOCAL, place, &came_to)
            .expect("a term and a row key encode");
        let commit = CoreCommit::new(gate, WORK_MODEL_IDS, &subject).batch(writes.put(kept));
        if !landed(gate, pass, commit) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proofs_harness::proptest::collection::vec;
    use proofs_harness::proptest::sample::select;
    use proofs_harness::{Held, claim, hold};

    fn id(of: &str, n: u64) -> Id {
        Id::of(PURPOSE_TICK, &[of.as_bytes(), &n.to_le_bytes()])
    }

    fn machine(n: u64) -> MachineId {
        MachineId(id("a machine", n))
    }

    /// The `n`th record, made at the moment `n`.
    fn record(n: u64, from: u64, to: u64, state: HomeState) -> HandOverRecord {
        HandOverRecord {
            id: id("a hand-over", n),
            from: machine(from),
            to: machine(to),
            state,
            compare: id("a compare", n),
            image: None,
            at: Moment(n),
            sealed_by_from: None,
            adopted_by_to: None,
            left_by_from: None,
            cancel_taken_by_to: None,
            picked_by_to: None,
            term_evidence: None,
        }
    }

    /// Hand-overs taken, offered and called off, and picks, one after another between any of four machines. The
    /// numbers move when the machine that gives them handed its home over and the other took it, and by nothing else.
    /// What the old one writes later does not count. An open offer of its own stops the machine that gives, and each
    /// decided hand-over that names it begins one new term.
    fn only_a_hand_over_that_was_taken_moves_the_numbers() -> Held {
        let states = select(vec![
            HomeState::HomeIsA,
            HomeState::SealedNotYetAdopted,
            HomeState::HomeIsB,
            HomeState::HomeIsBAndAByItsOwnCopy,
        ]);
        let cases = vec((0..4u64, 1..4u64, states), 0..10);
        hold("the one machine that gives", cases, |steps| {
            let (mut gives, mut records) = (0, Vec::new());
            let mut was = Issuers::after(machine(0), &records);
            for (n, (from, on, state)) in (1..).zip(steps) {
                let to = (from + on) % 4;
                records.insert(0, record(n, from, to, state));
                let is = Issuers::after(machine(0), &records);
                if from == gives && state == HomeState::HomeIsB {
                    gives = to;
                    let machine = machine(from).0;
                    let (who, basis) = (machine, id("a receipt", n));
                    let later = Stamp {
                        who,
                        when: Moment(n + 1),
                        basis,
                        machine,
                    };
                    claim(!is.wrote(&later), "the old one still gives")?;
                }
                claim(
                    is.now == machine(gives),
                    "the numbers moved by something else",
                )?;
                let open = |h: &HandOverRecord| h.state == HomeState::SealedNotYetAdopted;
                let offers = records.iter().any(|h| open(h) && h.from == is.now);
                claim(
                    is.frozen == offers,
                    "an open offer stops it, and nothing else",
                )?;
                let decided = matches!(state, HomeState::HomeIsA | HomeState::HomeIsB);
                let its_own = decided && [from, to].contains(&gives);
                claim(
                    (is.term != was.term) == its_own,
                    "a term begins with a hand-over",
                )?;
                was = is;
            }
            Ok(())
        })
    }

    proofs_harness::join!(the_numbers_move_by_a_hand_over_alone: only_a_hand_over_that_was_taken_moves_the_numbers());
}

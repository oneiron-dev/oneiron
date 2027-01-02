//! What this machine sends a peer (step 2, 4.5 "A machine that joins later", step 3: "the
//! authority log first ... Then the catalogue rows. Then the rest"; RP-4, RP-6): decided here, by
//! the machine that sends, from the peer's wants.

mod outgoing;
pub use outgoing::{HeldByPeer, JudgedBy, Outgoing, OutgoingCursor, OutgoingView, RetentionMark};

use super::handed::peer_wants;
use crate::folded::Folded;
use crate::types::Times;
use crate::Gate;
use core_machine::MachineId;
use core_pack::TABLE_CATALOGUE;
use core_replica::behind::{PeerWants, StoredBehind, fresh_state_for_counted, peer_copy};
use crate::tables::keys;
use core_base::register::{Name, Refusal};
use core_replica::versions_beside::{VersionBeside, VersionId, version_beside_key};
use core_replica::{BytesBound, CarriedUse, Piece, Unit};
use core_rows::store::{RowKey, View};
use core_store::{Snapshot, Store};
use core_vault::{ActId, Ancestry, SignedAct};
use std::collections::{BTreeMap, BTreeSet};

/// Encodes the travelling Replica row units for the specific authorized `keys` on behalf of
/// `peer` (used by `Gate::serve_peer_read` after caller authorization has already been proved).
/// Enforces copy join, `Carriage`, marks, fold views, roster exclusion, and large-bytes uses.
pub(crate) fn admitted_row_units(
    gate: &Gate,
    snapshot: &Snapshot,
    peer: MachineId,
    times: Times,
    keys: &BTreeSet<RowKey>,
) -> Vec<Vec<u8>> {
    if !gate.copy.joined || peer_copy(snapshot, peer).state == StoredBehind::BehindErase {
        return Vec::new();
    }
    let wants = peer_wants(gate, snapshot, peer, times);
    let units: Vec<Unit> = keys
        .iter()
        .filter_map(|key| {
            core_replica::row_unit_if_admitted(
                snapshot,
                &gate.folded.machine,
                &wants,
                Some(&TABLE_CATALOGUE),
                key,
            )
        })
        .collect();
    let unread = gate.store.unread_so_far();
    let (units, _) = filtered(gate, snapshot, units, None);
    if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
        return Vec::new();
    }
    encode_ordered(units)
}

/// The encoded units this machine sends `peer` now, in the order of sending.
pub(super) fn units_for(gate: &Gate, peer: MachineId, times: Times) -> Vec<Vec<u8>> {
    let snapshot = gate.store.snapshot();
    let unread = gate.store.unread_so_far();
    let units = sent_to(gate, &snapshot, peer, times, None);
    if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
        return Vec::new();
    }
    encode_ordered(units)
}

fn encode_ordered(units: Vec<Unit>) -> Vec<Vec<u8>> {
    in_sending_order(units)
        .iter()
        .map(core_replica::encode)
        .collect()
}

/// One hand-over to a peer: the encoded units, in the order of sending, the mark of the peer's wants they were judged
/// by (`core_replica::wants_mark`), and how they were found.
#[derive(Clone, Debug)]
pub struct Handing {
    pub units: Vec<Vec<u8>>,
    pub wants: core_base::fingerprint::Id,
    pub pass: Pass,
    /// The row units the hand-over left out because the large bytes they use cannot be read here now: owed to the
    /// peer, so the sender passes over the whole vault at a following commit until none is left out.
    pub left_out: usize,
}

impl Handing {
    /// A hand-over of no unit, the whole vault passed over for `why`.
    pub(super) fn nothing(why: &'static str) -> Handing {
        let wants = core_base::fingerprint::Id::of(core_replica::PURPOSE_WANTS_MARK, &[]);
        Handing { units: Vec::new(), wants, pass: Pass::Full { why, looked: 0 }, left_out: 0 }
    }
}

/// How a hand-over was found, with the rows passed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Only the rows the feed names after commit `after` (and the rows whose units carry one of them).
    Changes { after: u64, looked: usize },
    /// The whole vault, and why.
    Full { why: &'static str, looked: usize },
}

impl Pass {
    pub fn looked(&self) -> usize {
        match self {
            Pass::Changes { looked, .. } | Pass::Full { looked, .. } => *looked,
        }
    }
}

fn changes_after(
    gate: &Gate,
    snapshot: &Snapshot,
    peer: MachineId,
    mark: core_base::fingerprint::Id,
    base: Option<(u64, core_base::fingerprint::Id)>,
    owes: Option<&'static str>,
) -> Result<u64, &'static str> {
    let (after, was) = base.ok_or("a peer new to this open")?;
    if let Some(why) = owes {
        return Err(why);
    }
    if was != mark {
        return Err("the peer's wants changed, or a kind started to travel");
    }
    if gate.store.feed_pruned_through() > after || after > core_rows::store::View::seq(snapshot) {
        return Err("the feed no longer keeps what follows the commit the peer applied");
    }
    if !gate.copy.joined || peer_copy(snapshot, peer).state == StoredBehind::BehindErase {
        return Err("the peer is behind an erase, or this copy has not joined");
    }
    Ok(after)
}

/// [`Gate::units_owed`](crate::Gate::units_owed): `owes` names why the peer is owed more than the feed since
/// `base` (a hand-over left rows out, or the peer refused units of one), and then the whole vault is passed over.
pub(super) fn units_since(gate: &Gate, peer: MachineId, times: Times, base: Option<(u64, core_base::fingerprint::Id)>, owes: Option<&'static str>) -> Handing {
    let snapshot = gate.store.snapshot();
    let wants = peer_wants(gate, &snapshot, peer, times);
    let mark = mark_with_kinds(
        &snapshot,
        core_replica::wants_mark(&snapshot, &gate.folded.machine, &wants),
    );
    let scope = changes_after(gate, &snapshot, peer, mark, base, owes);
    let changed = if let Ok(after) = scope {
        if snapshot.fault().is_some() {
            return Handing::nothing("a page of the vault could not be read");
        }
        let unread = gate.store.unread_so_far();
        let keys = gate.store.feed_since(after)
            .into_iter()
            .map(|entry| entry.key)
            .collect();
        if gate.store.unread_since(unread).is_some() {
            return Handing::nothing("a page of the feed could not be read");
        }
        Some(keys)
    } else {
        None
    };
    let unread = gate.store.unread_so_far();
    let (units, looked, left_out) = sent_counted(gate, &snapshot, peer, &wants, changed.as_ref());
    if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
        return Handing::nothing("a page of the vault could not be read");
    }
    let pass = match scope {
        Ok(after) => Pass::Changes { after, looked },
        Err(why) => Pass::Full { why, looked },
    };
    Handing {
        units: encode_ordered(units),
        wants: mark,
        pass,
        left_out,
    }
}

/// The mark of a peer's wants with the kinds whose rows stay on this machine: a kind that starts to travel (a pack's
/// accepted upgrade) moves it, and the old rows of that kind go with the whole pass that follows.
fn mark_with_kinds(snapshot: &Snapshot, wants: core_base::fingerprint::Id) -> core_base::fingerprint::Id {
    let stay = snapshot.kinds_that_stay();
    let parts: Vec<&[u8]> = std::iter::once(&wants.as_bytes()[..]).chain(stay.iter().map(|name| name.as_str().as_bytes())).collect();
    core_base::fingerprint::Id::of(core_replica::PURPOSE_WANTS_MARK, &parts)
}

/// [`sent_to`] for the whole list (`changed`: none) or for the rows changed, with the rows passed over and the row
/// units left out because the large bytes they use cannot be read here now.
fn sent_counted(
    gate: &Gate,
    snapshot: &Snapshot,
    peer: MachineId,
    wants: &PeerWants,
    changed: Option<&BTreeSet<RowKey>>,
) -> (Vec<Unit>, usize, usize) {
    if !gate.copy.joined {
        return (Vec::new(), 0, 0);
    }
    let this = MachineId(gate.machine);
    let (units, looked) = match (peer_copy(snapshot, peer).state, changed) {
        (StoredBehind::BehindErase, _) => fresh_state_for_counted(
            snapshot,
            this,
            &gate.folded.machine,
            wants,
            Some(&TABLE_CATALOGUE),
        )
        .unwrap_or_default(),
        (_, Some(changed)) => core_replica::units_for_rows(
            snapshot,
            &gate.folded.machine,
            wants,
            Some(&TABLE_CATALOGUE),
            changed,
        ),
        (_, None) => core_replica::units_for_peer_counted(
            snapshot,
            &gate.folded.machine,
            wants,
            Some(&TABLE_CATALOGUE),
        ),
    };
    let (units, left_out) = filtered(gate, snapshot, units, None);
    (units, looked, left_out)
}

/// What this machine's sender gives `peer` now: the one judgement the sender and the server of an ask for large
/// bytes share, so that the server gives a machine no byte of a row the sender does not give it. `only`: the one
/// row an ask names (the cost of that row), or none for the whole list. Every row unit names the large bytes its
/// row uses here, each with its length (need G3 on a second machine); a row one of whose bytes cannot be read
/// here now does not leave in this exchange.
fn sent_to(gate: &Gate, snapshot: &Snapshot, peer: MachineId, times: Times, only: Option<&RowKey>) -> Vec<Unit> {
    // RP-16: the rows of a copy that has not joined are bounds, not the vault; it sends nothing.
    // CHOICE[C58]: until a restored copy joins it does only reads, the work to join and its own pending updates.
    // TRIAL[gate-g7r-12]: seam 11 lists what waits on a copy that has not joined (claims, sends that leave, holds); a send to a peer is none of them. Built: such a copy sends nothing to a peer, so its old rows cannot spread before it joins.
    if !gate.copy.joined {
        return Vec::new();
    }
    let wants = peer_wants(gate, snapshot, peer, times);
    let this = MachineId(gate.machine);
    let units = match (peer_copy(snapshot, peer).state, only) {
        // RP-4: a machine behind an erase is given a fresh state of the part, by the home machine
        // only; any other machine sends it nothing.
        (StoredBehind::BehindErase, _) => core_replica::fresh_state_for(snapshot, this, &gate.folded.machine, &wants, Some(&TABLE_CATALOGUE)).unwrap_or_default(),
        (_, Some(key)) => core_replica::row_unit_for_peer(snapshot, &gate.folded.machine, &wants, Some(&TABLE_CATALOGUE), key).into_iter().collect(),
        (_, None) => core_replica::units_for_peer(snapshot, &gate.folded.machine, &wants, Some(&TABLE_CATALOGUE)),
    };
    filtered(gate, snapshot, units, only).0
}

/// PK-7 permits a non-widening local upgrade without a signed install.
/// Peers must receive the last catalogue row actually proved by the owner.
fn proved_catalogue_unit(folded: &Folded, snapshot: &Snapshot, unit: Unit) -> Option<Unit> {
    let Unit::Catalogue(c) = unit else {
        return Some(unit);
    };
    if folded.rooted
        && let Some(pack) = core_pack::read_body(&c.row.body)
        && let Some(pins) = folded.pins.get(pack.name())
        && !core_pack::proved_by_installs(&c.key, &c.row, pins)
    {
        let kept = crate::open::read_proved_catalogue(snapshot, pack.name())?;
        return core_pack::is_non_widening_over_proved(&c.key, &c.row, &kept, pins)
            .then(|| Unit::Catalogue(core_replica::CatalogueUnit::new(c.key, kept)));
    }
    Some(Unit::Catalogue(c))
}

/// Full passes, feed deltas, piece requests and paged workers share this
/// last decision. Workers need only a snapshot, store and fold, never keys.
fn prepare(
    store: &Store,
    folded: &Folded,
    snapshot: &Snapshot,
    unit: Unit,
    only: Option<&RowKey>,
    left_out: &mut usize,
) -> Option<Unit> {
    let unit = proved_catalogue_unit(folded, snapshot, unit)?;
    let asked = only.is_none_or(|key| {
        matches!(&unit, Unit::Row(c) if c.key == *key)
            || matches!(&unit, Unit::DeleteMark(m) if m.key == *key && !m.with.is_empty())
    });
    if !asked || (folded.rooted && is_view_of_the_fold(&unit)) || carries_a_roster_row(&unit) {
        return None;
    }
    let named = name_uses(store, snapshot, unit);
    *left_out += usize::from(named.is_none());
    named
}

fn unit_is_owed(gate: &Gate, snapshot: &Snapshot, unit: Unit) -> bool {
    prepare(&gate.store, &gate.folded, snapshot, unit, None, &mut 0).is_some()
}

fn filtered(
    gate: &Gate,
    snapshot: &Snapshot,
    units: Vec<Unit>,
    only: Option<&RowKey>,
) -> (Vec<Unit>, usize) {
    let mut left_out = 0;
    let units = units
        .into_iter()
        .filter_map(|u| prepare(&gate.store, &gate.folded, snapshot, u, only, &mut left_out))
        .collect();
    (units, left_out)
}

/// Name uses on the actual projected version, including any companions.
/// A missing length excludes the whole unit so no reference is silently lost.
fn name_uses(store: &Store, snapshot: &Snapshot, unit: Unit) -> Option<Unit> {
    let read = |key: &RowKey| -> Option<Vec<CarriedUse>> {
        snapshot
            .blobs_of_row(key)
            .into_iter()
            .map(|hash| {
                let len = store.blob_len(&hash).ok()??;
                Some(CarriedUse { hash, len })
            })
            .collect()
    };
    let with = match &unit {
        Unit::Row(c) => &c.with,
        Unit::DeleteMark(m) => &m.with,
        _ => return Some(unit),
    };
    let mut beside = Vec::new();
    for (key, _) in with {
        if key.table == core_replica::TABLE_VERSION_BESIDE {
            let uses = read(key)?;
            if !uses.is_empty() {
                beside.push((key.clone(), uses));
            }
        }
    }
    Some(match unit {
        Unit::Row(mut c) => {
            let uses = if snapshot.get(&c.key).as_ref() == Some(&c.row) {
                read(&c.key)?
            } else {
                let key = version_beside_key(&c.key, VersionId::of_row(&c.row));
                if snapshot
                    .get(&key)
                    .and_then(|r| r.read_in_form::<VersionBeside>().ok())
                    .is_some_and(|v| v.key == c.key && v.row == c.row)
                {
                    read(&key)?
                } else {
                    Vec::new()
                }
            };
            if !uses.is_empty() {
                c = c.using(uses);
            }
            if !beside.is_empty() {
                c = c.using_beside(beside);
            }
            Unit::Row(c)
        }
        Unit::DeleteMark(m) if !beside.is_empty() => Unit::DeleteMark(m.using_beside(beside)),
        _ => unit,
    })
}

/// This machine's answer to one ask of `peer` for a piece of the large bytes of a row: the ask is judged, every
/// time, on the one unit the sender gives that machine NOW for the asked row ([`sent_to`]), then the stretch is
/// read. One word for every miss (Replica's `replica.no_such_large_bytes`).
pub(super) fn piece_for(gate: &Gate, peer: MachineId, ask: &[u8], times: Times) -> Result<Vec<u8>, Refusal> {
    let ask = core_replica::decode_ask(ask)?;
    let snapshot = gate.store.snapshot();
    let unread = gate.store.unread_so_far();
    let sent = sent_to(gate, &snapshot, peer, times, Some(&ask.row));
    if let Some(refusal) = snapshot.fault().or_else(|| gate.store.unread_since(unread)) {
        return Err(refusal);
    }
    let range = core_replica::piece_to_serve(&sent, &ask, bound_of_one(gate, &keys::LARGE_BYTES_ONE_MAX)?)?;
    let none = || Refusal::new(core_replica::words::NO_SUCH_LARGE_BYTES, "no such large bytes for this machine: the row is not there, is not sent to it, or does not use them");
    let bytes = gate.store.blob_range(&ask.hash, range)?.ok_or_else(none)?;
    Ok(core_replica::encode_piece(&Piece { ask, bytes }))
}

/// The bound of a piece and of the bytes of one use: the Setting for the bytes of one staging.
pub(super) fn bound_of_one<'a>(gate: &Gate, setting: &'a Name) -> Result<BytesBound<'a>, Refusal> {
    Ok(BytesBound { max_bytes: crate::tick::bound_in_force(gate, setting)?.unwrap_or(u64::MAX), setting })
}

/// Scope's two roster tables (a room's, a private thread's). A roster is made on every machine from counted acts,
/// by Scope's signed fold: its rows are not sent, and no row of one is taken from a unit that arrives.
pub(crate) const ROSTER_TABLES: &[core_base::register::Name] = &[core_scope::TABLE_ROOM, core_scope::TABLE_THREAD];

/// True when a unit carries a row of a roster's table: as the row itself, as a row that lands with it, as a mark
/// or as a catalogue row. Replica refuses the first; the Gate refuses every one of them before anything is judged.
pub(crate) fn carries_a_roster_row(unit: &Unit) -> bool {
    let roster = |table: &core_base::register::Name| ROSTER_TABLES.contains(table);
    match unit {
        Unit::Row(c) => roster(&c.key.table) || c.with.iter().any(|(key, _)| roster(&key.table)),
        Unit::DeleteMark(m) | Unit::EraseMark(m) => roster(&m.key.table),
        Unit::Catalogue(c) => roster(&c.key.table),
        Unit::Act(_) => false,
    }
}

/// The tables whose rows each machine of a rooted vault writes from its own fold of the log: a
/// view of the fold, never a fact of its own. Grant's (`grant.grant`, from `GrantPart` by
/// `rewrite_rows`); Machine's and Project's views already stay on one machine by their kinds.
/// Passes and guests are written by the same `rewrite_rows`, but a pass's row may run ahead of
/// the part (Grant keeps the higher state), so they still travel.
pub(crate) const FOLD_VIEW_TABLES: &[core_base::register::Name] = &[core_grant::rows::TABLE_GRANT];

/// A row of a view of the fold. Sent, it arrives on a machine whose fold wrote the same row, wins
/// by its later stamp or loses, and in either case changes the next round: one more round and one
/// more commit after every act (NOTES-G7-RECEIVE, "Views of the fold travel back"). Made again
/// from the log on every machine (VA-9), it does not travel.
// TRIAL[gate-j3-6]: Grant declares `grant.grant` as a kind that travels; the second design (C.4 step 5) says "the fold view wins for a key both name"; built: a rooted vault does not send it and does not take it in, and Grant should declare it as staying on one machine.
pub(crate) fn is_view_of_the_fold(unit: &Unit) -> bool {
    matches!(unit, Unit::Row(c) if FOLD_VIEW_TABLES.contains(&c.key.table))
}

/// The signed acts first, parents before children (the fold's own order, so a peer that takes
/// all of them holds none aside), then the catalogue rows, then the rest in key order. A receipt
/// of an arrival is not among them: its kind, `gate.receipt_of_arrival`, is declared to stay on one
/// machine (card T21), and Replica sends no row of such a kind.
pub(super) fn in_sending_order(units: Vec<Unit>) -> Vec<Unit> {
    let mut acts: Vec<SignedAct> = Vec::new();
    let mut catalogue = Vec::new();
    let mut rest = Vec::new();
    for unit in units {
        match unit {
            Unit::Act(a) => acts.push(a),
            Unit::Catalogue(_) => catalogue.push(unit),
            _ => rest.push(unit),
        }
    }
    let order = Ancestry::of(acts.iter()).order(&BTreeSet::new());
    let mut by_id: BTreeMap<ActId, SignedAct> = acts.into_iter().map(|a| (a.id(), a)).collect();
    let mut out: Vec<Unit> = order.acts.iter().filter_map(|id| by_id.remove(id)).map(Unit::Act).collect();
    // Acts the order cannot place (a parent this machine does not hold either) go last.
    out.extend(by_id.into_values().map(Unit::Act));
    out.extend(catalogue);
    out.extend(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{HeldByPeer, JudgedBy, RetentionMark, units_for, units_since};
    use crate::receive::tests::{
        acts, decoded, fixture, id, me, put_memo, put_note, residence, say_follows, sync, t, world, write,
    };
    use core_grant::Reach;
    use core_machine::ResidenceLevel;
    use core_replica::Unit;
    use core_rows::store::Batch;
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use core_replica::behind::{StoredBehind, move_copy, peer_copy};
    use core_replica::{BehindMove, BehindState};
    use core_rows::store::WholeView;

    fn mark_behind_erase(
        gate: &mut crate::Gate,
        o: &crate::receive::tests::Owner,
        peer: core_machine::MachineId,
        at: u64,
    ) {
        if peer_copy(&gate.store.snapshot(), peer).state == StoredBehind::NotFilled {
            let batch = move_copy(
                &gate.store.snapshot(),
                peer,
                BehindMove::Fill,
                BehindState::Behind,
                None,
            )
            .expect("NotFilled -> Behind");
            write(gate, o, "fill", batch, at);
        }
        let batch = move_copy(
            &gate.store.snapshot(),
            peer,
            BehindMove::FallBehindErase,
            BehindState::BehindErase,
            None,
        )
        .expect("Behind -> BehindErase");
        write(gate, o, "behind erase", batch, at + 1);
    }

    #[test]
    fn behind_erase_pass_carries_kept_row_count_without_raw_rows_walk() {
        let mut f = fixture(true, Reach::Vault);
        put_memo(
            &mut f.a,
            &f.o,
            "m1",
            "alpha bravo charlie delta echo",
            Vec::new(),
            40,
        );
        sync(&mut f.a, &mut f.b, 50);

        let peer_a = me(&f.a);
        let peer_b = me(&f.b);
        mark_behind_erase(&mut f.a, &f.o, peer_b, 60);
        std::sync::Arc::make_mut(&mut f.a.folded).machine.set_home(peer_a);

        let snap_a = f.a.store.snapshot();
        let kept_count = snap_a.rows_kept().count();
        let raw_count = WholeView::raw_rows(&snap_a).count();
        assert!(
            raw_count > kept_count,
            "indexed memo produces word rows in raw_rows outside rows_kept"
        );

        let handing = units_since(&f.a, peer_b, t(70), None, None);
        assert!(!handing.units.is_empty(), "home sends fresh state");
        assert_eq!(
            handing.pass.looked(),
            kept_count,
            "BehindErase carries rows_kept count from the first pass"
        );
        assert_eq!(handing.units, units_for(&f.a, peer_b, t(70)));

        // Non-home machine sends nothing and walks zero rows when peer is BehindErase.
        mark_behind_erase(&mut f.b, &f.o, peer_a, 80);
        std::sync::Arc::make_mut(&mut f.b.folded).machine.set_home(peer_a);
        let non_home = units_since(&f.b, peer_a, t(90), None, None);
        assert!(non_home.units.is_empty());
        assert_eq!(non_home.pass.looked(), 0);
    }

    /// Every unit of the next pass for `peer`, in lots of `most` rows, and what they were judged by.
    fn handed_over(
        gate: &crate::Gate,
        peer: core_machine::MachineId,
        at: u64,
        base: Option<(u64, core_base::fingerprint::Id)>,
        held: Option<&HeldByPeer>,
        (most, resumes): (usize, bool),
    ) -> (BTreeSet<Vec<u8>>, (u64, core_base::fingerprint::Id), Arc<JudgedBy>, Option<RetentionMark>) {
        let plan = gate.outgoing_beyond(peer, t(at), base, None, held, None::<fn(u64)>);
        let mut plan = plan.expect("the pass is planned");
        let mut units = BTreeSet::new();
        while !plan.finished() {
            units.extend(plan.next_part(gate, t(at), most).expect("the cut stands"));
            if resumes && let Some(cursor) = plan.place() {
                let again = gate.outgoing_from_cursor(peer, t(at), cursor);
                let mut again = again.expect("the cut goes on");
                again.go_on_from(&mut plan);
                plan = again;
            }
        }
        let applied = (plan.commit(), plan.wants());
        let requires = plan.beyond_requires();
        (units, applied, plan.judged_by().clone(), requires)
    }

    /// From each level to each other, with rows written and taken away between: the pass after a change of the wants
    /// alone holds every unit the peer lacks, and each unit it leaves out the peer was handed before.
    #[test]
    fn a_pass_after_a_change_of_wants_leaves_out_only_what_the_peer_holds() {
        use ResidenceLevel::{FollowWorlds, FullCopy, Shallow};
        let mut f = fixture(true, Reach::Vault);
        let b = me(&f.b);
        sync(&mut f.a, &mut f.b, 39);
        let source = put_memo(&mut f.a, &f.o, "m1", "alpha bravo", Vec::new(), 40);
        put_memo(&mut f.a, &f.o, "m2", "charlie delta", vec![source], 41);
        for n in 0..6 {
            put_note(&mut f.a, &f.o, &format!("n{n}"), ["w1", "w2"][n % 2], "stood", 42);
        }
        say_follows(&mut f.b, [id("w1")].into(), 43).expect("B says what it follows");
        sync(&mut f.b, &mut f.a, 44);
        let mut at = 50;
        let mut smaller = 0;
        for was in [Shallow, FollowWorlds, FullCopy] {
            for is in [Shallow, FollowWorlds, FullCopy] {
                if was == is {
                    continue;
                }
                let level = residence(&f.a, b, was);
                acts(&mut f.a, &f.o, vec![level], Batch::new(), at);
                let (first, base, judged, _) = handed_over(&f.a, b, at, None, None, (64, false));
                let held = HeldByPeer {
                    judged_by: judged,
                    retained: f.b.retention_mark().unwrap(),
                };
                let level = residence(&f.a, b, is);
                acts(&mut f.a, &f.o, vec![level], Batch::new(), at + 1);
                put_note(&mut f.a, &f.o, "n1", "w1", &format!("again {at}"), at + 2);
                put_note(&mut f.a, &f.o, &format!("new {at}"), "w1", "came after", at + 3);
                let (whole, now, _, _) = handed_over(&f.a, b, at + 4, None, None, (64, false));
                for lots in [(1_000, false), (7, false), (7, true)] {
                    let (units, applied, _, req) =
                        handed_over(&f.a, b, at + 4, Some(base), Some(&held), lots);
                    assert_eq!(applied, now);
                    assert!(units.is_subset(&whole), "nothing but what the whole pass holds");
                    let left_out: Vec<_> = whole.difference(&units).collect();
                    assert!(left_out.iter().all(|unit| first.contains(*unit)), "{was:?} to {is:?}");
                    let less = (is as u8) < (was as u8);
                    assert!(!less || left_out.is_empty(), "a lower level is owed the whole vault");
                    assert_eq!(req.is_some(), !less);
                    let plan = f.a.outgoing_beyond(
                        b,
                        t(at + 4),
                        Some(base),
                        None,
                        Some(&held),
                        None::<fn(u64)>,
                    );
                    let kept = plan.expect("the pass is planned").cursor().is_some();
                    assert_eq!(
                        kept, less,
                        "no checkpoint is kept of a pass that leaves out what the peer holds"
                    );
                    smaller += usize::from(units.len() * 2 < whole.len());
                }
                // With no word of what the first was judged by, the whole vault leaves.
                let (units, ..) = handed_over(&f.a, b, at + 4, Some(base), None, (64, false));
                assert_eq!(units, whole);
                at += 10;
            }
        }
        assert_eq!(smaller, 9, "each pass for a higher level left out most of the vault");
    }

    /// What the peer follows is in the mark of its wants too, and the hand-over it was judged by is not taken for one
    /// with another mark, another Grant, or units still owed.
    #[test]
    fn a_pass_after_a_change_of_wants_is_whole_when_more_than_the_wants_moved() {
        let mut f = fixture(true, Reach::At(world("w1")));
        let b = me(&f.b);
        let level = residence(&f.a, b, ResidenceLevel::FollowWorlds);
        acts(&mut f.a, &f.o, vec![level], Batch::new(), 40);
        sync(&mut f.a, &mut f.b, 41);
        let inside = put_note(&mut f.a, &f.o, "n1", "w1", "inside B's Grant", 50);
        let (first, base, judged, _) = handed_over(&f.a, b, 51, None, None, (64, false));
        let held = HeldByPeer {
            judged_by: judged,
            retained: f.b.retention_mark().unwrap(),
        };
        say_follows(&mut f.b, [id("w1")].into(), 52).expect("B says it follows w1");
        sync(&mut f.b, &mut f.a, 53);
        let (whole, ..) = handed_over(&f.a, b, 54, None, None, (64, false));
        let (units, ..) = handed_over(&f.a, b, 54, Some(base), Some(&held), (64, false));
        let holds = |units: &BTreeSet<Vec<u8>>| {
            let units: Vec<_> = units.iter().cloned().collect();
            decoded(&units).iter().any(|u| matches!(u, Unit::Row(c) if c.key == inside))
        };
        assert!(!holds(&first) && holds(&units), "the followed world's row is owed");
        assert!(units.len() < whole.len());
        let plan = |base, owes, held: &HeldByPeer| {
            let plan = f.a.outgoing_beyond(b, t(54), Some(base), owes, Some(held), None::<fn(u64)>);
            let mut plan = plan.expect("the pass is planned");
            let units = plan.next_part(&f.a, t(54), 100_000).expect("the cut stands");
            units.into_iter().collect::<BTreeSet<_>>()
        };
        assert_eq!(plan(base, None, &held), units);
        assert_eq!(plan(base, Some("units were refused"), &held), whole);
        let other_mark =
            core_base::fingerprint::Id::of(core_replica::PURPOSE_WANTS_MARK, &[b"other"]);
        assert_eq!(plan((base.0, other_mark), None, &held), whole);
        let (_, _, of_c_judged, _) = handed_over(&f.a, me(&f.c), 54, None, None, (64, false));
        let of_c = HeldByPeer {
            judged_by: of_c_judged,
            retained: f.c.retention_mark().unwrap(),
        };
        assert_eq!(plan(base, None, &of_c), whole, "the judgement of another machine");
    }

    /// P1 #3a regression: B applies FollowWorlds (receiving note n1 in w1), then locally evicts n1
    /// under RP-7 without sending a delete mark. When A promotes B to FullCopy, `Beyond` carries
    /// B's pre-eviction `RetentionMark`; B detects `!b.retains(req)`, invalidates `Beyond`, and the
    /// fallback full pass restores n1 on B (verified by inspecting B's actual rows!).
    #[test]
    fn beyond_upgrade_detects_receiver_rp7_eviction_and_restores_actual_rows() {
        use core_rows::store::View;
        use ResidenceLevel::{FollowWorlds, FullCopy};

        let mut f = fixture(true, Reach::Vault);
        let a_id = me(&f.a);
        let b_id = me(&f.b);
        sync(&mut f.a, &mut f.b, 39);

        // Put B at FollowWorlds (following w1) BEFORE creating n1/n2 so B receives only n1.
        let level_fw = residence(&f.a, b_id, FollowWorlds);
        acts(&mut f.a, &f.o, vec![level_fw], Batch::new(), 40);
        say_follows(&mut f.b, [id("w1")].into(), 41).expect("B follows w1");
        sync(&mut f.b, &mut f.a, 42);
        let n1 = put_note(&mut f.a, &f.o, "n1", "w1", "in followed world", 43);
        let n2 = put_note(&mut f.a, &f.o, "n2", "w2", "only in full copy", 44);
        let (fw_units, base, judged, _) = handed_over(&f.a, b_id, 45, None, None, (64, false));
        let rep = f.b.receive(a_id, fw_units.into_iter().collect(), t(46));
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        assert!(f.b.store.snapshot().get(&n1).is_some(), "B holds n1 after FollowWorlds");
        assert!(f.b.store.snapshot().get(&n2).is_none(), "B does not yet hold n2");

        // Record B's retention mark as acknowledged after FollowWorlds.
        let mark_before_eviction = f.b.retention_mark().unwrap();
        let held = HeldByPeer {
            judged_by: judged,
            retained: mark_before_eviction,
        };

        // B locally evicts n1 under RP-7 (no delete mark travels to A).
        let evict_batch = core_replica::eviction(&f.b.store.snapshot(), &[n1.clone()]);
        write(&mut f.b, &f.o, "rp7-evict-n1", evict_batch, 47);
        assert!(f.b.store.snapshot().get(&n1).is_none(), "n1 locally evicted on B");
        assert_ne!(
            f.b.retention_mark().unwrap(),
            mark_before_eviction,
            "RP-7 eviction must advance B's RetentionMark"
        );

        // A promotes B to FullCopy and plans a Beyond pass referencing B's pre-eviction mark.
        let level_full = residence(&f.a, b_id, FullCopy);
        acts(&mut f.a, &f.o, vec![level_full], Batch::new(), 48);
        let (beyond_units, _, _, required) =
            handed_over(&f.a, b_id, 49, Some(base), Some(&held), (64, false));
        let required = required.expect("upgrade planned Beyond with retention precondition");
        assert_eq!(required, mark_before_eviction);
        assert!(!f.b.retains(required), "B MUST reject Beyond after RP-7 eviction");

        // Contrast: applying only beyond_units would miss n1, so rejecting Beyond forces full pass.
        assert!(
            !decoded(&beyond_units.into_iter().collect::<Vec<_>>())
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == n1)),
            "Beyond skipped n1 as expected"
        );

        // Fallback full pass (held = None) restores BOTH n1 and n2 on B!
        let (full_units, _, _, req_full) =
            handed_over(&f.a, b_id, 50, Some(base), None, (64, false));
        assert_eq!(req_full, None);
        let rep = f.b.receive(a_id, full_units.into_iter().collect(), t(51));
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        assert_eq!(
            f.b.store.snapshot().get(&n1),
            f.a.store.snapshot().get(&n1),
            "B's actual row n1 restored after Beyond invalidation"
        );
        assert_eq!(
            f.b.store.snapshot().get(&n2),
            f.a.store.snapshot().get(&n2),
            "B's actual row n2 delivered on FullCopy"
        );
    }

    /// P1 #3b regression: if A gains a blob binding (`Op::UseBlobFor`) on an already-present row
    /// WITHOUT an `Op::Put` (so `core-store` emits no feed item), `Beyond` must NOT skip that row
    /// on upgrade — B must receive both the row and its blob bytes.
    #[test]
    fn beyond_upgrade_resends_row_with_late_blob_binding_without_put() {
        use core_rows::store::View;
        use ResidenceLevel::{FollowWorlds, FullCopy};

        let mut f = fixture(true, Reach::Vault);
        let a_id = me(&f.a);
        let b_id = me(&f.b);
        sync(&mut f.a, &mut f.b, 39);

        let n1 = put_note(&mut f.a, &f.o, "n1-blob", "w1", "row gaining late blob", 40);
        say_follows(&mut f.b, [id("w1")].into(), 41).expect("B follows w1");
        sync(&mut f.b, &mut f.a, 42);

        // Deliver FollowWorlds pass to B (n1 has NO blob yet).
        let level_fw = residence(&f.a, b_id, FollowWorlds);
        acts(&mut f.a, &f.o, vec![level_fw], Batch::new(), 43);
        let (fw_units, base, judged, _) = handed_over(&f.a, b_id, 44, None, None, (64, false));
        let rep = f.b.receive(a_id, fw_units.into_iter().collect(), t(45));
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        assert!(f.b.store.snapshot().get(&n1).is_some());
        assert!(f.b.store.snapshot().blobs_of_row(&n1).is_empty());

        let held = HeldByPeer {
            judged_by: judged,
            retained: f.b.retention_mark().unwrap(),
        };

        // A gains a blob binding on n1 via Op::UseBlobFor WITHOUT Op::Put (no feed entry!).
        let payload = b"late-bound-blob-bytes".to_vec();
        let blob_hash = crate::commit::stage_blob(&mut f.a, &payload).expect("stage blob");
        let bind_batch = Batch::new().use_blob(n1.clone(), blob_hash);
        write(&mut f.a, &f.o, "late-bind-blob", bind_batch, 46);
        assert_eq!(f.a.store.snapshot().blobs_of_row(&n1), vec![blob_hash]);

        // Promote B to FullCopy and run Beyond (B did NOT evict, so retention mark still matches).
        let level_full = residence(&f.a, b_id, FullCopy);
        acts(&mut f.a, &f.o, vec![level_full], Batch::new(), 47);
        let (beyond_units, _, _, required) =
            handed_over(&f.a, b_id, 48, Some(base), Some(&held), (64, false));
        assert!(f.b.retains(required.expect("Beyond active")));

        // Apply Beyond units to B while answering blob piece asks from A.
        let units_vec: Vec<Vec<u8>> = beyond_units.into_iter().collect();
        let rep = f.b.receive_asking(a_id, units_vec, t(49), &mut |ask| {
            f.a.piece_for(b_id, ask, t(49))
        });
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        assert_eq!(
            f.b.store.snapshot().blobs_of_row(&n1),
            vec![blob_hash],
            "B must receive late-bound blob reference during Beyond upgrade"
        );
        assert_eq!(
            f.b.store.blob(&blob_hash).expect("read blob").as_deref(),
            Some(payload.as_slice()),
            "B must store the late-bound blob bytes"
        );
    }
}

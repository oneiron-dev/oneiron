//! What this machine sends a peer (step 2, 4.5 "A machine that joins later", step 3: "the
//! authority log first ... Then the catalogue rows. Then the rest"; RP-4, RP-6): decided here, by
//! the machine that sends, from the peer's wants.

mod outgoing;
pub use outgoing::{Outgoing, OutgoingCursor, OutgoingView};

use super::handed::peer_wants;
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
use core_store::Snapshot;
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
    let units = filtered(gate, snapshot, units, None);
    if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
        return Vec::new();
    }
    in_sending_order(units)
        .iter()
        .map(core_replica::encode)
        .collect()
}

/// The encoded units this machine sends `peer` now, in the order of sending.
pub(super) fn units_for(gate: &Gate, peer: MachineId, times: Times) -> Vec<Vec<u8>> {
    let snapshot = gate.store.snapshot();
    let unread = gate.store.unread_so_far();
    let units = sent_to(gate, &snapshot, peer, times, None);
    if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
        return Vec::new();
    }
    in_sending_order(units).iter().map(core_replica::encode).collect()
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
    let mark = mark_with_kinds(&snapshot, core_replica::wants_mark(&snapshot, &gate.folded.machine, &wants));
    let full = |why: &'static str| {
        let unread = gate.store.unread_so_far();
        let (units, looked, left_out) = sent_counted(gate, &snapshot, peer, &wants, None);
        if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
            return Handing::nothing("a page of the vault could not be read");
        }
        Handing { units: in_sending_order(units).iter().map(core_replica::encode).collect(), wants: mark, pass: Pass::Full { why, looked }, left_out }
    };
    let after = match changes_after(gate, &snapshot, peer, mark, base, owes) {
        Ok(after) => after,
        Err(why) => return full(why),
    };
    if snapshot.fault().is_some() {
        return Handing::nothing("a page of the vault could not be read");
    }
    let unread = gate.store.unread_so_far();
    let changed: BTreeSet<RowKey> = gate.store.feed_since(after).into_iter().map(|entry| entry.key).collect();
    if gate.store.unread_since(unread).is_some() {
        return Handing::nothing("a page of the feed could not be read");
    }
    let unread = gate.store.unread_so_far();
    let (units, looked, left_out) = sent_counted(gate, &snapshot, peer, &wants, Some(&changed));
    if snapshot.fault().is_some() || gate.store.unread_since(unread).is_some() {
        return Handing::nothing("a page of the vault could not be read");
    }
    Handing { units: in_sending_order(units).iter().map(core_replica::encode).collect(), wants: mark, pass: Pass::Changes { after, looked }, left_out }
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
    let (units, left_out) = filtered_counted(gate, snapshot, units, None);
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
    filtered(gate, snapshot, units, only)
}

/// The filters of the sender after Replica's judgement: the one row an ask names, no view of the fold in a rooted
/// vault, no roster row, and the large bytes each row uses named with their lengths.
fn filtered(gate: &Gate, snapshot: &Snapshot, units: Vec<Unit>, only: Option<&RowKey>) -> Vec<Unit> {
    filtered_counted(gate, snapshot, units, only).0
}

/// [`filtered`], with the number of units left out because the large bytes they use cannot be read here now.
/// Keeps outgoing `CatalogueUnit`s PK-7 proved in a rooted vault: when a pack's catalogue row on
/// this machine moved via local non-widening auto-land (so its current pin has no Owner `ACT_INSTALL`
/// in `gate.folded.pins`), send the saved Owner-proved catalogue row instead so peers on older or
/// newer builds converge cleanly without breaking PK-7.
fn proved_catalogue_unit(gate: &Gate, snapshot: &Snapshot, unit: Unit) -> Option<Unit> {
    let Unit::Catalogue(c) = unit else {
        return Some(unit);
    };
    if !gate.folded.rooted {
        return Some(Unit::Catalogue(c));
    }
    let Some(pack) = core_pack::read_body(&c.row.body).map(|r| r.name().clone()) else {
        return Some(Unit::Catalogue(c));
    };
    let Some(pins) = gate.folded.pins.get(&pack) else {
        return Some(Unit::Catalogue(c));
    };
    if core_pack::proved_by_installs(&c.key, &c.row, pins) {
        return Some(Unit::Catalogue(c));
    }
    let kept = crate::open::read_proved_catalogue(snapshot, &pack)?;
    core_pack::is_non_widening_over_proved(&c.key, &c.row, &kept, pins)
        .then(|| Unit::Catalogue(core_replica::CatalogueUnit::new(c.key, kept)))
}

fn unit_passes_filters(
    gate: &Gate,
    snapshot: &Snapshot,
    unit: Unit,
    only: Option<&RowKey>,
    uses: &mut BTreeMap<RowKey, Vec<CarriedUse>>,
    beside_uses: &mut BTreeMap<RowKey, Vec<(RowKey, Vec<CarriedUse>)>>,
    left_out: &mut usize,
) -> Option<Unit> {
    let unit = proved_catalogue_unit(gate, snapshot, unit)?;
    let asked = only.is_none_or(|key| {
        matches!(&unit, Unit::Row(c) if c.key == *key)
            || matches!(&unit, Unit::DeleteMark(m) if m.key == *key && !m.with.is_empty())
    });
    let allowed = asked
        && !(gate.folded.rooted && is_view_of_the_fold(&unit))
        && !carries_a_roster_row(&unit);
    if !allowed {
        return None;
    }
    let read = uses_read(gate, snapshot, &unit, uses, beside_uses);
    *left_out += usize::from(!read);
    read.then_some(unit)
}

/// True when `unit` survives the Gate's own send filters (catalogue proof, fold view, roster,
/// and readable large-bytes uses) without naming uses or encoding.
fn unit_is_owed(gate: &Gate, snapshot: &Snapshot, unit: Unit) -> bool {
    let mut uses = BTreeMap::new();
    let mut beside_uses = BTreeMap::new();
    let mut left_out = 0;
    unit_passes_filters(
        gate,
        snapshot,
        unit,
        None,
        &mut uses,
        &mut beside_uses,
        &mut left_out,
    )
    .is_some()
}

fn filtered_counted(gate: &Gate, snapshot: &Snapshot, units: Vec<Unit>, only: Option<&RowKey>) -> (Vec<Unit>, usize) {
    let mut uses = BTreeMap::new();
    let mut beside_uses = BTreeMap::new();
    let mut left_out = 0;
    let units: Vec<Unit> = units
        .into_iter()
        .filter_map(|u| {
            unit_passes_filters(
                gate,
                snapshot,
                u,
                only,
                &mut uses,
                &mut beside_uses,
                &mut left_out,
            )
        })
        .collect();
    (core_replica::name_all_uses(units, &uses, &beside_uses), left_out)
}

/// Reads what a unit's main row and any `replica.version_beside` companions use here, each with its
/// length. False when the length of one cannot be read: the unit would arrive naming fewer bytes
/// than it uses, and end them on the next machine.
fn uses_read(
    gate: &Gate,
    snapshot: &Snapshot,
    unit: &Unit,
    uses: &mut BTreeMap<RowKey, Vec<CarriedUse>>,
    beside_uses: &mut BTreeMap<RowKey, Vec<(RowKey, Vec<CarriedUse>)>>,
) -> bool {
    let read_one = |k: &RowKey| -> Option<Vec<CarriedUse>> {
        let used = snapshot.blobs_of_row(k);
        if used.is_empty() {
            return Some(Vec::new());
        }
        used.into_iter()
            .map(|hash| gate.store.blob_len(&hash).ok().flatten().map(|len| CarriedUse { hash, len }))
            .collect()
    };
    let (unit_key, with) = match unit {
        Unit::Row(c) => {
            let main_storage = if View::get(snapshot, &c.key).as_ref() == Some(&c.row) {
                Some(c.key.clone())
            } else {
                let vb_key = version_beside_key(&c.key, VersionId::of_row(&c.row));
                View::get(snapshot, &vb_key)
                    .and_then(|r| r.read_in_form::<VersionBeside>().ok())
                    .filter(|vb| vb.key == c.key && vb.row == c.row)
                    .map(|_| vb_key)
            };
            let Some(main_uses) = (match main_storage {
                Some(ref k) => read_one(k),
                None => Some(Vec::new()),
            }) else {
                return false;
            };
            if !main_uses.is_empty() {
                uses.insert(c.key.clone(), main_uses);
            }
            (&c.key, c.with.as_slice())
        }
        Unit::DeleteMark(m) if !m.with.is_empty() => (&m.key, m.with.as_slice()),
        _ => return true,
    };
    let mut per_beside: Vec<(RowKey, Vec<CarriedUse>)> = Vec::new();
    for (k, _) in with {
        if k.table == core_replica::TABLE_VERSION_BESIDE {
            let Some(bu) = read_one(k) else { return false };
            if !bu.is_empty() {
                per_beside.push((k.clone(), bu));
            }
        }
    }
    if !per_beside.is_empty() {
        beside_uses.insert(unit_key.clone(), per_beside);
    }
    true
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
    use super::{units_for, units_since};
    use crate::receive::tests::{fixture, me, put_memo, sync, t, write};
    use core_grant::Reach;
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
}

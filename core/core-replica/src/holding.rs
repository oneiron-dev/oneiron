//! Which machine holds what, who else holds some bytes before an erase, and carrying an erase on
//! (step 2, seam 8: "Carrying the erase to other copies, keeping it from coming back, and knowing
//! who still holds what are Replica's"; step 3, 1.5, the rows after the purge; ME-6, ME-11).

use crate::behind::Level;
use crate::copies::copy_state;
use crate::residence::residence_level;
use crate::unit::{MarkUnit, Unit};
use crate::{
    KIND_ERASE_CARRY, KIND_ERASE_CONFIRMATION, KIND_FOLLOWS, KIND_HOLDING, POWER_HOLD, TABLE_ERASE_CARRY, TABLE_ERASE_CONFIRMATION,
    TABLE_FOLLOWS, TABLE_HOLDING, words,
};
use core_base::fingerprint::Id;
use core_decls::grant::Holder;
use core_grant::{GrantPart, Reach, ReachRule};
use core_machine::{MachineId, MachinePart, Residence};
use core_memory::marks::erase_case;
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_memory::{HolderFacts, PresenceState, confirm_erase, mark_key_of, row_of_erase_marker};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_vault::log::log_place;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What one machine may carry now, by its Grant: the reach of every standing Grant it holds that
/// names [`POWER_HOLD`] (Machine's `machine.hold`, the power pairing gives), less the narrowings
/// that remove that power ("A machine holds only the worlds its grant admits", CROSS-ARCH-0024
/// `#my-network`). Since the third pass this is the one power (gate-j3-1, gate-g7r-8); Replica's
/// own `replica.carry` ([`crate::POWER_CARRY`]) is no longer read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Carriage {
    reaches: Vec<Reach>,
    except: Vec<Reach>,
}

impl Carriage {
    /// A machine that may carry nothing: its Grant was taken back, or it never had one.
    pub fn nothing() -> Carriage {
        Carriage::default()
    }
    /// A machine whose Grant reaches the whole vault.
    pub fn whole_vault() -> Carriage {
        Carriage { reaches: vec![Reach::Vault], except: Vec::new() }
    }
    /// A machine whose Grant reaches these places.
    pub fn at(places: &[Place]) -> Carriage {
        Carriage { reaches: places.iter().map(|p| Reach::At(*p)).collect(), except: Vec::new() }
    }
    /// Read from Grant's part of the folded state, as the Gate hands it down, without a clock.
    pub fn of(part: &GrantPart, machine: MachineId) -> Carriage {
        Self::of_filtered(part, machine, None)
    }

    /// Read from Grant's part of the folded state at authority moment `now`: any timed Grant
    /// (such as `GrantKind::ComputePermit { ends }`) whose end has arrived (`now >= ends`) carries
    /// nothing, whether or not its lapse act or machine removal has landed yet.
    pub fn of_at(part: &GrantPart, machine: MachineId, now: Moment) -> Carriage {
        Self::of_filtered(part, machine, Some(now))
    }

    fn of_filtered(part: &GrantPart, machine: MachineId, now: Option<Moment>) -> Carriage {
        let mut out = Carriage::nothing();
        for g in part.standing_of(&Holder::machine(machine.0)) {
            if let Some(at) = now
                && g.kind.ends().is_some_and(|ends| at >= ends)
            {
                continue;
            }
            if g.powers.contains(&POWER_HOLD) {
                out.reaches.push(g.reach);
                out.except.extend(g.narrowings.iter().filter(|n| n.removes.contains(&POWER_HOLD)).map(|n| n.at));
            }
        }
        out
    }
    pub fn is_nothing(&self) -> bool {
        self.reaches.is_empty()
    }
    /// True when the Grant reaches the whole vault and nothing narrows it: only such a machine can
    /// hold every row (Machine's `holds_whole_vault` judges the same of its residence).
    pub fn is_whole_vault(&self) -> bool {
        self.reaches.contains(&Reach::Vault) && self.except.is_empty()
    }
    /// True when the Grant reaches some part of `world`. A mark sits at the whole of its row's
    /// world (memory-6), so a machine that carries any part of that world carries the mark: it is
    /// what keeps a late copy of the row out there.
    pub fn admits_world(&self, world: core_base::fingerprint::Id) -> bool {
        self.reaches.iter().any(|r| match r {
            Reach::Vault => true,
            Reach::At(p) => p.world == world,
        })
    }
    /// True when a row at `place` may be carried.
    pub fn admits(&self, place: &Place) -> bool {
        let target = Reach::At(*place);
        let chain = ParentChain::alone(*place);
        self.reaches.iter().any(|r| r.reaches(&target, &chain)) && !self.except.iter().any(|r| r.reaches(&target, &chain))
    }
    /// True when a machine with this `Carriage` carries a row (or a mark, when `mark` is true) at
    /// `place`: nothing when its Grant was taken back (`is_nothing`), every vault-wide place
    /// (`vault_wide`) otherwise, and any other place only when its Grant admits it (`admits_world`
    /// for a mark, `admits` for a row).
    pub(crate) fn carries(&self, place: &Place, mark: bool) -> bool {
        !self.is_nothing()
            && (vault_wide(place)
                || if mark {
                    self.admits_world(place.world)
                } else {
                    self.admits(place)
                })
    }
}

/// A row of the whole vault (the authority log's place, where Replica's own travelling rows sit
/// too): every machine of the vault carries it.
pub(crate) fn vault_wide(place: &Place) -> bool {
    *place == log_place()
}

// ---------------------------------------------------------------------------------------------
// Which machine holds what
// ---------------------------------------------------------------------------------------------

/// The row of what one machine holds. Each machine writes its own; it travels, so that the
/// machine where an erase is asked can make the statement before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holding {
    pub machine: MachineId,
    /// Its level on the dial (the owner's Setting; Machine's record holds it too).
    pub level: Residence,
    /// The places its Grant admits, when it last wrote this row.
    pub carriage: Carriage,
    /// When it last compared what it holds with a full copy and found both the same (RP-11).
    pub compared_at: Option<Moment>,
}

fn holding_key(machine: MachineId) -> RowKey {
    RowKey::by_id(TABLE_HOLDING, machine.0)
}

/// The batch that writes this machine's own holding row.
pub fn record_holding(view: &dyn View, holding: &Holding) -> Batch {
    let key = holding_key(holding.machine);
    let is = view.get(&key).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent);
    Batch::new().expect(key.clone(), is).put(crate::draft_in_form(key, KIND_HOLDING, log_place(), holding))
}

pub fn holding_of(view: &dyn View, machine: MachineId) -> Option<Holding> {
    view.get(&holding_key(machine))?.read_in_form().ok()
}

// ---------------------------------------------------------------------------------------------
// What a machine follows (third pass, item 5a; gate-g7r-11)
// ---------------------------------------------------------------------------------------------

/// What one machine says it follows, beside its level: the worlds and places it picked, the start
/// of its window, and what it opened. Written by that machine alone ([`say_follows`],
/// [`say_opened`]); it travels, so every machine that sends to it reads it in `units_for_peer`.
/// It is a wish and never a reach: the sender bounds it by the machine's Grant and level, as it
/// judges them itself from its own fold (RP-6: decided by the machine that sends).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Follows {
    pub machine: MachineId,
    /// The worlds it follows: every row of each comes at "follow worlds" ("Window documents are
    /// keyed by world (project) as well as by month, so a device follows only the projects it
    /// picks", ARCH-0023b `#partial-sync`).
    pub worlds: BTreeSet<Id>,
    /// Places it follows in addition to whole worlds, such as one project in a shared world.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub places: BTreeSet<Place>,
    /// The start of its window: the thin index of the current windows (every level above thin)
    /// and every row written since ("recent N months").
    // TRIAL[replica-24]: a window of "the last N months" slides with a clock the sender does not read; built: a start moment the machine says again to move it.
    pub since: Option<Moment>,
    /// The rows it opened: each comes at every level above thin, an entity with its parts ("what
    /// it opened", `#path-e-residence`); the seeds of the predicted level's walk.
    pub opened: BTreeSet<RowKey>,
    /// When it said so, by the recording clock handed in.
    pub at: Moment,
}

impl Follows {
    /// A machine that follows nothing beyond its level's own rule.
    pub fn nothing(machine: MachineId, at: Moment) -> Follows {
        Follows {
            machine,
            worlds: BTreeSet::new(),
            places: BTreeSet::new(),
            since: None,
            opened: BTreeSet::new(),
            at,
        }
    }
    /// The entities among what it opened: the seeds of `crate::path::predict` for the predicted
    /// level, which the home machine walks ("Home seeds a machine's walk from that machine's
    /// touches", ARCH-0023b `#predicted-board-seeds`).
    pub fn seeds(&self) -> Vec<Id> {
        self.opened.iter().filter(|k| k.table == core_rows::memory::TABLE_ENTITY).filter_map(|k| Id::from_stored(&k.key)).collect()
    }
}

fn follows_key(machine: MachineId) -> RowKey {
    RowKey::by_id(TABLE_FOLLOWS, machine.0)
}

/// What `machine` says it follows, as this machine holds it.
pub fn follows_of(view: &dyn View, machine: MachineId) -> Option<Follows> {
    view.get(&follows_key(machine))?.read_in_form().ok()
}

fn not_own() -> Refusal {
    Refusal::new(words::NOT_OWN_FOLLOWS, "a machine says only what it follows itself")
}

/// A machine says what it follows: the batch that writes its own row whole. Refused for another
/// machine's row, and for a world or place its Grant does not admit now (`this_carries`, as the
/// Gate reads it for `receive`). What it opened is not judged here (it may not be held yet): every
/// sender leaves out what the machine may not hold.
pub fn say_follows(view: &dyn View, this: MachineId, this_carries: &Carriage, follows: &Follows) -> Result<Batch, Refusal> {
    if follows.machine != this {
        return Err(not_own());
    }
    if let Some(w) = follows.worlds.iter().find(|w| !this_carries.admits_world(**w)) {
        return Err(Refusal::new(words::NOT_CARRIED_HERE, format!("this machine's Grant does not admit the world {}", w.short())));
    }
    if follows.places.iter().any(|p| !this_carries.admits(p)) {
        return Err(Refusal::new(
            words::NOT_CARRIED_HERE,
            "this machine's Grant does not admit a place it asked to follow",
        ));
    }
    let key = follows_key(this);
    let is = view.get(&key).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent);
    Ok(Batch::new().expect(key.clone(), is).put(crate::draft_in_form(key, KIND_FOLLOWS, log_place(), follows)))
}

/// A machine opened these rows (a first touch): they are added to its word, the rest stays.
pub fn say_opened(view: &dyn View, this: MachineId, this_carries: &Carriage, opened: &[RowKey], at: Moment) -> Result<Batch, Refusal> {
    let mut follows = follows_of(view, this).unwrap_or_else(|| Follows::nothing(this, at));
    follows.opened.extend(opened.iter().cloned());
    follows.at = at;
    say_follows(view, this, this_carries, &follows)
}

/// The check `receive` makes of an arriving row of what a machine follows: its key names the
/// machine its body names, and its stamp says that machine wrote it. A peer that relays it may
/// not change it; no other machine's word stands for a machine's own.
// TRIAL[replica-25]: a row has no signature of its own (replica-10), so "written by that machine" rests on the stamp's machine id, which the relaying peer could forge; the Grant bound at the sender is what holds whatever the row says.
pub(crate) fn follows_written_by_its_machine(key: &RowKey, row: &Row) -> Result<(), (Name, String)> {
    if key.table != TABLE_FOLLOWS {
        return Ok(());
    }
    let own = row.read_in_form::<Follows>().ok().is_some_and(|f| follows_key(f.machine) == *key && MachineId(row.stamp.machine) == f.machine);
    if own { Ok(()) } else { Err((words::NOT_OWN_FOLLOWS, "the row of what a machine follows was not written by that machine".into())) }
}

/// Whether one machine holds the bytes, as far as this machine can know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderAnswer {
    /// A full copy whose Grant admits the place, and which compared with a full copy since.
    Holds,
    /// Its Grant does not admit the place, or its level keeps no rows.
    DoesNotHold,
    /// It cannot be reached, has said nothing, or holds part of the vault only.
    Unknown,
}

/// The second half of the statement before an erase (ME-11): recoverable elsewhere, intentionally
/// the last, or unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastCopy {
    RecoverableElsewhere,
    IntentionallyTheLast,
    Unknown,
}

/// Who else holds some bytes: each other machine of the vault, and the saved copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhoHolds {
    pub machines: BTreeMap<MachineId, HolderAnswer>,
    /// Saved copies (checkpoints, backups) that may hold the bytes: each counts as unknown.
    pub saved_copies: usize,
    pub verdict: LastCopy,
}

impl WhoHolds {
    /// The machines that must confirm the erase: every one that holds the bytes or may hold them.
    pub fn must_confirm(&self) -> BTreeSet<MachineId> {
        self.machines.iter().filter(|(_, a)| **a != HolderAnswer::DoesNotHold).map(|(m, _)| *m).collect()
    }
}

/// "Who else holds these bytes", for the statement the Gate puts together before an erase (step 2,
/// seam 8). An unreachable machine counts as unknown; an old backup counts as unknown.
// CHOICE[C18]: other copies are shown before destruction; unreachable machines and old backups are unknown.
// TRIAL[replica-16]: Replica knows what a machine may hold (its level and its Grant), not which rows it took in, so only a compared full copy "holds"; every other admitted machine is unknown.
pub fn who_else_holds(
    view: &dyn View,
    this: MachineId,
    machines: &MachinePart,
    place: &Place,
    reachable: &BTreeSet<MachineId>,
    saved_copies: usize,
) -> WhoHolds {
    let mut out = BTreeMap::new();
    for m in machines.everyone_in().into_iter().filter(|m| *m != this) {
        // What a level holds is the one table's (`crate::RESIDENCE_LEVELS`): thin holds no copy;
        // only the level that holds everything its Grant admits can be said to hold the bytes.
        let answer = match holding_of(view, m) {
            _ if !reachable.contains(&m) => HolderAnswer::Unknown,
            None => HolderAnswer::Unknown,
            Some(h)
                if residence_level(h.level).level == Level::Thin
                    || !h.carriage.carries(place, false) =>
            {
                HolderAnswer::DoesNotHold
            }
            Some(h) if residence_level(h.level).level == Level::FullCopy && h.compared_at.is_some() => HolderAnswer::Holds,
            Some(_) => HolderAnswer::Unknown,
        };
        out.insert(m, answer);
    }
    let verdict = if out.values().any(|a| *a == HolderAnswer::Holds) {
        LastCopy::RecoverableElsewhere
    } else if saved_copies > 0 || out.values().any(|a| *a == HolderAnswer::Unknown) {
        LastCopy::Unknown
    } else {
        LastCopy::IntentionallyTheLast
    };
    WhoHolds { machines: out, saved_copies, verdict }
}

// ---------------------------------------------------------------------------------------------
// Carrying an erase on
// ---------------------------------------------------------------------------------------------

/// The carrier's own record of an erase: whom it waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseCarry {
    pub asked: RowKey,
    /// Every machine that held the bytes or may have held them, this one included.
    pub holders: BTreeSet<MachineId>,
    pub began: Moment,
}

/// One machine's confirmation that the bytes it held of an erase are gone. One row per machine,
/// so two machines that confirm at once write two rows, never one (the union of keys).
// TRIAL[replica-12]: confirmations are Replica's rows, one per machine, because Memory's case on one mark row loses one of two confirmations written at once (memory-10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseConfirmation {
    pub asked: RowKey,
    pub machine: MachineId,
    pub at: Moment,
}

fn asked_prefix(asked: &RowKey) -> Vec<u8> {
    postcard::to_allocvec(asked).expect("a row key encodes")
}

pub(crate) fn confirmation_key(asked: &RowKey, machine: MachineId) -> RowKey {
    let mut k = asked_prefix(asked);
    k.extend_from_slice(&machine.0.to_stored());
    RowKey::new(TABLE_ERASE_CONFIRMATION, k)
}

pub(crate) fn confirmation_draft(c: &EraseConfirmation) -> Draft {
    crate::draft_in_form(confirmation_key(&c.asked, c.machine), KIND_ERASE_CONFIRMATION, log_place(), c)
}

fn carry_key(asked: &RowKey) -> RowKey {
    RowKey::new(TABLE_ERASE_CARRY, asked_prefix(asked))
}

/// This machine confirms an erase it carried out itself (after its own sweep). A restored copy
/// that has not joined confirms nothing (RP-12, seam 11): the batch is empty.
pub fn confirm_here(view: &dyn View, asked: &RowKey, this: MachineId, at: Moment) -> Batch {
    let key = confirmation_key(asked, this);
    if view.get(&key).is_some() || !copy_state(view).joined {
        return Batch::new();
    }
    Batch::new().expect(key, Expected::Absent).put(confirmation_draft(&EraseConfirmation { asked: asked.clone(), machine: this, at }))
}

/// Carries an erase on, from Memory's marker `memory.erase.carry` (its key is the asked row's
/// key in Memory's encoding). Gives the erase marks of every row the erase reached here, to be
/// sent to each machine that must confirm, and the batch of the carrier's record. The marker is
/// cleared by the Gate when [`carry_progress`] says the erase is complete. A restored copy that
/// has not joined carries nothing on (RP-12: no send leaves): the marker stays until it joins.
// CHOICE[C30]: Memory says what must go, the Store destroys, Replica carries the erase on and says who holds it, Secret retires the keys, the Gate puts it together.
pub fn carry_erase(view: &dyn View, marker_key: &[u8], who: &WhoHolds, this: MachineId, at: Moment) -> Result<(Vec<Unit>, Batch), Refusal> {
    if !copy_state(view).joined {
        return Err(Refusal::new(crate::copies::words::WAITS_FOR_JOIN, "this copy has not joined: the erase is carried on once it joins"));
    }
    let asked = row_of_erase_marker(marker_key).ok_or_else(|| Refusal::new(words::NOT_AN_ERASE, "the marker's key names no row"))?;
    let (stage, case) = erase_case(view, &asked).ok_or_else(|| Refusal::new(words::NOT_AN_ERASE, "no erase was begun for this row"))?;
    if stage == PresenceState::EraseBegun {
        return Err(Refusal::new(words::NOT_AN_ERASE, "the erase is not purged here yet; nothing is carried before the purge"));
    }
    let mut units = Vec::new();
    for k in &case.reach {
        let key = mark_key_of(k);
        if let Some(row) = view.get(&key) {
            units.push(Unit::EraseMark(MarkUnit::new(key, row)));
        }
    }
    let mut holders = who.must_confirm();
    holders.insert(this);
    let record = EraseCarry { asked: asked.clone(), holders, began: at };
    let key = carry_key(&asked);
    let batch = match view.get(&key) {
        Some(_) => Batch::new(),
        None => Batch::new().expect(key.clone(), Expected::Absent).put(crate::draft_in_form(key, KIND_ERASE_CARRY, log_place(), &record)),
    };
    Ok((units, batch))
}

/// How far an erase carried on has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarryProgress {
    pub holders: BTreeSet<MachineId>,
    pub confirmed: BTreeSet<MachineId>,
    /// Every frozen holder confirmed or was named as removed in the closed case (ME-6).
    /// `confirmed` contains only actual confirmations.
    pub complete: bool,
}

/// The machines that confirmed the erase of `asked`, from the confirmation rows.
pub fn confirmations(view: &dyn View, asked: &RowKey) -> BTreeSet<MachineId> {
    view.scan(&TABLE_ERASE_CONFIRMATION, &asked_prefix(asked))
        .into_iter()
        .filter_map(|(_, r)| r.read_in_form::<EraseConfirmation>().ok())
        .filter(|c| &c.asked == asked)
        .map(|c| c.machine)
        .collect()
}

/// The progress of an erase this machine carries on: whom it waits for, who confirmed. `None`
/// when it carries no such erase. Memory's [`core_memory::erase_progress`] is the other report,
/// of the erase's own stage on this machine; the two names were one until the third pass.
pub fn carry_progress(view: &dyn View, asked: &RowKey) -> Option<CarryProgress> {
    let carry: EraseCarry = view.get(&carry_key(asked))?.read_in_form().ok()?;
    let confirmed = confirmations(view, asked);
    let complete = carry.holders.is_subset(&confirmed)
        || erase_case(view, asked).is_some_and(|(stage, case)| {
            stage == PresenceState::ErasedClosedWithRemovedMachine
                && carry.holders.difference(&confirmed).all(|m| case.never_confirmed.contains(&m.0))
        });
    Some(CarryProgress { holders: carry.holders, confirmed, complete })
}

/// The old name of [`carry_progress`], kept for the callers built against it.
#[deprecated(note = "one name for two things: `core_memory::erase_progress` is the erase's stage; use `carry_progress` for the carrier's record")]
pub fn erase_progress(view: &dyn View, asked: &RowKey) -> Option<CarryProgress> {
    carry_progress(view, asked)
}

/// What Memory's `carry_step` needs of Replica and Machine, as values (third pass): every machine
/// the carrier waits for, the machines whose confirmation Replica holds, and the machines Machine
/// says were removed (handed in). `None` when this machine carries no such erase.
pub fn holder_facts(view: &dyn View, asked: &RowKey, removed: &BTreeSet<MachineId>) -> Option<HolderFacts> {
    let progress = carry_progress(view, asked)?;
    Some(HolderFacts {
        held_by: progress.holders.iter().map(|m| m.0).collect(),
        confirmed: progress.confirmed.iter().map(|m| m.0).collect(),
        removed: removed.iter().map(|m| m.0).collect(),
    })
}

/// The writer of what a machine does for itself and for no person: its confirmation of an erase
/// folded into Memory's case (Memory's `WriterClass::Machine`, third pass; gate-g7r-5 had to
/// hand the sending machine as `Outside`).
pub fn machine_writer(machine: MachineId, at: Moment) -> WriteContext {
    WriteContext { writer: Writer { id: machine.0, class: WriterClass::Machine }, at }
}

/// The next confirmation Memory's case has not taken yet, as Memory's own move (`confirm_erase`,
/// one machine per commit, so that two are never written over each other). `None` when Memory's
/// case holds every confirmation there is. Memory refuses it before this machine's sweep is done.
// CHOICE[C36]: a machine that never confirms is removed to close the case (Memory's `close_erase_case`); Replica only says whom it waits for.
pub fn next_memory_confirmation(view: &dyn View, cx: &WriteContext, asked: &RowKey) -> Result<Option<Batch>, Refusal> {
    let Some(progress) = carry_progress(view, asked) else { return Ok(None) };
    let (_, case) = erase_case(view, asked).ok_or_else(|| Refusal::new(words::NOT_AN_ERASE, "no erase was begun for this row"))?;
    let held_by: BTreeSet<core_base::fingerprint::Id> = progress.holders.iter().map(|m| m.0).collect();
    match progress.confirmed.iter().find(|m| !case.confirmed.contains(&m.0)) {
        Some(m) => Ok(Some(confirm_erase(view, cx, asked, m.0, &held_by)?)),
        None => Ok(None),
    }
}

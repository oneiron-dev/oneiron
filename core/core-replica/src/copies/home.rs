//! The hand-over of the home machine (step 3, 1.13, "The home machine"; card T26). Only a full
//! copy can become the home machine (RP-8); whether it may is a fact about two things at once, a
//! machine still in (Machine's part) and a copy proved full, worked out at the hand-over from both,
//! by one writer: the home machine that hands over (DESIGN.md 3.4). Picking a home moves no key
//! and no root: nothing here touches a key, the log or the root; the pick itself is Machine's
//! signed act.
//!
//! What "a full copy" is proved from (card T26, "What full is"): the RECORD OF THE COMPARE. The
//! frozen home lists the id and version of every row of a kind that travels ([`HomePoint`]); the
//! copy holds every one of them at that version (it may hold more), and both machines sign the
//! fingerprint of that list. Rows are compared by id and by what travels of them, never by stored
//! bytes nor by the stamp a machine gave them ([`travelling_version`]), and a row that stays on one
//! machine (a receipt of an arrival, by its kind's declaration, card T21) is no part of it. The record names
//! the home's point: a copy is full AS OF that point ([`super::Fullness::FullAsOf`]). The level
//! counts too, read from the crate's one table (`crate::RESIDENCE_LEVELS`): a machine whose own
//! holding row names a level that may not become the home is refused.
//!
//! What crosses, and under which key: Secret's seal for the next home ([`SealForMachine`]), a fresh
//! key wrapped for that machine's encryption key; only its keystore opens it ([`OpenSealedHere`]).
//! No file key, no signing key and no root moves.
// CHOICE[C74]: Replica judges the hand-over of the home.
// CHOICE[C56]: the new home adopts before it serves; a cancel shuts it out before the old one serves again.
// REWRITE of crates/oneiron/src/sync/home_handoff/ @ fc850abbb26 (card T26): its cases (freeze before send, adopt in one write, cancel, a pick while the home is away) are the specification; its envelope and key transit are Secret's seal now.

use super::image::{ImageForm, RestoreFacts, Restored, SavedImage, open_image_here, restore_opened, seal_image, seal_image_for};
use super::rows::{HandOverAdoption, HandOverTermEvidence};
use super::rows::{
    HandOverRecord, KIND_COMPARE_WITH_HOME, TABLE_COMPARE_WITH_HOME, TABLE_HOME_HANDOVER, copies_place, handover_draft, handover_key, handovers,
};
use super::{HOME_LIFE, HomeMove, HomeState, WholeView, declaration, words};
use core_base::fingerprint::{Id, Purpose};
use core_machine::{MachineId, MachinePart, Residence};
use core_base::register::{Name, Refusal};
use core_rows::scope::Moment;
use core_secret::{FileKey, KeyHandle, Keystore, PublicKey, Signature};
use core_rows::store::{Batch, Expected, KindDecl, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PURPOSE_FULL_COPY_MARK: Purpose = Purpose::new("replica.full_copy_mark");
pub const PURPOSE_TABLE_PRINT: Purpose = Purpose::new("replica.table_print");
pub const PURPOSE_HANDOVER: Purpose = Purpose::new("replica.home_handover");
pub const PURPOSE_HANDOVER_SEALED: Purpose = Purpose::new("replica.home_handover_sealed");
pub const PURPOSE_ADOPTED: Purpose = Purpose::new("replica.home_adopted");
pub const PURPOSE_HOME_POINT: Purpose = Purpose::new("replica.home_point");
pub const PURPOSE_COMPARE: Purpose = Purpose::new("replica.compare_with_home");
pub const PURPOSE_HANDOVER_IMAGE: Purpose = Purpose::new("replica.home_handover_image");
pub const PURPOSE_WHAT_TRAVELS: Purpose = Purpose::new("replica.what_travels_of_a_row");
pub const PURPOSE_OFFER_LEFT: Purpose = Purpose::new("replica.home_handover_left");
pub const PURPOSE_CANCEL_TAKEN: Purpose = Purpose::new("replica.home_handover_cancel_taken");
pub const PURPOSE_PICKED: Purpose = Purpose::new("replica.home_picked");

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// Secret's seal for a machine (card T26: "seal for a machine's public key"): `plain` sealed under
/// a fresh key wrapped for `to`'s encryption key, read from its signed profile. The Gate hands it in.
// TRIAL[join-secret-seal]: Secret's key-agreement suite and its seal are the Secret builder's; until they land, the Gate (or a test) implements this.
pub trait SealForMachine {
    fn seal_for(&self, to: MachineId, binding: &[u8], plain: &[u8]) -> Result<Vec<u8>, Refusal>;
}

/// Secret's open of what was sealed for this machine (card T26), with this machine's keystore.
// TRIAL[join-secret-seal]: as [`SealForMachine`].
pub trait OpenSealedHere {
    fn open_sealed(&self, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>>;
}

/// Whether a row is part of what the compare covers: a kind that travels (or one this machine does
/// not know), not one of the kinds the Gate hands in as written here for this machine alone
/// (`local`: the Gate's receipts of arrivals, card T21, `gate.receipt_of_arrival`), not a record
/// of a hand-over, which each side writes at its own moment, and not a roster, which each machine
/// makes from counted acts and the receive never takes as a row (`receive::roster_made_here`). No
/// other kind is left out by name here: a receipt of an act travels and is compared.
fn compared(kinds: &[KindDecl], local: &[Name], key: &RowKey, kind: &Name) -> bool {
    declaration(kinds, &[], kind).is_none_or(|d| d.travels())
        && !local.contains(kind)
        && key.table != TABLE_HOME_HANDOVER
        && !crate::receive::roster_made_here(&key.table)
}

/// What travels of a row, as one id: a signed act by its own id; any other row by its kind, its
/// place and its body. Never the stamp: a machine that lands an arriving act stamps the row with its
/// own commit (`Row::version` includes that stamp), so two copies in step would differ by it.
pub fn travelling_version(row: &Row) -> Id {
    if row.kind == core_vault::log::KIND_SIGNED_ACT
        && let Some(act) = core_vault::log::read_act(row)
    {
        return act.id().0;
    }
    let place = core_rows::form::encode(&row.place).expect("a place has a stored form");
    Id::of(PURPOSE_WHAT_TRAVELS, &[row.kind.as_str().as_bytes(), &place, &row.body])
}

/// What the frozen home held of the kinds that travel: what travels of each row
/// ([`travelling_version`]) by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomePoint {
    pub home: MachineId,
    /// The home's commit the list was read at.
    pub seq: u64,
    pub at: Moment,
    pub rows: BTreeMap<RowKey, Id>,
}

impl HomePoint {
    /// One fingerprint of every id and version of the point: what both machines sign.
    pub fn listing(&self) -> Id {
        let mut all = Vec::new();
        for (key, version) in &self.rows {
            all.extend_from_slice(&postcard::to_allocvec(key).expect("a key encodes"));
            all.extend_from_slice(&version.to_stored());
        }
        Id::of(PURPOSE_HOME_POINT, &[&all])
    }
}

/// On the home, frozen: the id of every row of a kind that travels, with what travels of it, at
/// this commit.
pub fn point_at_home(view: &dyn WholeView, kinds: &[KindDecl], home: MachineId, at: Moment) -> HomePoint {
    point_at_home_leaving_out(view, kinds, &[], home, at)
}

/// [`point_at_home`], leaving out exactly the `local` kinds the Gate hands in: rows each machine
/// writes for itself though their kind is declared to travel (card T21).
pub fn point_at_home_leaving_out(view: &dyn WholeView, kinds: &[KindDecl], local: &[Name], home: MachineId, at: Moment) -> HomePoint {
    let rows = view.every_row().into_iter().filter(|(k, r)| compared(kinds, local, k, &r.kind)).map(|(k, r)| (k, travelling_version(&r))).collect();
    HomePoint { home, seq: view.seq(), at, rows }
}

/// What a compare found (card T26, RP-11): the home's point, the copy compared, and the
/// fingerprint of the ids and versions the home held there. The copy is full AS OF `seq` of the
/// home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compared {
    pub home: MachineId,
    pub copy: MachineId,
    pub seq: u64,
    pub at: Moment,
    pub rows: u64,
    pub listing: Id,
}

impl Compared {
    fn statement(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&self.home.0.to_stored());
        b.extend_from_slice(&self.copy.0.to_stored());
        b.extend_from_slice(&self.seq.to_le_bytes());
        b.extend_from_slice(&self.at.0.to_le_bytes());
        b.extend_from_slice(&self.rows.to_le_bytes());
        b.extend_from_slice(&self.listing.to_stored());
        b
    }
}

/// The record of the compare, signed by both machines: the proof that the copy is full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareRecord {
    pub compared: Compared,
    pub by_copy: Signature,
    pub by_home: Option<Signature>,
}

impl CompareRecord {
    pub fn id(&self) -> Id {
        Id::of(PURPOSE_COMPARE, &[&self.compared.statement()])
    }
}

/// On the copy: compares what it holds with the home's point and, when it holds every row the home
/// held there at the same version, signs the record. It may hold more. Refused with the count of
/// the rows it lacks, and when its own holding row names a level that does not keep everything.
pub fn compare_with_home(
    view: &dyn WholeView,
    kinds: &[KindDecl],
    point: &HomePoint,
    me: MachineId,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<CompareRecord, Refusal> {
    compare_with_home_leaving_out(view, kinds, &[], point, me, keystore, key)
}

/// [`compare_with_home`], leaving out the same `local` kinds the home's point left out
/// ([`point_at_home_leaving_out`]).
pub fn compare_with_home_leaving_out(
    view: &dyn WholeView,
    kinds: &[KindDecl],
    local: &[Name],
    point: &HomePoint,
    me: MachineId,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<CompareRecord, Refusal> {
    level_may_become_home(crate::holding::holding_of(view, me).map(|h| h.level))?;
    let here = point_at_home_leaving_out(view, kinds, local, me, point.at).rows;
    let lacks: Vec<&RowKey> = point.rows.iter().filter(|(k, v)| here.get(*k) != Some(*v)).map(|(k, _)| k).collect();
    if let Some(first) = lacks.first() {
        return Err(refuse(
            words::NOT_A_FULL_COPY,
            format!("this copy lacks {} row(s) the home held at its commit {}, the first of {}", lacks.len(), point.seq, first.table),
        ));
    }
    let compared = Compared { home: point.home, copy: me, seq: point.seq, at: point.at, rows: point.rows.len() as u64, listing: point.listing() };
    let by_copy = keystore.sign(key, PURPOSE_COMPARE, &compared.statement()).ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "this machine's key is not here"))?;
    Ok(CompareRecord { compared, by_copy, by_home: None })
}

/// The level a machine holds at, for the judgement: its own holding row, else the level Machine's
/// record of it names. A view that does not show the row never lets a machine through unjudged.
fn level_of(view: &dyn View, machines: &MachinePart, machine: MachineId) -> Option<Residence> {
    crate::holding::holding_of(view, machine).map(|h| h.level).or_else(|| machines.record(&machine).map(|r| r.residence))
}

fn level_may_become_home(level: Option<Residence>) -> Result<(), Refusal> {
    match level {
        Some(l) if !crate::residence_level(l).may_become_home => Err(refuse(
            words::NOT_A_FULL_COPY,
            format!("the machine is set to hold \"{}\", a level that does not become the home", crate::residence_level(l).name),
        )),
        _ => Ok(()),
    }
}

/// Whether `signature` is `machine`'s, by the key Machine's record names, over `statement` for
/// `purpose`: the one check of every signed word of a compare and of a hand-over.
fn signed_by(machines: &MachinePart, machine: MachineId, purpose: Purpose, statement: &[u8], signature: &Signature) -> bool {
    machines.record(&machine).is_some_and(|r| core_secret::verify(&r.key, purpose, statement, signature))
}

/// On the home: checks that the record is of this point (its home, commit, time and listing) and
/// that the copy signed it by the key Machine's record names, then signs too. Each of the two keeps the record ([`keep_compare`]).
pub fn countersign_compare(point: &HomePoint, record: &CompareRecord, machines: &MachinePart, keystore: &Keystore, key: &KeyHandle) -> Result<CompareRecord, Refusal> {
    let c = &record.compared;
    if c.home != point.home || c.seq != point.seq || c.at != point.at || c.listing != point.listing() || c.rows != point.rows.len() as u64 {
        return Err(refuse(words::COMPARE_NOT_SIGNED, "the record is not of this home's point"));
    }
    if !machines.is_in(&c.copy) || !signed_by(machines, c.copy, PURPOSE_COMPARE, &c.statement(), &record.by_copy) {
        return Err(refuse(words::COMPARE_NOT_SIGNED, "the record is not signed by a machine in the vault that it names"));
    }
    let by_home = keystore.sign(key, PURPOSE_COMPARE, &c.statement()).ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the home machine's key is not here"))?;
    Ok(CompareRecord { by_home: Some(by_home), ..record.clone() })
}

/// The judgement of RP-8 from a record of the compare: the copy is still in (Machine's part), both
/// machines signed by the keys Machine's records name, and the copy's level keeps everything (its
/// holding row, else Machine's record of it).
pub fn judge_compare(view: &dyn View, machines: &MachinePart, record: &CompareRecord) -> Result<(), Refusal> {
    let c = &record.compared;
    if !machines.is_in(&c.copy) {
        return Err(refuse(words::MACHINE_NOT_IN, "the machine is not in the vault"));
    }
    let statement = c.statement();
    let by_home = record.by_home.as_ref().is_some_and(|s| signed_by(machines, c.home, PURPOSE_COMPARE, &statement, s));
    if !by_home || !signed_by(machines, c.copy, PURPOSE_COMPARE, &statement, &record.by_copy) {
        return Err(refuse(words::COMPARE_NOT_SIGNED, "the record of the compare is not signed by both machines it names"));
    }
    level_may_become_home(level_of(view, machines, c.copy))
}

/// [`judge_compare`], with what the Gate knows of the copy now (card T26, "What full is"): the
/// level in force (the Setting as its Grant caps it today, never the uncapped one of Machine's
/// record) and what its Grant carries. A record signed before the Grant narrowed no longer makes
/// its copy full.
pub fn judge_compare_as_held_now(view: &dyn View, machines: &MachinePart, record: &CompareRecord, level: crate::Level, carries: &crate::Carriage) -> Result<(), Refusal> {
    judge_compare(view, machines, record)?;
    let row = crate::level_row(level);
    if !row.may_become_home {
        return Err(refuse(words::NOT_A_FULL_COPY, format!("the machine holds \"{}\" now, a level that does not become the home", row.name)));
    }
    if !carries.is_whole_vault() {
        return Err(refuse(words::NOT_A_FULL_COPY, "the machine's Grant does not reach the whole vault now"));
    }
    Ok(())
}

fn compare_key(copy: MachineId, home: MachineId) -> RowKey {
    RowKey::new(TABLE_COMPARE_WITH_HOME, [copy.0.to_stored(), home.0.to_stored()].concat())
}

/// The row that keeps a record of the compare, on either of the two machines: the latest per copy
/// and home.
pub fn keep_compare(record: &CompareRecord) -> Batch {
    Batch::new().put(crate::draft_in_form(compare_key(record.compared.copy, record.compared.home), KIND_COMPARE_WITH_HOME, copies_place(), record))
}

/// The last record of the compare this copy keeps of `copy` against `home`.
pub fn last_compare(view: &dyn View, copy: MachineId, home: MachineId) -> Option<CompareRecord> {
    view.get(&compare_key(copy, home)).and_then(|r| r.read_in_form().ok())
}

// TRIAL[join-t26-gate]: the full-copy mark and its table prints, which card T26 replaces by the record of the compare above. They stay only while the Gate's `hand_over_step` and `Gate::mark_full_copy` (and the walk's item 4) call them; they go when the Gate runs the compare.

/// What a copy holds of one table: how many rows, and one fingerprint of them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TablePrint {
    pub rows: u64,
    pub print: Id,
}

/// What a machine says it holds, at one commit of its copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullCopyMark {
    pub machine: MachineId,
    pub storage: Id,
    pub seq: u64,
    pub at: Moment,
    pub tables: BTreeMap<Name, TablePrint>,
}

/// The mark with the machine's signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedFullCopyMark {
    pub mark: FullCopyMark,
    pub signer: PublicKey,
    pub signature: Signature,
}

impl SignedFullCopyMark {
    pub fn id(&self) -> Id {
        Id::of(PURPOSE_FULL_COPY_MARK, &[&postcard::to_allocvec(&self.mark).expect("a mark encodes")])
    }
}

/// What the vault part of a copy holds, by table: every row of a kind that travels, and of a kind
/// this machine does not know. Rows that stay on one machine are no part of the vault.
pub fn what_the_vault_holds(view: &dyn WholeView, kinds: &[KindDecl]) -> BTreeMap<Name, TablePrint> {
    let mut parts: BTreeMap<Name, (u64, Vec<u8>)> = BTreeMap::new();
    for (key, row) in view.every_row() {
        if declaration(kinds, &[], &row.kind).is_some_and(|d| !d.travels()) || key.table == crate::copies::rows::TABLE_HOME_HANDOVER {
            continue;
        }
        let place = postcard::to_allocvec(&row.place).expect("a place encodes");
        // A row's readers are a part of what it holds when it names them; a row that names none prints as before.
        let readers = row.readers.as_ref().map(core_rows::readers::Readers::to_bytes);
        let held: Vec<&[u8]> = [&key.key[..], row.kind.as_str().as_bytes(), &place, &row.body].into_iter().chain(readers.as_deref()).collect();
        let one = Id::of(PURPOSE_TABLE_PRINT, &held);
        let e = parts.entry(key.table).or_default();
        e.0 += 1;
        e.1.extend_from_slice(&one.to_stored());
    }
    parts.into_iter().map(|(t, (rows, all))| (t, TablePrint { rows, print: Id::of(PURPOSE_TABLE_PRINT, &[&all]) })).collect()
}

/// A machine marks what its copy holds and signs it with its own key.
pub fn mark_full_copy(
    view: &dyn WholeView,
    kinds: &[KindDecl],
    machine: MachineId,
    keystore: &Keystore,
    key: &KeyHandle,
    at: Moment,
) -> Result<SignedFullCopyMark, Refusal> {
    let storage = core_rows::store::read_storage_id(view).ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let mark = FullCopyMark { machine, storage, seq: view.seq(), at, tables: what_the_vault_holds(view, kinds) };
    let signer = keystore.public(key).ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the machine's key is not here"))?;
    let bytes = postcard::to_allocvec(&mark).expect("a mark encodes");
    let signature = keystore
        .sign(key, PURPOSE_FULL_COPY_MARK, &bytes)
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the machine's key is not here"))?;
    Ok(SignedFullCopyMark { mark, signer, signature })
}

// TRIAL[join-t26-gate]: kept for the Gate's present step only.
/// The judgement of RP-8, from both facts at once: the machine is still in (Machine's part), and
/// its signed mark holds every table the judging copy holds, with the same rows. The mark may
/// hold more than the judge.
pub fn judge_full_copy(view: &dyn WholeView, kinds: &[KindDecl], machines: &MachinePart, mark: &SignedFullCopyMark) -> Result<(), Refusal> {
    let record = machines.record(&mark.mark.machine).filter(|_| machines.is_in(&mark.mark.machine));
    let record = record.ok_or_else(|| refuse(words::MACHINE_NOT_IN, "the machine is not in the vault"))?;
    let bytes = postcard::to_allocvec(&mark.mark).expect("a mark encodes");
    if record.key != mark.signer || !core_secret::verify(&mark.signer, PURPOSE_FULL_COPY_MARK, &bytes, &mark.signature) {
        return Err(refuse(words::MARK_NOT_SIGNED, "the mark is not signed by the machine it names"));
    }
    level_may_become_home(level_of(view, machines, mark.mark.machine))?;
    for (table, print) in what_the_vault_holds(view, kinds) {
        if mark.mark.tables.get(&table) != Some(&print) {
            return Err(refuse(words::NOT_A_FULL_COPY, format!("the copy does not hold what the home holds of {table}")));
        }
    }
    Ok(())
}

/// What the Gate hands to a hand-over (card T26: the Gate runs the compare; the owner names only `to`).
pub struct HandOverOnCompare<'a> {
    pub kinds: &'a [KindDecl],
    /// The kinds the Gate writes for this machine alone though declared to travel, left out of the
    /// compare exactly ([`point_at_home_leaving_out`]); the same list the compare was made with.
    pub local: &'a [Name],
    pub machines: &'a MachinePart,
    /// The machine this copy is.
    pub me: MachineId,
    /// The machine the owner picked.
    pub to: MachineId,
    /// The record of the compare between this home, frozen, and `to`, signed by both.
    pub compare: &'a CompareRecord,
}

/// A hand-over begun on the old home machine: its record, the sealed image for B, the batch.
#[derive(Debug)]
pub struct HandedOver {
    pub record: HandOverRecord,
    pub image: SavedImage,
    pub batch: Batch,
}

/// What the old home signs when it seals an offer: the hand-over (its two machines and moment are
/// in its id), the compare it was judged on and the image, so no other compare stands under it.
pub(crate) fn sealed_statement(id: Id, compare: Id, image: Id) -> Vec<u8> {
    [id.to_stored(), compare.to_stored(), image.to_stored()].concat()
}

/// What Secret's seal binds the hand-over's image to: this one hand-over.
fn image_binding(id: Id) -> Vec<u8> {
    Id::of(PURPOSE_HANDOVER_IMAGE, &[&id.to_stored()]).to_stored().to_vec()
}

fn handover_id(from: MachineId, to: MachineId, now: Moment) -> Id {
    Id::of(PURPOSE_HANDOVER, &[&from.0.to_stored(), &to.0.to_stored(), &now.0.to_le_bytes()])
}

// Like the last compare, the decision is local. A peer can send a signed record, never
// install our decision by copying a row. This short key is disjoint from pairs of ids.
pub(super) fn term_key() -> RowKey {
    RowKey::new(TABLE_COMPARE_WITH_HOME, b"home-term")
}

fn term_error() -> Refusal {
    refuse(
        words::HANDOVER_STATE,
        "the Home term, predecessor or signed cut does not hold",
    )
}

impl HandOverTermEvidence {
    pub fn current(view: &dyn View) -> Result<Option<Self>, Refusal> {
        let Some(row) = view.get(&term_key()) else {
            return Ok(None);
        };
        let head: Self = row.read_in_form().map_err(|_| term_error())?;
        if core_vault::log::identity(view).map(|i| i.vault) != Some(head.vault) {
            return Err(term_error());
        }
        Ok(Some(head))
    }

    // Older copies could keep a decision without writing the local term. Recover only a
    // unique, proved successor, never a sealed offer, a cancel or a quarantined fork.
    fn predecessor(
        view: &dyn View,
        machines: &MachinePart,
        at: Moment,
    ) -> Result<Option<Self>, Refusal> {
        let head = Self::current(view)?;
        let records = handovers(view);
        let Some((record, proof)) = records
            .iter()
            .filter_map(|r| r.decided_term().map(|p| (r, p)))
            .filter(|(_, p)| head.as_ref().is_none_or(|h| p.term > h.term))
            .max_by_key(|(_, p)| p.term)
        else {
            return Ok(head);
        };
        if records.iter().any(|r| {
            r.decided_term().is_some_and(|p| p.term == proof.term && p != proof)
        }) {
            return Err(term_error());
        }
        proved_steps(machines, record)?;
        match record.advance_decision(view, machines, at)? {
            (HandOverAdoption::Adopted { .. }, _) => Ok(Some(proof.clone())),
            _ => Err(term_error()),
        }
    }

    fn statement(&self, from: MachineId) -> Vec<u8> {
        term_statement(
            from,
            self.vault,
            self.term,
            self.previous_term,
            self.successor,
            self.writer,
            self.cut,
            self.valid_from,
            self.valid_until,
        )
    }

    fn holds(&self, r: &HandOverRecord, machines: &MachinePart) -> bool {
        let pick = r.state == HomeState::HomeIsBAndAByItsOwnCopy;
        self.previous_term.checked_add(1) == Some(self.term)
            && self.successor == r.to
            && self.writer == if pick { r.to } else { r.from }
            && self.cut == r.compare
            && self.valid_from == r.at
            && r.at < self.valid_until
            && signed_by(
                machines,
                self.writer,
                PURPOSE_HANDOVER,
                &self.statement(r.from),
                &self.signature,
            )
    }
}

#[allow(clippy::too_many_arguments)]
fn term_statement(
    from: MachineId,
    vault: core_vault::VaultId,
    term: u64,
    previous_term: u64,
    successor: MachineId,
    writer: MachineId,
    cut: Id,
    valid_from: Moment,
    valid_until: Moment,
) -> Vec<u8> {
    postcard::to_allocvec(&(
        "home-term-v1",
        from,
        vault,
        term,
        previous_term,
        successor,
        writer,
        cut,
        valid_from,
        valid_until,
    ))
    .expect("a Home term encodes")
}

/// Bind the proof into the id that all later steps sign. Stripping a term cannot turn a
/// versioned decision into a valid legacy pick or offer.
fn record_id(
    from: MachineId,
    to: MachineId,
    at: Moment,
    proof: Option<&HandOverTermEvidence>,
) -> Id {
    let id = handover_id(from, to, at);
    match proof {
        None => id,
        Some(p) => Id::of(PURPOSE_HANDOVER, &[&id.to_stored(), &p.statement(from)]),
    }
}

#[allow(clippy::too_many_arguments)]
fn sign_term(
    view: &dyn View,
    machines: &MachinePart,
    from: MachineId,
    to: MachineId,
    writer: MachineId,
    cut: Id,
    now: Moment,
    until: Moment,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<Option<HandOverTermEvidence>, Refusal> {
    let head = HandOverTermEvidence::predecessor(view, machines, now)?;
    // No vault identity before rooting or pairing: there is no vault to sign for.
    let Some(identity) = core_vault::log::identity(view) else {
        return Ok(None);
    };
    if from == to || head.as_ref().is_some_and(|h| h.successor != from) || now >= until {
        return Err(term_error());
    }
    let previous_term = head.map_or(0, |h| h.term);
    let term = previous_term.checked_add(1).ok_or_else(term_error)?;
    let vault = identity.vault;
    let bytes = term_statement(
        from,
        vault,
        term,
        previous_term,
        to,
        writer,
        cut,
        now,
        until,
    );
    let signature = keystore
        .sign(key, PURPOSE_HANDOVER, &bytes)
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the writer's key is not here"))?;
    Ok(Some(HandOverTermEvidence {
        vault,
        term,
        previous_term,
        successor: to,
        writer,
        cut,
        valid_from: now,
        valid_until: until,
        signature,
    }))
}

impl HandOverRecord {
    /// On meeting another copy: retain competing signed cuts for inspection, never as the
    /// local predecessor. No tail is applied or erased by this decision.
    pub fn adopt_term(
        &self,
        view: &dyn View,
        machines: &MachinePart,
        at: Moment,
    ) -> Result<(HandOverAdoption, Batch), Refusal> {
        proved_steps(machines, self)?;
        let (decision, mut batch) = self.advance_decision(view, machines, at)?;
        if decision == HandOverAdoption::ReplayRejected {
            return Ok((decision, batch));
        }
        match held(view, self.id).transpose()? {
            Some(here) if here == *self => {}
            Some(here) if !same_hand_over(&here, self) || progress(&here) >= progress(self) => {
                return Err(term_error());
            }
            _ => batch = batch.and(put_record(view, self.clone()).1),
        }
        Ok((decision, batch))
    }

    fn decided_term(&self) -> Option<&HandOverTermEvidence> {
        match self.state {
            HomeState::HomeIsB | HomeState::HomeIsBAndAByItsOwnCopy => self.term_evidence.as_ref(),
            _ => None,
        }
    }

    // The receive carries the signed record under its original stamp, even on conflict.
    // Only the local term goes in its batch, never a second put of that record.
    pub(crate) fn arrival_term(
        &self,
        view: &dyn View,
        machines: &MachinePart,
        at: Moment,
    ) -> Result<Batch, Refusal> {
        let Some(proof) = self.decided_term() else {
            return Ok(Batch::new());
        };
        // Validate an early decision at the start of its window. Until our clock
        // catches up, keep the signed record but not the local advance.
        let (_, batch) = self.advance_decision(view, machines, at.max(proof.valid_from))?;
        if at < proof.valid_from {
            return Ok(Batch::new());
        }
        Ok(batch)
    }

    fn advance_decision(
        &self,
        view: &dyn View,
        machines: &MachinePart,
        at: Moment,
    ) -> Result<(HandOverAdoption, Batch), Refusal> {
        self.decided_term().ok_or_else(term_error)?;
        let head = HandOverTermEvidence::current(view)?;
        let result = self.advance(view, at, head.as_ref())?;
        if matches!(result.0, HandOverAdoption::Adopted { .. }) {
            let pick = self.state == HomeState::HomeIsBAndAByItsOwnCopy;
            if !machines.is_in(&self.to)
                || (pick && machines.home() != Some(self.to))
                || (!pick && ![Some(self.from), Some(self.to)].contains(&machines.effective_home()))
            {
                return Err(term_error());
            }
        }
        Ok(result)
    }

    fn advance(
        &self,
        view: &dyn View,
        at: Moment,
        head: Option<&HandOverTermEvidence>,
    ) -> Result<(HandOverAdoption, Batch), Refusal> {
        let proof = self.term_evidence.as_ref().ok_or_else(term_error)?;
        if core_vault::log::identity(view).map(|i| i.vault) != Some(proof.vault)
            || self.from == self.to
            || at < proof.valid_from
            || at >= proof.valid_until
            || proof.previous_term.checked_add(1) != Some(proof.term)
        {
            return Err(term_error());
        }
        if head == Some(proof) {
            return Ok((HandOverAdoption::ReplayRejected, Batch::new()));
        }
        // A proved decision can catch up across missed terms. An offer still needs the
        // exact predecessor, and a known predecessor must name the outgoing Home.
        let current_term = head.map_or(0, |h| h.term);
        if proof.previous_term < current_term
            || (proof.previous_term > current_term && self.decided_term().is_none())
            || (proof.previous_term == current_term && head.is_some_and(|h| h.successor != self.from))
        {
            let conflict = HandOverAdoption::QuarantinedConflict {
                competing: proof.successor,
                term: proof.term,
                unproved_cut: proof.cut,
            };
            return Ok((conflict, Batch::new()));
        }
        // All successors contend on the SAME row, even when their hand-over ids differ.
        let expected = view
            .get(&term_key())
            .map_or(Expected::Absent, |r| Expected::Version(r.version()));
        let draft = crate::draft_in_form(term_key(), KIND_COMPARE_WITH_HOME, copies_place(), proof);
        let batch = Batch::new().expect(term_key(), expected).put(draft);
        Ok((HandOverAdoption::Adopted { term: proof.term }, batch))
    }

    fn require_advance(
        &self,
        view: &dyn View,
        machines: &MachinePart,
        at: Moment,
    ) -> Result<Batch, Refusal> {
        let head = HandOverTermEvidence::predecessor(view, machines, at)?;
        if self.term_evidence.is_none() && head.is_none() {
            return Ok(Batch::new());
        }
        match self.advance(view, at, head.as_ref())? {
            (HandOverAdoption::Adopted { .. }, batch) => Ok(batch),
            _ => Err(term_error()),
        }
    }
}

fn compare_names(compare: &CompareRecord, home: MachineId, copy: MachineId) -> Result<(), Refusal> {
    if compare.compared.home != home || compare.compared.copy != copy {
        return Err(refuse(words::COMPARE_NOT_SIGNED, "the record of the compare is of other machines than the hand-over names"));
    }
    Ok(())
}

/// Hands the home over from this machine (A) to the owner's pick (B), on the record of the compare
/// made at A's frozen point (card T26). A checks the record (both signed, B in, B's level keeps
/// everything) and that it still holds exactly what it listed then; freezes (its record says
/// "sealed, not yet adopted", and [`home_work_allowed`] answers no from this batch on); and has
/// Secret seal the image for B. The image is a value the Gate sends only after this batch has
/// landed (RP-9, RP-10).
pub fn hand_over_on_compare(
    view: &dyn WholeView,
    facts: &HandOverOnCompare<'_>,
    seal: &dyn SealForMachine,
    keystore: &Keystore,
    key: &KeyHandle,
    now: Moment,
) -> Result<HandedOver, Refusal> {
    may_hand_over(view, facts.machines, facts.me)?;
    compare_names(facts.compare, facts.me, facts.to)?;
    judge_compare(view, facts.machines, facts.compare)?;
    if point_at_home_leaving_out(view, facts.kinds, facts.local, facts.me, now).listing() != facts.compare.compared.listing {
        return Err(refuse(words::NOT_A_FULL_COPY, "this home holds other rows than at the compare: freeze and compare again"));
    }
    let cut = facts.compare.id();
    let proof = sign_term(
        view,
        facts.machines,
        facts.me,
        facts.to,
        facts.me,
        cut,
        now,
        Moment(u64::MAX),
        keystore,
        key,
    )?;
    let id = record_id(facts.me, facts.to, now, proof.as_ref());
    let image = seal_image_for(view, facts.kinds, facts.to, seal, &image_binding(id), now)?;
    let mut handed = frozen(
        id, facts.me, facts.to, cut, image, keystore, key, now, proof,
    )?;
    handed.batch = handed.batch.and(keep_compare(facts.compare));
    Ok(handed)
}

/// Whether this machine may begin a hand-over: it is the home, and none is open.
fn may_hand_over(view: &dyn View, machines: &MachinePart, me: MachineId) -> Result<(), Refusal> {
    HOME_LIFE.go(HomeState::HomeIsA, HomeMove::HandOver, HomeState::SealedNotYetAdopted)?;
    if machines.home() != Some(me) {
        return Err(refuse(words::NOT_THE_HOME, "only the home machine hands the home over"));
    }
    let has_head = HandOverTermEvidence::current(view)?.is_some();
    if has_head && !home_work_allowed(view, machines, me) {
        return Err(term_error());
    }
    // With a head, the work check already blocks every newer offer. Use the
    // open-offer rule only where there are no terms to compare.
    if handovers(view).iter().any(|r| {
        r.state == HomeState::SealedNotYetAdopted
            && (r.from == me || r.to == me)
            && (!has_head || r.term_evidence.is_none())
    }) {
        return Err(refuse(words::HANDOVER_STATE, "a hand-over is already open"));
    }
    Ok(())
}

/// The old home's record "sealed, not yet adopted", signed over the record's id and the image: the
/// freeze, in one batch.
#[allow(clippy::too_many_arguments)]
fn frozen(
    id: Id,
    from: MachineId,
    to: MachineId,
    compare: Id,
    image: SavedImage,
    keystore: &Keystore,
    key: &KeyHandle,
    now: Moment,
    term_evidence: Option<HandOverTermEvidence>,
) -> Result<HandedOver, Refusal> {
    let sealed_by_from = keystore
        .sign(key, PURPOSE_HANDOVER_SEALED, &sealed_statement(id, compare, image.content))
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the home machine's key is not here"))?;
    let record = HandOverRecord {
        id,
        from,
        to,
        state: HomeState::SealedNotYetAdopted,
        compare,
        image: Some(image.content),
        at: now,
        sealed_by_from: Some(sealed_by_from),
        adopted_by_to: None,
        left_by_from: None,
        cancel_taken_by_to: None,
        picked_by_to: None,
        term_evidence,
    };
    let draft = handover_draft(&record);
    let batch = Batch::new().expect(draft.key.clone(), Expected::Absent).put(draft);
    Ok(HandedOver { record, image, batch })
}

/// What the Gate's present step hands to a hand-over: the picked machine's signed mark.
// TRIAL[join-t26-gate]: kept for the Gate's present `hand_over_step` only; it goes when the step hands [`HandOverOnCompare`].
pub struct HandOverFacts<'a> {
    pub kinds: &'a [KindDecl],
    pub machines: &'a MachinePart,
    pub me: MachineId,
    pub to: MachineId,
    pub mark: &'a SignedFullCopyMark,
}

/// The hand-over on a full-copy mark, sealed under this copy's file key, which the next home
/// cannot open (gate-jb-3).
// TRIAL[join-t26-gate]: kept for the Gate's present `hand_over_step` only; [`hand_over_on_compare`] replaces it.
pub fn hand_over(
    view: &dyn WholeView,
    facts: &HandOverFacts<'_>,
    image_key: &FileKey,
    keystore: &Keystore,
    key: &KeyHandle,
    now: Moment,
) -> Result<HandedOver, Refusal> {
    may_hand_over(view, facts.machines, facts.me)?;
    if facts.mark.mark.machine != facts.to {
        return Err(refuse(words::MARK_NOT_SIGNED, "the mark is of another machine than the one picked"));
    }
    judge_full_copy(view, facts.kinds, facts.machines, facts.mark)?;
    let image = seal_image(view, ImageForm::HandOver, facts.kinds, image_key, None, now)?;
    let cut = facts.mark.id();
    let proof = sign_term(
        view,
        facts.machines,
        facts.me,
        facts.to,
        facts.me,
        cut,
        now,
        Moment(u64::MAX),
        keystore,
        key,
    )?;
    let id = record_id(facts.me, facts.to, now, proof.as_ref());
    frozen(
        id, facts.me, facts.to, cut, image, keystore, key, now, proof,
    )
}

/// The record this copy holds of a hand-over.
fn held(view: &dyn View, id: Id) -> Option<Result<HandOverRecord, Refusal>> {
    let read = |r: Row| r.read_in_form::<HandOverRecord>().map_err(|_| refuse(words::HANDOVER_STATE, "this copy's record of the hand-over does not read"));
    view.get(&handover_key(id)).map(read)
}

/// The record this copy holds of a hand-over, when it holds one: what decides, not the record a
/// caller hands in. A sealed offer that was cancelled (or adopted) since is refused, though the
/// offer itself still says "sealed, not yet adopted". A copy that holds no record yet takes the
/// one that came with the image.
fn still_waiting(view: &dyn View, record: &HandOverRecord) -> Result<(), Refusal> {
    match held(view, record.id).transpose()? {
        Some(h) if h.state != HomeState::SealedNotYetAdopted => {
            Err(refuse(words::HANDOVER_STATE, format!("this copy holds the hand-over as {:?}, not as the offer handed in", h.state)))
        }
        _ => Ok(()),
    }
}

fn expect_record(view: &dyn View, id: Id) -> Expected {
    view.get(&handover_key(id)).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent)
}

fn put_record(view: &dyn View, next: HandOverRecord) -> (HandOverRecord, Batch) {
    let draft = handover_draft(&next);
    let batch = Batch::new().expect(draft.key.clone(), expect_record(view, next.id)).put(draft);
    (next, batch)
}

fn signed_word(machines: &MachinePart, by: MachineId, purpose: Purpose, id: Id, word: &Option<Signature>) -> bool {
    word.as_ref().is_some_and(|s| signed_by(machines, by, purpose, &id.to_stored(), s))
}

/// On the old home, before the Gate gives the sealed image to the host: its signed word that the
/// offer leaves, in a batch that lands first. [`adopt`] takes only an offer that carries this word,
/// so while this machine's own record lacks it no machine was ever able to adopt, and from this
/// write on a cancel needs the next home's word ([`take_cancel`], [`cancel_taken`]).
pub fn offer_leaves(view: &dyn View, record: &HandOverRecord, keystore: &Keystore, key: &KeyHandle) -> Result<(HandOverRecord, Batch), Refusal> {
    let waits = |h: &HandOverRecord| h.state == HomeState::SealedNotYetAdopted && h.left_by_from.is_none();
    let Some(here) = held(view, record.id).transpose()?.filter(waits) else {
        return Err(refuse(words::HANDOVER_STATE, "this machine holds no sealed offer that has not left yet"));
    };
    let left = keystore
        .sign(key, PURPOSE_OFFER_LEFT, &here.id.to_stored())
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the home machine's key is not here"))?;
    Ok(put_record(view, HandOverRecord { left_by_from: Some(left), ..here }))
}

/// B adopts: it opens what A sealed for it with its own keystore (card T26), takes all of it in
/// one write (the restore's batches and the record, joined by the Gate into one commit) and signs
/// that it did. The rows land under B's own file key, as every row B stores. Refused once this
/// copy took a cancel of the offer, and for an offer without A's word that it left.
#[allow(clippy::too_many_arguments)]
pub fn adopt(
    view: &dyn WholeView,
    record: &HandOverRecord,
    image: &SavedImage,
    opener: &dyn OpenSealedHere,
    facts: &RestoreFacts<'_>,
    machines: &MachinePart,
    me: MachineId,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<(HandOverRecord, Restored), Refusal> {
    if record.state != HomeState::SealedNotYetAdopted || record.to != me {
        return Err(refuse(words::HANDOVER_STATE, "this machine has no hand-over waiting for it to adopt"));
    }
    still_waiting(view, record)?;
    HOME_LIFE.go(record.state, HomeMove::Adopt, HomeState::HomeIsB)?;
    if !signed_word(machines, record.from, PURPOSE_OFFER_LEFT, record.id, &record.left_by_from) {
        return Err(refuse(words::HANDOVER_STATE, "the offer does not carry the old home's word that it left"));
    }
    let sealed_ok = record.image == Some(image.content)
        && record.sealed_by_from.as_ref().is_some_and(|sig| {
            signed_by(machines, record.from, PURPOSE_HANDOVER_SEALED, &sealed_statement(record.id, record.compare, image.content), sig)
        });
    if !sealed_ok {
        return Err(refuse(words::HANDOVER_STATE, "the image is not the one the old home sealed for this hand-over"));
    }
    check_term(record, machines)?;
    let advance = record.require_advance(view, machines, facts.now)?;
    let opened = open_image_here(image, opener, &image_binding(record.id))?;
    let mut restored = restore_opened(view, image, opened, facts, crate::reach::DELETED_SINCE_THE_COPY)?;
    let adopted = keystore
        .sign(key, PURPOSE_ADOPTED, &record.id.to_stored())
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "this machine's key is not here"))?;
    let (next, b) = put_record(view, HandOverRecord { state: HomeState::HomeIsB, adopted_by_to: Some(adopted), ..record.clone() });
    restored.steps.push((super::RestoreStep::Record, b.and(advance)));
    Ok((next, restored))
}

/// The owner cancels a hand-over whose offer never left this machine: no machine was able to adopt
/// it, so this machine serves again by its own write. Once the offer left ([`offer_leaves`]) this is
/// refused: the next home decides ([`take_cancel`]) and this machine stays frozen until it holds
/// that machine's word ([`cancel_taken`]) or its adoption.
pub fn cancel_handover(view: &dyn View, record: &HandOverRecord) -> Result<Batch, Refusal> {
    if record.state != HomeState::SealedNotYetAdopted {
        return Err(refuse(words::HANDOVER_STATE, "only a hand-over that is not yet adopted can be cancelled"));
    }
    // What decides is the sealed record this machine holds, never the caller's copy of it.
    let Some(here) = held(view, record.id).transpose()?.filter(|h| h.state == HomeState::SealedNotYetAdopted && h.from == record.from) else {
        return Err(refuse(words::HANDOVER_STATE, "this machine holds no sealed offer of that hand-over"));
    };
    if here.left_by_from.is_some() {
        return Err(refuse(words::HANDOVER_STATE, "the offer left this machine: the next home takes the cancel before this one serves again"));
    }
    HOME_LIFE.go(here.state, HomeMove::Cancel, HomeState::HomeIsA)?;
    Ok(put_record(view, HandOverRecord { state: HomeState::HomeIsA, ..here }).1)
}

/// On the next home: takes the owner's cancel of an offer it has not adopted, under its signature.
/// From this write on its record no longer waits, so [`adopt`] refuses the offer; the signed record
/// goes back to the old home. A copy that adopted already refuses, and its adoption stands.
pub fn take_cancel(view: &dyn View, record: &HandOverRecord, me: MachineId, keystore: &Keystore, key: &KeyHandle) -> Result<(HandOverRecord, Batch), Refusal> {
    if record.state != HomeState::SealedNotYetAdopted || record.to != me {
        return Err(refuse(words::HANDOVER_STATE, "this machine has no hand-over waiting for it to cancel"));
    }
    still_waiting(view, record)?;
    HOME_LIFE.go(record.state, HomeMove::Cancel, HomeState::HomeIsA)?;
    let taken = keystore
        .sign(key, PURPOSE_CANCEL_TAKEN, &record.id.to_stored())
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "this machine's key is not here"))?;
    Ok(put_record(view, HandOverRecord { state: HomeState::HomeIsA, cancel_taken_by_to: Some(taken), ..record.clone() }))
}

/// On the old home, frozen: the next home's signed word that it took the cancel ([`take_cancel`])
/// lets this machine serve again. Nothing else does once the offer left.
pub fn cancel_taken(view: &dyn View, taken: &HandOverRecord, machines: &MachinePart) -> Result<Batch, Refusal> {
    let frozen_here = |h: &HandOverRecord| h.state == HomeState::SealedNotYetAdopted && h.from == taken.from && h.to == taken.to;
    if held(view, taken.id).transpose()?.filter(frozen_here).is_none() {
        return Err(refuse(words::HANDOVER_STATE, "this machine holds no sealed offer of that hand-over"));
    }
    if taken.state != HomeState::HomeIsA || !signed_word(machines, taken.to, PURPOSE_CANCEL_TAKEN, taken.id, &taken.cancel_taken_by_to) {
        return Err(refuse(words::HANDOVER_STATE, "the cancel is not signed as taken by the machine the offer went to"));
    }
    Ok(put_record(view, taken.clone()).1)
}

/// How far a record of a hand-over has gone: sealed, sealed and left, decided.
fn progress(r: &HandOverRecord) -> u8 {
    match (r.state, r.left_by_from.is_some()) {
        (HomeState::SealedNotYetAdopted, false) => 0,
        (HomeState::SealedNotYetAdopted, true) => 1,
        _ => 2,
    }
}

fn check_term(r: &HandOverRecord, machines: &MachinePart) -> Result<(), Refusal> {
    if r.id != record_id(r.from, r.to, r.at, r.term_evidence.as_ref())
        || r.term_evidence
            .as_ref()
            .is_some_and(|p| !p.holds(r, machines))
    {
        return Err(term_error());
    }
    Ok(())
}

/// The steps of Replica's life table a record of a hand-over has gone through from "home machine is
/// A", each with the signed word that proves it, as the record carries them. A record whose words
/// do not prove every step it claims is refused.
fn proved_steps(machines: &MachinePart, r: &HandOverRecord) -> Result<Vec<(HomeState, HomeMove, HomeState)>, Refusal> {
    let unproved = |why: &str| Err(refuse(words::HANDOVER_STATE, format!("a record of a hand-over that arrives: {why}")));
    check_term(r, machines)?;
    // A pick while the old home was away: Machine's signed act of the pick is folded into Machine's
    // part, which then names the picked machine as the home; and the picked machine's signed word
    // binds the pick's two machines, its moment and the compare it stands on.
    if r.state == HomeState::HomeIsBAndAByItsOwnCopy {
        let others = r.image.is_some() || r.sealed_by_from.is_some() || r.adopted_by_to.is_some() || r.left_by_from.is_some() || r.cancel_taken_by_to.is_some();
        if others {
            return unproved("a pick cannot also be a sealed offer");
        }
        if !r.picked_by_to.as_ref().is_some_and(|s| signed_by(machines, r.to, PURPOSE_PICKED, &pick_statement(r.id, r.compare), s)) {
            return unproved("a pick without the picked machine's signed word on its machines, its moment and its compare");
        }
        return Ok(vec![(HomeState::HomeIsAAndACannotBeReached, HomeMove::PickAnother, HomeState::HomeIsBAndAByItsOwnCopy)]);
    }
    let sealed = match (r.image, &r.sealed_by_from) {
        (Some(image), Some(s)) => signed_by(machines, r.from, PURPOSE_HANDOVER_SEALED, &sealed_statement(r.id, r.compare, image), s),
        _ => false,
    };
    if !sealed {
        return unproved("it does not carry the old home's signed word that it sealed the offer");
    }
    if r.left_by_from.is_some() && !signed_word(machines, r.from, PURPOSE_OFFER_LEFT, r.id, &r.left_by_from) {
        return unproved("its word that the offer left is not the old home's");
    }
    let mut steps = vec![(HomeState::HomeIsA, HomeMove::HandOver, HomeState::SealedNotYetAdopted)];
    match r.state {
        HomeState::SealedNotYetAdopted if r.adopted_by_to.is_none() && r.cancel_taken_by_to.is_none() => {}
        HomeState::HomeIsB
            if r.cancel_taken_by_to.is_none()
                && r.left_by_from.is_some()
                && signed_word(machines, r.to, PURPOSE_ADOPTED, r.id, &r.adopted_by_to) =>
        {
            steps.push((HomeState::SealedNotYetAdopted, HomeMove::Adopt, HomeState::HomeIsB));
        }
        // A cancel travels only as the next home's signed word that it took it; a cancel before the
        // offer left stays on the old home, the one machine that ever held the offer.
        HomeState::HomeIsA if r.adopted_by_to.is_none() && signed_word(machines, r.to, PURPOSE_CANCEL_TAKEN, r.id, &r.cancel_taken_by_to) => {
            steps.push((HomeState::SealedNotYetAdopted, HomeMove::Cancel, HomeState::HomeIsA));
        }
        _ => return unproved("its state is not proved by the signed word that state must carry"),
    }
    for (from, by, to) in &steps {
        HOME_LIFE.go(*from, *by, *to)?;
    }
    Ok(steps)
}

/// What the record says of the hand-over itself, which no later step changes.
fn same_hand_over(a: &HandOverRecord, b: &HandOverRecord) -> bool {
    a.term_evidence == b.term_evidence &&
    (a.id, a.from, a.to, a.compare, a.image, a.at, &a.sealed_by_from) == (b.id, b.from, b.to, b.compare, b.image, b.at, &b.sealed_by_from)
}

/// The one door for a record of a hand-over that arrives as a row, on every path that lands one
/// (card T26): it is taken only as a later state of the record this store holds, by Replica's life
/// table, with the signed word of every step between carried and verified ([`proved_steps`]). A
/// record that skips a word, names another hand-over under the same key, or differs from the held
/// one at the same step is refused; a proved one that has gone less far changes nothing.
/// Several steps at once are taken (a peer sends the row as it stands, not each version it had),
/// but only when each of them is proved.
/// `held` is the row this store holds under `key`, read by the receive: the judgement takes values.
pub(crate) fn arriving_handover_holds(
    key: &RowKey,
    row: &Row,
    held: Option<&Row>,
    machines: &MachinePart,
) -> Result<HandOverRecord, Refusal> {
    let unread = || refuse(words::HANDOVER_STATE, "a record of a hand-over that arrives does not read");
    let arriving = row.read_in_form::<HandOverRecord>().map_err(|_| unread())?;
    if arriving.state == HomeState::HomeIsBAndAByItsOwnCopy && machines.home() != Some(arriving.to)
    {
        return Err(refuse(
            words::HANDOVER_STATE,
            "Machine does not name the picked Home",
        ));
    }
    if *key != handover_key(arriving.id) {
        return Err(refuse(words::HANDOVER_STATE, "a record of a hand-over arrives under the key of another"));
    }
    let here = held
        .map(|r| r.read_in_form::<HandOverRecord>().map_err(|_| refuse(words::HANDOVER_STATE, "this copy's record of the hand-over does not read")))
        .transpose()?;
    if let Some(here) = here {
        if !same_hand_over(&here, &arriving) {
            return Err(refuse(
                words::HANDOVER_STATE,
                "a record of a hand-over arrives that names another offer than the one held",
            ));
        }
        // The life table never changes a decision into another or drops a word at the same step.
        if here != arriving && progress(&arriving) == progress(&here) {
            return Err(refuse(
                words::HANDOVER_STATE,
                "a record of a hand-over arrives at the step held here but differs from it",
            ));
        }
    }
    // Even an exact repeat can repair a missing local term, so verify its words too.
    proved_steps(machines, &arriving)?;
    Ok(arriving)
}

/// Which of two rows of one hand-over stands when they meet in the receive: the record that has
/// gone further, whatever the two machines' clocks say, so a decided hand-over never goes back to
/// "sealed" on a stale row (and the offer is never open again on the machine that took its
/// cancel). None for another table, or when neither has gone further: the kind's own rule decides.
pub(crate) fn handover_that_stands(key: &RowKey, held: &Row, arriving: &Row) -> Option<crate::Merged> {
    if key.table != TABLE_HOME_HANDOVER {
        return None;
    }
    let (h, a) = (held.read_in_form::<HandOverRecord>().ok()?, arriving.read_in_form::<HandOverRecord>().ok()?);
    match progress(&h).cmp(&progress(&a)) {
        std::cmp::Ordering::Less => Some(crate::Merged::Take(arriving.clone())),
        std::cmp::Ordering::Greater => Some(crate::Merged::Keep),
        std::cmp::Ordering::Equal => None,
    }
}

/// The home machine cannot be reached and the owner picks another (card T26, "Who is the home"):
/// the pick is full as of its last compare with that home, the record both signed, which the
/// picked copy keeps: an older record, though signed, is refused. What the old home wrote after that stays on it and joins when the two meet
/// (RP-14). Until they meet, both act as home (step 3, choice 16); the pick itself is Machine's
/// signed act.
/// What the picked machine signs of a pick: its id (the two machines and the moment) and the compare.
fn pick_statement(id: Id, compare: Id) -> Vec<u8> {
    [id.to_stored(), compare.to_stored()].concat()
}

/// The picked machine signs the pick with `key`, its own: the record is taken by another copy only
/// with that word ([`proved_steps`]).
pub fn pick_another(
    view: &dyn WholeView,
    facts: &HandOverOnCompare<'_>,
    unreachable: MachineId,
    now: Moment,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<(HandOverRecord, Batch), Refusal> {
    pick_until(
        view,
        facts,
        unreachable,
        now,
        Moment(u64::MAX),
        keystore,
        key,
    )
}

// The default appointment lasts until superseded; it is not a lease to execute work.
fn pick_until(
    view: &dyn WholeView,
    facts: &HandOverOnCompare<'_>,
    unreachable: MachineId,
    now: Moment,
    until: Moment,
    keystore: &Keystore,
    key: &KeyHandle,
) -> Result<(HandOverRecord, Batch), Refusal> {
    if facts.machines.home() != Some(unreachable) {
        return Err(refuse(words::NOT_THE_HOME, "the machine that cannot be reached is not the home machine"));
    }
    compare_names(facts.compare, unreachable, facts.to)?;
    if last_compare(view, facts.to, unreachable).as_ref() != Some(facts.compare) {
        return Err(refuse(words::COMPARE_NOT_SIGNED, "the record is not the last compare the picked copy keeps with that home"));
    }
    judge_compare(view, facts.machines, facts.compare)?;
    HOME_LIFE.go(HomeState::HomeIsAAndACannotBeReached, HomeMove::PickAnother, HomeState::HomeIsBAndAByItsOwnCopy)?;
    let term_evidence = sign_term(
        view,
        facts.machines,
        unreachable,
        facts.to,
        facts.to,
        facts.compare.id(),
        now,
        until,
        keystore,
        key,
    )?;
    let record = HandOverRecord {
        id: record_id(unreachable, facts.to, now, term_evidence.as_ref()),
        from: unreachable,
        to: facts.to,
        state: HomeState::HomeIsBAndAByItsOwnCopy,
        compare: facts.compare.id(),
        image: None,
        at: now,
        sealed_by_from: None,
        adopted_by_to: None,
        left_by_from: None,
        cancel_taken_by_to: None,
        picked_by_to: None,
        term_evidence,
    };
    let picked = keystore
        .sign(key, PURPOSE_PICKED, &pick_statement(record.id, record.compare))
        .filter(|s| signed_by(facts.machines, facts.to, PURPOSE_PICKED, &pick_statement(record.id, record.compare), s))
        .ok_or_else(|| refuse(words::SIGNER_KEY_NOT_HERE, "the picked machine's key is not here"))?;
    let record = HandOverRecord { picked_by_to: Some(picked), ..record };
    let draft = handover_draft(&record);
    let batch = record.require_advance(view, facts.machines, now)?;
    Ok((
        record,
        batch.expect(draft.key.clone(), Expected::Absent).put(draft),
    ))
}

/// RP-9: a versioned Home serves only on its locally adopted term. A competing decision
/// or a newer offer or decision stops work even when it cannot move the local head.
/// Only a history with no terms uses the legacy hand-over rule.
pub fn home_work_allowed(view: &dyn View, machines: &MachinePart, me: MachineId) -> bool {
    let is_home = machines.home() == Some(me);
    let records = handovers(view);
    let Ok(head) = HandOverTermEvidence::current(view) else {
        return false;
    };
    if let Some(head) = head {
        if head.successor != me || !machines.is_in(&me) {
            return false;
        }
        return !records.iter().any(|r| {
            r.state != HomeState::HomeIsA
                && r.term_evidence.as_ref().is_some_and(|p| {
                    p.term > head.term
                        || (p.term == head.term && p != &head && r.decided_term().is_some())
                })
        });
    }
    if records
        .iter()
        .any(|r| r.term_evidence.is_some() && r.state != HomeState::HomeIsA)
    {
        return false;
    }
    let latest = records
        .into_iter()
        .filter(|h| h.from == me || h.to == me)
        .max_by_key(|h| (h.at, h.id));
    let Some(h) = latest else { return is_home };
    match h.state {
        HomeState::SealedNotYetAdopted => false,
        HomeState::HomeIsB => h.to == me,
        // A copy that holds the pick's record has met the new home: only the pick serves.
        HomeState::HomeIsBAndAByItsOwnCopy => h.to == me,
        HomeState::HomeIsA | HomeState::HomeIsAAndACannotBeReached => is_home,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Copy, Vault, note_key, note_unit, record};
    use core_rows::store::Change;
    use core_vault::VaultId;

    #[test]
    fn a_waking_home_keeps_its_tail_but_cannot_use_an_old_or_competing_cut() {
        let (mut a, mut b, mut c) = (
            Copy::new("a", true, false),
            Copy::new("b", true, false),
            Copy::new("c", true, false),
        );
        let mut v = Vault::of(&["a", "b", "c"]);
        let vault = VaultId::of(&[b"home"]);
        let mut ks = Keystore::in_memory();
        let (ka, kb, kc) = (ks.generate(), ks.generate(), ks.generate());
        for (copy, key) in [(&mut a, &ka), (&mut b, &kb), (&mut c, &kc)] {
            let mut m = record(copy.me, 6);
            m.key = ks.public(key).unwrap();
            v.machines.admit(m);
            copy.write(1, core_vault::log::pin(&copy.view(), vault).unwrap());
        }
        v.machines.set_home(a.me);
        let mut kinds = core_rows::store::kinds();
        kinds.extend(super::super::kinds());
        let pick = |home: &Copy, to: &mut Copy, old, new, machines: &MachinePart, time| {
            let point = point_at_home(&home.view(), &kinds, home.me, Moment(time));
            let proof = compare_with_home(&to.view(), &kinds, &point, to.me, &ks, new).unwrap();
            let cut = countersign_compare(&point, &proof, machines, &ks, old).unwrap();
            to.write(time, keep_compare(&cut));
            let facts = HandOverOnCompare {
                kinds: &kinds,
                local: &[],
                machines,
                me: to.me,
                to: to.me,
                compare: &cut,
            };
            pick_until(
                &to.view(),
                &facts,
                home.me,
                Moment(time),
                Moment(100),
                &ks,
                new,
            )
            .unwrap()
        };
        let (first, batch) = pick(&a, &mut b, &ka, &kb, &v.machines, 5);
        b.write(5, batch);
        let (rival, _) = pick(&a, &mut c, &ka, &kc, &v.machines, 40);
        a.take(&v, b.me, &note_unit("b", 6, "pending", "beyond the cut"))
            .unwrap();
        assert!(home_work_allowed(&a.view(), &v.machines, a.me));
        let mut other = v.machines.clone();
        other.set_home(c.me);
        let (_, stale) = rival.adopt_term(&a.view(), &other, Moment(41)).unwrap();
        v.machines.set_home(b.me);
        let decide =
            |record: &HandOverRecord| record.adopt_term(&a.view(), &v.machines, Moment(41));
        let mut altered = first.clone();
        altered.term_evidence.as_mut().unwrap().valid_until = Moment(101);
        assert!(decide(&altered).is_err());
        altered.term_evidence = None;
        assert!(decide(&altered).is_err());
        assert!(
            first
                .adopt_term(&a.view(), &v.machines, Moment(100))
                .is_err()
        );
        let (result, batch) = decide(&first).unwrap();
        assert_eq!(result, HandOverAdoption::Adopted { term: 1 });
        a.write(41, batch);
        assert!(
            a.handle
                .apply(Change::from_batch(stale, &a.stamp(42)))
                .is_err()
        );
        assert!(!home_work_allowed(&a.view(), &v.machines, a.me));
        assert_eq!(
            first
                .adopt_term(&a.view(), &v.machines, Moment(42))
                .unwrap()
                .0,
            HandOverAdoption::ReplayRejected
        );
        let conflict = HandOverAdoption::QuarantinedConflict {
            competing: c.me,
            term: 1,
            unproved_cut: rival.compare,
        };
        let (result, batch) = rival
            .adopt_term(&a.view(), &v.machines, Moment(42))
            .unwrap();
        assert_eq!(result, conflict);
        a.write(42, batch);
        assert!(!home_work_allowed(&a.view(), &other, c.me));
        assert!(handovers(&a.view()).contains(&rival));
        let (_, next) = pick(&b, &mut a, &kb, &ka, &v.machines, 43);
        a.write(43, next);
        assert_eq!(
            rival.adopt_term(&a.view(), &other, Moment(44)).unwrap().0,
            conflict
        );
        assert!(home_work_allowed(&a.view(), &v.machines, a.me));
        assert!(!home_work_allowed(&a.view(), &other, c.me));
        assert!(a.view().get(&note_key("pending")).is_some());
        assert!(b.view().get(&note_key("pending")).is_none());
    }
}

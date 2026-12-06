// PORTED FROM crates/oneiron-authority/src/authority/log_entry_op.rs @ fc850abbb26 (the frame's shape checks; no bound on the parents beyond the act's bytes, FIX 8527: test va18)
// PORTED FROM crates/oneiron/src/batch/authority_log.rs @ fc850abbb26 (an act's row is keyed by its id and never replaced: tests a_replay_of_an_act_in_the_log_changes_nothing, va7, va12)
// PORTED FROM crates/oneiron/src/authority/ancestor_index.rs @ fc850abbb26 (an act waits until every parent is here, then lands in every arrival order: tests va_10_*, t2_every_arrival_order_*)
//! The authority log as rows, and the frame's checks (step 2, 3.3: "the form every signed act has
//! (its hash, its signer's sequence, its parents, its signatures)").
//!
//! Every function here is a move of rule 1 (step 2, 4.1): it reads a view and answers with a
//! [`Batch`]; only the Gate applies it. The frame judges no standing: whether the signer may sign
//! this kind is the Gate's question to People, Machine and Grant, asked with the [`Ancestry`]
//! (`crate::order`).

use crate::life::{ACT_LIFE, ActMove, ActState};
use crate::part::{FirstAct, KIND_FIRST_ACT};
use crate::{ActId, SignedAct, VaultId, vault_id_of, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::{PublicKey, SignerKeys};
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, Stamp, View, Want};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The signed acts of the log, keyed by act id. Travels.
pub const TABLE_ACT: Name = Name::new("vault.act");
/// The heads of the log on this machine: acts no other act here builds on.
pub const TABLE_HEAD: Name = Name::new("vault.head");
/// Each signer's last sequence number, keyed by the signer key's id.
pub const TABLE_SIGNER_SEQ: Name = Name::new("vault.signer_seq");
/// The vault's id and its first act on this machine (or the id pinned at pairing).
pub const TABLE_IDENTITY: Name = Name::new("vault.identity");
/// The post-quantum keys the log's acts proved for a signer, by its key's id ([`SignedAct::pins_carried`]): the
/// first proof stands, a pin is never replaced.
pub const TABLE_SIGNER_PINS: Name = Name::new("vault.signer_pins");
/// Acts held aside: framed as far as they can be, not in the log, not applied.
pub const TABLE_HELD: Name = Name::new("vault.held");
/// What each held act waits for: key = the id waited for (33 bytes) then the held act's id.
pub const TABLE_HELD_WAIT: Name = Name::new("vault.held_wait");
/// The fold's verdict on each act in the log, made on this machine.
pub const TABLE_VERDICT: Name = Name::new("vault.verdict");

pub const KIND_SIGNED_ACT: Name = Name::new("vault.signed_act");
pub const KIND_HEAD: Name = Name::new("vault.head");
pub const KIND_SIGNER_SEQ: Name = Name::new("vault.signer_seq");
pub const KIND_IDENTITY: Name = Name::new("vault.identity");
pub const KIND_SIGNER_PINS: Name = Name::new("vault.signer_pins");
pub const KIND_HELD_ASIDE: Name = Name::new("vault.held_aside");
pub const KIND_HELD_WAIT: Name = Name::new("vault.held_wait");
pub const KIND_VERDICT: Name = Name::new("vault.verdict");

/// The work owed when an act lands that a held act waits for: the Gate's `tick` tries the held
/// act again (`retry`). Key: the held act's id.
pub const WORK_RETRY_HELD: Name = Name::new("vault.retry_held");

/// The purpose of the place every row of the log carries.
pub const PURPOSE_LOG_PLACE: Purpose = Purpose::new("vault.log_place");
const PURPOSE_OVERLAY: Purpose = Purpose::new("vault.overlay");
const IDENTITY_KEY: &[u8] = b"vault";

/// The place of every row of the log.
// TRIAL[vault-7]: a signed act belongs to no world; `core_rows::scope::Location::Vault` names the vault (card T5), but the Store still wants a Place on every row (seam-T5), so the log sits in a world of its own id.
pub fn log_place() -> Place {
    Place::whole_world(Id::of(PURPOSE_LOG_PLACE, &[]))
}

/// The vault this machine's log is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub vault: VaultId,
    /// `None` on a machine that was paired and has not yet taken in the first act.
    pub first: Option<ActId>,
}

/// A signer's last sequence number in the log, and the act that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignerSeq {
    pub last: u64,
    pub act: ActId,
}

/// Why an act is held aside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeldReason {
    /// Acts it builds on that this machine does not hold yet.
    MissingParents(Vec<ActId>),
    /// The first act of the vault this machine was paired with has not arrived (step 2, 4.5:
    /// "receive takes the authority log first").
    FirstActMissing,
    /// The fold does not know the signer yet. Said by the Gate, from People and Machine.
    SignerNotKnown(PublicKey),
}

/// An act held aside, with what it waits for. The act is kept whole, so that it is applied
/// later without being asked for again. When it was held is the row's stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAside {
    #[serde(with = "crate::stored::Act")]
    pub act: SignedAct,
    pub reasons: Vec<HeldReason>,
}

/// The fold's verdict on one act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Counted,
    /// Counts for nothing, with the word of the rule that said so.
    CountsForNothing(Name),
    /// Card T2: an end of standing proved on its own branch. It counts, and it holds whichever branch wins: no later
    /// fold, refold or arrival changes this verdict. The one move out is the owner's ruling on two Owners
    /// ([`record_no_owner_left`]); none goes back to `Counted`.
    Proved,
}

impl Verdict {
    fn state(&self) -> ActState {
        match self {
            Verdict::Counted => ActState::Counted,
            Verdict::CountsForNothing(_) => ActState::CountsForNothing,
            Verdict::Proved => ActState::Proved,
        }
    }
}

/// What an arrival came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// The act is already in the log: nothing is written.
    AlreadyInLog,
    /// The frame holds; the batch puts the act in the log. The Gate folds it in the same commit.
    Framed,
    /// Held aside; the batch writes the held row. Nothing is applied.
    HeldAside(Vec<HeldReason>),
    /// It was held aside and still waits; the batch writes what it waits for now.
    StillHeld(Vec<HeldReason>),
    /// It was held aside, and what it waited for arrived, and the frame refuses it: the batch
    /// removes the held row.
    SetAside(Refusal),
}

/// The answer of [`append`].
// TRIAL[vault-9]: `append` answers with the arrival beside the batch; a batch alone cannot tell the Gate that an act was held aside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Appended {
    pub id: ActId,
    pub arrival: Arrival,
    pub batch: Batch,
}

fn key_of(table: Name, id: ActId) -> RowKey {
    RowKey::by_id(table, id.0)
}
fn seq_key(signer: &PublicKey) -> RowKey {
    RowKey::by_id(TABLE_SIGNER_SEQ, signer.id())
}
fn pins_key(signer: &PublicKey) -> RowKey {
    RowKey::by_id(TABLE_SIGNER_PINS, signer.id())
}
fn identity_key() -> RowKey {
    RowKey::new(TABLE_IDENTITY, IDENTITY_KEY)
}
fn wait_key(waited: Id, held: ActId) -> RowKey {
    let mut k = waited.to_stored().to_vec();
    k.extend_from_slice(&held.0.to_stored());
    RowKey::new(TABLE_HELD_WAIT, k)
}
/// A row of the log in the stored form (`core_rows::form`): fields by name, read back by [`read`] alone.
fn draft<T: Serialize>(key: RowKey, kind: Name, value: &T) -> Draft {
    Draft::in_form(key, kind, log_place(), value).expect("a row of the log has a stored form")
}
/// The one reader of a row of the log written by [`draft`].
fn read<T: Serialize + serde::de::DeserializeOwned>(row: Row) -> Option<T> {
    row.read_in_form().ok()
}
/// The one reader of a signed act's row (`TABLE_ACT`), for every crate that reads the log's rows.
pub fn read_act(row: &Row) -> Option<SignedAct> {
    row.read_in_form::<crate::stored::Row>().ok().map(|stored| stored.0)
}
/// The body of a signed act's row in the stored form, for a crate that makes the row itself (an archive brought in).
/// The bytes the act is signed over are its body's own (`SignedAct::id`), not these.
pub fn act_row_body(act: &SignedAct) -> Vec<u8> {
    core_rows::form::encode(&crate::stored::RowOf(act)).expect("a signed act has a stored form")
}
/// The one reader of a verdict's body (`TABLE_VERDICT`), for every crate that reads a verdict row or draft.
pub fn read_verdict(body: &[u8]) -> Option<Verdict> {
    core_rows::form::decode(body).ok()
}
fn expect_as_now(batch: Batch, view: &dyn View, key: &RowKey) -> Batch {
    let is = view.get(key).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent);
    batch.expect(key.clone(), is)
}

// ---------------------------------------------------------------------------------------------
// Reads
// ---------------------------------------------------------------------------------------------

pub fn identity(view: &dyn View) -> Option<Identity> {
    read(view.get(&identity_key())?)
}
pub fn act(view: &dyn View, id: &ActId) -> Option<SignedAct> {
    read_act(&view.get(&key_of(TABLE_ACT, *id))?)
}
pub fn in_log(view: &dyn View, id: &ActId) -> bool {
    view.get(&key_of(TABLE_ACT, *id)).is_some()
}
/// The keys of every part the log holds proved for `signer`: its row of [`TABLE_SIGNER_PINS`], else the pins of the
/// vault's first act when `signer` signed it. `None`: its acts count by the classical key alone (format 1).
pub fn signer_pins(view: &dyn View, signer: &PublicKey) -> Option<SignerKeys> {
    if let Some(pins) = view.get(&pins_key(signer)).and_then(read::<crate::part::PostQuantumPins>) {
        return Some(pins.with(*signer));
    }
    identity(view)?.first.and_then(|first| act(view, &first))?.own_pins().filter(|pins| pins.classical == *signer)
}
/// Every act of the log, in id order.
pub fn acts(view: &dyn View) -> Vec<SignedAct> {
    view.scan(&TABLE_ACT, b"").into_iter().filter_map(|(_, r)| read_act(&r)).collect()
}
/// The heads of the log on this machine, in id order: the parents of this machine's next act.
pub fn heads(view: &dyn View) -> Vec<ActId> {
    view.scan(&TABLE_HEAD, b"").into_iter().filter_map(|(k, _)| Id::from_stored(&k).map(ActId)).collect()
}
pub fn signer_seq(view: &dyn View, signer: &PublicKey) -> Option<SignerSeq> {
    read(view.get(&seq_key(signer))?)
}
pub fn held(view: &dyn View, id: &ActId) -> Option<HeldAside> {
    read(view.get(&key_of(TABLE_HELD, *id))?)
}
pub fn held_all(view: &dyn View) -> Vec<(ActId, HeldAside)> {
    view.scan(&TABLE_HELD, b"")
        .into_iter()
        .filter_map(|(k, r)| Some((ActId(Id::from_stored(&k)?), read(r)?)))
        .collect()
}
/// The held acts that wait for `waited`: an act id, the vault id (for the first act), or a
/// signer key's id.
pub fn waiting_for(view: &dyn View, waited: Id) -> Vec<ActId> {
    view.scan(&TABLE_HELD_WAIT, &waited.to_stored())
        .into_iter()
        .filter_map(|(k, _)| Id::from_stored(k.get(33..)?).map(ActId))
        .collect()
}
pub fn verdict(view: &dyn View, id: &ActId) -> Option<Verdict> {
    read_verdict(&view.get(&key_of(TABLE_VERDICT, *id))?.body)
}

/// True when `ancestor` is among the ancestors of an act whose parents are `parents`, walking
/// the log in `view`.
fn among_ancestors(view: &dyn View, ancestor: &ActId, parents: &[ActId]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = parents.to_vec();
    while let Some(id) = todo.pop() {
        if &id == ancestor {
            return true;
        }
        if seen.insert(id) {
            if let Some(a) = act(view, &id) {
                todo.extend(a.body.parents);
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Moves
// ---------------------------------------------------------------------------------------------

/// A joining machine, at pairing: it writes the vault's id it was given, before any act. The
/// first act that arrives must fingerprint to it (step 2, 4.5, "A machine that joins later").
pub fn pin(view: &dyn View, vault: VaultId) -> Result<Batch, Refusal> {
    match identity(view) {
        Some(i) if i.vault == vault => Ok(Batch::new()),
        Some(_) => Err(Refusal::new(words::WRONG_VAULT, "this store already holds another vault")),
        None => Ok(expect_as_now(Batch::new(), view, &identity_key())
            .put(draft(identity_key(), KIND_IDENTITY, &Identity { vault, first: None }))),
    }
}

/// VA-12: a vault with no root yet, and not paired, takes nothing in. The Gate asks this at
/// `receive` before it hands an arriving act to [`append`].
pub fn may_take_in(view: &dyn View) -> Result<(), Refusal> {
    match identity(view) {
        Some(_) => Ok(()),
        None => Err(Refusal::new(words::NOT_ROOTED, "a vault with no root is one machine: nothing arrives")),
    }
}

/// Appends one signed act: the frame's checks only. The signature verifies; the vault's id
/// matches, or is absent only in the first act; the signer's number is the next one and its
/// last act is among this act's ancestors; every parent is in the log, else the act is held
/// aside. An act already in the log changes nothing.
pub fn append(view: &dyn View, act: &SignedAct) -> Result<Appended, Refusal> {
    let id = act.id();
    if in_log(view, &id) {
        return Ok(Appended { id, arrival: Arrival::AlreadyInLog, batch: Batch::new() });
    }
    let was_held = held(view, &id);
    let from = if was_held.is_some() { ActState::Waiting } else { ActState::Met };
    let by = if was_held.is_some() { ActMove::NeedsArrive } else { ActMove::CheckFrame };
    let ident = identity(view);
    let outcome = frame(view, act, ident);
    let mut batch = Batch::new();
    if let Some(h) = &was_held {
        batch = unhold(batch, id, h, ident);
    }
    match outcome {
        Err(refusal) => {
            ACT_LIFE.go(from, by, ActState::Refused)?;
            match was_held {
                Some(_) => Ok(Appended { id, arrival: Arrival::SetAside(refusal), batch }),
                None => Err(refusal),
            }
        }
        Ok(Some(reasons)) => {
            let arrival = match was_held {
                Some(_) => Arrival::StillHeld(reasons.clone()),
                None => {
                    ACT_LIFE.go(ActState::Met, ActMove::CheckFrame, ActState::Framed)?;
                    ACT_LIFE.go(ActState::Framed, ActMove::Wait, ActState::Waiting)?;
                    Arrival::HeldAside(reasons.clone())
                }
            };
            batch = hold(batch, act, id, reasons, ident);
            Ok(Appended { id, arrival, batch })
        }
        Ok(None) => {
            ACT_LIFE.go(from, by, ActState::Framed)?;
            batch = expect_as_now(batch, view, &key_of(TABLE_ACT, id))
                .put(draft(key_of(TABLE_ACT, id), KIND_SIGNED_ACT, &crate::stored::RowOf(act)));
            for p in &act.body.parents {
                batch = batch.delete(key_of(TABLE_HEAD, *p));
            }
            batch = batch.put(draft(key_of(TABLE_HEAD, id), KIND_HEAD, &()));
            batch = expect_as_now(batch, view, &seq_key(&act.body.signer))
                .put(draft(seq_key(&act.body.signer), KIND_SIGNER_SEQ, &SignerSeq { last: act.body.seq, act: id }));
            if let Some((key, pins)) = act.pins_carried().filter(|(key, _)| view.get(&pins_key(key)).is_none()) {
                batch = expect_as_now(batch, view, &pins_key(&key)).put(draft(pins_key(&key), KIND_SIGNER_PINS, &pins));
            }
            let mut woken = waiting_for(view, id.0);
            if act.body.vault.is_none() {
                let vault = vault_id_of(act);
                batch = expect_as_now(batch, view, &identity_key())
                    .put(draft(identity_key(), KIND_IDENTITY, &Identity { vault, first: Some(id) }));
                woken.extend(waiting_for(view, vault.0));
            }
            woken.sort();
            woken.dedup();
            for w in woken {
                batch = batch.owe(WORK_RETRY_HELD, w.0.to_stored().to_vec());
            }
            Ok(Appended { id, arrival: Arrival::Framed, batch })
        }
    }
}

/// Tries a held act again, from the marker [`WORK_RETRY_HELD`]. The same as [`append`].
pub fn retry(view: &dyn View, id: &ActId) -> Result<Appended, Refusal> {
    match held(view, id) {
        Some(h) => append(view, &h.act),
        None => Ok(Appended { id: *id, arrival: Arrival::AlreadyInLog, batch: Batch::new() }),
    }
}

/// The Gate holds an act aside because the fold does not know its signer yet (step 2, 4.5 item
/// 4). It calls this instead of applying the batch [`append`] gave for that act.
pub fn hold_signer_not_known(view: &dyn View, act: &SignedAct) -> Result<Batch, Refusal> {
    let id = act.id();
    if in_log(view, &id) {
        return Err(Refusal::new(words::ALREADY_IN_LOG, "the act is in the log already"));
    }
    let ident = identity(view);
    let reason = HeldReason::SignerNotKnown(act.body.signer);
    let mut batch = Batch::new();
    let reasons = match held(view, &id) {
        Some(h) => {
            batch = unhold(batch, id, &h, ident);
            let mut r = h.reasons;
            if !r.contains(&reason) {
                r.push(reason);
            }
            r
        }
        None => {
            ACT_LIFE.go(ActState::Framed, ActMove::Wait, ActState::Waiting)?;
            vec![reason]
        }
    };
    Ok(hold(batch, act, id, reasons, ident))
}

/// The fold now knows `signer`: the held acts that waited for it are owed a retry.
pub fn wake_for_signer(view: &dyn View, signer: &PublicKey) -> Batch {
    waiting_for(view, signer.id())
        .into_iter()
        .fold(Batch::new(), |b, w| b.owe(WORK_RETRY_HELD, w.0.to_stored().to_vec()))
}

/// The fold's verdict on an act, written by the Gate in the commit that folds it (VA-10). The
/// act may be in this same batch, so the view need not hold it yet. A proved end is left as it is:
/// a fold made again does not take its verdict away (card T2), so the batch is empty.
pub fn record_verdict(view: &dyn View, id: &ActId, v: Verdict) -> Result<Batch, Refusal> {
    let before = verdict(view, id);
    if before == Some(v.clone()) || before == Some(Verdict::Proved) {
        return Ok(Batch::new());
    }
    let from = before.as_ref().map(Verdict::state).unwrap_or(ActState::Framed);
    let by = if from == ActState::Framed { ActMove::Fold } else { ActMove::Refold };
    if from != v.state() {
        ACT_LIFE.go(from, by, v.state())?;
    }
    Ok(Batch::new().put(draft(key_of(TABLE_VERDICT, *id), KIND_VERDICT, &v)))
}

/// Card T2: the Gate has tried to prove an end of standing on its own branch (its signer's standing among the end's
/// own ancestors, `Ancestry::branch_of`). The proof holds whichever branch wins, so the stored row follows it. The
/// fold's `Counted` is written [`Verdict::Proved`]. What a proof does to the verdict stored before it:
/// - none (framed): `Proved`, or `CountsForNothing` kept in the log as a proposal;
/// - `Counted` met by a proof: `Proved` ("an end that counts is proved": counted at the tip, or on one branch before
///   an arrival);
/// - `Counted` met by `CountsForNothing(w)`: `CountsForNothing(w)`; counted at the tip, its own branch does not prove it;
/// - `CountsForNothing(a)` met by a proof: `Proved`; it counted for nothing at the tip or was reached by a proved end
///   before its own proof was made, and in the other arrival order it is proved and stays so;
/// - `CountsForNothing(a)` met by `CountsForNothing(b)`: no move; the row takes `b`, the latest fold's word (nothing is
///   written when `a == b`);
/// - `Proved`: nothing is written; the one move out of it is [`record_no_owner_left`].
///
/// The caller asks this for an end only; [`record_end_proof`] checks that with the kind's answer.
pub fn record_proof(view: &dyn View, id: &ActId, v: Verdict) -> Result<Batch, Refusal> {
    let to = match v {
        Verdict::Counted | Verdict::Proved => Verdict::Proved,
        Verdict::CountsForNothing(w) => Verdict::CountsForNothing(w),
    };
    let before = verdict(view, id);
    if before.as_ref() == Some(&to) || before == Some(Verdict::Proved) {
        return Ok(Batch::new());
    }
    let from = before.as_ref().map(Verdict::state).unwrap_or(ActState::Framed);
    if from != to.state() {
        ACT_LIFE.go(from, ActMove::Prove, to.state())?;
    }
    Ok(Batch::new().put(draft(key_of(TABLE_VERDICT, *id), KIND_VERDICT, &to)))
}

/// [`record_proof`] behind its guard: `is_end` says that the act's kind ends a standing (the kind's rule,
/// `FoldRule::ends`, answers a name; the Gate's fold holds it as `Judged::end`). An act whose kind ends no standing is
/// refused with [`words::NOT_AN_END`], so `Counted -> Proved` is taken by an end alone.
pub fn record_end_proof(view: &dyn View, id: &ActId, is_end: bool, v: Verdict) -> Result<Batch, Refusal> {
    if !is_end {
        return Err(Refusal::new(words::NOT_AN_END, "a proof is made for an act that ends a standing"));
    }
    record_proof(view, id, v)
}

/// The owner's ruling (1 Dec 2026): the proved ends of one moment would leave the vault without an Owner, and the
/// Gate's fold makes the one it names count for nothing with `word` (Grant's `grant.last_owner`). This is the one
/// move out of `Proved`. Counted or framed, it is the refold's or the proof's move; already counting for nothing,
/// it writes nothing.
pub fn record_no_owner_left(view: &dyn View, id: &ActId, word: Name) -> Result<Batch, Refusal> {
    let (from, by) = match verdict(view, id) {
        Some(Verdict::Proved) => (ActState::Proved, ActMove::NoOwnerLeft),
        Some(Verdict::Counted) => (ActState::Counted, ActMove::Refold),
        Some(Verdict::CountsForNothing(_)) => return Ok(Batch::new()),
        None => (ActState::Framed, ActMove::Prove),
    };
    ACT_LIFE.go(from, by, ActState::CountsForNothing)?;
    let v = Verdict::CountsForNothing(word);
    Ok(Batch::new().put(draft(key_of(TABLE_VERDICT, *id), KIND_VERDICT, &v)))
}

/// Card T2: a proved end arrives that had not seen this counted act (`Ancestry::reaches`). The act counts for
/// nothing from now on, with the end's word, and stays in the log as a proposal its writer can make again. A
/// proved end is not reached: it holds (between two Owners the fixed order of Q2 decides, in the Gate).
pub fn record_reached(view: &dyn View, id: &ActId, word: Name) -> Result<Batch, Refusal> {
    let from = match verdict(view, id) {
        Some(Verdict::Counted) => ActState::Counted,
        Some(Verdict::CountsForNothing(_)) | Some(Verdict::Proved) => return Ok(Batch::new()),
        None => ActState::Framed,
    };
    ACT_LIFE.go(from, ActMove::ProvedEndArrives, ActState::CountsForNothing)?;
    let v = Verdict::CountsForNothing(word);
    Ok(Batch::new().put(draft(key_of(TABLE_VERDICT, *id), KIND_VERDICT, &v)))
}

/// Appends several acts in one batch, each framed against the log as the acts before it leave
/// it: the rooting commit of start A or B, or a run of acts that arrived together. One refusal
/// refuses the whole batch.
pub fn append_many(view: &dyn View, acts: &[SignedAct]) -> Result<(Batch, Vec<(ActId, Arrival)>), Refusal> {
    let mut overlay = Overlay { base: view, rows: BTreeMap::new() };
    let mut out = Batch::new();
    let mut arrivals = Vec::with_capacity(acts.len());
    for a in acts {
        let Appended { id, arrival, batch } = append(&overlay, a)?;
        // An expectation is about the store before this batch; one on a row an earlier act of
        // the batch wrote would never hold.
        let expects: Vec<_> = batch.expects.iter().filter(|e| !overlay.rows.contains_key(&e.key)).cloned().collect();
        overlay.absorb(&batch);
        out = out.and(Batch { expects, wants: batch.wants, uses: batch.uses });
        arrivals.push((id, arrival));
    }
    Ok((out, arrivals))
}

/// Whether an act counts by what the log holds: a first act by the pins it carries, another act by the pins the log
/// holds proved for its signer ([`signer_pins`]: the first act's, a root's pin act's, a hand-over's for the incoming
/// root); the pins are read only for a format-2 act.
pub fn counts_in_log(view: &dyn View, act: &SignedAct) -> bool {
    act.counts(signer_pins_of_dual(view, act).as_ref())
}

fn signer_pins_of_dual(view: &dyn View, act: &SignedAct) -> Option<SignerKeys> {
    (act.signature.format() == core_secret::SIGNATURE_FORMAT_DUAL).then(|| signer_pins(view, &act.body.signer)).flatten()
}

/// The frame. `Ok(None)`: it holds. `Ok(Some(reasons))`: hold the act aside. `Err`: refused.
fn frame(view: &dyn View, act: &SignedAct, ident: Option<Identity>) -> Result<Option<Vec<HeldReason>>, Refusal> {
    let body = &act.body;
    // TRIAL[vault-13]: the fixed frame carries one signature; co-signatures and the second signature of 8 Oct 2026 have no place.
    let bad_signature = || Refusal::new(words::BAD_SIGNATURE, "the signature is not the signer's over this act");
    let pins = signer_pins_of_dual(view, act);
    // A format-2 act whose signer's pins this log does not hold yet may wait for the act that pins them (the first act
    // above all): its classical part, which needs no pin, is verified before it is held; it is held when it waits
    // anyway, verified in full when tried again, and refused otherwise. So no act forged in a signer's name is held.
    let pins_not_here = act.signature.format() == core_secret::SIGNATURE_FORMAT_DUAL && pins.is_none() && body.vault.is_some();
    if (pins_not_here && !act.classical_part_verifies()) || (!pins_not_here && !act.counts(pins.as_ref())) {
        return Err(bad_signature());
    }
    if !body.parents.windows(2).all(|w| w[0] < w[1]) {
        return Err(Refusal::new(words::PARENTS_NOT_CANONICAL, "the parents are not in ascending order, once each"));
    }
    match body.vault {
        None => {
            if body.kind != KIND_FIRST_ACT {
                return Err(Refusal::new(words::VAULT_MISSING, "only the first act names no vault"));
            }
            if body.seq != 1 || !body.parents.is_empty() || act.read::<FirstAct>().is_none() {
                return Err(Refusal::new(words::FIRST_ACT_MALFORMED, "a first act has number 1, no parents and a first act's payload"));
            }
            match ident {
                Some(Identity { first: Some(_), .. }) => {
                    Err(Refusal::new(words::SECOND_FIRST_ACT, "this vault already has its first act"))
                }
                Some(Identity { vault, first: None }) if vault != vault_id_of(act) => Err(Refusal::new(
                    words::FIRST_ACT_NOT_PINNED,
                    "the first act does not fingerprint to the vault id given at pairing",
                )),
                _ => Ok(None),
            }
        }
        Some(v) => {
            if body.kind == KIND_FIRST_ACT {
                return Err(Refusal::new(words::FIRST_ACT_MALFORMED, "a first act names no vault"));
            }
            let Some(ident) = ident else {
                return Err(Refusal::new(words::NOT_ROOTED, "a vault with no root is one machine: nothing arrives"));
            };
            if ident.vault != v {
                return Err(Refusal::new(words::WRONG_VAULT, "the act names another vault"));
            }
            if body.parents.is_empty() {
                return Err(Refusal::new(words::NO_PARENTS, "every act after the first builds on an act of the log"));
            }
            let mut reasons = Vec::new();
            if ident.first.is_none() {
                reasons.push(HeldReason::FirstActMissing);
            }
            let missing: Vec<ActId> = body.parents.iter().filter(|p| !in_log(view, p)).copied().collect();
            if !missing.is_empty() {
                reasons.push(HeldReason::MissingParents(missing));
            }
            if !reasons.is_empty() {
                return Ok(Some(reasons));
            }
            if pins_not_here {
                return Err(bad_signature());
            }
            // TRIAL[vault-8]: a number used twice is refused, so a root key copied to two machines splits the log instead of reaching VA-6.
            let last = signer_seq(view, &body.signer);
            let expected = last.map(|s| s.last + 1).unwrap_or(1);
            if body.seq < expected {
                return Err(Refusal::new(words::SEQUENCE_REUSED, format!("the signer's number {} is used already", body.seq)));
            }
            if body.seq > expected {
                // Every ancestor is in the log, so the signer's missing acts can never be ancestors.
                return Err(Refusal::new(words::SEQUENCE_GAP, format!("the signer's next number is {expected}, not {}", body.seq)));
            }
            if let Some(last) = last {
                if !among_ancestors(view, &last.act, &body.parents) {
                    return Err(Refusal::new(words::SEQUENCE_OFF_CHAIN, "the act does not build on its signer's last act"));
                }
            }
            Ok(None)
        }
    }
}

fn waited_ids(reasons: &[HeldReason], ident: Option<Identity>) -> Vec<Id> {
    let mut out = Vec::new();
    for r in reasons {
        match r {
            HeldReason::MissingParents(ps) => out.extend(ps.iter().map(|p| p.0)),
            HeldReason::FirstActMissing => {
                if let Some(i) = ident {
                    out.push(i.vault.0);
                }
            }
            HeldReason::SignerNotKnown(k) => out.push(k.id()),
        }
    }
    out
}

fn hold(mut batch: Batch, act: &SignedAct, id: ActId, reasons: Vec<HeldReason>, ident: Option<Identity>) -> Batch {
    for w in waited_ids(&reasons, ident) {
        batch = batch.put(draft(wait_key(w, id), KIND_HELD_WAIT, &()));
    }
    batch.put(draft(key_of(TABLE_HELD, id), KIND_HELD_ASIDE, &HeldAside { act: act.clone(), reasons }))
}

fn unhold(mut batch: Batch, id: ActId, h: &HeldAside, ident: Option<Identity>) -> Batch {
    for w in waited_ids(&h.reasons, ident) {
        batch = batch.delete(wait_key(w, id));
    }
    batch.delete(key_of(TABLE_HELD, id))
}

/// A view with a batch laid over it, so that several acts frame against one another before the
/// batch is applied. Its rows carry a stamp of no one: only this module reads them, by body.
struct Overlay<'a> {
    base: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
}

impl Overlay<'_> {
    fn absorb(&mut self, batch: &Batch) {
        let nobody = Id::of(PURPOSE_OVERLAY, &[]);
        let stamp = Stamp { who: nobody, when: Moment(0), basis: nobody, machine: nobody };
        for w in &batch.wants {
            match w {
                Want::Put(d) => {
                    let row = Row::new(d.kind.clone(), d.place, stamp, d.body.clone()).with_readers(d.readers.clone());
                    self.rows.insert(d.key.clone(), Some(row));
                }
                Want::Delete(k) => {
                    self.rows.insert(k.clone(), None);
                }
                Want::Owe { .. } => {}
            }
        }
    }
}

impl View for Overlay<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.rows.get(key) {
            Some(r) => r.clone(),
            None => self.base.get(key),
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> = self.base.scan(table, prefix).into_iter().collect();
        for (k, r) in &self.rows {
            if &k.table == table && k.key.starts_with(prefix) {
                match r {
                    Some(row) => {
                        merged.insert(k.key.clone(), row.clone());
                    }
                    None => {
                        merged.remove(&k.key);
                    }
                }
            }
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
}

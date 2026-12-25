//! Step 6 of the tick: Line, Grant and Secret, each by its own move (step 2, 4.4: "Line (settle a
//! hold whose effect is confirmed)"; Grant's `lapse_due`, grant-10; Secret's cutoff of a lend).

use super::{CoreCommit, Pass, land};
use crate::Gate;
use core_base::register::Refusal;
use core_grant::{GrantId, GrantState};
use core_line::{HoldId, HoldStage};
use core_machine::MachineId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use core_run::{ClosedAs, EndHow};
use core_secret::custody::{
    EndReason, KIND_CUSTODY_RECORD, KIND_LEND, TABLE_CUSTODY, TABLE_LEND, WORK_LEND_CLEANUP,
};
use core_secret::{CustodyRecord, KeyHandle, LendRecord};
use core_vault::{ActBody, SignedAct};

/// Line: a hold still held whose try ended done (its effect is confirmed) is settled at `tick`
/// ("settle in the commit of the outcome, or at `tick`"), for the whole hold when no cost was
/// reported (LN-3). Only the issuer of the hold's generation settles it; on another machine Line
/// refuses and the report says so.
// TRIAL[gate-g7-tick-12]: nothing records that a try's effect was unknown before it was confirmed, so the late settle cannot be told from the plain one; built: `settle_late` (the brief's) for every held hold whose try ended done.
/// True when a hold still belongs to an act's outside intent that has not confirmed as `Sent`.
/// A scheduled paid firing closes its schedule try when its intent is written; settling the hold
/// before the outside intent actually leaves and confirms would violate LN-3/LN-4/LN-5 and leave
/// the intent unable to send.
fn hold_awaits_outside_outcome(view: &dyn View, row: &core_line::HoldRow) -> bool {
    let core_line::HeldFor::Act(act) = row.held_for else {
        return false;
    };
    match crate::effect::rows::intents_of_act(view, &crate::types::CallId(act)) {
        Ok(intents) => intents.iter().any(|i| {
            i.hold == Some(row.hold)
                && !matches!(i.outcome, Some(crate::effect::IntentOutcome::Sent { .. }))
        }),
        Err(_) => true,
    }
}

pub(super) fn settle_holds(gate: &mut Gate, pass: &mut Pass<'_>) {
    let view = gate.store.snapshot();
    let me = MachineId(gate.machine);
    let holds: Vec<HoldId> = core_run::tries_with_a_hold(&view)
        .into_iter()
        .filter(|tr| tr.machine() == me)
        .filter(|tr| tr.closed_as() == Some(&ClosedAs::Ended(EndHow::Done)))
        .filter_map(|tr| tr.record().hold)
        .filter(|h| !crate::meter::metered_hold(&view, h))
        .filter(|h| {
            core_line::read_hold_row(&view, h).is_some_and(|row| {
                row.stage == HoldStage::Held && !hold_awaits_outside_outcome(&view, &row)
            })
        })
        .collect();
    drop(view);
    for hold in holds {
        if !pass.take() {
            return;
        }
        // The settlement takes the hold's tries out of Run's index in its own commit (`settled_in`).
        let batch = {
            let view = gate.store.snapshot();
            let here = core_line::ThisMachine {
                machine: MachineId(gate.machine),
                machines: &gate.folded.machine,
            };
            core_line::settle_late(&view, &here, &hold, None)
                .map(|batch| core_run::settled_in(&view, hold, batch))
        };
        let batch = match batch {
            Ok(batch) => batch,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let c = CoreCommit::new(gate, core_line::KIND_HOLD, &hold.0.to_stored()).batch(batch);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
}

/// Grant: a Grant that ends by time and whose end this machine's clock has passed gets its lapse
/// entry, a signed act of this machine (ARCH-0086 1.6: "A lapse is an entry"; grant-10), folded in
/// its commit. Until it lands the judgement refuses the Grant at `now >= end` already.
pub(super) fn lapse_grants(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    let part = &gate.folded.grant;
    let due: Vec<GrantId> = part
        .all()
        .filter(|(g, s)| *s == GrantState::Standing && core_grant::lapse_due(part, &g.id, now))
        .map(|(g, _)| g.id)
        .collect();
    if due.is_empty() {
        give_up_temporary_at_cutoff(gate, pass);
        return;
    }
    if gate.signing_key.is_none() {
        pass.refuse(Refusal::new(
            crate::words::NO_KEY_HERE,
            "a Grant ran out and this machine holds no key to sign its lapse",
        ));
        return;
    }
    for grant in due {
        if !pass.take() {
            return;
        }
        let payload = postcard::to_allocvec(&core_grant::fold::Lapse { grant })
            .expect("a lapse's payload is plain data");
        let act = match core_act(gate, core_grant::act_kinds::LAPSE, payload, now) {
            Ok(act) => act,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let mut c = CoreCommit::new(gate, core_grant::act_kinds::LAPSE, &grant.0.to_stored());
        c.acts.push(act);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
    give_up_temporary_at_cutoff(gate, pass);
}

/// A temporary machine still running when its cutoff arrives gives itself up (`machine.removed`,
/// `RemovalReason::GaveUp`), signed by its own key.
fn give_up_temporary_at_cutoff(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    if !gate.folded.rooted {
        return;
    }
    let me = MachineId(gate.machine);
    if !gate.folded.machine.is_in(&me) {
        return;
    }
    let Some(temp) = gate.folded.machine.temporary_use(&me) else {
        return;
    };
    if now < temp.cutoff {
        return;
    }
    if !pass.take() {
        return;
    }
    let heads = core_vault::log::heads(&gate.store.snapshot());
    let allowed = core_machine::settings::allows_removing_last_full_copy(&gate.folded.setting);
    if let Err(r) = core_machine::removal_leaves_a_full_copy(
        &gate.folded.machine,
        &core_machine::ProvedFullCopies::default(),
        &heads,
        allowed,
        &me,
    ) {
        pass.refuse(r);
        return;
    }
    let drafts = match core_machine::removal_plan(
        &gate.folded.machine,
        &gate.folded.grant,
        me,
        core_machine::acts::RemovalReason::GaveUp,
    ) {
        Ok(drafts) => drafts,
        Err(r) => {
            pass.refuse(r);
            return;
        }
    };
    let pairs: Vec<(core_base::register::Name, Vec<u8>)> =
        drafts.into_iter().map(|d| (d.kind, d.payload)).collect();
    let acts = match machine_acts(gate, pairs, now) {
        Ok(acts) => acts,
        Err(r) => {
            pass.refuse(r);
            return;
        }
    };
    let mut c = CoreCommit::new(gate, core_machine::acts::KIND_REMOVED, &me.0.to_stored());
    c.acts.extend(acts);
    match land(gate, c, pass.times) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// A signed act of the core's own upkeep (a Grant's lapse entry), signed by the key this machine
/// acts with after every head of the log, to be folded in its commit.
pub(super) fn core_act(
    gate: &Gate,
    kind: core_base::register::Name,
    payload: Vec<u8>,
    at: Moment,
) -> Result<SignedAct, Refusal> {
    let key = gate.signing_key.ok_or_else(no_key)?;
    signed_by(gate, key, kind, payload, at)
}

/// Signed acts that count only from this machine itself (card T24: the one end of a way back in,
/// its enrolment and its removals are the settling machine's), each signed by the key of this
/// machine's own profile, as ONE chain for one commit: the first after every head of the log, each
/// next one after the one before it AND after the first. The first is the end of the hold, and
/// People counts an enrolment or a removal of a landing only when it names that end among its own
/// parents (each act of a landing is bound to its own end). The key this machine acts with may be
/// the root's (the machine that rooted the vault holds both): that key names no machine, and the
/// fold counts no end of a hold from it.
pub(super) fn machine_acts(
    gate: &Gate,
    drafts: Vec<(core_base::register::Name, Vec<u8>)>,
    at: Moment,
) -> Result<Vec<SignedAct>, Refusal> {
    let me = MachineId(gate.machine);
    let of_profile = gate
        .folded
        .machine
        .record(&me)
        .map(|r| KeyHandle(r.key.id()));
    // A vault with no root has one machine and no profile: its acting key is the machine's when it names it.
    let acting = gate.signing_key.filter(|k| {
        gate.keystore
            .public(k)
            .is_some_and(|p| MachineId::of_key(&p) == me)
    });
    let key = of_profile
        .or(acting)
        .filter(|k| gate.keystore.holds(k))
        .ok_or_else(no_key)?;
    let mut after = None;
    let mut acts: Vec<SignedAct> = Vec::with_capacity(drafts.len());
    for (kind, payload) in drafts {
        let act = signed_after(gate, key, kind, payload, at, after.take())?;
        let mut parents = vec![acts.first().map_or(act.id(), SignedAct::id), act.id()];
        parents.sort();
        parents.dedup();
        after = Some((act.body.seq, parents));
        acts.push(act);
    }
    Ok(acts)
}

fn no_key() -> Refusal {
    Refusal::new(
        crate::words::NO_KEY_HERE,
        "the key this machine signs with is not in its keystore",
    )
}

/// One act signed by `key` after every head of the log, with the signer's next number.
pub(super) fn signed_by(
    gate: &Gate,
    key: KeyHandle,
    kind: core_base::register::Name,
    payload: Vec<u8>,
    at: Moment,
) -> Result<SignedAct, Refusal> {
    signed_after(gate, key, kind, payload, at, None)
}

/// One act signed by `key`: after `after` (the number of the signer's act before it in the same
/// commit, and the acts of that commit it names as its parents), or after every head of the log
/// with the signer's next number.
fn signed_after(
    gate: &Gate,
    key: KeyHandle,
    kind: core_base::register::Name,
    payload: Vec<u8>,
    at: Moment,
    after: Option<(u64, Vec<core_vault::ActId>)>,
) -> Result<SignedAct, Refusal> {
    let view = gate.store.snapshot();
    let identity = core_vault::log::identity(&view).ok_or_else(|| {
        Refusal::new(
            crate::words::NO_KEY_HERE,
            "this store holds no vault to sign an act in",
        )
    })?;
    let signer = gate.keystore.public(&key).ok_or_else(no_key)?;
    let (seq, parents) = match after {
        Some((seq, parents)) => (seq + 1, parents),
        None => {
            let mut heads = core_vault::log::heads(&view);
            heads.sort();
            (
                core_vault::log::signer_seq(&view, &signer).map_or(1, |s| s.last + 1),
                heads,
            )
        }
    };
    let body = ActBody {
        vault: Some(identity.vault),
        kind,
        payload,
        signer,
        seq,
        parents,
        at,
        actor: None,
    };
    SignedAct::sign(body, &gate.keystore, &key).ok_or_else(no_key)
}

/// Secret: an open lend whose cutoff has passed is ended by the core (step 3, 1.2, the row "end";
/// "an open lend whose bytes never left ends at its cutoff (`tick`)"), its custody record and lend
/// rewritten from Secret's `end`, and its clean-up owed by a marker in the same commit.
// TRIAL[gate-g7-tick-13]: the custody rows' keys are made in `core_body/secret.rs`, privately; the tick makes them again by the same rule (`RowKey::by_id` of the table and the id).
pub(super) fn end_lends_at_cutoff(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    let view = gate.store.snapshot();
    let ending: Vec<LendRecord> = view
        .scan(&TABLE_LEND, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<LendRecord>())
        .filter(|lend| lend.cutoff_passed(now))
        .collect();
    drop(view);
    for lend in ending {
        if !pass.take() {
            return;
        }
        let batch = match end_lend(&gate.store.snapshot(), &lend) {
            Ok(batch) => batch,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let c = CoreCommit::new(gate, KIND_LEND, &lend.id.0.to_stored()).batch(batch);
        match land(gate, c, pass.times) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
}

fn end_lend(view: &dyn View, lend: &LendRecord) -> Result<Batch, Refusal> {
    let missing = |what: &str| {
        Refusal::new(
            core_secret::words::LEND_NOT_OPEN,
            format!("{what} is not on this machine"),
        )
    };
    let lend_key = RowKey::by_id(TABLE_LEND, lend.id.0);
    let record_key = RowKey::by_id(TABLE_CUSTODY, lend.secret.0);
    let lend_row = view
        .get(&lend_key)
        .ok_or_else(|| missing("the lend's row"))?;
    let record_row = view
        .get(&record_key)
        .ok_or_else(|| missing("the lent value's custody record"))?;
    let record = record_row
        .read::<CustodyRecord>()
        .ok_or_else(|| missing("a readable custody record"))?;
    let (record, ended, _receipt) = core_secret::custody::end(&record, lend, EndReason::Cutoff)?;
    Ok(Batch::new()
        .expect(record_key.clone(), Expected::Version(record_row.version()))
        .put(Draft::of(
            record_key,
            KIND_CUSTODY_RECORD,
            record.place,
            &record,
        ))
        .expect(lend_key.clone(), Expected::Version(lend_row.version()))
        .put(Draft::of(lend_key, KIND_LEND, lend_row.place, &ended))
        .owe(WORK_LEND_CLEANUP, lend.id.0.to_stored().to_vec()))
}

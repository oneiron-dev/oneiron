//! The end of a try, signed (RN-6: "The receipt is signed by the machine that ran the work. It
//! proves who ran it and how it ended, not that the result is good"; gate-g7-tick-18).
//!
//! Run leans on no notion that holds keys or verifies a signature (Secret, Vault), so it cannot
//! check one. What it fixes is WHAT is signed ([`EndClaim`] and its bytes), and what it checks is
//! the Gate's verdict ([`EndVerdict`]): that the act or receipt the Gate verified with the key
//! Machine's part records for `signer` says this try's end, and that `signer` is the machine that
//! ran the try. Between two machines the work's row carries a pointer to that act
//! ([`SignedEnd`]), so the receiving machine's Gate can find it, verify it, and hand Run the
//! verdict for [`arriving_end_carried`].

use crate::executor::machine_in;
use crate::rows::{ClosedAs, EndHow, Holder, TryRef, TryRow, WorkRow};
use crate::tries::{Closing, confirmed, ended};
use crate::{Here, TryId, WorkId, words};
use core_base::fingerprint::Id;
use core_machine::{MachineId, MachinePart};
use core_base::register::Refusal;
use core_rows::store::{Batch, View};
use serde::{Deserialize, Serialize};

/// What the machine that ran a try signs at its end: the work, the try, the fence number it ran
/// under, the machine, and how it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndClaim {
    pub work: WorkId,
    pub try_id: TryId,
    pub fence: u64,
    pub machine: MachineId,
    pub how: EndHow,
}

/// The prefix of the signed bytes, so that a signature over an end is never a signature over
/// another kind of statement.
const SIGNED_PREFIX: &[u8] = b"run.end\0";

impl EndClaim {
    /// The claim of `tr`'s end.
    pub fn of(tr: &TryRow, how: EndHow) -> EndClaim {
        EndClaim { work: tr.work(), try_id: tr.id(), fence: tr.fence(), machine: tr.machine(), how }
    }
    /// The bytes the machine signs with its own key: the prefix, then the claim in the stored form
    /// (one version byte, the fields by name), so one claim has one run of bytes.
    pub fn signed_bytes(&self) -> Vec<u8> {
        let mut out = SIGNED_PREFIX.to_vec();
        out.extend(core_rows::form::encode(self).expect("an EndClaim of ids, numbers and names has canonical bytes"));
        out
    }
    /// The claim back from its signed bytes.
    pub fn from_signed_bytes(bytes: &[u8]) -> Option<EndClaim> {
        core_rows::form::decode(bytes.strip_prefix(SIGNED_PREFIX)?).ok()
    }
}

/// The Gate's verdict on a signed end: it read the act or receipt `act`, decoded its claim from
/// [`EndClaim::signed_bytes`], and verified the signature with the key that Machine's part records
/// for `signer`. A verdict exists only for a signature that verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndVerdict {
    pub act: Id,
    pub signer: MachineId,
    pub claim: EndClaim,
}

/// What the work's row carries of the signed end of its latest try.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedEnd {
    pub try_id: TryId,
    /// The id of the act or receipt that carries the signature.
    pub act: Id,
}

fn unsigned(why: impl Into<String>) -> Refusal {
    Refusal::new(words::END_NOT_SIGNED, why)
}

/// RN-6 on a verdict: signed by the machine that ran the try (the claim's machine), a machine of
/// the vault, about `work`.
fn signed_by_the_runner(work: WorkId, verdict: &EndVerdict, machines: &MachinePart) -> Result<(), Refusal> {
    if verdict.signer != verdict.claim.machine {
        return Err(unsigned("the end is signed by another machine than the one that ran the try (RN-6)"));
    }
    if !machine_in(machines, verdict.signer) {
        return Err(unsigned("the machine that signed the end is not in the vault"));
    }
    if verdict.claim.work != work {
        return Err(unsigned("the signed end is of another piece of work"));
    }
    Ok(())
}

// TRIAL[run-19]: RN-6's signature cannot be checked by Run (no lean on Secret or Vault) and the Gate's receipt has no signature (gate-g7-tick-18); built: the signed bytes fixed here, the check of the Gate's verdict.
/// The check of a signed end against a work's row, as any machine holds it: the verdict is signed
/// by the machine that ran the try, a machine of the vault; the row's latest try is the claim's,
/// at its fence number, on its machine, closed as ended exactly as the claim says. Pure.
pub fn check_signed_end(work: &WorkRow, verdict: &EndVerdict, machines: &MachinePart) -> Result<(), Refusal> {
    signed_by_the_runner(work.work(), verdict, machines)?;
    let claim = &verdict.claim;
    let Some(latest) = work.latest() else { return Err(unsigned("the work names no try")) };
    if (latest.id, latest.fence, latest.machine) != (claim.try_id, claim.fence, claim.machine) {
        return Err(unsigned("the signed end names another try, fence number or machine than the row's latest"));
    }
    if latest.closed_as != Some(ClosedAs::Ended(claim.how.clone())) {
        return Err(unsigned(format!("the row says {:?}; the signed end says {:?}", latest.closed_as, claim.how)));
    }
    Ok(())
}

fn claim_names(tr: &TryRow, verdict: &EndVerdict, how: &EndHow) -> Result<(), Refusal> {
    let claim = &verdict.claim;
    if (claim.try_id, claim.fence, claim.machine) != (tr.id(), tr.fence(), tr.machine()) || &claim.how != how {
        return Err(unsigned("the signed end is not this try's, at its fence number, as it ended"));
    }
    Ok(())
}

fn with_signature(mut closing: Closing, verdict: &EndVerdict) -> Result<Batch, Refusal> {
    closing.tr.end_act = Some(verdict.act);
    closing.work.signed_end = Some(SignedEnd { try_id: closing.tr.id(), act: verdict.act });
    closing.batch()
}

/// End, with the signed end the Gate made on this machine for this try (the machine signs
/// [`EndClaim::signed_bytes`], the Gate verifies it and hands the verdict): the same move as
/// [`end`](crate::end), and the try and the work's row name the act that carries the signature.
pub fn end_signed(
    view: &dyn View,
    here: &Here,
    at: TryRef,
    holder: &Holder,
    verdict: &EndVerdict,
    machines: &MachinePart,
) -> Result<Batch, Refusal> {
    let closing = ended(view, here, at, holder, verdict.claim.how.clone())?;
    signed_here(closing, here, verdict, machines)
}

/// A closing end on this machine, checked against the verdict of its signature and carrying it.
pub(crate) fn signed_here(closing: Closing, here: &Here, verdict: &EndVerdict, machines: &MachinePart) -> Result<Batch, Refusal> {
    signed_by_the_runner(closing.tr.work(), verdict, machines)?;
    if verdict.signer != here.machine {
        return Err(unsigned("a try's end is signed by this machine, which ran it (RN-6)"));
    }
    let how = match &closing.tr.closed_as {
        Some(ClosedAs::Ended(how)) => how.clone(),
        _ => return Err(unsigned("only an end is signed")),
    };
    claim_names(&closing.tr, verdict, &how)?;
    with_signature(closing, verdict)
}

/// A late receipt of an unconfirmed try (the row "unconfirmed | a late receipt | the old holder's
/// machine when it can be reached again"), signed by that machine: the same move as
/// [`confirm`](crate::confirm), checked against the verdict. A check of the far side (GA-5) is the
/// Gate's look-up and is not a signed end: it stays `confirm`.
pub fn confirm_signed(view: &dyn View, here: &Here, try_id: TryId, verdict: &EndVerdict, machines: &MachinePart) -> Result<Batch, Refusal> {
    let closing = confirmed(view, here, try_id, verdict.claim.how.clone())?;
    signed_by_the_runner(closing.tr.work(), verdict, machines)?;
    claim_names(&closing.tr, verdict, &verdict.claim.how)?;
    with_signature(closing, verdict)
}

/// For `receive`, before a `run.work` row from another machine is settled and written: when the
/// arriving row says its latest try ENDED (done or failed) and this machine's copy does not say so
/// already, that end must be carried by a signed end of the machine that ran it: the arriving
/// row names the act ([`WorkRow::signed_end`]), and the Gate hands the verdict it made of that act.
/// Any other change (a new executor, a cancel, a write-off) is not an end and passes here.
pub fn arriving_end_carried(
    local: Option<&WorkRow>,
    arriving: &WorkRow,
    verdict: Option<&EndVerdict>,
    machines: &MachinePart,
) -> Result<(), Refusal> {
    let Some(latest) = arriving.latest() else { return Ok(()) };
    if !matches!(latest.closed_as, Some(ClosedAs::Ended(_))) {
        return Ok(());
    }
    if local.and_then(|l| l.latest()).is_some_and(|known| known == latest) {
        return Ok(());
    }
    let Some(verdict) = verdict else { return Err(unsigned("an end arrived with no signed end of the machine that ran it (RN-6)")) };
    if arriving.signed_end().is_none_or(|s| s.try_id != latest.id || s.act != verdict.act) {
        return Err(unsigned("the arriving row does not name the act that carries its end"));
    }
    check_signed_end(arriving, verdict, machines)
}

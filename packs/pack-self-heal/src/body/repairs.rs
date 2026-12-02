//! The repair as a link (`heal.repair.link`, `heal.repair.settle`), the take-back of a run (`heal.revert_run`) and
//! the pack's two jobs (`heal.detect`, `heal.prove`). This pack has no apply verb: the act that mends is a verb of the
//! pack that owns the mended thing (design choice 1, `// CHOICE[heal-1]`).

use super::diagnostics::diagnostic_key;
use super::{Act, done, refuse};
use crate::forms::{JobDone, Mended, MendedBy, RepairLinkArgs, RepairMoved, RepairRow, RepairSettleArgs, RepairState, RevertArgs, Settle};
use crate::{kinds, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey};

/// The bytes a repair's key begins with: the stored id of what it mends (a case, an issue) or the diagnostic's key,
/// so the repair goes with the erase of what it mends.
fn mended_prefix(mends: &Mended) -> Vec<u8> {
    match mends {
        Mended::Case(id) | Mended::Issue(id) => id.to_stored().to_vec(),
        Mended::Diagnostic { diagnostic, case } => diagnostic_key(*diagnostic, *case).key,
    }
}

fn mended_id(mends: &Mended) -> Id {
    match mends {
        Mended::Case(id) | Mended::Issue(id) | Mended::Diagnostic { diagnostic: id, .. } => *id,
    }
}

/// The id of a repair: what it mends, and whether an act or a proposal mends it, and which (an act and a proposal
/// of the same id are two repairs).
pub fn repair_id(mends: &Mended, by: &MendedBy) -> Id {
    let (sort, by) = match by {
        MendedBy::Act(by) => (b"act", by),
        MendedBy::Proposal(by) => (b"pro", by),
    };
    Id::of(purposes::REPAIR, &[&mended_id(mends).to_stored(), sort, &by.to_stored()])
}

fn repair_key(mends: &Mended, repair: Id) -> RowKey {
    RowKey::new(kinds::REPAIR, [mended_prefix(mends).as_slice(), b"/repair/", &repair.to_stored()].concat())
}

impl Act<'_> {
    /// The place of what a repair mends, when it is shown to this act and within reach.
    fn mended_place(&self, mends: &Mended) -> Result<Place, Refusal> {
        match mends {
            Mended::Case(id) => self.case(*id).map(|(place, _)| place).ok_or_else(|| refuse(words::NO_SUCH_CASE, "no case with that id at this place")),
            Mended::Issue(id) => self.issue(*id).map(|(place, _)| place).ok_or_else(|| refuse(words::NO_SUCH_ISSUE, "no issue with that id at this place")),
            Mended::Diagnostic { diagnostic, case } => self.diagnostic(&diagnostic_key(*diagnostic, *case)).map(|(row, _)| row.place).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place")),
        }
    }

    fn put_repair(&self, key: RowKey, place: Place, row: &RepairRow) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key, kinds::REPAIR, place, row).map_err(|_| refuse(words::DRAFT_REFUSED, "a repair does not write as its stored form"))?;
        Ok(Batch::new().put(draft))
    }

    /// `heal.repair.link`: the proved actor records that its act or proposal mends a case, an issue or a
    /// diagnostic. A second link of the same pair answers the first.
    pub fn repair_link(&self, args: RepairLinkArgs) -> Result<Answer, Refusal> {
        let place = self.mended_place(&args.mends)?;
        let repair = repair_id(&args.mends, &args.by);
        let key = repair_key(&args.mends, repair);
        if let Some(stood) = self.view.get(&key).filter(|row| self.reaches(row)).and_then(|row| row.read_in_form::<RepairRow>().ok()) {
            return done(&RepairMoved { repair, state: stood.state }, Batch::new());
        }
        let row = RepairRow { mends: args.mends, by: args.by, proposer: self.cx.actor.id, state: RepairState::Proposed, at: self.cx.at };
        done(&RepairMoved { repair, state: row.state }, self.put_repair(key, place, &row)?)
    }

    /// `heal.repair.settle`: applied, declined or reverted; not by the proposer (its lineage: G76).
    pub fn repair_settle(&self, args: RepairSettleArgs) -> Result<Answer, Refusal> {
        let key = repair_key(&args.mends, args.repair);
        let row = self.view.get(&key).filter(|row| row.kind == kinds::REPAIR && self.reaches(row)).ok_or_else(|| refuse(words::NO_SUCH_REPAIR, "no repair with that id at this place"))?;
        let mut stored = row.read_in_form::<RepairRow>().map_err(|_| refuse(words::NO_SUCH_REPAIR, "the repair's row does not read"))?;
        if stored.proposer == self.cx.actor.id {
            return Err(refuse(words::NOT_BY_THE_WRITER, "who proposed a repair does not settle it"));
        }
        stored.state = match (stored.state, args.to) {
            (RepairState::Proposed, Settle::Applied) => RepairState::Applied,
            (RepairState::Proposed | RepairState::Applied, Settle::Declined) => RepairState::Declined,
            (RepairState::Applied | RepairState::Proved, Settle::Reverted) => RepairState::Reverted,
            (state, to) => return Err(refuse(words::WRONG_STATE, format!("a repair that is {state:?} is not settled as {to:?}"))),
        };
        let state = stored.state;
        done(&RepairMoved { repair: args.repair, state }, self.put_repair(key, row.place, &stored)?)
    }

    /// `heal.revert_run`: takes back what one run landed by each act's declared undo. The acts of a run are in the
    /// run's record, which no pack reads yet (G15); one receipt for the run's take-back is G164.
    pub fn revert_run(&self, _args: RevertArgs) -> Result<Answer, Refusal> {
        Err(refuse(words::RUN_RECORD_UNREAD, "the acts of a run are read from the run's record, which the core does not give a pack yet (G15, G164)"))
    }

    /// `heal.detect`: the fixed rules over one window. Every rule reads the Gate's receipts, the search records or
    /// the record of a run (G15), none of which a pack may read yet: the job writes nothing and says so in its
    /// answer, never a finding over sources it did not read. The typed question waits for `checkin.decide` (G9).
    // CHOICE[heal-4]: the rules are this pack's job with no agent woken.
    pub fn detect(&self) -> Result<Answer, Refusal> {
        done(&JobDone::default(), Batch::new())
    }

    /// `heal.prove`: a repair of a tier 1 finding is proved when the rule that found it stays quiet for
    /// `heal.proof.clean_windows` windows. Quiet is known only from the rule's run over the sources (G15): until
    /// then the job proves nothing, so no repair is written proved over windows nobody looked at.
    pub fn prove(&self) -> Result<Answer, Refusal> {
        done(&JobDone::default(), Batch::new())
    }
}

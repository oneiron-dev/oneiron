//! The repair as a link (`heal.repair.link`, `heal.repair.settle`), the take-back of a run (`heal.revert_run`) and
//! the pack's two jobs (`heal.detect`, `heal.prove`). This pack has no apply verb: the act that mends is a verb of the
//! pack that owns the mended thing (design choice 1, `// CHOICE[heal-1]`).

use super::diagnostics::finding_sources;
use super::{Act, done, field_of, read_fields, refuse};
use crate::forms::{JobDone, Mended, MendedBy, RepairLinkArgs, RepairMoved, RepairRow, RepairSettleArgs, RepairState, RevertArgs, Settle, SettleRow};
use crate::{kinds, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey};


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

/// The field of a `heal.repair` entity that holds the link.
const LINK: &str = "repair";
/// The field of a `heal.repair` entity that settles a link.
const SETTLE: &str = "settle";
/// The label a repair entity is shown by.
const LABEL: &str = "a repair";

/// The origin of a repair's entity: the row it mends, then the repair's id (the same pair is one repair; the same
/// diagnostic at two places is two rows, so two repairs).
fn repair_origin(mended: &RowKey, repair: Id) -> Vec<u8> {
    [mended.table.as_str().as_bytes(), b"/", mended.key.as_slice(), b"/repair/", &repair.to_stored()].concat()
}

impl Act<'_> {
    /// The place, the row and the sources of what a repair mends, when it is shown to this act and within reach. A
    /// repair is written from what it mends. An entity names no plain row as its source, so a repair of a finding
    /// about an actor is written from the case that finding is kept under (a reader not shown the case is shown no
    /// repair of it; the case's erase takes it), and from nothing only when the finding is under no case (NEED
    /// HEAL-RECORD-OF-ACTOR: that one outlives the actor's erase, ids and states only).
    fn mended(&self, mends: &Mended) -> Result<(Place, RowKey, Vec<RowKey>), Refusal> {
        let entity = |place: Place, id: Id| (place, RowKey::by_id(TABLE_ENTITY, id), vec![RowKey::by_id(TABLE_ENTITY, id)]);
        match mends {
            Mended::Case(id) => self.case(*id).map(|(place, _)| entity(place, *id)).ok_or_else(|| refuse(words::NO_SUCH_CASE, "no case with that id at this place")),
            Mended::Issue(id) => self.issue(*id).map(|(place, _)| entity(place, *id)).ok_or_else(|| refuse(words::NO_SUCH_ISSUE, "no issue with that id at this place")),
            Mended::Diagnostic { diagnostic, case } => {
                let finding = self.find_diagnostic(*diagnostic, *case).ok_or_else(|| refuse(words::NO_SUCH_DIAGNOSTIC, "no diagnostic with that id at this place"))?;
                let sources = if finding.key.table == kinds::DIAGNOSTIC_OF_ACTOR { finding_sources(finding.stored.case) } else { vec![finding.key.clone()] };
                Ok((finding.row.place, finding.key, sources))
            }
        }
    }

    /// A repair's link, shown to this act and within reach, and its state: the latest settle written from it (by
    /// its moment, then its entity), else the link's own.
    fn repair(&self, entity: Id) -> Option<(Place, RepairRow, RepairState)> {
        let (row, body) = self.entity(&kinds::REPAIR, entity)?;
        let link: RepairRow = read_fields(&body.fields, LINK)?;
        let prefix = [entity.to_stored().as_slice(), b"/settle/"].concat();
        let settled = self
            .entities(&kinds::REPAIR)
            .into_iter()
            .filter_map(|(id, _, body)| Some((id, read_fields::<SettleRow>(&body.fields, SETTLE)?, read_fields::<Vec<u8>>(&body.fields, "of")?)))
            .filter(|(_, _, of)| of == &prefix)
            .max_by_key(|(id, settle, _)| (settle.at, *id))
            .map(|(_, settle, _)| settle.to);
        let state = settled.unwrap_or(link.state);
        Some((row.place, link, state))
    }

    /// `heal.repair.link`: the proved actor records that its act or proposal mends a case, an issue or a
    /// diagnostic: an entity written from what it mends (a reader not shown that is shown no repair of it; its erase
    /// takes the repair). A second link of the same pair answers the first.
    pub fn repair_link(&self, args: RepairLinkArgs) -> Result<Answer, Refusal> {
        let (place, mended, sources) = self.mended(&args.mends)?;
        let repair = repair_id(&args.mends, &args.by);
        let origin = repair_origin(&mended, repair);
        if let Some((_, _, state)) = self.repair(Act::entity_id(&kinds::REPAIR, &origin)) {
            return done(&RepairMoved { repair, state }, Batch::new());
        }
        let row = RepairRow { mends: args.mends, by: args.by, proposer: self.cx.actor.id, state: RepairState::Proposed, at: self.cx.at };
        let (_, batch) = self.put_entity(&kinds::REPAIR, origin, place, LABEL, vec![(LINK, field_of(&row))], None, sources)?;
        done(&RepairMoved { repair, state: row.state }, batch)
    }

    /// `heal.repair.settle`: applied, declined or reverted, by a LATER entity beside the link, written from it (the
    /// link is never written again); not by the proposer (its lineage: G76).
    pub fn repair_settle(&self, args: RepairSettleArgs) -> Result<Answer, Refusal> {
        let (_, mended, _) = self.mended(&args.mends)?;
        let entity = Act::entity_id(&kinds::REPAIR, &repair_origin(&mended, args.repair));
        let (place, link, state) = self.repair(entity).ok_or_else(|| refuse(words::NO_SUCH_REPAIR, "no repair with that id at this place"))?;
        if link.proposer == self.cx.actor.id {
            return Err(refuse(words::NOT_BY_THE_WRITER, "who proposed a repair does not settle it"));
        }
        let to = match (state, args.to) {
            (RepairState::Proposed, Settle::Applied) => RepairState::Applied,
            (RepairState::Proposed | RepairState::Applied, Settle::Declined) => RepairState::Declined,
            (RepairState::Applied | RepairState::Proved, Settle::Reverted) => RepairState::Reverted,
            (state, to) => return Err(refuse(words::WRONG_STATE, format!("a repair that is {state:?} is not settled as {to:?}"))),
        };
        let of = [entity.to_stored().as_slice(), b"/settle/"].concat();
        let origin = [of.as_slice(), &self.cx.act.to_stored()].concat();
        let settle = SettleRow { to, by: self.cx.actor.id, at: self.cx.at };
        let (_, batch) = self.put_entity(&kinds::REPAIR, origin, place, LABEL, vec![(SETTLE, field_of(&settle)), ("of", field_of(&of))], None, vec![RowKey::by_id(TABLE_ENTITY, entity)])?;
        done(&RepairMoved { repair: args.repair, state: to }, batch)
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

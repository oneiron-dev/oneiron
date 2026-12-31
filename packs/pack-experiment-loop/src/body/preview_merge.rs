//! A preview is a pair of references, never a copy of either artifact. A merge decision
//! concerns only the proposal: the owning pack still controls the installed version.

use super::rows::{self, MergeProposalRow, VerdictRow};
use super::{Call, campaign, done, draft, stored};
use crate::forms::{
    CandidateRef, MergeDecideArgs, MergeDecision, MergeProposalRef, MergeProposalSeen,
    MergeProposalState, MergeProposeArgs, PreviewPutArgs, VisualPreviewSeen,
};
use crate::parent_selection::TREE_NODES_MAX;
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey};

fn refused(why: &str) -> Refusal {
    Refusal::new(words::INPUT_REFUSED, why)
}

fn pair_shown(call: &Call, incumbent: &RowKey, candidate: &RowKey) -> bool {
    incumbent != candidate
        && call.view.get(incumbent).is_some()
        && call.view.get(candidate).is_some()
}

pub(super) fn put(call: &Call, args: PreviewPutArgs) -> Result<Answer, Refusal> {
    let (row, campaign) = campaign::load(call, args.campaign)?;
    campaign::pin_stands(call, &campaign)?;
    let of = CandidateRef {
        campaign: args.campaign,
        hash: args.candidate,
    };
    campaign::candidate(call, &of)?;
    if !pair_shown(call, &args.incumbent_artifact, &args.candidate_artifact) {
        return Err(Refusal::new(
            words::NOT_SHOWN,
            "two distinct preview artifacts are not shown",
        ));
    }
    if args.media_type.trim().is_empty() || args.media_type.len() > 128 || args.summary.len() > 1024
    {
        return Err(refused(
            "a preview needs a media type and a bounded summary",
        ));
    }
    let pair = VisualPreviewSeen {
        campaign: args.campaign,
        candidate: args.candidate,
        incumbent_artifact: args.incumbent_artifact,
        candidate_artifact: args.candidate_artifact,
        media_type: args.media_type.trim().into(),
        summary: args.summary.trim().into(),
        at: call.cx.at,
    };
    let key = rows::preview_key(of.campaign, &of.hash);
    let preview = draft(key, kinds::VISUAL_PREVIEW, row.place, &pair)?;
    // Memory can follow an erase of a file or record. A plain table key is not a
    // Memory source; both kinds of reference are looked up afresh on every read.
    let mut sources = vec![campaign.goal, campaign.target.thing];
    for key in [pair.incumbent_artifact, pair.candidate_artifact] {
        if key.table == TABLE_ENTITY || key.table == TABLE_RECORD {
            sources.push(key);
        }
    }
    let batch = call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::VISUAL_PREVIEW),
        &call.writer(),
        preview,
        &sources,
    )?;
    done(&of, batch)
}

pub(super) fn preview(call: &Call, of: CandidateRef) -> Result<Option<VisualPreviewSeen>, Refusal> {
    if let Err(err) = campaign::load(call, of.campaign) {
        return if err.word == words::NO_SUCH_CAMPAIGN {
            Ok(None)
        } else {
            Err(err)
        };
    }
    let Some(row) = call.own_row(&rows::preview_key(of.campaign, &of.hash)) else {
        return Ok(None);
    };
    let pair: VisualPreviewSeen = stored(&row, "the visual preview")?;
    Ok(pair_shown(call, &pair.incumbent_artifact, &pair.candidate_artifact).then_some(pair))
}

fn merge_text(text: &str) -> Result<String, Refusal> {
    if text.trim().is_empty() || text.len() > 512 {
        return Err(refused(
            "a merge intent or reason needs 1 to 512 bytes of text",
        ));
    }
    Ok(text.trim().into())
}

pub(super) fn propose(call: &Call, args: MergeProposeArgs) -> Result<Answer, Refusal> {
    if args.parent_a == args.parent_b
        || args.merged_pin == args.parent_a
        || args.merged_pin == args.parent_b
    {
        return Err(refused("a merge needs three distinct pins"));
    }
    let intent = merge_text(&args.intent)?;
    if let Some(id) = args.campaign {
        let (_, campaign) = campaign::load(call, id)?;
        campaign::pin_stands(call, &campaign)?;
    }
    let proposal = MergeProposalRow {
        parent_a: args.parent_a,
        parent_b: args.parent_b,
        merged_pin: args.merged_pin,
        intent,
        campaign: args.campaign,
        widening_requires_owner: !args.non_widening,
        state: MergeProposalState::Proposed,
        verdict: None,
        owner_approved: false,
        reason: None,
        at: call.cx.at,
    };
    proposal.save(call.cx.act, call.cx.place, Expected::Absent)
}

/// A verdict id is not a row key. Search only the named campaign's bounded set.
fn standing_verdict(call: &Call, campaign: Id, id: Id) -> Result<(), Refusal> {
    campaign::load(call, campaign)?;
    let prefix = rows::prefix_under(campaign, &[rows::VERDICTS]);
    let verdicts = call.own_rows(&kinds::VERDICT, &prefix);
    if verdicts.len() > TREE_NODES_MAX {
        return Err(Refusal::new(words::CEILING_REACHED, "too many verdicts"));
    }
    for (_, row) in verdicts {
        let verdict: VerdictRow = stored(&row, "the verdict's row")?;
        if verdict.verdict == id {
            if verdict.voided {
                return Err(Refusal::new(
                    words::VERDICT_ALREADY_VOID,
                    "the verdict is void",
                ));
            }
            return Ok(());
        }
    }
    Err(Refusal::new(
        words::NO_SUCH_VERDICT,
        "the campaign holds no verdict of that id",
    ))
}

fn load(call: &Call, id: Id) -> Result<Option<(Row, MergeProposalRow)>, Refusal> {
    let key = rows::merge_proposal_key(id);
    let Some(row) = call
        .view
        .get(&key)
        .filter(|r| r.place.is_inside(&call.cx.place))
    else {
        return Ok(None);
    };
    let proposal = stored(&row, "the merge proposal")?;
    Ok(Some((row, proposal)))
}

pub(super) fn decide(call: &Call, args: MergeDecideArgs) -> Result<Answer, Refusal> {
    use MergeProposalState::*;
    let (row, mut proposal) = load(call, args.proposal)?
        .ok_or_else(|| Refusal::new(words::NOT_SHOWN, "no merge proposal shown at this place"))?;
    proposal.state = match (proposal.state, args.decision) {
        (
            Proposed,
            MergeDecision::Admit {
                verdict,
                owner_approved,
            },
        ) => {
            // A caller with the decision power cannot assert an Owner's approval by proxy.
            if proposal.widening_requires_owner
                && (!owner_approved
                    || call.core.called_by_a_body()
                    || !call.cx.actor_is_owner(&call.core.owners()?))
            {
                return Err(Refusal::new(
                    words::MERGE_WIDENING_NEEDS_OWNER,
                    "a widening merge needs the Owner's explicit approval",
                ));
            }
            if let (Some(campaign), Some(id)) = (proposal.campaign, verdict) {
                standing_verdict(call, campaign, id)?;
            }
            proposal.verdict = verdict;
            proposal.owner_approved = owner_approved;
            Admitted
        }
        (Proposed | Admitted, MergeDecision::Rollback { reason }) => {
            proposal.reason = Some(merge_text(&reason)?);
            RolledBack
        }
        (Proposed, MergeDecision::Reject { reason }) => {
            proposal.reason = Some(merge_text(&reason)?);
            Rejected
        }
        _ => {
            return Err(Refusal::new(
                words::MERGE_STATE_INVALID,
                "that decision cannot follow the proposal's current state",
            ));
        }
    };
    proposal.at = call.cx.at;
    proposal.save(args.proposal, row.place, Expected::Version(row.version()))
}

impl MergeProposalRow {
    fn save(self, id: Id, place: Place, expected: Expected) -> Result<Answer, Refusal> {
        let key = rows::merge_proposal_key(id);
        let batch = Batch::new().expect(key.clone(), expected).put(draft(
            key,
            kinds::MERGE_PROPOSAL,
            place,
            &self,
        )?);
        done(&self.seen(id), batch)
    }

    fn seen(self, proposal: Id) -> MergeProposalSeen {
        use MergeProposalState::{Rejected, RolledBack};
        let restore_parents = matches!(self.state, Rejected | RolledBack)
            .then(|| [self.parent_a.clone(), self.parent_b.clone()]);
        MergeProposalSeen {
            proposal,
            parent_a: self.parent_a,
            parent_b: self.parent_b,
            merged_pin: self.merged_pin,
            intent: self.intent,
            campaign: self.campaign,
            widening_requires_owner: self.widening_requires_owner,
            state: self.state,
            verdict: self.verdict,
            owner_approved: self.owner_approved,
            reason: self.reason,
            at: self.at,
            restore_parents,
        }
    }
}

pub(super) fn read(
    call: &Call,
    of: MergeProposalRef,
) -> Result<Option<MergeProposalSeen>, Refusal> {
    Ok(load(call, of.proposal)?.map(|(_, row)| row.seen(of.proposal)))
}

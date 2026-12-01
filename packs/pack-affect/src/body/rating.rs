//! A claim's rating (old `affect/consolidation.rs`, `affect/consolidation/reappraisal.rs`), its read
//! (`affect.read`) and the processed mark (old `affect/processed.rs`). A rating and a mark are rows of this
//! pack's own tables keyed by the claim's key and a generation (`// CHOICE[AFFECT-1]`, `// CHOICE[AFFECT-5]`):
//! no field of a core row is written (AFFECT-I6).

use super::{AffectBody, done, refuse, writer};
use crate::forms::{ClaimRating, ClaimVadRow, MAX_ASKED, MAX_RESOLUTION_BYTES, Marked, ProcessedArgs, ProcessedOutput, ProcessedRow, RateOutcome, RateOutput, ReadArgs, ReadOutput, Standing};
use crate::{kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, claim_of_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeardChanges, armed_about};

/// The keys of a claim's rows in `table` start with the claim's key bytes and this part.
fn generations_prefix(table: &Name, claim: &RowKey) -> Vec<u8> {
    let mut k = claim.key.clone();
    k.extend_from_slice(if *table == kinds::PROCESSED { b"/p" } else { b"/g" });
    k
}

/// The key of one generation of a claim's row in `table` (`affect.claim_vad` or `affect.processed`).
pub fn generation_key(table: &Name, claim: &RowKey, generation: u32) -> RowKey {
    let mut k = generations_prefix(table, claim);
    k.extend_from_slice(&generation.to_be_bytes());
    RowKey::new(table.clone(), k)
}

/// Every generation of a claim's rows in `table` that the act's view gives, oldest first.
fn generations<T: serde::Serialize + serde::de::DeserializeOwned + Generation>(view: &dyn View, table: &Name, claim: &RowKey) -> Vec<(RowKey, Place, T)> {
    let mut rows: Vec<(RowKey, Place, T)> = view
        .scan(table, &generations_prefix(table, claim))
        .into_iter()
        .filter_map(|(key, row)| Some((RowKey::new(table.clone(), key), row.place, row.read_in_form::<T>().ok()?)))
        .filter(|(_, _, r)| r.claim() == claim)
        .collect();
    rows.sort_by_key(|(_, _, r)| r.generation());
    rows
}

/// What the two generation tables share.
pub trait Generation {
    fn claim(&self) -> &RowKey;
    fn generation(&self) -> u32;
}

impl Generation for ClaimVadRow {
    fn claim(&self) -> &RowKey {
        &self.claim
    }
    fn generation(&self) -> u32 {
        self.generation
    }
}

impl Generation for ProcessedRow {
    fn claim(&self) -> &RowKey {
        &self.claim
    }
    fn generation(&self) -> u32 {
        self.generation
    }
}

/// The claim at `key` as this act's view gives it, decoded; `None` when it is not shown.
fn claim_shown(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Result<Option<(Place, ClaimBody)>, Refusal> {
    if claim_of_key(key).is_none() {
        return Err(refuse(words::NOT_A_CLAIM, "the key named is not a claim's".into()));
    }
    Ok(core.memory().read_row(view, key).and_then(|row| Some((row.place, row.read::<ClaimBody>()?))))
}

/// A claim a rating may stand on: approved and still believed (old `claim_consolidatable`).
fn ratable(claim: &ClaimBody, at: Moment) -> bool {
    claim.approval == ApprovalState::Approved && claim.belief == BeliefState::Believed && claim.believed_at(at)
}

impl AffectBody {
    /// `affect.read`: the live rating of each asked claim the caller is shown, in the order asked. Writes nothing.
    pub(super) fn read(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: ReadArgs = self.args(&verbs::READ, cx, input)?;
        if a.claims.len() > MAX_ASKED {
            return Err(refuse(words::TOO_MANY, format!("at most {MAX_ASKED} claims in one read (forms::MAX_ASKED)")));
        }
        let mut ratings = Vec::new();
        for claim in &a.claims {
            // A claim the caller may not read gives nothing, as one with no rating.
            if claim_of_key(claim).is_none() || core.memory().read_row(view, claim).is_none() {
                continue;
            }
            let live = generations::<ClaimVadRow>(view, &kinds::CLAIM_VAD, claim).into_iter().rev().find(|(_, _, r)| r.standing == Standing::Live);
            if let Some((_, _, r)) = live {
                let age_ms = cx.at.0.saturating_sub(r.made_at.0);
                ratings.push(ClaimRating { claim: r.claim, generation: r.generation, vad: r.vad, evidence: r.evidence.len() as u32, stale: r.stale, made_at: r.made_at, age_ms });
            }
        }
        Ok(Answer { output: postcard::to_allocvec(&ReadOutput { ratings }).expect("plain data"), ..Answer::default() })
    }

    /// `affect.processed.mark`: one live mark per claim; a new mark supersedes every earlier one in the same
    /// commit (old `mark_memory_processed`). The claim must be a claim the act is shown.
    pub(super) fn processed_mark(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: ProcessedArgs = self.args(&verbs::PROCESSED_MARK, cx, input)?;
        if a.resolution.as_ref().is_some_and(|r| r.len() > MAX_RESOLUTION_BYTES) {
            return Err(refuse(words::TOO_MANY, format!("a resolution has at most {MAX_RESOLUTION_BYTES} bytes (forms::MAX_RESOLUTION_BYTES)")));
        }
        let (place, _) = claim_shown(view, core, &a.claim)?.ok_or_else(|| refuse(words::NO_SUCH_ROW, "the claim is not shown to this act".into()))?;
        let standing = generations::<ProcessedRow>(view, &kinds::PROCESSED, &a.claim);
        let generation = standing.last().map_or(0, |(_, _, r)| r.generation) + 1;
        let kind = self.kind(&kinds::PROCESSED);
        let mut batch = Batch::new();
        // The mark stands on the claim's own place and reader set, never wider (FIX 9553's shape).
        let put = |row: &ProcessedRow, place: Place, batch: Batch| -> Result<Batch, Refusal> {
            let draft = Draft::in_form(generation_key(&kinds::PROCESSED, &a.claim, row.generation), kinds::PROCESSED, place, row)
                .map_err(|_| refuse(words::INPUT_UNREADABLE, "the mark's row".into()))?;
            Ok(batch.and(core.memory().put_table_row(view, kind, &writer(cx), draft, std::slice::from_ref(&a.claim))?))
        };
        for (_, row_place, row) in standing.iter().filter(|(_, _, r)| r.standing == Standing::Live) {
            batch = put(&ProcessedRow { standing: Standing::Superseded, ..row.clone() }, *row_place, batch)?;
        }
        let row = ProcessedRow { claim: a.claim.clone(), generation, processed_at: cx.at, resolution: a.resolution, standing: Standing::Live };
        batch = put(&row, place, batch)?;
        done(&ProcessedOutput { row: generation_key(&kinds::PROCESSED, &a.claim, generation), generation }, batch)
    }

    /// The entry that hears `tag.observation`. A new reading of a turn should arm `affect.rate.pay` for every
    /// claim the turn is evidence of; the core gives no read of the rows written from a row (NEED[AFFECT-N3]),
    /// and an approved claim of another pack's kind is not heard (NEED[AFFECT-N1]). So it arms nothing and
    /// acknowledges the stretch; an erased observation needs nothing here (the rows that name its turn go with
    /// the turn's erase).
    pub(super) fn mark(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let _heard = HeardChanges::read(input)?;
        done(&Marked { armed: 0 }, Batch::new())
    }

    /// `affect.rate.pay`, armed for one claim. A claim no longer ratable loses its rows (FIX 9598: the work
    /// owed settles with the cleared outputs). Its evidence turns are its sources, which no call of the core
    /// reads yet (NEED[AFFECT-N2]): the act ends refused, and the rating is written by `sums::plan_rating` once
    /// they are read.
    pub(super) fn rate_pay(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let claim = armed_about(input)?;
        let standing = generations::<ClaimVadRow>(view, &kinds::CLAIM_VAD, &claim);
        let shown = claim_shown(view, core, &claim)?;
        if !shown.as_ref().is_some_and(|(_, body)| ratable(body, cx.at)) {
            let generation = standing.last().map_or(0, |(_, _, r)| r.generation);
            let batch = standing.into_iter().fold(Batch::new(), |b, (key, _, _)| b.delete(key));
            return done(&RateOutput { outcome: RateOutcome::Cleared, generation }, batch);
        }
        Err(refuse(words::EVIDENCE_UNREADABLE, "NEED[AFFECT-N2]: the core gives no read of a claim's sources (its evidence turns)".into()))
    }
}

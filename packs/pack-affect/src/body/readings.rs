//! Readings by hand (`affect.annotate`, `affect.annotate.remove`; old `affect/annotation_as.rs`,
//! `affect/consolidation/entity_vad.rs`) and the one reading of a turn the other verbs use.

use super::{AffectBody, Stop, done, refuse, writer};
use crate::forms::{AnnotateArgs, AnnotateOutput, RemoveArgs, RemoveOutput, Vad, VadRow};
use crate::sums::{Reading, out_of_range};
use crate::tagging_forms::{
    Freshness, ReadArgs as TagReadArgs, ReadOutput as TagReadOutput, mood_reading,
};
use crate::{kinds, tagging, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// NAMES[talk]: the kinds a reading may be on, as the tagging pack's names file spells them (`talk` has
/// published no names yet). The old door took a TURN or a MESSAGE and refused any other row.
pub const TARGET_KINDS: [Name; 2] = [Name::new("talk.turn"), Name::new("talk.message")];

/// The bytes every key about a target starts with: its table, `/`, its key bytes.
fn target_bytes(target: &RowKey) -> Vec<u8> {
    let mut k = target.table.as_str().as_bytes().to_vec();
    k.push(b'/');
    k.extend_from_slice(&target.key);
    k
}

/// The keys of the readings by hand on `target` start with these bytes.
pub fn vad_prefix(target: &RowKey) -> Vec<u8> {
    let mut k = target_bytes(target);
    k.extend_from_slice(b"/by/");
    k
}

/// The key of `writer`'s reading on `target`: one row per target and writer.
pub fn vad_key(target: &RowKey, writer: &Id) -> RowKey {
    let mut k = vad_prefix(target);
    k.extend_from_slice(&writer.to_stored());
    RowKey::new(kinds::VAD, k)
}

impl AffectBody {
    /// A reading by hand on a turn or a message, written as the caller (FIX 8222), at the target's place. The
    /// caller's earlier reading of the same target is replaced (old `entity_vad.rs`: one slot, written over).
    pub(super) fn annotate(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: AnnotateArgs = self.args(&verbs::ANNOTATE, cx, input)?;
        if let Some(part) = out_of_range(&a.vad) {
            return Err(refuse(words::READING_OUT_OF_RANGE, format!("the {part} of the reading is off the page's scale")));
        }
        let target = view.get(&a.target).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the target is not shown to this act".into()))?;
        if !TARGET_KINDS.contains(&target.kind) {
            return Err(refuse(words::NOT_A_TURN, format!("a reading is on a turn or a message, not a row of {}", target.kind)));
        }
        let key = vad_key(&a.target, &cx.actor.id);
        let row = VadRow { target: a.target.clone(), vad: a.vad, written_by: cx.actor.id, written_at: cx.at };
        let draft = Draft::in_form(key.clone(), kinds::VAD, target.place, &row).map_err(|_| refuse(words::INPUT_UNREADABLE, "the reading's row".into()))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::VAD), &writer(cx, core), draft, &[a.target])?;
        done(&AnnotateOutput { row: key }, batch)
    }

    /// Takes the caller's own reading on the target away; another writer's reading stays.
    pub(super) fn annotate_remove(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let a: RemoveArgs = self.args(&verbs::ANNOTATE_REMOVE, cx, input)?;
        let key = vad_key(&a.target, &cx.actor.id);
        let removed = view.get(&key).is_some();
        let batch = if removed { Batch::new().delete(key) } else { Batch::new() };
        done(&RemoveOutput { removed }, batch)
    }
}

/// The one reading of a turn that this act is shown. A reading by hand first (the old door read the annotation
/// before the tagger's saved mood): the caller's OWN when they gave one, else the newest by any writer the act
/// is shown; else the tagger's observation through `tag.read` ([`tag_answer`]). `None` when the turn is not shown
/// or carries none; a held `tag.read` stops the act, which waits on it.
pub fn reading_of(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Result<Option<Reading>, Stop> {
    let Some(place) = view.get(turn).map(|row| row.place) else { return Ok(None) };
    let by_hand = view
        .scan(&kinds::VAD, &vad_prefix(turn))
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<VadRow>().ok())
        .filter(|row| row.target == *turn && out_of_range(&row.vad).is_none())
        .max_by_key(|row| (row.written_by == cx.actor.id, row.written_at, row.written_by));
    if let Some(row) = by_hand {
        return Ok(Some(Reading { vad: row.vad, stale: false, at: row.written_at }));
    }
    // NAMES[tagging]: `tag.read` takes its place from the frame; the turn's own place is named.
    let args = postcard::to_allocvec(&TagReadArgs { turns: vec![turn.clone()] }).expect("plain data");
    tag_answer(core.call_verb(&tagging::READ, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()), turn)
}

/// The tagger's reading of `turn` from what a call of `tag.read` answered. Three answers are told apart (shared
/// core page 13, line 7): DONE reads the turn's entry (none, or a mood off the scale: no reading); HELD stops the act,
/// which waits on the read; done and NOT AT HAND is refused `affect.reading_not_at_hand`, and nothing is rated from
/// it. A REFUSED read (the caller holds no `tag.read`, or no tagger is on this machine) shows no reading, as a turn
/// the caller may not read.
pub(crate) fn tag_answer(call: InnerCall, turn: &RowKey) -> Result<Option<Reading>, Stop> {
    let bytes = match call {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Err(Stop::Waits(held)),
        InnerCall::DoneNotAtHand(why) => return Err(refuse(words::READING_NOT_AT_HAND, format!("the answer of tag.read is not at hand ({why:?})")).into()),
        InnerCall::Refused(_) => return Ok(None),
    };
    let out: TagReadOutput = postcard::from_bytes(&bytes).map_err(|_| refuse(words::INPUT_UNREADABLE, "the answer of tag.read".into()))?;
    Ok(out.turns.into_iter().find(|t| t.turn == *turn).and_then(|t| {
        let (vad, carried): (Vad, bool) =
            mood_reading(&t.observation.mood).filter(|(v, _)| out_of_range(v).is_none())?;
        Some(Reading { vad, stale: carried || t.state == Freshness::Stale, at: t.observation.observed_at })
    }))
}

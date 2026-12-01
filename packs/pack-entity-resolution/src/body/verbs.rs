//! The verbs a person, an agent or a sender calls: the read for one reader (old `T/save/lane.rs`), the need before
//! an act for a named person (old `I/act_now.rs`), settle and take back (old `I/settlement.rs`, `I/settle_undo.rs`),
//! and the late pass (old `I/recheck.rs`).

use super::lookup::{mentions_of, provisional_rows, tag_read};
use super::{ResolveBody, TURNS_CEILING, done, entity_key, link_of, links_inside, writer};
use crate::forms::{Binding, Choice, Link, LinkState, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput, RecheckOutput, Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput};
use crate::rungs;
use crate::{keys, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source};
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

impl ResolveBody {
    /// `resolve.read`: links decided again for the reader; a read writes nothing.
    pub(super) fn read(&self, cx: &ActContext, view: &dyn View, args: ReadArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let reads = |entity: &EntityId| core.memory().read_row(view, &entity_key(entity)).is_some();
        let links = match args {
            ReadArgs::Turns(turns) => {
                if turns.len() > TURNS_CEILING {
                    return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("{} turns asked; this code reads at most {TURNS_CEILING} in one read", turns.len())));
                }
                let mut links = Vec::new();
                for turn in &turns {
                    // A turn whose observation the reader is not shown gives nothing.
                    let Some((turn, observation, labels)) = tag_read(core, turn, cx.place) else { continue };
                    let turn = &turn;
                    let decided = self.decide_turn(view, core, cx.place, turn, &observation, &labels);
                    for (mention, decision) in mentions_of(turn, &observation).into_iter().zip(decided) {
                        match link_of(view, &mention).filter(|(row, _)| row.place.is_inside(&cx.place)) {
                            // The stored link, as this reader may read it.
                            Some((_, link)) => links.push(Link { binding: rungs::for_reader(&link.binding, reads), ..link }),
                            // A link the reader is not shown (it names an entity he does not read): decided again
                            // over what he reads, in the same order of the rungs; nothing is written.
                            None => {
                                let Some((binding, rung, confidence)) = decision else { continue };
                                let binding = rungs::for_reader(&binding, reads);
                                links.push(Link { mention, observation: super::observation_key(turn), binding, rung, confidence, state: LinkState::Suggested, before: None, at: cx.at });
                            }
                        }
                    }
                }
                links
            }
            ReadArgs::Entity(entity) => links_inside(view, core, cx)
                .into_iter()
                .filter(|(_, _, link)| rungs::entities(&link.binding).contains(&entity))
                .map(|(_, _, link)| Link { binding: rungs::for_reader(&link.binding, reads), ..link })
                .collect(),
        };
        done(&ReadOutput { links }, Batch::new())
    }

    /// `resolve.need`: the settled entity, or "asked". CHOICE[JUDGE-G1]: while the core's `checkin.decide` (need G9)
    /// is not built, no question is put; the link is written unsure with its candidates and the caller does not
    /// go ahead.
    pub(super) fn need(&self, cx: &ActContext, view: &dyn View, args: NeedArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let Some((row, link)) = link_of(view, &args.mention).filter(|(row, _)| row.place.is_inside(&cx.place)) else {
            return done(&NeedOutput { mention: args.mention, need: Need::NoLink }, Batch::new());
        };
        let readable = |entity: &EntityId| core.memory().read_row(view, &entity_key(entity)).is_some();
        let need = match (&link.binding, link.state) {
            (Binding::Known(entity), LinkState::Suggested | LinkState::Settled) if readable(entity) => Need::Settled(*entity),
            (binding, _) => Need::Asked { candidates: rungs::entities(binding).into_iter().filter(|entity| readable(entity)).collect() },
        };
        let batch = match &need {
            Need::Asked { .. } if link.state != LinkState::Unsure => self.put_link(cx, view, core, &Link { state: LinkState::Unsure, at: cx.at, ..link }, row.place)?,
            _ => Batch::new(),
        };
        done(&NeedOutput { mention: args.mention, need }, batch)
    }

    /// `resolve.settle`: a person's answer. "Someone new" puts one entity of Memory from the provisional row and
    /// writes again every link that named the provisional id.
    pub(super) fn settle(&self, cx: &ActContext, view: &dyn View, args: SettleArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let no_mention = || Refusal::new(words::NO_SUCH_MENTION, "no link for that mention at this place");
        let (row, link) = link_of(view, &args.mention).filter(|(row, _)| row.place.is_inside(&cx.place)).ok_or_else(no_mention)?;
        let mut batch = Batch::new();
        let someone = match (&args.choice, &link.binding) {
            (Choice::Entity(entity), _) if core.memory().read_row(view, &entity_key(entity)).is_none() => {
                return Err(Refusal::new(words::NO_SUCH_ENTITY, "the chosen entity is not one the caller is shown"));
            }
            (Choice::SomeoneNew, Binding::Provisional(id)) => {
                let (_, provisional) = provisional_rows(view, core, cx.place).into_iter().find(|(_, row)| row.id == *id).ok_or_else(no_mention)?;
                let new = NewEntity {
                    origin: id.to_stored().to_vec(),
                    place: row.place,
                    label: provisional.name,
                    fields: Default::default(),
                    level: 0,
                    document: None,
                    source: Source::UserStated,
                    // Its label is words of the turn: it goes with an erase of the turn's observation (FIX 10168: it
                    // is born at the turn's place).
                    written_from: vec![link.observation.clone()],
                };
                let (entity, put) = core.memory().put_entity(view, self.kind(&crate::kinds::SOMEONE), &writer(cx), new)?;
                batch = batch.and(put);
                Some(entity)
            }
            (Choice::SomeoneNew, _) => return Err(Refusal::new(words::NO_SUCH_MENTION, "the mention names no provisional entity to make someone new of")),
            _ => None,
        };
        let settled = rungs::settled(&link, &args.choice, someone, cx.at).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTITY, "the mention does not name that entity"))?;
        batch = batch.and(self.put_link(cx, view, core, &settled, row.place)?);
        // Every other link that named the same provisional id now names the entity put.
        if let (Some(entity), Binding::Provisional(id)) = (someone, &link.binding) {
            for (_, other_row, other) in links_inside(view, core, cx) {
                if other.mention != link.mention && other.binding == Binding::Provisional(*id) {
                    let named = Link { binding: Binding::Known(entity), rung: Rung::Settled, at: cx.at, ..other };
                    batch = batch.and(self.put_link(cx, view, core, &named, other_row.place)?);
                }
            }
        }
        done(&SettleOutput { mention: args.mention, binding: settled.binding }, batch)
    }

    /// `resolve.unsettle`: the link before the settle, restored only where the link is still the settled one.
    pub(super) fn unsettle(&self, cx: &ActContext, view: &dyn View, args: UnsettleArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (row, link) = link_of(view, &args.mention)
            .filter(|(row, _)| row.place.is_inside(&cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_MENTION, "no link for that mention at this place"))?;
        let Some(restored) = rungs::unsettled(&link, cx.at) else {
            return done(&UnsettleOutput { mention: args.mention, restored: false }, Batch::new());
        };
        let batch = self.put_link(cx, view, core, &restored, row.place)?;
        done(&UnsettleOutput { mention: args.mention, restored: true }, batch)
    }

    /// `resolve.recheck`: the late pass. Need G9: with no question on the core's path and no answer handed back,
    /// no case is answered, so no hint is made and nothing is settled; the pass counts the unsure links it read,
    /// at most `resolve.recheck.turns_per_run` of them.
    pub(super) fn recheck(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let most = cx.settings.get(&keys::RECHECK_TURNS_PER_RUN).and_then(|value| value.as_int()).unwrap_or(1).max(1) as usize;
        let unsure = links_inside(view, core, cx).into_iter().filter(|(_, _, link)| link.state != LinkState::Settled && !matches!(link.binding, Binding::Known(_))).take(most).count();
        done(&RecheckOutput { read: unsure as u32, ..RecheckOutput::default() }, Batch::new())
    }
}

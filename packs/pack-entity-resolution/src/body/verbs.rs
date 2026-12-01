//! The verbs a person, an agent or a sender calls: the read for one reader (old `T/save/lane.rs`), the need before
//! an act for a named person (old `I/act_now.rs`), settle and take back (old `I/settlement.rs`, `I/settle_undo.rs`),
//! and the late pass (old `I/recheck.rs`).

use super::lookup::{mentions_of, provisional_row, tag_read};
use super::{ResolveBody, TURNS_CEILING, done, done_as, entity_key, link_of, links_inside, writer};
use crate::forms::{Binding, Choice, Link, LinkState, Need, NeedArgs, NeedOutput, Provisional, ReadArgs, ReadOutput, RecheckOutput, Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput};
use crate::rungs;
use crate::{keys, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriterClass};
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// A provisional row this act may write again: one its view gives INSIDE the place the act was judged at.
fn provisional_here(view: &dyn View, cx: &ActContext, id: &core_pack_api::base::fingerprint::Id) -> Option<(core_pack_api::rows::scope::Place, Provisional)> {
    provisional_row(view, id).filter(|(place, _)| place.is_inside(&cx.place))
}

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
                for asked in &turns {
                    // A turn whose observation the reader is not shown gives nothing.
                    let Some((turn, observation, labels)) = tag_read(core, asked, cx.place) else { continue };
                    let mentions = mentions_of(&turn, &observation);
                    // The stored links first: the rungs run only when a mention has no link this reader is shown.
                    let stored: Vec<Option<Link>> = mentions.iter().map(|mention| link_of(view, mention).filter(|(row, _)| row.place.is_inside(&cx.place)).map(|(_, link)| link)).collect();
                    let decided = if stored.iter().all(Option::is_some) {
                        Vec::new()
                    } else {
                        // A provisional row is its observation's place's own: the turn's place, where the reader is shown it.
                        let place = core.memory().read_row(view, &turn).map_or(cx.place, |row| row.place);
                        self.decide_turn(view, core, place, &turn, &observation, &labels, None)
                    };
                    for (index, (mention, stored)) in mentions.into_iter().zip(stored).enumerate() {
                        match stored {
                            // The stored link, as this reader may read it.
                            Some(link) => links.push(Link { binding: rungs::for_reader(&link.binding, reads), ..link }),
                            // A link the reader is not shown (it names an entity he does not read): decided again
                            // over what he reads, in the same order of the rungs; nothing is written.
                            None => {
                                let Some((binding, rung, confidence)) = decided.get(index).cloned().flatten() else { continue };
                                let binding = rungs::for_reader(&binding, reads);
                                links.push(Link { mention, observation: asked.clone(), binding, rung, confidence, state: LinkState::Suggested, before: None, at: cx.at });
                            }
                        }
                    }
                }
                links
            }
            ReadArgs::Entity(entity) => links_inside(view, cx)?
                .into_iter()
                .filter(|(_, link)| rungs::entities(&link.binding).contains(&entity))
                .map(|(_, link)| Link { binding: rungs::for_reader(&link.binding, reads), ..link })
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
        let own = match (&link.binding, link.state) {
            (Binding::Known(entity), LinkState::Suggested | LinkState::Settled) if readable(entity) => Need::Settled(*entity),
            (binding, _) => Need::Asked { candidates: rungs::entities(binding).into_iter().filter(|entity| readable(entity)).collect() },
        };
        // The old rule read the NEWEST saved mention of the name before the act, not the one the caller picked (old
        // `I/act_now.rs` lines 42 to 56). A link holds no word and no moment of its turn, so the rule here is the
        // stricter one: any other link the caller is shown that still weighs this entity among several stops the act.
        let open = match &own {
            Need::Settled(entity) => links_inside(view, cx)?.into_iter().find_map(|(_, other)| match other.binding {
                Binding::Candidates(several) if other.mention != link.mention && several.contains(entity) => Some(several),
                _ => None,
            }),
            Need::Asked { .. } | Need::NoLink => None,
        };
        // A link a person settled is left as it is, "apart" too: only the lookup's own suggestion is marked unsure.
        let batch = match (&own, link.state) {
            (Need::Asked { .. }, LinkState::Suggested) => self.put_link(cx, view, core, &Link { state: LinkState::Unsure, at: cx.at, ..link }, row.place)?,
            _ => Batch::new(),
        };
        let need = open.map_or(own, |several| Need::Asked { candidates: several.into_iter().filter(|entity| readable(entity)).collect() });
        let word = if matches!(need, Need::Settled(_)) { words::KNOWN } else { words::ASKED };
        Ok(done(&NeedOutput { mention: args.mention, need }, batch)?.ending_in(word))
    }

    /// `resolve.settle`: a person's answer. "Someone new" puts one entity of Memory from the provisional row. That
    /// entity, or the entity a provisional mention is confirmed as, is named on the provisional row, and every link
    /// that named the provisional id is settled as it, each keeping what it was before.
    pub(super) fn settle(&self, cx: &ActContext, view: &dyn View, args: SettleArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let no_mention = || Refusal::new(words::NO_SUCH_MENTION, "no link for that mention at this place");
        let not_a_candidate = || Refusal::new(words::NO_SUCH_ENTITY, "the chosen entity is not one of the mention's candidates");
        let (row, link) = link_of(view, &args.mention).filter(|(row, _)| row.place.is_inside(&cx.place)).ok_or_else(no_mention)?;
        let mut batch = Batch::new();
        let someone = match (&args.choice, &link.binding) {
            (Choice::Entity(entity), binding) => {
                let chosen = core.memory().read_row(view, &entity_key(entity)).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTITY, "the chosen entity is not one the caller is shown"))?;
                // A provisional mention is confirmed as an entity OF ITS KIND (old `T/provisional.rs`,
                // `resolve_provisional_entity`); any other choice is checked against the candidates by `rungs::settled`.
                // The entity is named on the provisional row, so every link that named the row names the entity and a
                // later mention of the name finds it (the old redirect of every tag set, and the row's retirement).
                match binding {
                    Binding::Provisional(id) => {
                        let (place, provisional) = provisional_here(view, cx, id).filter(|(_, provisional)| chosen.kind.as_str() == provisional.kind).ok_or_else(not_a_candidate)?;
                        batch = batch.and(self.put_provisional(cx, view, core, place, &Provisional { someone: Some(*entity), ..provisional })?);
                        Some(*entity)
                    }
                    _ => None,
                }
            }
            (Choice::SomeoneNew, Binding::Provisional(id)) => {
                let (place, provisional) = provisional_here(view, cx, id).ok_or_else(no_mention)?;
                let who = writer(cx, core);
                let new = NewEntity {
                    origin: id.to_stored().to_vec(),
                    place: row.place,
                    label: provisional.name.clone(),
                    fields: Default::default(),
                    level: 0,
                    document: None,
                    // A person's own word only when a person made the act; an agent's answer is reasoned from the talk.
                    source: if who.writer.class == WriterClass::Human { Source::UserStated } else { Source::Inferred },
                    // Its label is words of the turn the name was first said in: it goes with an erase of that
                    // turn's observation, as its provisional row does (FIX 10168: it is born at the turn's place).
                    written_from: vec![provisional.observation.clone()],
                };
                let (entity, put) = core.memory().put_entity(view, self.kind(&crate::kinds::SOMEONE), &who, new)?;
                batch = batch.and(put).and(self.put_provisional(cx, view, core, place, &Provisional { someone: Some(entity), ..provisional })?);
                Some(entity)
            }
            (Choice::SomeoneNew, _) => return Err(Refusal::new(words::NO_SUCH_MENTION, "the mention names no provisional entity to make someone new of")),
            (Choice::Apart(_), _) => None,
        };
        let settled = rungs::settled(&link, &args.choice, someone, cx.at).ok_or_else(not_a_candidate)?;
        batch = batch.and(self.put_link(cx, view, core, &settled, row.place)?);
        // Every other link that named the same provisional id is settled as the entity put, and keeps its `before`.
        if let (Some(entity), Binding::Provisional(_)) = (someone, &link.binding) {
            for (other_row, other) in links_inside(view, cx)? {
                if other.mention != link.mention && other.binding == link.binding {
                    if let Some(named) = rungs::settled(&other, &Choice::SomeoneNew, Some(entity), cx.at) {
                        batch = batch.and(self.put_link(cx, view, core, &named, other_row.place)?);
                    }
                }
            }
        }
        let answer = done_as(&SettleOutput { mention: args.mention, binding: settled.binding.clone() }, batch, &settled.binding)?;
        Ok(if args.choice == Choice::SomeoneNew { answer.ending_in(words::NEW) } else { answer })
    }

    /// `resolve.unsettle`: the link before the settle, restored only where the link is still the settled one. A
    /// "someone new" is taken back whole: every link it settled goes back to the provisional id, and the provisional
    /// row names no entity any more, so the next mention of the name finds the provisional row and nobody known.
    pub(super) fn unsettle(&self, cx: &ActContext, view: &dyn View, args: UnsettleArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (row, link) = link_of(view, &args.mention)
            .filter(|(row, _)| row.place.is_inside(&cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_MENTION, "no link for that mention at this place"))?;
        let Some(restored) = rungs::unsettled(&link, cx.at) else {
            return done(&UnsettleOutput { mention: args.mention, restored: false }, Batch::new());
        };
        let mut batch = self.put_link(cx, view, core, &restored, row.place)?;
        if let (Binding::Known(entity), Binding::Provisional(id)) = (&link.binding, &restored.binding) {
            if let Some((place, provisional)) = provisional_here(view, cx, id).filter(|(_, provisional)| provisional.someone == Some(*entity)) {
                batch = batch.and(self.put_provisional(cx, view, core, place, &Provisional { someone: None, ..provisional })?);
                // An entity this pack put for the row is found through the row alone: every link that names it is
                // this name's. An entity a person confirmed has links of its own name, which are not this row's.
                let put_for_the_row = core.memory().read_row(view, &entity_key(entity)).is_some_and(|row| row.kind == crate::kinds::SOMEONE);
                for (other_row, other) in links_inside(view, cx)?.into_iter().filter(|(_, other)| other.mention != link.mention && other.binding == link.binding) {
                    // A link the settle wrote goes back to what it was; a link the lookup made since, which found the
                    // entity put through the provisional row, names that row again.
                    let back = match other.before.as_ref().is_some_and(|before| before.binding == restored.binding) {
                        true => rungs::unsettled(&other, cx.at),
                        false => (put_for_the_row && other.state != LinkState::Settled).then(|| Link { binding: restored.binding.clone(), rung: Rung::ExactKey, confidence: 0.5, at: cx.at, ..other }),
                    };
                    if let Some(back) = back {
                        batch = batch.and(self.put_link(cx, view, core, &back, other_row.place)?);
                    }
                }
            }
        }
        done_as(&UnsettleOutput { mention: args.mention, restored: true }, batch, &restored.binding)
    }

    /// `resolve.recheck`: the late pass. Need G9: with no question on the core's path and no answer handed back,
    /// no case is answered, so no hint is made and nothing is settled; the pass counts the unsure links it read,
    /// at most `resolve.recheck.turns_per_run` of them.
    pub(super) fn recheck(&self, cx: &ActContext, view: &dyn View, _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let most = cx.settings.get(&keys::RECHECK_TURNS_PER_RUN).and_then(|value| value.as_int()).unwrap_or(1).max(1) as usize;
        let unsure = links_inside(view, cx)?.into_iter().filter(|(_, link)| link.state != LinkState::Settled && !matches!(link.binding, Binding::Known(_))).take(most).count();
        done(&RecheckOutput { read: unsure as u32, ..RecheckOutput::default() }, Batch::new())
    }
}

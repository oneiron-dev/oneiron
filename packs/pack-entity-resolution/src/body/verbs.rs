//! The verbs a person, an agent or a sender calls: the read for one reader (old `T/save/lane.rs`), the need before
//! an act for a named person (old `I/act_now.rs`), settle and take back (old `I/settlement.rs`, `I/settle_undo.rs`),
//! and the late pass (old `I/recheck.rs`).

use super::lookup::{mentions_of, provisional_row, tag_read};
use super::{ResolveBody, TURNS_CEILING, confirmed, done, done_as, entity_key, link_of, links_where, shows, writer};
use crate::forms::{Binding, Choice, Link, LinkState, Need, NeedArgs, NeedOutput, Provisional, ReadArgs, ReadOutput, RecheckOutput, Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput};
use crate::rungs;
use crate::{keys, kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The field of an entity a "someone new" answer put: the kind of thing its mention named (a kind's name, no word
/// of the talk). By it the entity is chosen for another mention of that kind (a nickname, the name at another place).
pub const KIND_FIELD: &str = "kind";

/// The most turns one take-back of a confirm reads to find the links made through its row (each is one `tag.read`
/// and the reads of the turn's messages).
pub const TAKE_BACK_TURNS_CEILING: usize = 256;

/// Whether an entity is of a mention's kind: an entity of that kind, or one put for a provisional row of that kind.
fn of_kind(chosen: &Row, kind: &str) -> bool {
    chosen.kind.as_str() == kind || (chosen.kind == kinds::SOMEONE && chosen.read::<EntityBody>().is_some_and(|body| body.fields.get(KIND_FIELD).is_some_and(|its| its == kind)))
}

/// A provisional row this act may write again: one its view gives INSIDE the place the act was judged at.
fn provisional_here(view: &dyn View, cx: &ActContext, id: &core_pack_api::base::fingerprint::Id) -> Option<(Place, Provisional)> {
    provisional_row(view, id).filter(|(place, _)| place.is_inside(&cx.place))
}

impl ResolveBody {
    /// The provisional row of a link's mention as this act may write it, for the link's `binding`: the stored row of
    /// the id it names; else the stored row of the id the mention's own observation gives; else that row made ANEW
    /// from the mention's own observation (the stored one went with the turn that first said the name, or the lookup
    /// made none). `None` when the observation is not shown or names another row than the binding does.
    fn provisional_of(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, binding: &Binding, link: &Link, place: Place) -> Result<Option<(Place, Provisional)>, Refusal> {
        let named = match binding {
            Binding::Provisional(id) => Some(id),
            _ => None,
        };
        if let Some(stored) = named.and_then(|id| provisional_here(view, cx, id)) {
            return Ok(Some(stored));
        }
        let anew = self.row_anew(cx, view, core, link, place)?.filter(|anew| named.is_none_or(|id| *id == anew.id));
        // A row made anew carries the entity a person confirmed the name as, while a stored link still says so.
        Ok(anew.map(|anew| {
            provisional_here(view, cx, &anew.id).unwrap_or_else(|| {
                let someone = confirmed(view, &cx.place).get(&anew.id).copied().filter(|entity| shows(view, core, entity));
                (place, Provisional { someone, ..anew })
            })
        }))
    }
}

impl ResolveBody {
    /// `resolve.read`: links decided again for the reader; a read writes nothing.
    pub(super) fn read(&self, cx: &ActContext, view: &dyn View, args: ReadArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let reads = |entity: &EntityId| shows(view, core, entity);
        let by_name = super::lookup::ByName::with_page_size(self.lookup_page_size);
        let links = match args {
            ReadArgs::Turns(turns) => {
                if turns.len() > TURNS_CEILING {
                    return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("{} turns asked; this code reads at most {TURNS_CEILING} in one read", turns.len())));
                }
                let mut links = Vec::new();
                for asked in &turns {
                    // A turn whose observation the reader is not shown gives nothing.
                    let Some((turn, observation, labels)) = tag_read(core, asked, cx.place)? else { continue };
                    let mentions = mentions_of(&turn, &observation);
                    // The stored links first, narrowed to what this reader may read: the rungs run
                    // only when a mention has no link this reader is shown, and any dependent
                    // mention inherits its antecedent's visible served binding.
                    let served: Vec<Option<Link>> = mentions
                        .iter()
                        .map(|mention| {
                            link_of(view, mention)
                                .filter(|(row, _)| row.place.is_inside(&cx.place))
                                .map(|(_, link)| rungs::served(link, reads))
                        })
                        .collect();
                    let bindings: Vec<Option<Binding>> = served
                        .iter()
                        .map(|link| link.as_ref().map(|link| link.binding.clone()))
                        .collect();
                    let decided = if served.iter().all(Option::is_some) {
                        Vec::new()
                    } else {
                        // A provisional row is its observation's place's own: the turn's place, where the reader is shown it.
                        let place = core
                            .memory()
                            .read_row(view, &turn)
                            .map_or(cx.place, |row| row.place);
                        self.decide_turn(
                            view,
                            core,
                            place,
                            &turn,
                            &observation,
                            &labels,
                            &bindings,
                            &by_name,
                            None,
                        )
                    };
                    for (index, (mention, served)) in mentions.into_iter().zip(served).enumerate() {
                        match served {
                            // The stored link, already narrowed to what this reader may read: an
                            // entity he is not shown is named nowhere in it, and it is not served
                            // as settled.
                            Some(link) => links.push(link),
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
            // An entity the caller is not shown (erased, or not his to read) has no links for him.
            ReadArgs::Entity(entity) if !reads(&entity) => Vec::new(),
            ReadArgs::Entity(entity) => links_where(view, &cx.place, |link| rungs::entities(&link.binding).contains(&entity)).into_iter().map(|(_, link)| rungs::served(link, reads)).collect(),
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
        // An entity the caller is not shown is never answered `Settled`: no sender acts for an entity that is gone.
        let readable = |entity: &EntityId| shows(view, core, entity);
        let own = match (&link.binding, link.state) {
            (Binding::Known(entity), LinkState::Suggested | LinkState::Settled) if readable(entity) => Need::Settled(*entity),
            (binding, _) => Need::Asked { candidates: rungs::entities(binding).into_iter().filter(|entity| readable(entity)).collect() },
        };
        // The old rule read the NEWEST saved mention of the name before the act, not the one the caller picked (old
        // `I/act_now.rs` lines 42 to 56). A link holds no word and no moment of its turn, so the rule here is the
        // stricter one: any other link the caller is shown that still weighs this entity among several stops the act.
        let open = match &own {
            Need::Settled(entity) => links_where(view, &cx.place, |other| other.mention != link.mention && matches!(&other.binding, Binding::Candidates(several) if several.contains(entity))).into_iter().next().map(|(_, other)| rungs::entities(&other.binding)),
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
        // The link as the caller is answered it. A provisional mention, and a link with NO CANDIDATE LEFT (the lookup
        // found nothing, a role phrase of a turn with no author, an entity that is gone, an "apart" of the only one),
        // takes "someone new" and an entity of its label's kind. Its provisional row is the stored one, or is made
        // anew from the mention's own observation.
        let shown = rungs::for_reader(&link.binding, |entity| shows(view, core, entity));
        let provisional = match matches!(shown, Binding::Provisional(_)) || rungs::no_candidate_left(&shown) {
            true => self.provisional_of(cx, view, core, &link.binding, &link, row.place)?,
            false => None,
        };
        let mut batch = Batch::new();
        let mut of_its_kind = false;
        let someone = match (&args.choice, provisional) {
            (Choice::Entity(entity), provisional) => {
                let chosen = core.memory().read_row(view, &entity_key(entity)).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTITY, "the chosen entity is not one the caller is shown"))?;
                // An entity OF THE MENTION'S KIND (old `T/provisional.rs`, `resolve_provisional_entity`); any other
                // choice is checked against the candidates by `rungs::settled`.
                of_its_kind = provisional.as_ref().is_some_and(|(_, provisional)| of_kind(&chosen, &provisional.kind));
                match (&link.binding, provisional) {
                    // A provisional mention confirmed: the entity is named on the provisional row, so every link that
                    // named the row names the entity and a later mention of the name finds it (the old redirect of
                    // every tag set, and the row's retirement).
                    (Binding::Provisional(_), Some((place, provisional))) if of_its_kind => {
                        batch = batch.and(self.put_provisional(cx, view, core, place, &Provisional { someone: Some(*entity), ..provisional })?);
                        Some(*entity)
                    }
                    (Binding::Provisional(_), _) => return Err(not_a_candidate()),
                    _ => None,
                }
            }
            (Choice::SomeoneNew, Some((place, provisional))) => {
                let who = writer(cx, core);
                // One entity for one provisional row: the row's key (its id and its observation). An entity the row
                // names that is gone (erased) closed that origin for good: a put there is answered with the old id
                // and stores a row no act is shown. The answer given again is put at the row's key and this act's moment.
                let mut origin = crate::forms::provisional_key(&provisional.id, &provisional.observation).key;
                if provisional.someone.is_some_and(|gone| !shows(view, core, &gone)) {
                    origin.extend_from_slice(&cx.at.0.to_be_bytes());
                }
                let new = NewEntity {
                    origin,
                    place: row.place,
                    label: provisional.name.clone(),
                    fields: [(KIND_FIELD.to_string(), provisional.kind.clone())].into(),
                    level: 0,
                    document: None,
                    // A person's own word only when a person made the act; an agent's answer is reasoned from the talk.
                    source: if who.writer.class == WriterClass::Human { Source::UserStated } else { Source::Inferred },
                    // Its label is words of the turn the row was made from: it goes with an erase of that turn's
                    // observation, as its provisional row does (FIX 10168: it is born at the turn's place).
                    written_from: vec![provisional.observation.clone()],
                };
                let (entity, put) = core.memory().put_entity(view, self.kind(&kinds::SOMEONE), &who, new)?;
                batch = batch.and(put).and(self.put_provisional(cx, view, core, place, &Provisional { someone: Some(entity), ..provisional })?);
                Some(entity)
            }
            (Choice::SomeoneNew, None) => return Err(Refusal::new(words::NO_SUCH_MENTION, "the mention has candidates, or its observation is not shown: nobody new is made of it")),
            (Choice::Apart(_), _) => None,
        };
        let settled = rungs::settled(&link, &args.choice, someone, of_its_kind, cx.at).ok_or_else(not_a_candidate)?;
        batch = batch.and(self.put_link(cx, view, core, &settled, row.place)?);
        // Every other link that named the same provisional id is settled as the entity put, and keeps its `before`.
        if let (Some(entity), Binding::Provisional(_)) = (someone, &link.binding) {
            for (other_row, other) in links_where(view, &cx.place, |other| other.mention != link.mention && other.binding == link.binding) {
                if let Some(named) = rungs::settled(&other, &Choice::SomeoneNew, Some(entity), false, cx.at) {
                    batch = batch.and(self.put_link(cx, view, core, &named, other_row.place)?);
                }
            }
        }
        let answer = done_as(&SettleOutput { mention: args.mention, binding: settled.binding.clone() }, batch, &settled.binding)?;
        Ok(if args.choice == Choice::SomeoneNew { answer.ending_in(words::NEW) } else { answer })
    }

    /// `resolve.unsettle`: a settled link is given back the link before the settle, only where it is still the
    /// settled one; a KNOWN link the lookup made is taken back as "not that entity" (`rungs::unsettled`). A settle
    /// that named an entity on the name's provisional row ("someone new", or a confirm) is taken back whole: the row
    /// names no entity any more, and every link of that name that names the entity goes back to the provisional id,
    /// so the next mention finds the provisional row and nobody known, and no sender acts for the entity.
    pub(super) fn unsettle(&self, cx: &ActContext, view: &dyn View, args: UnsettleArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (row, link) = link_of(view, &args.mention)
            .filter(|(row, _)| row.place.is_inside(&cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_MENTION, "no link for that mention at this place"))?;
        let Some(restored) = rungs::unsettled(&link, cx.at) else {
            return done(&UnsettleOutput { mention: args.mention, restored: false }, Batch::new());
        };
        let mut batch = self.put_link(cx, view, core, &restored, row.place)?;
        if let (Binding::Known(entity), LinkState::Settled) = (&link.binding, link.state) {
            // Only a settle that BROUGHT the entity (the link before it did not name it: "someone new", or a confirm)
            // named it on the row; a choice among the link's own candidates leaves the row as it is.
            let named_on_its_row = match rungs::entities(&restored.binding).contains(entity) {
                true => None,
                false => self.provisional_of(cx, view, core, &restored.binding, &link, row.place)?.filter(|(_, provisional)| provisional.someone == Some(*entity)),
            };
            if let Some((place, provisional)) = named_on_its_row {
                batch = batch.and(self.put_provisional(cx, view, core, place, &Provisional { someone: None, ..provisional.clone() })?);
                // The key finds an entity by itself when its kind is the row's and one of its own names (its label
                // or an alias) is the row's: a link to it is the key's, not this row's, and stays. Any other entity
                // (one this pack put, or a person confirmed under a name not their own) is found through the row
                // alone.
                let include_aliases =
                    rungs::matches_aliases(&provisional.label, &provisional.kind);
                let by_its_own_name = core
                    .memory()
                    .read_row(view, &entity_key(entity))
                    .filter(|found| found.kind.as_str() == provisional.kind)
                    .and_then(|found| found.read::<EntityBody>())
                    .is_some_and(|body| {
                        rungs::matches_name(&body, &provisional.name, include_aliases)
                    });
                let back_to = Binding::Provisional(provisional.id);
                let mut turns_read = 0;
                for (other_row, other) in links_where(view, &cx.place, |other| other.mention != link.mention && other.binding == link.binding) {
                    // A link the settle wrote goes back to what it was. A link the lookup made since through the row
                    // (its own mention gives this row's id; an observation not shown counts as this row's, so that
                    // no send stays open) names the row again. The link's own fields are asked first: only one that
                    // could be the row's has its turn read, and at most `TAKE_BACK_TURNS_CEILING` turns are read in
                    // one act. Past that the link is left UNSURE with its binding: no sender acts on it unasked, it
                    // is bound to no row it may not be of, and its observation heard again decides it.
                    let back = if other.before.as_ref().is_some_and(|before| before.binding == back_to) {
                        rungs::unsettled(&other, cx.at)
                    } else if by_its_own_name || !rungs::could_be_through_the_row(&other) {
                        None
                    } else if turns_read == TAKE_BACK_TURNS_CEILING {
                        Some(Link { state: LinkState::Unsure, at: cx.at, ..other })
                    } else {
                        turns_read += 1;
                        let the_rows = self.row_anew(cx, view, core, &other, other_row.place)?.is_none_or(|anew| anew.id == provisional.id);
                        the_rows.then(|| Link { binding: back_to.clone(), rung: Rung::ExactKey, confidence: 0.5, at: cx.at, ..other })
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
        let unsure = links_where(view, &cx.place, |link| link.state != LinkState::Settled && !matches!(link.binding, Binding::Known(_))).len().min(most);
        done(&RecheckOutput { read: unsure as u32, ..RecheckOutput::default() }, Batch::new())
    }
}

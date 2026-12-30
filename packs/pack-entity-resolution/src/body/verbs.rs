//! The verbs a person, an agent or a sender calls: the read for one reader (old `T/save/lane.rs`), the need before
//! an act for a named person (old `I/act_now.rs`), settle and take back (old `I/settlement.rs`, `I/settle_undo.rs`),
//! and the late pass (old `I/recheck.rs`).

use super::lookup::{
    TagRead, antecedent_of, as_shown, mentions_of, position, provisional_row, tag_read, vector_order,
};
use super::{ResolveBody, TURNS_CEILING, confirmed, done, done_as, entity_key, link_of, links_where, shows, writer};
use crate::forms::{
    Binding, Choice, Link, LinkState, MentionAt, Need, NeedArgs, NeedOutput, Provisional, ReadArgs,
    ReadOutput, RecheckOutput, Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput,
};
use crate::rungs::{self, Stored};
use crate::{keys, kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow::{self, Break, Continue};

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

/// Index fills can arrive after the observation. A read may order an undecided key or
/// role match then, but it never changes a person's answer or writes a link.
fn ranked(view: &dyn View, core: &dyn CoreCalls, mut link: Link) -> Link {
    if link.state != LinkState::Settled
        && matches!(link.rung, Rung::ExactKey | Rung::Role | Rung::SoundsLike)
        && let Binding::Candidates(ids) = &link.binding
        && let Some(order) = vector_order(view, core, &link.mention.turn, ids)
    {
        link.binding = Binding::Candidates(order);
        link.rung = Rung::Vector;
    }
    link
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
                    let stored: Vec<Option<Stored>> = mentions
                        .iter()
                        .map(|mention| {
                            link_of(view, mention)
                                .filter(|(row, _)| row.place.is_inside(&cx.place))
                                .map(|(_, link)| as_shown(view, core, ranked(view, core, link)))
                        })
                        .collect();
                    let decided = if stored.iter().all(Option::is_some) {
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
                            &stored,
                            &by_name,
                            None,
                        )
                    };
                    for (index, (mention, stored)) in mentions.into_iter().zip(stored).enumerate() {
                        match stored {
                            // The stored link, narrowed to what this reader may read: an entity he
                            // is not shown is named nowhere in it, and it is not served as settled.
                            Some(stored) => links.push(rungs::served(stored.link, reads)),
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
            ReadArgs::Entity(entity) => links_where(view, &cx.place, |link| {
                rungs::entities(&link.binding).contains(&entity)
            })
            .into_iter()
            .map(|(_, link)| rungs::served(ranked(view, core, link), reads))
            .collect(),
        };
        done(&ReadOutput { links }, Batch::new())
    }

    /// `resolve.need`: the settled entity, or "asked". Only an act that leaves the vault is asked about: work inside
    /// it goes ahead on any name, and writes nothing. CHOICE[JUDGE-G1]: while the core's `checkin.decide` (need G9)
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
        // Work inside the vault is never held for a name, its own or another mention's: it is told who the name may
        // be, and the link stays the lookup's suggestion (unsure is of a question that is due, and none is).
        if !args.leaves_vault {
            let (need, word) = match own {
                Need::Asked { candidates } => (Need::Proceed { candidates }, words::CANDIDATES),
                known => (known, words::KNOWN),
            };
            let answer = done(&NeedOutput { mention: args.mention, need }, Batch::new())?;
            return Ok(answer.ending_in(word));
        }
        // The old rule read the NEWEST saved mention of the name before the act, not the one the caller picked (old
        // `I/act_now.rs` lines 42 to 56). A link holds no word and no moment of its turn, so the rule here is the
        // stricter one: any other link the caller is shown that still weighs this entity among several stops the act.
        let open = match &own {
            Need::Settled(entity) => links_where(view, &cx.place, |other| other.mention != link.mention && matches!(&other.binding, Binding::Candidates(several) if several.contains(entity))).into_iter().next().map(|(_, other)| rungs::entities(&other.binding)),
            Need::Asked { .. } | Need::Proceed { .. } | Need::NoLink => None,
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
    /// names no entity any more. Links through it go back to the provisional id, except that a tie
    /// the confirm broke for another name is left undecided (`TakeBack`).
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
                let mut take_back = TakeBack::new(
                    self,
                    cx,
                    view,
                    core,
                    (&link, row.place),
                    &restored,
                    &provisional,
                )?;
                for (other_row, other) in links_where(view, &cx.place, |other| {
                    other.mention != link.mention && other.binding == link.binding
                }) {
                    if let Some(back) = take_back.leaves(other, other_row.place)? {
                        batch = batch.and(self.put_link(cx, view, core, &back, other_row.place)?);
                    }
                }
            }
        }
        done_as(&UnsettleOutput { mention: args.mention, restored: true }, batch, &restored.binding)
    }

    /// `resolve.recheck`: the late pass. Need G9: with no question on the core's path and no answer handed back,
    /// no case is answered, so no hint is made and nothing is settled; the pass counts the unsure links it read,
    /// at most `resolve.recheck.turns_per_run` of them where it is set.
    pub(super) fn recheck(&self, cx: &ActContext, view: &dyn View, _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let most = match cx.settings.get(&keys::RECHECK_TURNS_PER_RUN) {
            None | Some(Value::Absent) => usize::MAX,
            Some(value) => value
                .as_int()
                .and_then(|most| usize::try_from(most).ok())
                .unwrap_or(1)
                .max(1),
        };
        let unsure = super::links_where_up_to(view, &cx.place, most, |link| {
            link.state != LinkState::Settled && !matches!(link.binding, Binding::Known(_))
        })
        .len();
        done(&RecheckOutput { read: unsure as u32, ..RecheckOutput::default() }, Batch::new())
    }
}

/// What becomes of a link that names the entity when the confirm of another mention is taken back.
#[derive(Clone)]
enum Fate {
    /// It stands without the confirm, and stays as it is.
    Stays,
    /// It stood on the confirm and must be given this binding instead.
    GoesBack(Binding),
    /// What it stood on is not told: it is left UNSURE with its binding. No sender acts on it
    /// unasked, it is bound to no row it may not be of, and its observation heard again decides it.
    NotTold,
}

/// One take-back of a confirm, and what it asks of every other link that names the entity: does
/// that link stand on what is taken back? A link stands on what the lookup made it from. One the
/// key made stands on its own name: it goes back only where that is the row's name and the key does
/// not find the entity by it under the label of THAT mention, for another label of the row's kind
/// may match another way (`rungs::finds`). One taken from the mention it goes back to (a pronoun,
/// or a name the key misses) shares that mention's fate. A hint can also depend on an antecedent,
/// but losing a tie-break for a different name must not bind it to this row. A person's answer
/// stands by itself.
struct TakeBack<'a> {
    body: &'a ResolveBody,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    /// The link whose answer is taken back, as it stood, and as it is given back.
    link: &'a Link,
    restored: &'a Link,
    /// The provisional row that named the entity.
    row: &'a Provisional,
    /// The entity as a row of Memory, where the act is shown it.
    entity: Option<Row>,
    /// Whether the key finds the entity by the row's name whatever a mention's label: no link the
    /// key made is then the row's, and none has its turn read to find out.
    under_every_label: bool,
    turns: TurnsRead,
    /// The fates found so far, by the mention of the link.
    fates: BTreeMap<MentionAt, Fate>,
}

impl<'a> TakeBack<'a> {
    fn new(
        body: &'a ResolveBody,
        cx: &'a ActContext,
        view: &'a dyn View,
        core: &'a dyn CoreCalls,
        (link, place): (&'a Link, Place),
        restored: &'a Link,
        row: &'a Provisional,
    ) -> Result<TakeBack<'a>, Refusal> {
        let named = rungs::entities(&link.binding);
        let entity = named
            .first()
            .and_then(|entity| core.memory().read_row(view, &entity_key(entity)));
        let mut turns = TurnsRead::default();
        // The label map in force comes with any reading: here with that of the answered mention.
        let none = BTreeMap::new();
        let read = turns.read(core, &link.mention.turn, place)?.flatten();
        let labels = read.map_or(&none, |(_, _, labels)| labels);
        let under_every_label = entity.as_ref().is_some_and(|entity| {
            rungs::finds_under_every_label(entity, labels, &row.kind, &row.name)
        });
        Ok(TakeBack {
            body,
            cx,
            view,
            core,
            link,
            restored,
            row,
            entity,
            under_every_label,
            turns,
            fates: BTreeMap::new(),
        })
    }

    /// Another link that names the entity, as the take-back leaves it. `None`: it stays as it is.
    fn leaves(&mut self, other: Link, place: Place) -> Result<Option<Link>, Refusal> {
        let at = self.cx.at;
        // A link the settle wrote goes back to what it was.
        if self.settle_wrote(&other) {
            return Ok(rungs::unsettled(&other, at));
        }
        Ok(match self.fate(&other, place)? {
            Fate::Stays => None,
            Fate::GoesBack(binding) => {
                let taken = other.rung == Rung::Context;
                let confidence = if taken { other.confidence } else { 0.5 };
                Some(Link {
                    binding,
                    confidence,
                    at,
                    ..other
                })
            }
            Fate::NotTold => Some(Link {
                state: LinkState::Unsure,
                at,
                ..other
            }),
        })
    }

    fn settle_wrote(&self, other: &Link) -> bool {
        let row = Binding::Provisional(self.row.id);
        other
            .before
            .as_ref()
            .is_some_and(|before| before.binding == row)
    }

    /// Follow antecedents once per mention. Two turns can point back to each other, in which
    /// case the whole path is unsure. Cache from the ancestor outwards: a hint for another name
    /// loses the pick, but neither it nor its dependents belong to the ancestor's row.
    fn fate(&mut self, other: &Link, place: Place) -> Result<Fate, Refusal> {
        let mut seen = BTreeSet::new();
        let mut way = Vec::new();
        let mut next = (other.clone(), place);
        let mut fate = loop {
            let (link, place) = next;
            if let Some(found) = self.fates.get(&link.mention) {
                break found.clone();
            }
            if !seen.insert(link.mention.clone()) {
                break Fate::NotTold;
            }
            let mut other_name = false;
            let step = self.step(&link, place, &mut other_name)?;
            way.push((link.mention, other_name));
            match step {
                Break(fate) => break fate,
                Continue(antecedent) => next = antecedent,
            }
        };
        for (mention, other_name) in way.into_iter().rev() {
            if other_name && matches!(fate, Fate::GoesBack(_)) {
                fate = Fate::GoesBack(Binding::Candidates(Vec::new()));
            }
            self.fates.insert(mention, fate.clone());
        }
        Ok(fate)
    }

    /// One link's fate, or its antecedent's link. Mark hints for a different name on the way.
    fn step(
        &mut self,
        link: &Link,
        place: Place,
        other_name: &mut bool,
    ) -> Result<ControlFlow<Fate, (Link, Place)>, Refusal> {
        let to_the_row = Fate::GoesBack(Binding::Provisional(self.row.id));
        if self.settle_wrote(link) {
            return Ok(Break(to_the_row));
        }
        // The link's own fields are asked first: only one that could be the row's needs its turn.
        let by_its_name = matches!(link.rung, Rung::ExactKey | Rung::Hint);
        if !rungs::could_be_through_the_row(link)
            || (link.rung == Rung::ExactKey && self.under_every_label)
        {
            return Ok(Break(Fate::Stays));
        }
        let Some(read) = self.turns.read(self.core, &link.mention.turn, place)? else {
            return Ok(Break(Fate::NotTold));
        };
        // An observation that is not shown, or no longer holds the mention, does not tell the name:
        // it counts as the row's, so that no send stays open. Nor does it tell which mention a link
        // was taken from: that one is no likelier the row's than another's, and is left unsure.
        let Some(read) = read.filter(|read| position(&read.1, &link.mention).is_some()) else {
            return Ok(Break(if by_its_name {
                to_the_row
            } else {
                Fate::NotTold
            }));
        };
        let (body, cx, view, core) = (self.body, self.cx, self.view, self.core);
        let own = by_its_name.then(|| body.row_of(cx, view, core, read, link, place));
        if let Some(own) = own.flatten() {
            if link.rung == Rung::ExactKey {
                let finds = |entity: &Row| rungs::finds(entity, &own.label, &own.kind, &own.name);
                let stays = own.id != self.row.id || self.entity.as_ref().is_some_and(finds);
                return Ok(Break(if stays { Fate::Stays } else { to_the_row }));
            }
            if own.id == self.row.id {
                return Ok(Break(to_the_row));
            }
            // Another name's hint may still have used this confirmation to break a tie.
            *other_name = true;
        }
        let Some(antecedent) = antecedent_of(read, &link.mention) else {
            return Ok(Break(if *other_name {
                Fate::Stays
            } else {
                Fate::NotTold
            }));
        };
        if antecedent == self.link.mention {
            return Ok(Break(Fate::GoesBack(self.restored.binding.clone())));
        }
        // The antecedent's link, while it names the entity: another by now does not say what this
        // one was taken from.
        let its = link_of(self.view, &antecedent).filter(|(row, its)| {
            row.place.is_inside(&self.cx.place) && its.binding == link.binding
        });
        Ok(its.map_or(Break(Fate::NotTold), |(row, its)| {
            Continue((its, row.place))
        }))
    }
}

/// The turns one take-back has read, each once, at most `TAKE_BACK_TURNS_CEILING` of them.
#[derive(Default)]
struct TurnsRead(BTreeMap<(RowKey, Place), Option<TagRead>>);

impl TurnsRead {
    /// The reading of a turn as an act at `place` is shown it: `None` past the ceiling, and
    /// `Some(None)` where no current reading is shown.
    fn read(
        &mut self,
        core: &dyn CoreCalls,
        turn: &RowKey,
        place: Place,
    ) -> Result<Option<Option<&TagRead>>, Refusal> {
        let asked = (turn.clone(), place);
        if !self.0.contains_key(&asked) {
            if self.0.len() == TAKE_BACK_TURNS_CEILING {
                return Ok(None);
            }
            let read = tag_read(core, turn, place)?;
            self.0.insert(asked.clone(), read);
        }
        Ok(self.0.get(&asked).map(Option::as_ref))
    }
}

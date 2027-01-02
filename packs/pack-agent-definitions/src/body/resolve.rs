//! `agentdef.resolve`: what a launch runs on, expanded from its root. A choice (`Select`) follows what is not pinned to
//! its newest version, once, when it is made; a recorded launch (`Run`) is read back from the versions the Gate
//! recorded, held to the digest recorded with them; and any version can be read exactly, as it stands under its label or
//! at one of its cuts. All of it is a read under the call's own view: it gives nobody anything. What a launch changes of
//! the view its child is given is answered beside the rest and is no part of it (`view_pin`).

use super::document::{Exact, is_in, together};
use super::projection::{Content, Fit};
use super::read::{Link, Reads, Stands};
use super::view_pin::{RecordedContext, kept_by};
use super::{AgentDefinitionsBody, MadeRow, answering, legacy, no_such_definition, version_key};
use crate::definition_forms::{CutSeen, Patch, ResolveAnswer, ResolveInput, Resolved, selector};
use crate::forms::VersionRef;
use crate::rules::tree::malformed;
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::definition::{ContextPatch, Cut};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, ContentHash, CoreCalls};
use serde::Deserialize;

/// The kind of agent one version read by itself is: it is launched by nobody.
const SOLO: &str = "solo";

/// What the Gate recorded of a launch (`CoreCalls::fork_context`), its fields in the order of those bytes.
#[derive(Deserialize)]
pub(super) struct Launch {
    child: Id,
    _asker: Id,
    _parent: Option<Id>,
    _anchor: VersionRef,
    kind: String,
    chain: Vec<VersionRef>,
    pub(super) one_shot: Option<Patch>,
    digest: ContentHash,
    /// Behind all that, where the launch changed the view.
    #[serde(skip)]
    pub(super) context: Option<RecordedContext>,
}

/// The record of the run `child`; `None`: it was started before a launch recorded what it ran on.
pub(super) fn recorded(core: &dyn CoreCalls, child: Id) -> Result<Option<Launch>, Refusal> {
    let Some(bytes) = core.fork_context(child)? else {
        return Ok(None);
    };
    let read = postcard::take_from_bytes::<Launch>(&bytes).ok();
    let of_the_run = read.filter(|(launch, _)| launch.child == child);
    let of_the_run = of_the_run.and_then(|(mut launch, rest)| {
        if rest.is_empty() {
            return Some(launch);
        }
        let (context, rest) = postcard::take_from_bytes(rest).ok()?;
        launch.context = Some(context);
        rest.is_empty().then_some(launch)
    });
    let why = "what the Gate recorded of the run does not read as a launch";
    let unreadable = || Refusal::new(words::STORED_UNREADABLE, why);
    of_the_run.map(Some).ok_or_else(unreadable)
}

/// The refusal of a recorded launch whose versions do not say any more what they said then.
pub(super) fn content_unreadable() -> Refusal {
    let why = "the versions the run was started on no longer read as they did then";
    Refusal::new(words::STORED_UNREADABLE, why)
}

/// What `chain`, the root first, says together.
pub(super) fn content_of(chain: &[Link], fit: Fit) -> Result<Content, Refusal> {
    let nothing = Content::default();
    chain
        .iter()
        .try_fold(nothing, |under, link| under.with(&link.sheet, fit))
}

impl Reads<'_> {
    /// `leaf` after every version it stands on, the root first. A pinned version is read at the cut its fork recorded,
    /// and a followed definition as it stands now.
    pub(super) fn chain(&self, leaf: Link, fit: Fit) -> Result<Vec<Link>, Refusal> {
        let mut chain = vec![leaf];
        while let Some(base) = chain.last().and_then(|link| link.sheet.base.clone()) {
            let next = if base.pin {
                self.version(&base.exact)?
            } else {
                self.latest(&self.stands(&base.exact.version.definition)?)?
            };
            if chain.iter().any(|link| link.exact == next.exact) {
                match fit {
                    Fit::Whole => return Err(malformed("its versions stand on each other".into())),
                    Fit::Rest => break,
                }
            }
            chain.push(next);
        }
        chain.reverse();
        Ok(chain)
    }

    /// `leaf` with what it stands on, as a new launch may take it: whole, and with every definition of the chain on and
    /// not retired, but for the caller's own (`own`), which whoever runs it has judged.
    fn to_launch(&self, leaf: Link, own: Option<Id>) -> Result<(Vec<Link>, Content), Refusal> {
        let chain = self.chain(leaf, Fit::Whole)?;
        let content = content_of(&chain, Fit::Whole)?;
        for link in &chain {
            let definition = link.exact.version.definition;
            if own == Some(definition) {
                continue;
            }
            let stands = self.stands(&definition)?;
            let stopped = match (stands.state.retired, stands.on()) {
                (true, _) => Some((words::RETIRED, "retired")),
                (false, false) => Some((words::OFF, "off")),
                (false, true) => None,
            };
            if let Some((word, how)) = stopped {
                let why = format!(
                    "the definition {} is {how}: nothing starts from it",
                    definition.short()
                );
                return Err(Refusal::new(word, why));
            }
        }
        Ok((chain, content))
    }

    /// True when a launch at the call's place can take its content from the definition.
    pub(super) fn usable(&self, stands: &Stands) -> bool {
        let launched = self
            .latest(stands)
            .and_then(|leaf| self.to_launch(leaf, None));
        launched.is_ok_and(|(_, content)| {
            let here = &self.cx.place;
            let bound = &content.fields.bound;
            let reaches = |place: &Place| here.is_inside(place) || place.is_inside(here);
            !bound.propose_only && (bound.places.is_empty() || bound.places.iter().any(reaches))
        })
    }

    /// A local name takes precedence over the same name at an enclosing place. Within
    /// that choice prefer a definition the launch can use, as for a selector.
    fn named(&self, name: &str) -> Result<Stands, Refusal> {
        let called = self
            .definitions(true)
            .filter(|stands| self.is_called(stands, name));
        let mut called: Vec<Stands> = called.collect();
        let local = |stands: &Stands| stands.place.is_inside(&self.cx.place);
        if called.iter().any(local) {
            called.retain(local);
        }
        if called.len() > 1 {
            let (usable, others): (Vec<Stands>, Vec<Stands>) =
                called.into_iter().partition(|stands| self.usable(stands));
            called = if usable.is_empty() { others } else { usable };
        }
        if let [_, _, ..] = called.as_slice() {
            let of = |stands: &Stands| selector(&stands.state.definition);
            let several: Vec<String> = called.iter().map(of).collect();
            let several = several.join(", ");
            let why = format!("several definitions have this name: say which ({several})");
            return Err(Refusal::new(words::NAME_NOT_ONE, why));
        }
        let why = "no definition of this name is at the call's place";
        called
            .pop()
            .ok_or_else(|| Refusal::new(words::NO_SUCH_DEFINITION, why))
    }

    /// The versions a launch recorded, each at the cut that gives the digest recorded with them, and what they and the
    /// change of that launch say together. A label tells a version; where machines each saved one under it, or saves
    /// were joined since, only the digest tells which was run.
    pub(super) fn launched(&self, launch: &Launch) -> Result<(Vec<Link>, Content), Refusal> {
        let mut found: Vec<(Vec<Link>, Content)> = vec![Default::default()];
        for version in &launch.chain {
            let mut next: Vec<(Vec<Link>, Content)> = Vec::new();
            for link in self.versions_of(version)? {
                for (chain, under) in &found {
                    let read = under.clone().with(&link.sheet, Fit::Whole);
                    let read = read
                        .ok()
                        .filter(|read| next.iter().all(|(_, seen)| seen != read));
                    let Some(content) = read else {
                        continue;
                    };
                    let mut chain = chain.clone();
                    chain.push(link.clone());
                    next.push((chain, content));
                }
            }
            found = next;
        }
        let ran = found.into_iter().find_map(|(chain, content)| {
            let content = match &launch.one_shot {
                Some(change) => content.changed(change).ok()?,
                None => content,
            };
            (content.digest() == launch.digest).then_some((chain, content))
        });
        ran.ok_or_else(content_unreadable)
    }

    /// Every reading a recorded label can stand for, the plainest first: what stands under it; the definition as it
    /// stood when all saves up to it were known; and each save under it alone, or with those before it.
    fn versions_of(&self, version: &VersionRef) -> Result<Vec<Link>, Refusal> {
        let stands = self.stands(&version.definition)?;
        let labelled = stands.exact(version.version);
        let mut readings = vec![labelled.cut.clone()];
        if labelled.cut.is_some() {
            readings.push(together(
                stands.up_to(version.version).map(|save| &save.cut),
            ));
            let earlier: Vec<_> = stands.up_to(version.version.saturating_sub(1)).collect();
            for save in stands.under(version.version) {
                let joined = earlier.iter().copied().chain([save]);
                readings.push(Some(save.cut.clone()));
                readings.push(together(joined.map(|save| &save.cut)));
            }
        }
        let mut links: Vec<Link> = Vec::new();
        let mut refused = None;
        for cut in readings {
            let exact = Exact {
                version: *version,
                cut,
            };
            match self.version(&exact) {
                Ok(link) if links.iter().any(|seen| seen.sheet == link.sheet) => {}
                Ok(link) => links.push(link),
                Err(refusal) => refused = Some(refusal),
            }
        }
        // An agent that holds the definition by its binding alone is given none of these but its own cut, which a base it
        // followed when it was bound can have been read at under no save's.
        if refused.is_some()
            && let Some(bound) = self.bound(version)
            && let Ok(link) = self.version(&bound)
            && links.iter().all(|seen| seen.sheet != link.sheet)
        {
            links.push(link);
        }
        match refused {
            Some(refusal) if links.is_empty() => Err(refusal),
            _ => Ok(links),
        }
    }

    /// What an agent was made from: the versions as they were then, never what stands under their labels now.
    pub(super) fn made_of(&self, made: &MadeRow) -> Result<Content, Refusal> {
        let chain = made
            .versions()
            .into_iter()
            .map(|exact| self.version(&exact));
        let chain = chain.collect::<Result<Vec<Link>, Refusal>>()?;
        let content = content_of(&chain, Fit::Whole)?;
        if made
            .digest
            .is_some_and(|digest| digest != legacy::digest(&content.answered()))
        {
            let why = "the version an agent was made from does not read as it did then";
            return Err(Refusal::new(words::STORED_UNREADABLE, why));
        }
        Ok(content)
    }

    fn ran(&self, launch: Launch) -> Result<ResolveAnswer, Refusal> {
        let (chain, content) = self.launched(&launch)?;
        let context = launch.context.map(|context| self.recorded_context(context));
        let ran = resolved(launch.kind, &chain, content, launch.one_shot);
        Ok(ResolveAnswer::of(ran, context.transpose()?))
    }

    /// The choice of a new launch, with the change of the view that its call says. What the versions of the choice keep
    /// of such changes counts only where the launch picked them: one of the starter's own definition is a fork of
    /// nothing, and the Gate lays nothing of what that keeps.
    fn select(
        &self,
        core: &dyn CoreCalls,
        own: VersionRef,
        kind: String,
        template: Option<&str>,
        one_shot: Option<Patch>,
        context: Option<ContextPatch>,
    ) -> Result<ResolveAnswer, Refusal> {
        let leaf = chosen(*self, own, template, one_shot.as_ref())?;
        let (chain, content) = self.to_launch(leaf, Some(own.definition))?;
        let content = match &one_shot {
            Some(change) => content.changed(change)?,
            None => content,
        };
        let base = one_shot.as_ref().and_then(|change| change.base);
        let picked = template.is_some() || base.is_some() || self.is_named(core, &own);
        let laid = if picked { &chain[..] } else { &[] };
        let context = self.context(laid, context)?;
        let chosen = resolved(kind, &chain, content, one_shot);
        Ok(ResolveAnswer::of(chosen, context))
    }

    /// True for a launch of a definition that it names by its id. The question has that version in the place of the
    /// starter's own and does not say so, but nobody else than the starter's own is what the starter is made from.
    /// Who asks by hand launches nothing, and is taken at their word.
    fn is_named(&self, core: &dyn CoreCalls, own: &VersionRef) -> bool {
        core.called_by_a_body() && self.made_caller(own).is_none()
    }

    /// A version, as it stands under its label or at one of its cuts, after every version it takes its words from.
    fn at(&self, version: VersionRef, cut: Option<Cut>) -> Result<Vec<Link>, Refusal> {
        match cut {
            None => self.under_label(&version, Fit::Rest),
            cut => self.chain(self.version(&Exact { version, cut })?, Fit::Rest),
        }
    }
}

/// One version read by itself.
fn inspected(chain: &[Link]) -> Result<ResolveAnswer, Refusal> {
    let read = resolved(SOLO.into(), chain, content_of(chain, Fit::Rest)?, None);
    Ok(ResolveAnswer::of(read, kept_by(chain)?))
}

fn resolved(kind: String, chain: &[Link], content: Content, one_shot: Option<Patch>) -> Resolved {
    let leaf = chain.last().filter(|_| one_shot.is_none());
    let saved = leaf.and_then(|leaf| leaf.sheet.patch(&leaf.exact.version.definition));
    Resolved {
        kind,
        chain: chain.iter().map(|link| link.exact.version).collect(),
        entries: content.entries(),
        fields: content.fields,
        delta: one_shot.or(saved),
        from_child: leaf.and_then(|leaf| leaf.sheet.from_child),
    }
}

impl AgentDefinitionsBody {
    pub(super) fn resolve(
        &self,
        reads: Reads<'_>,
        core: &dyn CoreCalls,
        input: ResolveInput,
    ) -> Result<Answer, Refusal> {
        let answer = match input {
            ResolveInput::Select {
                own,
                kind,
                template,
                one_shot,
            } => reads.select(core, own, kind, template.as_deref(), one_shot, None)?,
            ResolveInput::InContext {
                own,
                kind,
                template,
                one_shot,
                context,
            } => {
                let context = Some(*context);
                reads.select(core, own, kind, template.as_deref(), one_shot, context)?
            }
            ResolveInput::Run { child } => match recorded(core, child)? {
                Some(launch) => reads.ran(launch)?,
                None => ResolveAnswer::Resolved(None),
            },
            ResolveInput::Inspect { version } => inspected(&reads.at(version, None)?)?,
            ResolveInput::InspectCut { version, cut } => inspected(&reads.at(version, Some(cut))?)?,
            ResolveInput::Cuts { version } => ResolveAnswer::Cuts(cuts(reads, version)?),
            ResolveInput::Blocks { version, cut } => {
                let content = content_of(&reads.at(version, cut)?, Fit::Rest)?;
                ResolveAnswer::Blocks(content.blocks())
            }
        };
        Ok(answering(&answer, Batch::new()))
    }
}

/// The version a new launch by an agent made from `own` stands on: the base its change names, else the template, else
/// its own. A template, and a base that is not pinned, are followed to their newest version; with no change and no
/// template its own version stays the exact one.
fn chosen(
    reads: Reads<'_>,
    own: VersionRef,
    template: Option<&str>,
    one_shot: Option<&Patch>,
) -> Result<Link, Refusal> {
    let base = one_shot.and_then(|change| change.base);
    if let (None, Some(name)) = (base, template) {
        return reads.latest(&reads.named(name)?);
    }
    let base = base.unwrap_or(own);
    if one_shot.is_none_or(|change| change.pin) {
        let leaf = reads.under_label(&base, Fit::Rest)?.pop();
        return leaf.ok_or_else(|| no_such_definition(&base.definition));
    }
    reads.latest(&reads.stands(&base.definition)?)
}

/// Each save under a label, by itself. An agent that holds the definition by its binding alone is told of the save it is
/// bound to, and of none made beside it.
fn cuts(reads: Reads<'_>, version: VersionRef) -> Result<Vec<CutSeen>, Refusal> {
    let stands = reads.stands(&version.definition)?;
    if reads.row(&version_key(&version)).is_none() {
        return Err(no_such_definition(&version.definition));
    }
    let bound = (!reads.is_live(&version.definition))
        .then(|| reads.bound(&version))
        .flatten()
        .and_then(|bound| bound.cut);
    let saves = stands.under(version.version);
    let saves = saves.filter(|save| bound.as_ref().is_none_or(|bound| is_in(&save.cut, bound)));
    let seen = saves.map(|save| CutSeen {
        cut: save.cut.clone(),
        act: save.act,
        saved_by: save.saved_by,
        saved_at: save.saved_at,
    });
    Ok(seen.collect())
}

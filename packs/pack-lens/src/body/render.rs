//! `lens.render` and `lens.action.resolve`: a lens drawn for its viewer.
//!
//! The tree holds no row and no row id: an atom names a handle, and the rows of a handle come from the read verb the
//! file names, CALLED THROUGH THE GATE AS THE VIEWER while this body runs. What the viewer may not read never reaches
//! this body. An action answers one verb call for the host to make as the clicker; nothing is executed here.

use super::{
    CachedLens, CachedRender, CachedTheme, LensBody, done, encode, etag_matches, limits_digest, no_such,
};
use crate::forms::{Action, ActionArgs, AtomRef, LensFile, LiveAnswer, LiveRequest, ReadAnswer, RenderArgs, RenderSource, RenderWhat, Rendered, Slot};
use crate::wire::atom::{LensAtom, LensTextSpan, TextBlockAtom};
use crate::wire::bounds::LensLimits;
use crate::wire::generated_ui::{
    GeneratedUiActionDeclaration, GeneratedUiActionEvent, GeneratedUiActionTier,
    GeneratedUiCard, GeneratedUiCatalog, GeneratedUiPrimitive, GeneratedUiRender,
    GeneratedUiStateSnapshot, GeneratedUiSurfaceCapabilities,
};
#[cfg(test)]
use crate::wire::generated_ui::GeneratedLens;
use crate::wire::wire_ids::LensRenderId;
use crate::{builtin, file, keys, port, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, BlobHash, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};
use std::collections::BTreeSet;
use std::sync::Arc;

struct Loaded {
    file: Arc<LensFile>,
    lens: Arc<CachedLens>,
    cache_key: Option<BlobHash>,
    source: RenderSource,
    version: Option<Id>,
    refs: Vec<AtomRef>,
}

enum Load {
    Found(Loaded),
    Waits(HeldAct),
}

/// A drawing that gave an atom as its fallback text ends its receipt in `lens.lowered`.
pub(super) fn ending_lowered(answer: Answer, lowered: u32) -> Answer {
    match lowered {
        0 => answer,
        _ => answer.ending_in(words::LOWERED),
    }
}

pub(super) fn tree_refused(why: impl std::fmt::Display) -> Refusal {
    Refusal::new(words::TREE_REFUSED, why.to_string())
}

use crate::wire::bounds::within;

/// Lowers a FLAT render for a surface, in place: the lowering of a card put together from its parts, which has no
/// tree to lower (a lens is lowered from its tree by the wire's own `render_for_surface`, with the same rules).
/// Every atom the surface does not draw becomes its fallback text, and a lowered element hosts no action and
/// drives no bound property. A result set the surface cannot draw lowers with its backing refs, and the controls
/// its action bar lists lower beside it (the old wire's fix 9892). The render then names the surface's catalogue.
/// Answers how many atoms were lowered.
pub(super) fn lower(render: &mut GeneratedUiRender, surface: &GeneratedUiSurfaceCapabilities) -> u32 {
    let state = &render.state;
    let stripped: BTreeSet<&str> =
        if render.actions.is_empty() || surface.supports(GeneratedUiPrimitive::ResultSet) {
            BTreeSet::new()
        } else {
            let lost_actions: BTreeSet<&str> = render
                .nodes
                .iter()
                .filter(|node| !surface.supports_atom(&node.atom, state))
                .filter_map(|node| node.atom.result_set_payload())
                .flat_map(|set| set.action_bar.iter().map(|id| id.as_str()))
                .collect();
            render
                .actions
                .iter()
                .filter(|action| lost_actions.contains(action.action_id.as_str()))
                .map(|action| action.element_id.as_str())
                .collect()
        };
    let mut lowered = 0;
    for node in &mut render.nodes {
        let strip = stripped.contains(node.id.as_str());
        if !strip && surface.supports_atom(&node.atom, state) {
            continue;
        }
        if strip || matches!(node.atom, LensAtom::ResultSet(_)) {
            node.bindings.clear();
        }
        node.atom = LensAtom::TextBlock(TextBlockAtom { spans: vec![LensTextSpan::Literal(node.fallback_text.clone())] });
        node.state_bindings.clear();
        lowered += 1;
    }
    let offered: BTreeSet<&str> = render.nodes.iter().filter(|node| node.atom.action().is_some()).map(|node| node.id.as_str()).collect();
    render.actions.retain(|action| offered.contains(action.element_id.as_str()));
    render.catalog = surface.catalog.clone();
    render.catalog_version = surface.catalog_version.clone();
    lowered
}

/// The card of a lens: its tree, one declared action per control, and whether any component requests execution.
fn card_of(file: &LensFile, checked: file::CheckedFile) -> Result<CachedLens, Refusal> {
    let lens = checked.lens;
    let mut actions = Vec::new();
    let mut has_execution = false;
    let mut stack = vec![lens.root()];
    while let Some(node) = stack.pop() {
        if matches!(&node.atom, LensAtom::Component(c) if c.execution.is_some()) {
            has_execution = true;
        }
        if let Some(action) = node.atom.action() {
            actions.push(GeneratedUiActionDeclaration { element_id: node.id.clone(), action_id: action.command.clone(), tier: GeneratedUiActionTier::DeterministicTool, action: action.clone() });
        }
        stack.extend(&node.children);
    }
    let card = LensRenderId::new(file.slot.view.clone()).map_err(tree_refused)?;
    let card = match actions.is_empty() {
        true => GeneratedUiCard::new(card, lens),
        false => GeneratedUiCard::interactive(card, lens, actions, GeneratedUiStateSnapshot::default()),
    }
    .map_err(tree_refused)?;
    Ok(CachedLens { card, fingerprint: checked.fingerprint, has_execution })
}

fn lens_cache_key(file_hash: BlobHash, limits: &LensLimits, refuse_addresses: bool) -> BlobHash {
    let lim = limits_digest(limits);
    let mut buf = [0u8; 65];
    buf[..32].copy_from_slice(&file_hash.0);
    buf[32..64].copy_from_slice(&lim.0);
    buf[64] = u8::from(refuse_addresses);
    BlobHash::of(&buf)
}

fn render_cache_key(
    lens_key: BlobHash,
    surface_hash: BlobHash,
    theme_digest: BlobHash,
) -> BlobHash {
    let mut buf = [0u8; 96];
    buf[..32].copy_from_slice(&lens_key.0);
    buf[32..64].copy_from_slice(&surface_hash.0);
    buf[64..96].copy_from_slice(&theme_digest.0);
    BlobHash::of(&buf)
}

fn render_etag(
    source: RenderSource,
    version: Option<Id>,
    fingerprint: Id,
    render_hash: BlobHash,
    reads: &[ReadAnswer],
    withheld: u32,
    refs: &[AtomRef],
    lowered: u32,
) -> String {
    let reads_bytes = encode(&reads);
    let refs_bytes = encode(&refs);
    let mut buf = Vec::with_capacity(96 + reads_bytes.len() + refs_bytes.len());
    buf.push(match source {
        RenderSource::Named => 0,
        RenderSource::Live => 1,
        RenderSource::Shipped => 2,
        RenderSource::Default => 3,
    });
    match version {
        Some(id) => {
            buf.push(1);
            buf.extend_from_slice(&id.to_stored());
        }
        None => buf.push(0),
    }
    buf.extend_from_slice(&fingerprint.to_stored());
    buf.extend_from_slice(&render_hash.0);
    buf.extend_from_slice(&withheld.to_le_bytes());
    buf.extend_from_slice(&lowered.to_le_bytes());
    buf.extend_from_slice(&(reads_bytes.len() as u64).to_le_bytes());
    buf.extend_from_slice(&reads_bytes);
    buf.extend_from_slice(&(refs_bytes.len() as u64).to_le_bytes());
    buf.extend_from_slice(&refs_bytes);
    format!("\"{}\"", BlobHash::of(&buf).to_hex())
}

fn themed(rendered: GeneratedUiRender, lowered: u32, theme: &CachedTheme) -> Result<CachedRender, Refusal> {
    let render = rendered.to_themed_json(&theme.public, theme.private.as_ref()).map_err(tree_refused)?;
    Ok(CachedRender { lowered, render_hash: BlobHash::of(render.as_bytes()), render })
}

impl LensBody {
    /// Only components that survive lowering need an execution profile and an isolated theme.
    pub(super) fn execution_profiles(&self, cx: &ActContext, render: &mut GeneratedUiRender) -> bool {
        let mut executable = false;
        let authority = std::cell::LazyCell::new(|| (self.authority)(cx));
        for node in &mut render.nodes {
            if let LensAtom::Component(component) = &mut node.atom
                && let Some(request) = &mut component.execution
            {
                executable = true;
                request.profile = Some(authority.resolve(
                    request,
                    &cx.settings,
                    &Default::default(),
                ));
            }
        }
        executable
    }

    /// What the calling host says it can draw; no word: every atom of the kit. What it names is held to the
    /// bounds in force, as every part of the wire that comes in is.
    pub(super) fn surface_of(&self, cx: &ActContext, text: &str) -> Result<GeneratedUiSurfaceCapabilities, Refusal> {
        let limits = self.bounds(cx);
        within(keys::FILE_BYTES_MAX, limits.file_bytes_max, text.len())?;
        let surface: GeneratedUiSurfaceCapabilities = if text.is_empty() {
            GeneratedUiSurfaceCapabilities::all_atom_kit()
        } else {
            serde_json::from_str(text).map_err(|why| {
                Refusal::new(
                    words::INPUT_UNREADABLE,
                    format!("the surface does not read: {why}"),
                )
            })?
        };
        limits.surface(surface.primitives.len(), surface.components.len())?;
        limits
            .check(&surface)
            .map_err(|why| Refusal::new(words::OVER_BOUND, why.to_string()))?;
        Ok(surface.with_limits(limits))
    }

    /// The version the filler of `lens.live` names for a slot at the place of the call; none when no filler is
    /// named, installed or switched on, or it names none (the empty state). `Err`: the filler's act waits.
    pub(super) fn live_version(&self, cx: &ActContext, core: &dyn CoreCalls, slot: &Slot) -> Result<Option<Id>, HeldAct> {
        // The filler is named by a Setting of this pack; the core keeps no default filler.
        let Some(filler) = self.value(cx, &keys::LIVE_FILLER).as_text().filter(|name| !name.is_empty()).and_then(|name| Name::parse(name).ok()) else { return Ok(None) };
        match core.call_port(&PortCall::new(port::LIVE, port::LIVE_VERSION).filled_by(filler), &encode(&LiveRequest { slot: slot.clone() }), None) {
            PortAnswer::Answered(bytes) => Ok(postcard::from_bytes::<LiveAnswer>(&bytes).ok().and_then(|answer| answer.version)),
            PortAnswer::Held(held) => Err(held),
            _ => Ok(None),
        }
    }

    fn load(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, what: &RenderWhat) -> Result<Load, Refusal> {
        let limits = self.bounds(cx);
        let cached = |source, version: Option<Id>, (file, hash): (Arc<LensFile>, BlobHash)| {
            // A stored file admitted with the address guard off must be checked again
            // when it comes back on. Shipped files are the pack's own words.
            let guard = version.is_some() && self.refuses_addresses(cx);
            let key = lens_cache_key(hash, &limits, guard);
            let lens = self.checked_cache.get_or_try_insert(key, || {
                card_of(&file, file::check(&file, limits, guard)?)
            })?;
            Ok(Load::Found(Loaded { file, lens, cache_key: Some(key), source, version, refs: Vec::new() }))
        };

        let slot = match what {
            RenderWhat::Version(id) => {
                let file = self.file_of_cached(cx, view, core, *id).ok_or_else(|| no_such("version"))?;
                return cached(RenderSource::Named, Some(*id), file);
            }
            RenderWhat::Slot(slot) => slot,
        };
        // The live filler cannot grant access or redirect to a different slot.
        let live = match self.live_version(cx, core, slot) {
            Ok(version) => version,
            Err(held) => return Ok(Load::Waits(held)),
        };
        if let Some(id) = live
            && let Some(file) = self.file_of_cached(cx, view, core, id)
            && &file.0.slot == slot
        {
            return cached(RenderSource::Live, Some(id), file);
        }
        if let Some(file) = builtin::shipped_arc(slot) {
            return cached(RenderSource::Shipped, None, file);
        }

        let (file, lens, refs) = self.default_view(cx, view, core, slot)?;
        let checked = file::check_built(&file, lens, limits)?;
        Ok(Load::Found(Loaded {
            lens: Arc::new(card_of(&file, checked)?),
            file: Arc::new(file),
            cache_key: None,
            source: RenderSource::Default,
            version: None,
            refs,
        }))
    }

    fn draw(&self, cx: &ActContext, core: &dyn CoreCalls, loaded: &Loaded, surface: &str) -> Result<Arc<CachedRender>, Refusal> {
        let capabilities = self.surface_of(cx, surface)?;
        let draw = || loaded.lens.card.render_for_surface_with_lowered(&capabilities).map_err(tree_refused);
        let resolve = |isolated: bool| {
            let viewer = (!isolated).then(|| self.themes.native_viewer(cx, core)).flatten();
            self.resolve_theme_cached(&cx.settings, cx.at, viewer)
        };
        if let Some(key) = loaded.cache_key.filter(|_| !loaded.lens.has_execution) {
            let theme = resolve(capabilities.catalog != GeneratedUiCatalog::LensAtomKit)?;
            let key = render_cache_key(key, BlobHash::of(surface.as_bytes()), theme.digest);
            return self.render_cache.get_or_try_insert(key, || {
                let (render, lowered) = draw()?;
                themed(render, lowered, &theme)
            });
        }

        let (mut render, lowered) = draw()?;
        let executable = self.execution_profiles(cx, &mut render);
        let theme = resolve(executable || render.catalog != GeneratedUiCatalog::LensAtomKit)?;
        Ok(Arc::new(themed(render, lowered, &theme)?))
    }

    pub(super) fn render(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: RenderArgs) -> Result<Answer, Refusal> {
        let loaded = match self.load(cx, view, core, &args.what)? {
            Load::Found(loaded) => loaded,
            Load::Waits(held) => return Ok(Answer::waiting_on(held)),
        };
        let fingerprint = loaded.lens.fingerprint;
        let drawn = self.draw(cx, core, &loaded, &args.surface)?;
        let lowered = drawn.lowered;
        // Every read the file names is called as the viewer. A read the viewer is refused gives no rows, and is counted.
        let mut withheld = 0;
        let mut reads = Vec::with_capacity(loaded.file.reads.len());
        for read in &loaded.file.reads {
            // The place of a read is the place of the drawing: named in the frame only for a verb that reads it there.
            let frame = ActInput { place: read.place_in_frame.then_some(cx.place), args: read.args.clone(), ..ActInput::default() };
            let (output, refused) = match core.call_verb(&read.verb, &frame.encode()) {
                InnerCall::Done(output) => (Some(output), None),
                InnerCall::Refused(refusal) => (None, Some(refusal.word)),
                // A read that waits is no refusal and no empty answer: the drawing waits on it, as the contract says.
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => (None, None),
            };
            withheld += u32::from(output.is_none());
            reads.push(ReadAnswer { handle: read.handle.clone(), verb: read.verb.clone(), output, refused });
        }
        let etag = render_etag(
            loaded.source,
            loaded.version,
            fingerprint,
            drawn.render_hash,
            &reads,
            withheld,
            &loaded.refs,
            lowered,
        );
        let unchanged = etag_matches(args.if_none_match.as_deref(), &etag);
        let (render, reads, refs) = if unchanged {
            (String::new(), Vec::new(), Vec::new())
        } else {
            (Arc::unwrap_or_clone(drawn).render, reads, loaded.refs)
        };
        done(
            &Rendered {
                source: loaded.source,
                version: loaded.version,
                fingerprint,
                render,
                reads,
                withheld,
                refs,
                lowered,
                not_modified: unchanged.then_some(true),
                etag: Some(etag),
            },
            Batch::new(),
        )
        .map(|answer| ending_lowered(answer, lowered))
    }

    pub(super) fn action_resolve(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ActionArgs) -> Result<Answer, Refusal> {
        let loaded = match self.load(cx, view, core, &args.what)? {
            Load::Found(loaded) => loaded,
            Load::Waits(held) => return Ok(Answer::waiting_on(held)),
        };
        // A click is on the drawing its clicker saw. When the lens the call names no longer gives that drawing's
        // reads and actions (the slot moved since), the click is refused: it never resolves to another version's verb.
        if loaded.lens.fingerprint != args.saw {
            return Err(Refusal::new(words::STALE_REF, "the lens is not the drawing this click saw: draw it again"));
        }
        let event: GeneratedUiActionEvent = serde_json::from_str(&args.event).map_err(|why| Refusal::new(words::INPUT_UNREADABLE, format!("the action event does not read: {why}")))?;
        crate::wire::bounds::check_wire_bounds(&event, &self.bounds(cx)).map_err(|why| Refusal::new(words::OVER_BOUND, why.to_string()))?;
        // The event names what was touched and nothing else: the element must be a control of THIS lens with that
        // command, and the command one the file names. The verb and its input come from the file, never the event.
        let action = loaded.lens.card.actions.iter()
            .find(|action| action.element_id == event.element_id && action.action_id == event.action_id)
            .ok_or_else(|| no_such("action"))?;
        let declared = loaded.file.actions.iter()
            .find(|decl| decl.command == action.action_id.as_str())
            .ok_or_else(|| no_such("action"))?;
        done(&Action { verb: declared.verb.clone(), input: declared.input.clone() }, Batch::new())
    }
}

#[test]
fn rendered_lowered_counts_coupled_actions_lowered_with_rejected_result_set() {
    use crate::forms::{ActionDecl, Proposed, SlotsArgs};
    use crate::verbs;
    use crate::wire::atom::{
        GeneratedUiResultSetAtom, GeneratedUiResultSetSelectAll, LensNode, LensText,
    };
    use crate::wire::generated_ui::GeneratedUiPrimitive;
    use crate::wire::self_ui::{ButtonControl, SelfUiAction, SelfUiControl};
    use crate::wire::wire_ids::{LensAtomId, SelfUiActionId, SelfUiControlId};
    use core_pack_api::rows::scope::Place;
    use proofs_host::{Build, Vault};

    let command = SelfUiActionId::new("list_views").unwrap();
    let set = GeneratedUiResultSetAtom {
        rows: Vec::new(),
        select_all: GeneratedUiResultSetSelectAll::Disabled {},
        action_bar: vec![command.clone()],
    };
    let button = ButtonControl {
        id: SelfUiControlId::new("list").unwrap(),
        label: LensText::new("List views").unwrap(),
        action: SelfUiAction { command: command.clone(), args: Vec::new() },
    };
    let mut root = LensNode::new(LensAtomId::new("views").unwrap(), LensAtom::ResultSet(set));
    root.children.push(LensNode::new(
        LensAtomId::new("button").unwrap(),
        LensAtom::SelfUi(SelfUiControl::Button(button)),
    ));
    let file = LensFile {
        slot: Slot { pack: crate::PACK, view: "views".into() },
        tree: serde_json::to_string(&GeneratedLens::new(root).unwrap()).unwrap(),
        reads: Vec::new(),
        actions: vec![ActionDecl {
            command: command.as_str().into(),
            verb: verbs::SLOTS,
            input: encode(&SlotsArgs::default()),
        }],
        intent: String::new(),
    };
    let mut vault = Vault::open(Build::default().with_pack(crate::declaration(), crate::body()));
    vault.install(&crate::declaration());
    let place = Place::whole_world(Id::of(crate::PURPOSE_REF, &[b"world"]));
    let proposed: Proposed = vault.owner_at(verbs::PROPOSE, &file, place);
    let mut surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
    surface.max_catalog_version = 2;
    assert!(surface.supports(GeneratedUiPrimitive::SelfUi));
    assert!(!surface.supports(GeneratedUiPrimitive::ResultSet));
    let args = RenderArgs {
        what: RenderWhat::Version(proposed.version),
        surface: serde_json::to_string(&surface).unwrap(),
        if_none_match: None,
    };
    let drawn: Rendered = vault.owner(verbs::RENDER, &args, place);
    assert_eq!(drawn.lowered, 2, "the result set and its button");
}

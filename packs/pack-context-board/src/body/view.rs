//! The view of a frame: what the one evaluator of definitions makes of everyone who has something to say of it, and
//! the room that leaves it. The lowest is the preset, with the fields of it that were set by their old names
//! ([`legacy_shape`]); over it the reader's own view, a template, and the call itself. What a dispatch child was opened
//! with is laid over the layer of whoever says it ([`opened_with`]).

pub(crate) mod sources;
mod tasks;

use super::{Call, legacy_shape, unreadable};
use crate::declaration::VIEW_BLOCKS;
use crate::forms::{Ceiling, RoomSeen, ScopedEdit, Select, SizedBy, ViewAsked, ViewEdits};
use crate::{keys, kinds, presets, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::{AppliedView, ChangeSaid};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::definition::{
    Basis, Block, BlockId, Bound, Bounded, Cut, Definition, DefinitionError, DefinitionReader,
    DefinitionWriter, Edit, Layer, Layers, Made, Origin, Overlay, PlannedBlock, Reference, Room,
    SaidAt, Size, ViewPlan, compare, digest_of, edited, overlaid, patches_in, resolve_over,
};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{NewEntity, Source, TABLE_ENTITY, document_op_key};
use core_pack_api::rows::scope::{Location, level};
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::{BTreeMap, BTreeSet};

/// A view as one frame is drawn from it.
pub(crate) struct View {
    pub kind: Name,
    pub plan: ViewPlan,
    pub scoped: Vec<ScopedEdit>,
    pub room: RoomSeen,
    /// The rows of the definitions it was made from, those this reader is shown.
    pub made_from: Vec<RowKey>,
    /// The total was said by the reader's own view, a template or the call: it is of everything, the blocks that say
    /// a size of their own with it.
    of_everything: bool,
    /// The total is what the preset gives: nobody set `board.budget.total` at the act's place, and what a view, a
    /// template or the call says of it, if anything, cannot be counted.
    unset: bool,
}

impl View {
    /// The typed value the view holds in `zone`.
    pub fn value(&self, zone: &str) -> Option<&Value> {
        let held = self.plan.values.iter();
        let mut here = held.filter(|value| value.path == [BlockId::from(zone)]);
        here.next().map(|value| &value.value)
    }

    /// Keeps the frame to its room, where the blocks' own sizes come to `beside` and the caller asks for `caller`
    /// tokens: the tokens before the caller's own reduction. The preset's total is how much a frame takes unasked and
    /// no limit: a caller that asks for more has it. A ceiling is of everything.
    pub fn keep_to(&mut self, beside: u64, caller: Option<u32>) -> usize {
        let room = &mut self.room;
        let beside_it = if self.of_everything { 0 } else { beside };
        let more = if self.unset {
            caller.map_or(0, u64::from)
        } else {
            0
        };
        let before = room.tokens.saturating_add(beside_it).max(more);
        let mut cap = before;
        if let Some(ceiling) = &mut room.ceiling {
            cap = before.min(ceiling.most);
            (ceiling.before, ceiling.after) = (before, cap);
        }
        room.beside = beside;
        usize::try_from(cap.min(u64::from(u32::MAX))).unwrap_or(usize::MAX)
    }

    /// Whose room a block is kept to.
    pub fn sized_by(&self, block: &PlannedBlock) -> SizedBy {
        let window = self.room.window.as_ref().map(|window| window.tokens);
        match (block.size.asked, window) {
            (None, _) => SizedBy::View,
            (Some(Size::Window { .. }), None) => SizedBy::WindowUnknown,
            (Some(Size::Window { num, den }), Some(window)) => {
                let rest = u128::from(window) * u128::from(num) % u128::from(den.get());
                SizedBy::Own {
                    rounded_down: rest != 0,
                }
            }
            (Some(Size::Tokens(_)), _) => SizedBy::Own {
                rounded_down: false,
            },
            (Some(Size::BoardPercent(percent)), _) => SizedBy::Own {
                rounded_down: u128::from(self.room.tokens) * u128::from(percent) % 100 != 0,
            },
        }
    }
}

/// The kind of the view a call selects.
pub(crate) fn kind_of(select: Select) -> Name {
    match select {
        Select::Turn => kinds::TURN_VIEW,
        Select::Start => kinds::START_VIEW,
    }
}

/// The row of the entity a line is of.
fn row_of(line: &DocumentId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, line.entity.0)
}

/// True for a view this dispatch child has from the one that opened it.
fn inherited(call: &Call<'_>, view: &AppliedView) -> bool {
    let seeded = call.child.iter().flat_map(|child| &child.views);
    seeded
        .into_iter()
        .any(|seed| seed.cut.line == view.cut.line)
}

/// True where `view` may still be shown: its document stands for this reader. An erase of it takes the view, whatever
/// the layout row still holds. What a child was given with its opening is its own, and nothing is read for it.
pub(crate) fn stands(call: &Call<'_>, view: &AppliedView) -> bool {
    inherited(call, view) || call.view.get(&row_of(&view.cut.line)).is_some()
}

/// What the opening of a dispatch child changes of the view it starts with.
#[derive(Default)]
struct OpenedWith {
    /// The version of a view it starts with, in place of the one it was given.
    pinned: Option<AppliedView>,
    /// The changes, those that a definition keeps under its cut.
    changes: Vec<Overlay>,
    /// Every row the words of these came from: what holds them goes with an erase of one. Once the child has made a view
    /// of its own, the rows that one was opened from.
    made_from: Vec<RowKey>,
}

/// What the child's opening changes of its view of `kind`; nothing for a call in no child, and once the child has made a
/// view of its own only the rows that one came from, for it holds the changes. `stands` is the view the reader's layout
/// row holds, where that stands. The changes are read again at every call, each where it is kept: one that is no longer
/// shown leaves no view to show. One that was erased leaves not the child's own either.
fn opened_with(
    call: &Call<'_>,
    kind: &Name,
    stands: Option<&AppliedView>,
) -> Result<OpenedWith, Refusal> {
    let mut opened = OpenedWith::default();
    let context = call.child.as_ref().and_then(|child| child.context.as_ref());
    let Some(context) = context.filter(|context| context.view == *kind) else {
        return Ok(opened);
    };
    let not_shown = || {
        let why = "what the run was started with changes the view, and is not shown any more";
        Refusal::new(words::SOURCE_HIDDEN, why)
    };
    let mut changes = context.changes.iter();
    if changes.any(|change| change.says == ChangeSaid::Erased) {
        return Err(not_shown());
    }
    if let Some(own) = stands.filter(|view| !inherited(call, view)) {
        opened.made_from = opened_from(call, own);
        return Ok(opened);
    }
    let reader = DefinitionReader {
        memory: call.core.memory(),
        view: call.view,
    };
    let read = |to: &Reference| reader.follow(to).ok().flatten().ok_or_else(not_shown);
    if let Some(pin) = &context.pin {
        let pinned = read(&Reference {
            kind: kind.clone(),
            line: pin.line,
            basis: Basis::Pinned(pin.at.clone()),
        })?;
        let shipped = presets::shipped(kind);
        opened.made_from.push(row_of(&pin.line));
        opened.pinned = Some(AppliedView {
            kind: pinned.kind,
            cut: pinned.cut,
            blocks: pinned.blocks,
            made_from: shipped.cut.clone(),
            preset: shipped.blocks.clone(),
        });
    }
    for change in &context.changes {
        let (cut, says) = match &change.says {
            ChangeSaid::Kept { at, digest } => {
                let kept = read(at)?;
                let says = patches_in(&kept).map_err(|_| not_shown())?;
                if digest_of(&says) != *digest {
                    return Err(not_shown());
                }
                opened.made_from.extend(rows_of_version(call, &kept.cut));
                (Some(kept.cut), says)
            }
            ChangeSaid::Call { says, made_from } => {
                opened.made_from.extend_from_slice(made_from);
                (None, vec![says.clone()])
            }
            ChangeSaid::Erased => return Err(not_shown()),
        };
        let changes = says.iter().map(|says| Overlay {
            layer: change.layer,
            cut: cut.clone(),
            says: says.says(),
        });
        opened.changes.extend(changes);
    }
    Ok(opened)
}

/// The rows the child's own view was opened from, those it is shown. One that was written again since is left to the
/// lineage of the view: what names it as it is now, beside a view made of it as it was, has no proof of either.
fn opened_from(call: &Call<'_>, own: &AppliedView) -> Vec<RowKey> {
    let document = row_of(&own.cut.line);
    let opened = call.view.get(&document).map(|row| row.stamp.when);
    let sources = call.core.memory().sources_of(call.view, &document);
    let mut rows = sources.map(|sources| sources.shown).unwrap_or_default();
    let as_it_was = |row: &RowKey| {
        let row = call.view.get(row);
        row.is_some_and(|row| Some(row.stamp.when) <= opened)
    };
    rows.retain(as_it_was);
    rows
}

/// The rows the words of a definition came from as they stand at `cut`: its document, and the versions its last edits
/// were written from, which carry those before them.
fn rows_of_version(call: &Call<'_>, cut: &Cut) -> Vec<RowKey> {
    let mut rows = vec![row_of(&cut.line)];
    for edit in &cut.at.layout.heads {
        // What the edit laid out is kept under the key its words have.
        let edit = document_op_key(cut.line.entity, *edit);
        for (key, _) in call.view.scan(&edit.table, &edit.key) {
            let laid_out = RowKey::new(edit.table.clone(), key);
            let sources = call.core.memory().sources_of(call.view, &laid_out);
            rows.extend(sources.into_iter().flat_map(|sources| sources.shown));
        }
    }
    rows
}

/// Each of `rows` that this reader is shown, once: what is made of them can name no other as its source.
fn those_shown(call: &Call<'_>, rows: impl IntoIterator<Item = RowKey>) -> Vec<RowKey> {
    let rows: BTreeSet<RowKey> = rows.into_iter().collect();
    let shown = |row: &RowKey| call.view.get(row).is_some();
    rows.into_iter().filter(shown).collect()
}

/// The ceiling in force at the act's place, and who set it; `None`: nobody did.
fn ceiling(call: &Call<'_>) -> Option<Ceiling> {
    let key = keys::CONTEXT_CEILING;
    let decided = call.core.setting_decided(&key);
    let (value, by) = match decided {
        Ok(decided) => (decided.value, decided.by),
        Err(_) => (call.cx.settings.get(&key)?.clone(), Vec::new()),
    };
    let most = value.as_int()?.max(0).unsigned_abs();
    let (before, after) = (most, most);
    Some(Ceiling {
        key,
        most,
        by,
        before,
        after,
    })
}

/// Where the ceiling was set, by the first and narrowest of [`Ceiling::by`]: at the place of that Project, whichever one
/// the call is made in; for the vault and for a person at the vault, where the core keeps a Setting of theirs (no
/// location names a person: `by` does).
fn set_at(call: &Call<'_>, ceiling: &Ceiling) -> Location {
    let Some(by) = ceiling.by.first() else {
        return Location::Vault;
    };
    let project = match by.place {
        SettingPlace::Project(project) => call.view.get(&RowKey::by_id(TABLE_ENTITY, project)),
        _ => None,
    };
    // A Project may stand in another world than one under it; one this act is not shown is told in the world of the call.
    let world = project.map_or(call.cx.place.world, |row| row.place.world);
    by.place.location(world)
}

/// The ceiling as the evaluator cuts by it: on each block, and on all of them.
fn bounds(call: &Call<'_>, ceiling: Option<&Ceiling>) -> Vec<Bound> {
    let bound = |ceiling: &Ceiling| {
        let place = set_at(call, ceiling);
        [Bounded::Size, Bounded::Total].map(|on| Bound {
            key: ceiling.key.clone(),
            place,
            on,
            most: ceiling.most,
        })
    };
    ceiling.map(bound).into_iter().flatten().collect()
}

/// Asks `then` of the last of `versions`, each made from the one before it and the first from `below`.
fn laid<R>(
    below: Option<&Made<'_>>,
    versions: &[Definition],
    then: &dyn Fn(Option<Made<'_>>) -> R,
) -> R {
    match versions.split_first() {
        None => then(below.copied()),
        Some((definition, rest)) => {
            let made = Made {
                definition,
                parent: below,
            };
            laid(Some(&made), rest, then)
        }
    }
}

/// The view of `kind` as this call is shown it: `own`, the views of the reader's own in force.
pub(crate) fn of(
    call: &Call<'_>,
    kind: &Name,
    own: &[AppliedView],
    asked: &ViewAsked,
) -> Result<View, Refusal> {
    let unread = |why: DefinitionError| unreadable(&format!("a definition of the view ({why})"));
    let shipped = presets::shipped(kind);
    let (versions, scoped) = legacy_shape::scoped(call.core, shipped);
    let reader = DefinitionReader {
        memory: call.core.memory(),
        view: call.view,
    };
    let template = match &asked.template {
        Some(to) => reader.follow(to).map_err(unread)?,
        None => None,
    };
    let own = own.iter().find(|view| &view.kind == kind);
    let own = own.filter(|view| stands(call, view));
    let opened = opened_with(call, kind, own)?;
    let own = opened.pinned.as_ref().or(own);
    let version = |cut: &Cut, blocks: &[Block]| {
        Definition::of_blocks(kind.clone(), cut.clone(), blocks.to_vec())
    };
    let made = own.map(|own| {
        let from = version(&own.made_from, &own.preset);
        (version(&own.cut, &own.blocks), from)
    });
    let from = made.as_ref().map(|(_, from)| Made::alone(from));
    let agent = made.as_ref().map(|(definition, _)| Made {
        definition,
        parent: from.as_ref(),
    });
    let follow = |to: &Reference| reader.follow(to);
    let planned = |room: &Room| {
        let of_layers = |preset: Option<Made<'_>>| {
            let layers = Layers {
                preset,
                agent,
                template: template.as_ref().map(Made::alone),
                call: asked.call.clone(),
            };
            resolve_over(&layers, &opened.changes, room, &follow)
        };
        laid(Some(&Made::alone(shipped)), &versions, &of_layers).map_err(unread)
    };

    let ceiling = ceiling(call);
    let window = asked.window.as_ref().map(|window| window.tokens);
    let mut room = Room {
        window,
        board: None,
        bounds: bounds(call, ceiling.as_ref()),
    };
    // The total first: a share of the board is a share of it.
    let first = planned(&room)?;
    let whole = first.zones.into_iter().find(|zone| zone.path.is_empty());
    let size = whole.as_ref().and_then(|whole| whole.total.asked);
    let told = size.and_then(|size| size.tokens(window, None));
    let shipped_total = || {
        let total = legacy_shape::shipped_value(&keys::BUDGET_TOTAL);
        total.as_int().unwrap_or_default().max(0).unsigned_abs()
    };
    let tokens = told.unwrap_or_else(shipped_total);
    room.board = Some(tokens);
    let plan = planned(&room)?;

    let by_layer = whole.as_ref().map(|whole| &whole.reason.from);
    let of_everything = matches!(
        by_layer,
        Some(Origin::Said(SaidAt { layer, .. })) if *layer != Layer::Preset
    );
    let set = scoped.iter().any(|edit| edit.key == keys::BUDGET_TOTAL);
    let unset = !set && (told.is_none() || !of_everything);
    let references = plan.references.iter().map(|read| &read.cut);
    let cuts = own.map(|own| &own.cut).into_iter().chain(references);
    let cuts = cuts.chain(template.as_ref().map(|template| &template.cut));
    let rows = cuts.map(|cut| row_of(&cut.line));
    let made_from = those_shown(call, rows.chain(opened.made_from));
    let room = RoomSeen {
        window: asked.window.clone(),
        asked: size,
        reason: whole.map(|whole| whole.reason),
        tokens,
        window_unknown: size.is_some() && told.is_none(),
        beside: 0,
        ceiling,
        caller: None,
        cap: 0,
    };
    Ok(View {
        kind: kind.clone(),
        plan,
        scoped,
        room,
        made_from,
        of_everything,
        unset,
    })
}

// ---------------------------------------------------------------------------------------------
// The reader's own view
// ---------------------------------------------------------------------------------------------

/// The view `asked` makes of the one that waits or is in force among `views`, the rows it is opened from, and the batch
/// that keeps it. The first edit opens a document of the reader's own that holds the preset with the edit made; so does
/// the first of a child, from what it was given with all its opening changed of it: that document names the rows of
/// those changes as its sources. Every later one is made on the document as it stands.
pub(crate) fn staged(
    call: &Call<'_>,
    views: &[AppliedView],
    asked: &ViewEdits,
) -> Result<(AppliedView, Vec<RowKey>, Batch), Refusal> {
    let refused = |why: String| Refusal::new(words::LAYOUT_REFUSED, why);
    let not_made = |why: DefinitionError| refused(format!("the view is not edited: {why}"));
    if asked
        .edits
        .iter()
        .any(|edit| matches!(edit, Edit::Hold { .. }))
    {
        let why = "the words of a block of a view are its own: say them in the edit";
        return Err(refused(why.to_owned()));
    }
    let kind = kind_of(asked.select);
    let shipped = presets::shipped(&kind);
    let now = views.iter().find(|view| view.kind == kind);
    let now = now.filter(|view| stands(call, view));
    let opened = opened_with(call, &kind, now)?;
    let memory = call.core.memory();
    let cx = call.writer();
    let writer = DefinitionWriter {
        memory,
        view: call.view,
        kind: call.kind(&kind),
        blocks: &VIEW_BLOCKS,
        cx: &cx,
        source: Source::Generated,
        written_from: &[],
    };
    let (cut, blocks, from, batch) = match now.filter(|view| !inherited(call, view)) {
        Some(own) => {
            let view = call.view;
            let reader = DefinitionReader { memory, view };
            let on = reader.read(&kind, own.cut.line, None).map_err(not_made)?;
            let blocks = edited(&on, &asked.edits).map_err(not_made)?;
            let (cut, batch) = writer.edit(&on, &asked.edits).map_err(not_made)?;
            (cut, blocks, Vec::new(), batch)
        }
        None => {
            let on = started_with(&kind, &opened, now, (&shipped.cut, &shipped.blocks));
            let blocks = edited(&on, &asked.edits).map_err(not_made)?;
            let from = those_shown(call, opened.made_from);
            let new = NewEntity {
                origin: call.cx.act.to_stored().to_vec(),
                place: call.cx.place,
                label: kind.as_str().to_owned(),
                fields: BTreeMap::new(),
                level: level::PRIVATE,
                document: Some(String::new()),
                source: Source::Generated,
                written_from: from.clone(),
            };
            let (cut, batch) = writer.open(new, &blocks).map_err(not_made)?;
            (cut, blocks, from, batch)
        }
    };
    let (made_from, preset) = now.map_or((&shipped.cut, &shipped.blocks), |view| {
        (&view.made_from, &view.preset)
    });
    let staged = AppliedView {
        kind,
        cut,
        blocks,
        made_from: made_from.clone(),
        preset: preset.clone(),
    };
    Ok((staged, from, batch))
}

/// The view of `kind` as it is shown before the reader edits it: the one that `stands`, else `preset`, with all that a
/// child's opening changed.
fn started_with(
    kind: &Name,
    opened: &OpenedWith,
    stands: Option<&AppliedView>,
    preset: (&Cut, &Vec<Block>),
) -> Definition {
    let given = opened.pinned.as_ref().or(stands);
    let (cut, blocks) = given.map_or(preset, |view| (&view.cut, &view.blocks));
    let mut started = Definition::of_blocks(kind.clone(), cut.clone(), blocks.clone());
    if !opened.changes.is_empty() {
        started.blocks = overlaid(&started, &opened.changes);
    }
    started
}

/// How many changes `next` makes of the view of its kind among `now`, or of the preset it was made from.
pub(crate) fn waiting(
    call: &Call<'_>,
    now: &[AppliedView],
    next: &AppliedView,
) -> Result<usize, Refusal> {
    if inherited(call, next) {
        return Ok(0);
    }
    let kind = &next.kind;
    let was = now.iter().find(|view| view.kind == *kind);
    let opened = opened_with(call, kind, was)?;
    let was = started_with(kind, &opened, was, (&next.made_from, &next.preset));
    let next = Definition::of_blocks(kind.clone(), next.cut.clone(), next.blocks.clone());
    Ok(compare(&was, &next).changes.len())
}

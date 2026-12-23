//! What a call, a template, an agent and a preset say together: one ordered plan for a reader.
//!
//! Each field of each block is asked of the call first, then of the template, the agent and the
//! preset. The first that speaks of it is taken, be it a zero, a false, an empty value or a
//! deletion; one that leaves it out leaves it to the next. A layer made from another definition
//! speaks only of what it changed of the version it was made from ([`Made`]), so a value it merely
//! carries along hides nothing below it. A bound cuts what was taken ([`Bound`]) and never hides
//! what it cut: every field of a planned block has its [`Reason`].
//!
//! The plan names sources and runs none: a board and a start read the same one, each for itself.

use super::document::{Changed, Outline, changes};
use super::{
    Basis, Block, BlockId, BlockKind, Cut, Definition, DefinitionError, Field, FieldValue, Fields,
    Placement, Program, Query, Reference, Size, When,
};
use core_base::register::Name;
use core_decls::setting::Value;
use core_rows::document::DocumentId;
use core_rows::form;
use core_rows::scope::Location;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

core_base::typed_id!(
    /// The digest of a plan, the same for the same inputs on every machine: of the cut and the
    /// sparse input of every layer, the definitions its references read, and the plan's own
    /// content in its order. It is not of the bytes a reader makes of the plan
    /// ([`RenderedDigest`]), and it is no address: nothing is found by it.
    pub DefinitionDigest, "pack.definition"
);

core_base::typed_id!(
    /// The digest of the bytes a reader made of a plan: `RenderedDigest::of(&[bytes])`. The bytes
    /// change with what the sources answer while the plan stays, so the two are kept apart. This
    /// one is no address either.
    pub RenderedDigest, "pack.definition_rendered"
);

// ---------------------------------------------------------------------------------------------
// The layers
// ---------------------------------------------------------------------------------------------

/// Who says something, the last to be asked first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Layer {
    Preset,
    Agent,
    Template,
    Call,
}

/// A definition as a layer holds it, and the definition it was made from.
#[derive(Clone, Copy, Debug)]
pub struct Made<'a> {
    pub definition: &'a Definition,
    /// What it was made from, at the very cut it was made at. The layer then says only what differs
    /// from that. Where no layer below holds the parent's line, at whatever cut, the parent is laid
    /// under it in the same layer, so that nothing of it is missing.
    pub parent: Option<&'a Made<'a>>,
}

impl<'a> Made<'a> {
    /// A definition that was made from no other.
    pub fn alone(definition: &'a Definition) -> Made<'a> {
        Made {
            definition,
            parent: None,
        }
    }
}

/// Everyone who has something to say of one view. Each may be absent.
#[derive(Clone, Debug, Default)]
pub struct Layers<'a> {
    pub preset: Option<Made<'a>>,
    pub agent: Option<Made<'a>>,
    pub template: Option<Made<'a>>,
    /// What this one call says, with no definition behind it.
    pub call: Sparse,
}

/// What one layer changes of those below it, by block id, and nothing else of them. It is plain
/// data: a call carries one in its arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sparse {
    /// The blocks it puts somewhere, in order.
    pub placed: Vec<Placed>,
    /// The blocks it takes out, each with everything still in it.
    pub removed: BTreeSet<BlockId>,
    /// The fields it deletes: what the layers below say of them does not count.
    pub deleted: BTreeMap<BlockId, BTreeSet<Field>>,
    pub said: BTreeMap<BlockId, Fields>,
}

/// A block a layer puts into a zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub block: BlockId,
    /// The layer brings the block, of this `kind` (`None`: a zone). False: it moves one from below.
    pub new: bool,
    pub kind: Option<BlockKind>,
    pub zone: BlockId,
    /// It goes just after the first of these that stands in the zone, and first where none does.
    pub after: Vec<BlockId>,
}

impl Sparse {
    /// This and `value` said of `block`.
    pub fn saying(mut self, block: &str, value: FieldValue) -> Sparse {
        self.said
            .entry(BlockId::from(block))
            .or_default()
            .set(value);
        self
    }

    /// This and `field` of `block` deleted.
    pub fn deleting(mut self, block: &str, field: Field) -> Sparse {
        self.deleted
            .entry(BlockId::from(block))
            .or_default()
            .insert(field);
        self
    }

    /// What `definition` changes of `parent`; with no parent, all it says.
    pub fn of(definition: &Definition, parent: Option<&Definition>) -> Sparse {
        let mut sparse = Sparse::default();
        let (mut new, mut moved) = (BTreeSet::new(), BTreeSet::new());
        for change in changes(
            parent.map_or(&[][..], |parent| &parent.blocks),
            &definition.blocks,
        ) {
            match change.what {
                Changed::Removed(block) => {
                    sparse.removed.insert(block.id);
                }
                Changed::Added(block) => {
                    if block.fields != Fields::default() {
                        sparse.said.insert(block.id.clone(), block.fields);
                    }
                    new.insert(block.id);
                }
                Changed::Moved { .. } => {
                    moved.insert(change.block);
                }
                Changed::Field {
                    after: Some(value), ..
                } => {
                    sparse.said.entry(change.block).or_default().set(value);
                }
                Changed::Field {
                    field, after: None, ..
                } => {
                    sparse
                        .deleted
                        .entry(change.block)
                        .or_default()
                        .insert(field);
                }
            }
        }
        let outline = Outline::of(&definition.blocks);
        for block in &definition.blocks {
            let new_here = new.contains(&block.id);
            if !new_here && !moved.contains(&block.id) {
                continue;
            }
            let siblings = outline.inside(&block.zone).iter();
            let mut before: Vec<BlockId> = siblings
                .take_while(|sibling| **sibling != block.id)
                .cloned()
                .collect();
            // One this layer brings stands there for certain: none before it need be named.
            if let Some(certain) = before.iter().rposition(|sibling| new.contains(sibling)) {
                before.drain(..certain);
            }
            before.reverse();
            sparse.placed.push(Placed {
                block: block.id.clone(),
                new: new_here,
                kind: block.kind,
                zone: block.zone.clone(),
                after: before,
            });
        }
        sparse
    }
}

/// A change that is laid over the layer of the one who says it, when all that layer holds is laid. It is for one that
/// is no definition of the view: the start of an agent says it, or the definition the agent is started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overlay {
    pub layer: Layer,
    /// The version of the definition that keeps it; `None`: a call said it.
    pub cut: Option<Cut>,
    pub says: Sparse,
}

// ---------------------------------------------------------------------------------------------
// The room
// ---------------------------------------------------------------------------------------------

/// What the reader has room for. With nothing said (`Room::default()`) a share of a window or a
/// board that is not known stays the share it was asked as, and nothing is cut.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    /// The window of the model that reads, in tokens.
    pub window: Option<u64>,
    /// The allotment of the board the plan is for, in tokens.
    pub board: Option<u64>,
    /// The ceilings in force. The strictest one on a measure cuts it.
    pub bounds: Vec<Bound>,
}

/// A ceiling in force, and whose it is: the key it is declared under and where it was set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    pub key: Name,
    pub place: Location,
    pub on: Bounded,
    pub most: u64,
}

/// What a ceiling is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bounded {
    /// The rows of each query block.
    Rows,
    /// The tokens of each block.
    Size,
    /// The tokens of the whole view.
    Total,
}

impl Room {
    /// `asked` under the strictest ceiling on it, and that ceiling where it cut something.
    fn cut(&self, on: Bounded, asked: Option<u64>) -> (Option<u64>, Option<BoundCut>) {
        let order = |bound: &&Bound| (bound.most, bound.key.clone(), bound.place);
        let strictest = self
            .bounds
            .iter()
            .filter(|bound| bound.on == on)
            .min_by_key(order);
        match strictest {
            Some(bound) if asked.is_none_or(|asked| asked > bound.most) => {
                let (key, place, after) = (bound.key.clone(), bound.place, bound.most);
                (
                    Some(after),
                    Some(BoundCut {
                        key,
                        place,
                        before: asked,
                        after,
                    }),
                )
            }
            _ => (asked, None),
        }
    }

    fn tokens(&self, asked: Option<Size>) -> Option<u64> {
        asked?.tokens(self.window, self.board)
    }
}

// ---------------------------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------------------------

/// What a reader shows, in order. It reads the sources itself, asks each block's `when`, and keeps
/// each block and each zone to its room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPlan {
    /// The blocks of the prefix, then those of the tail, each in the order of the tree.
    pub blocks: Vec<PlannedBlock>,
    /// The room of what holds blocks, wherever somebody says or bounds it. Of the whole view: the
    /// one of the empty path.
    pub zones: Vec<PlannedZone>,
    /// The typed values of the zones, each where it stands.
    pub values: Vec<PlannedValue>,
    /// The definitions that were read for a reference, each where it stands.
    pub references: Vec<ReferenceRead>,
    /// What was said and could not be followed: named here, never dropped in silence.
    pub left_out: Vec<LeftOut>,
    pub digest: DefinitionDigest,
}

/// One block of a plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedBlock {
    /// The zones and the references it stands in, from the outermost, then its own id.
    pub path: Vec<BlockId>,
    pub source: BlockSource,
    pub folded: bool,
    pub placement: Placement,
    pub when: When,
    pub size: Allotment,
    /// Why each field of the block is as it is; one for every field a block of its kind has.
    pub reasons: BTreeMap<Field, Reason>,
}

/// What a reader makes a block of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockSource {
    Text(String),
    Query(Query),
    Program(Program),
}

/// A room: what was asked, and the tokens that is for this reader (`None`: nothing says how many).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allotment {
    pub asked: Option<Size>,
    pub tokens: Option<u64>,
}

/// The room of everything under one path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedZone {
    pub path: Vec<BlockId>,
    pub total: Allotment,
    pub reason: Reason,
}

/// The typed value of a zone ([`FieldValue::Value`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedValue {
    pub path: Vec<BlockId>,
    pub value: Value,
    pub reason: Reason,
}

/// A definition that was read where a reference stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceRead {
    pub path: Vec<BlockId>,
    pub kind: Name,
    /// The very version that was read, of a followed line too.
    pub cut: Cut,
    pub followed: bool,
}

/// Why a field is as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub from: Origin,
    /// The ceiling that cut it.
    pub bound: Option<BoundCut>,
}

/// Where a field comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// Nobody speaks of it.
    Default,
    Said(SaidAt),
    /// It is as if nobody spoke of it, because this layer deleted it.
    Deleted(SaidAt),
}

/// Who said it, in which version of which definition, and of which block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidAt {
    pub layer: Layer,
    /// `None`: the call itself.
    pub cut: Option<Cut>,
    /// The path of the block it is said of: the block's own, or that of a zone or a reference
    /// around it.
    pub path: Vec<BlockId>,
}

/// What a ceiling cut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundCut {
    pub key: Name,
    pub place: Location,
    /// `None`: no amount was asked, or a share of something not known.
    pub before: Option<u64>,
    pub after: u64,
}

/// Something said that the plan does not hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub path: Vec<BlockId>,
    /// `None`: the block itself.
    pub field: Option<Field>,
    pub from: Origin,
    pub why: WhyLeftOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyLeftOut {
    /// The layers below hold no block of this id.
    NoSuchBlock,
    /// A block of its kind has no such field.
    NoSuchField,
    /// Its zone is not there, is no zone, or is inside the block: it stays where it stood.
    NoPlace,
    /// Nobody says what the block shows.
    NothingSaid,
    /// The reader is not given the definition it refers to.
    NotShown,
    /// The definition it refers to is being shown around it already.
    Cycle,
    /// The definition holds nodes this build does not read (`Definition::unread`).
    Unread,
}

// ---------------------------------------------------------------------------------------------
// Resolve
// ---------------------------------------------------------------------------------------------

/// One thing laid: who lays it, the cuts it was made of, and what it says. The plan's digest is of
/// all of them.
#[derive(Serialize)]
struct Input {
    layer: Layer,
    cut: Option<Cut>,
    parent: Option<Cut>,
    says: Sparse,
}

#[derive(Serialize)]
struct Trace<'t> {
    inputs: &'t [Input],
    references: &'t [ReferenceRead],
    blocks: &'t [PlannedBlock],
    zones: &'t [PlannedZone],
    /// Left out where there is none, so that a plan of before they were keeps its digest.
    #[serde(skip_serializing_if = "<[PlannedValue]>::is_empty")]
    values: &'t [PlannedValue],
    left_out: &'t [LeftOut],
}

/// The one plan of `layers`, for a reader with this `room`. `follow` reads what a reference names
/// as that reader sees it (`DefinitionReader::follow`). A reference is expanded where it stands, as
/// a zone of the definition it names; one whose definition is being expanded around it already is
/// left out and named, however deep that is.
pub fn resolve(
    layers: &Layers<'_>,
    room: &Room,
    follow: &dyn Fn(&Reference) -> Result<Option<Definition>, DefinitionError>,
) -> Result<ViewPlan, DefinitionError> {
    resolve_over(layers, &[], room, follow)
}

/// [`resolve`], with `overlays` laid over the layers, those of one layer in their order. With none it is the same plan,
/// under the same digest.
pub fn resolve_over(
    layers: &Layers<'_>,
    overlays: &[Overlay],
    room: &Room,
    follow: &dyn Fn(&Reference) -> Result<Option<Definition>, DefinitionError>,
) -> Result<ViewPlan, DefinitionError> {
    let mut plan = Planning {
        room,
        blocks: Vec::new(),
        zones: Vec::new(),
        values: Vec::new(),
        references: Vec::new(),
        left_out: Vec::new(),
    };
    let mut inputs: Vec<Input> = Vec::new();
    let mut laid = Laid::default();
    let mut lines: BTreeSet<DocumentId> = BTreeSet::new();
    let below_the_call = [
        (Layer::Preset, layers.preset),
        (Layer::Agent, layers.agent),
        (Layer::Template, layers.template),
        (Layer::Call, None),
    ];
    for (layer, made) in below_the_call {
        let mut line_of_making: Vec<Made<'_>> = Vec::new();
        let mut next = made;
        while let Some(made) = next {
            line_of_making.push(made);
            let parent = made.parent.copied();
            next = parent.filter(|parent| !lines.contains(&parent.definition.cut.line));
        }
        for made in line_of_making.into_iter().rev() {
            let parent = made.parent.map(|parent| parent.definition);
            let input = Input {
                layer,
                cut: Some(made.definition.cut.clone()),
                parent: parent.map(|parent| parent.cut.clone()),
                says: Sparse::of(made.definition, parent),
            };
            plan.lay(&mut laid, &input, &[], !made.definition.unread.is_empty());
            lines.insert(made.definition.cut.line);
            inputs.push(input);
        }
        for overlay in overlays.iter().filter(|overlay| overlay.layer == layer) {
            let input = Input {
                layer,
                cut: overlay.cut.clone(),
                parent: None,
                says: overlay.says.clone(),
            };
            plan.lay(&mut laid, &input, &[], false);
            inputs.push(input);
        }
    }
    let call = Input {
        layer: Layer::Call,
        cut: None,
        parent: None,
        says: layers.call.clone(),
    };
    plan.lay(&mut laid, &call, &[], false);
    inputs.push(call);

    let nothing = Rc::new(Around::new());
    plan.zone(
        Vec::new(),
        laid.field(&BlockId::WHOLE, Field::Total, &[], &nothing),
    );
    let whole = laid.field(&BlockId::WHOLE, Field::Value, &[], &nothing);
    plan.value(Vec::new(), whole);
    let around = laid.around(&BlockId::WHOLE, &[], &nothing);
    let mut open = opened(
        &Rc::new(laid),
        &BlockId::WHOLE,
        Vec::new(),
        around,
        Rc::default(),
    );
    while let Some(Open {
        laid,
        id,
        within,
        around,
        chain,
    }) = open.pop()
    {
        let path = path_of(&within, &id);
        match laid.kinds.get(&id).copied().flatten() {
            None => {
                plan.zone(path.clone(), laid.field(&id, Field::Total, &path, &around));
                plan.value(path.clone(), laid.field(&id, Field::Value, &path, &around));
                let around = laid.around(&id, &path, &around);
                open.extend(opened(&laid, &id, path, around, chain));
            }
            Some(BlockKind::Reference) => {
                let (value, from) = laid.field(&id, Field::Reference, &path, &around);
                let left_out = |why| {
                    let (path, from) = (path.clone(), from.clone());
                    LeftOut {
                        path,
                        field: Some(Field::Reference),
                        from,
                        why,
                    }
                };
                let (Some(FieldValue::Reference(to)), Origin::Said(said)) = (value, &from) else {
                    plan.left_out.push(left_out(WhyLeftOut::NothingSaid));
                    continue;
                };
                let Some(target) = follow(&to)? else {
                    plan.left_out.push(left_out(WhyLeftOut::NotShown));
                    continue;
                };
                // Around it stand the definition that says the reference and all that led to it.
                let mut chain = Vec::clone(&chain);
                if let Some(cut) = &said.cut
                    && chain.last() != Some(cut)
                {
                    chain.push(cut.clone());
                }
                if chain.contains(&target.cut) {
                    plan.left_out.push(left_out(WhyLeftOut::Cycle));
                    continue;
                }
                chain.push(target.cut.clone());
                let input = Input {
                    layer: said.layer,
                    cut: Some(target.cut.clone()),
                    parent: None,
                    says: Sparse::of(&target, None),
                };
                let mut inner = Laid::default();
                plan.lay(&mut inner, &input, &path, !target.unread.is_empty());
                let mut total = laid.field(&id, Field::Total, &path, &around);
                if total.1 == Origin::Default {
                    total = inner.field(&BlockId::WHOLE, Field::Total, &path, &around);
                }
                plan.zone(path.clone(), total);
                plan.references.push(ReferenceRead {
                    path: path.clone(),
                    kind: to.kind,
                    cut: target.cut,
                    followed: to.basis == Basis::Following,
                });
                let around = laid.around(&id, &path, &around);
                let around = inner.around(&BlockId::WHOLE, &path, &around);
                let inner = Rc::new(inner);
                open.extend(opened(
                    &inner,
                    &BlockId::WHOLE,
                    path,
                    around,
                    Rc::new(chain),
                ));
            }
            Some(kind) => plan.block(&laid, &id, kind, path, &around),
        }
    }
    plan.blocks.sort_by_key(|block| block.placement);
    let digest = DefinitionDigest::of(&[&form::encode(&Trace {
        inputs: &inputs,
        references: &plan.references,
        blocks: &plan.blocks,
        zones: &plan.zones,
        values: &plan.values,
        left_out: &plan.left_out,
    })?]);
    let Planning {
        blocks,
        zones,
        values,
        references,
        left_out,
        ..
    } = plan;
    Ok(ViewPlan {
        blocks,
        zones,
        values,
        references,
        left_out,
        digest,
    })
}

/// The blocks of `definition` with `overlays` laid over them, in their order: what a reader's own view is made on when he
/// first edits one that was changed for him. What finds no block, field or place there is left out.
pub fn overlaid(definition: &Definition, overlays: &[Overlay]) -> Vec<Block> {
    let mut laid = Laid::default();
    let all_of_it = Overlay {
        layer: Layer::Agent,
        cut: None,
        says: Sparse::of(definition, None),
    };
    for overlay in std::iter::once(&all_of_it).chain(overlays) {
        laid.lay(&Input {
            layer: overlay.layer,
            cut: None,
            parent: None,
            says: overlay.says.clone(),
        });
    }
    let fields_of = |id: &BlockId| {
        let said = laid.said.get(id).into_iter().flat_map(BTreeMap::values);
        let values = said.filter_map(|said| said.value.clone());
        Fields::from(values.collect::<Vec<FieldValue>>())
    };
    let mut blocks = Vec::new();
    let whole = fields_of(&BlockId::WHOLE);
    if whole != Fields::default() {
        blocks.push(Block {
            fields: whole,
            ..Block::whole()
        });
    }
    let mut open = vec![BlockId::WHOLE];
    while let Some(zone) = open.pop() {
        if let Some(kind) = laid.kinds.get(&zone) {
            let around = laid.outline.zone_of(&zone);
            blocks.push(Block {
                fields: fields_of(&zone),
                id: zone.clone(),
                kind: *kind,
                zone: around,
            });
        }
        open.extend(laid.outline.inside(&zone).iter().rev().cloned());
    }
    blocks
}

/// What the layers laid so far say together: of each field, the last that spoke of it.
#[derive(Default)]
struct Laid {
    outline: Outline,
    kinds: BTreeMap<BlockId, Option<BlockKind>>,
    said: BTreeMap<BlockId, BTreeMap<Field, Said>>,
}

/// What one layer says of a field: a value, or (`None`) that it is deleted.
struct Said {
    value: Option<FieldValue>,
    layer: Layer,
    cut: Option<Cut>,
}

impl Said {
    fn at(&self, path: &[BlockId]) -> SaidAt {
        SaidAt {
            layer: self.layer,
            cut: self.cut.clone(),
            path: path.to_vec(),
        }
    }
}

/// What is said of each block in a zone by what is around it, by field.
type Around = BTreeMap<Field, (FieldValue, SaidAt)>;

/// The fields that, said of a zone or a reference, are said of each block in it.
const OF_EACH: [Field; 4] = [Field::Folded, Field::Placement, Field::Size, Field::When];

impl Laid {
    /// Lays `input` over what is laid, and answers what of it found no block, field or place there.
    fn lay(&mut self, input: &Input) -> Vec<(BlockId, Option<Field>, WhyLeftOut)> {
        let says = &input.says;
        let mut unfit = Vec::new();
        for placed in &says.placed {
            let there = self.kinds.get(&placed.block).copied();
            let in_zone = placed.zone.is_whole() || self.kinds.get(&placed.zone) == Some(&None);
            if there.is_none() && !placed.new {
                unfit.push((placed.block.clone(), None, WhyLeftOut::NoSuchBlock));
            } else if !in_zone
                || !self
                    .outline
                    .place(&placed.block, &placed.zone, &placed.after)
            {
                unfit.push((placed.block.clone(), None, WhyLeftOut::NoPlace));
            } else if placed.new && there != Some(placed.kind) {
                // What was said of a block of another kind is not said of this one.
                self.said.remove(&placed.block);
                self.kinds.insert(placed.block.clone(), placed.kind);
            }
        }
        // Only now, when all that was moved out of them stands elsewhere.
        let new = says
            .placed
            .iter()
            .filter(|placed| placed.new)
            .map(|placed| &placed.block);
        let new: BTreeSet<&BlockId> = new.collect();
        for id in says.removed.iter().filter(|id| !new.contains(id)) {
            self.take_out(id);
        }
        for id in new {
            if self.kinds.get(id).is_some_and(Option::is_some) {
                for inside in self.outline.inside(id).to_vec() {
                    self.take_out(&inside);
                }
            }
        }
        let deleted = says.deleted.iter().flat_map(|(id, fields)| {
            fields
                .iter()
                .map(move |field| (id, *field, None::<&FieldValue>))
        });
        let said = says.said.iter().flat_map(|(id, fields)| {
            fields
                .values()
                .map(move |value| (id, value.field(), Some(value)))
        });
        for (id, field, value) in deleted.chain(said) {
            let kind = if id.is_whole() {
                Some(None)
            } else {
                self.kinds.get(id).copied()
            };
            match kind {
                Some(kind) if field.is_of(kind) => {
                    let (layer, cut) = (input.layer, input.cut.clone());
                    let said = Said {
                        value: value.cloned(),
                        layer,
                        cut,
                    };
                    self.said.entry(id.clone()).or_default().insert(field, said);
                }
                Some(_) => unfit.push((id.clone(), Some(field), WhyLeftOut::NoSuchField)),
                // The block itself is named already.
                None if unfit
                    .iter()
                    .any(|(block, field, _)| block == id && field.is_none()) => {}
                None => unfit.push((id.clone(), Some(field), WhyLeftOut::NoSuchBlock)),
            }
        }
        unfit
    }

    fn take_out(&mut self, block: &BlockId) {
        for gone in self.outline.take_out(block) {
            self.kinds.remove(&gone);
            self.said.remove(&gone);
        }
    }

    /// What is said of `field` of the block that stands at `path`: of itself, else by what is
    /// around it.
    fn field(
        &self,
        id: &BlockId,
        field: Field,
        path: &[BlockId],
        around: &Around,
    ) -> (Option<FieldValue>, Origin) {
        let own = self.said.get(id).and_then(|said| said.get(&field));
        if let Some(said) = own
            && let Some(value) = &said.value
        {
            return (Some(value.clone()), Origin::Said(said.at(path)));
        }
        if let Some((value, at)) = around.get(&field) {
            return (Some(value.clone()), Origin::Said(at.clone()));
        }
        (
            None,
            own.map_or(Origin::Default, |deleted| Origin::Deleted(deleted.at(path))),
        )
    }

    /// What is around the blocks in the zone `id`, which stands at `path` in `outer`.
    fn around(&self, id: &BlockId, path: &[BlockId], outer: &Around) -> Rc<Around> {
        let mut around = outer.clone();
        for (field, said) in self.said.get(id).into_iter().flatten() {
            if let Some(value) = said.value.as_ref().filter(|_| OF_EACH.contains(field)) {
                around.insert(*field, (value.clone(), said.at(path)));
            }
        }
        Rc::new(around)
    }
}

/// A block that is still to be planned, and what it stands in.
struct Open {
    laid: Rc<Laid>,
    id: BlockId,
    within: Rc<Vec<BlockId>>,
    around: Rc<Around>,
    /// The definitions being expanded around it.
    chain: Rc<Vec<Cut>>,
}

/// The blocks in `zone`, the last of them first: they are planned from the end of a list.
fn opened(
    laid: &Rc<Laid>,
    zone: &BlockId,
    within: Vec<BlockId>,
    around: Rc<Around>,
    chain: Rc<Vec<Cut>>,
) -> Vec<Open> {
    let within = Rc::new(within);
    let blocks = laid.outline.inside(zone).iter().rev();
    let open = blocks.map(|id| Open {
        laid: laid.clone(),
        id: id.clone(),
        within: within.clone(),
        around: around.clone(),
        chain: chain.clone(),
    });
    open.collect()
}

/// The path of a block of a definition that stands at `within`; of the definition's own, `within`.
fn path_of(within: &[BlockId], id: &BlockId) -> Vec<BlockId> {
    within
        .iter()
        .chain((!id.is_whole()).then_some(id))
        .cloned()
        .collect()
}

/// A plan while it is made.
struct Planning<'r> {
    room: &'r Room,
    blocks: Vec<PlannedBlock>,
    zones: Vec<PlannedZone>,
    values: Vec<PlannedValue>,
    references: Vec<ReferenceRead>,
    left_out: Vec<LeftOut>,
}

impl Planning<'_> {
    /// Lays `input` over `laid`, which stands at `within`, and names what of it does not fit there.
    fn lay(&mut self, laid: &mut Laid, input: &Input, within: &[BlockId], unread: bool) {
        let mut left_out = |path: Vec<BlockId>, field, why| {
            let said = SaidAt {
                layer: input.layer,
                cut: input.cut.clone(),
                path: path.clone(),
            };
            self.left_out.push(LeftOut {
                path,
                field,
                from: Origin::Said(said),
                why,
            });
        };
        if unread {
            left_out(within.to_vec(), None, WhyLeftOut::Unread);
        }
        for (id, field, why) in laid.lay(input) {
            left_out(path_of(within, &id), field, why);
        }
    }

    /// Lists the room of everything under `path`, where somebody says or bounds it.
    fn zone(&mut self, path: Vec<BlockId>, (total, from): (Option<FieldValue>, Origin)) {
        let asked = match total {
            Some(FieldValue::Total(size)) => Some(size),
            _ => None,
        };
        let (mut tokens, mut bound) = (self.room.tokens(asked), None);
        if path.is_empty() {
            (tokens, bound) = self.room.cut(Bounded::Total, tokens);
        }
        if from != Origin::Default || bound.is_some() {
            let (total, reason) = (Allotment { asked, tokens }, Reason { from, bound });
            self.zones.push(PlannedZone {
                path,
                total,
                reason,
            });
        }
    }

    /// Lists the value of the zone at `path`, where somebody says one.
    fn value(&mut self, path: Vec<BlockId>, (value, from): (Option<FieldValue>, Origin)) {
        if let Some(FieldValue::Value(value)) = value {
            let reason = Reason { from, bound: None };
            self.values.push(PlannedValue {
                path,
                value,
                reason,
            });
        }
    }

    /// Plans a block that shows something of its own.
    fn block(
        &mut self,
        laid: &Laid,
        id: &BlockId,
        kind: BlockKind,
        path: Vec<BlockId>,
        around: &Around,
    ) {
        let (mut folded, mut placement, mut when) = (false, Placement::Prefix, When::Always);
        let (mut asked, mut rows) = (None, None);
        let (mut text, mut read, mut program) = (None, None, None);
        let (mut args, mut filter, mut sort) = (Vec::new(), Vec::new(), Vec::new());
        let mut reasons: BTreeMap<Field, Reason> = BTreeMap::new();
        for field in Field::ALL
            .into_iter()
            .filter(|field| field.is_of(Some(kind)))
        {
            let (value, from) = laid.field(id, field, &path, around);
            reasons.insert(field, Reason { from, bound: None });
            match value {
                Some(FieldValue::Args(said)) => args = said,
                Some(FieldValue::Filter(said)) => filter = said,
                Some(FieldValue::Folded(said)) => folded = said,
                Some(FieldValue::Placement(said)) => placement = said,
                Some(FieldValue::Program(said)) => program = Some(said),
                Some(FieldValue::Read(said)) => read = Some(said),
                Some(FieldValue::Rows(said)) => rows = Some(said),
                Some(FieldValue::Size(said)) => asked = Some(said),
                Some(FieldValue::Sort(said)) => sort = said,
                Some(FieldValue::Text(said)) => text = Some(said),
                Some(FieldValue::When(said)) => when = said,
                Some(FieldValue::Reference(_) | FieldValue::Total(_) | FieldValue::Value(_))
                | None => {}
            }
        }
        let (tokens, size_cut) = self.room.cut(Bounded::Size, self.room.tokens(asked));
        let (most_rows, rows_cut) = self.room.cut(Bounded::Rows, rows);
        for (field, cut) in [(Field::Size, size_cut), (Field::Rows, rows_cut)] {
            if let Some(reason) = reasons.get_mut(&field) {
                reason.bound = cut;
            }
        }
        let (shows, source) = match kind {
            BlockKind::Program => (Field::Program, program.map(BlockSource::Program)),
            BlockKind::Query => {
                let query = |read| Query {
                    read,
                    args,
                    filter,
                    rows: most_rows,
                    sort,
                };
                (Field::Read, read.map(query).map(BlockSource::Query))
            }
            BlockKind::Reference => (Field::Reference, None),
            BlockKind::Text => (Field::Text, text.map(BlockSource::Text)),
        };
        if let Some(source) = source {
            let size = Allotment { asked, tokens };
            self.blocks.push(PlannedBlock {
                path,
                source,
                folded,
                placement,
                when,
                size,
                reasons,
            });
        } else if let Some(Reason { from, .. }) = reasons.remove(&shows) {
            let why = WhyLeftOut::NothingSaid;
            self.left_out.push(LeftOut {
                path,
                field: Some(shows),
                from,
                why,
            });
        }
    }
}

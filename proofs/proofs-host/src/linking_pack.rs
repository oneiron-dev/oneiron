//! A small pack of linked entities, so that a walk of the graph index has links to follow in a test: the words of a
//! node's label are indexed, and so are its edges for the graph.
//!
//! [`node`], [`held_node`] and [`link`] put them, as the Owner. A pack under test then asks or walks for itself; a test
//! of the host walks them with the pack's own read, [`WALK`].

use crate::{Vault, decode};
use core_checkin::classes::REVERSIBLE_WORK;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    EntityId, NewEdge, NewEntity, Source, TABLE_EDGE, TABLE_ENTITY, WriteContext, edge_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, VerbMark, Version,
};

pub const PACK: Name = Name::new("links");
/// Puts one node at the call's place, from its origin, its label and whether its holders alone read it: the node's
/// key.
pub const PUT: Name = Name::new("links.put");
/// Links two nodes by one edge at the call's place: the edge's key.
pub const LINK: Name = Name::new("links.link");
/// Walks the graph two links deep from one node, by its [`EntityId`]: the nodes it reached, each with its weight. A
/// read that may run beside others of its line.
pub const WALK: Name = Name::new("links.walk");
pub const KIND_NODE: Name = Name::new("links.node");
/// A node that only its holders read, as a private note is.
pub const KIND_HELD_NODE: Name = Name::new("links.held_node");
pub const KIND_EDGE: Name = Name::new("links.edge");
const EFFECT: Name = Name::new("links.rows");
const RELATION: Name = Name::new("links.linked_to");

/// The pack's body.
pub struct LinkingPack(Declaration);

/// The declaration and the body of the pack: hand both to `Build::with_pack`, and the declaration to
/// `Vault::install`.
pub fn linking() -> (Declaration, LinkingPack) {
    let form = Name::new("links.form");
    let writes = |verb: Name| {
        VerbDecl::write(
            verb,
            form.clone(),
            form.clone(),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        )
    };
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![node_kind(false), node_kind(true), edge_kind()];
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let walks = VerbDecl::read(WALK, form.clone(), form.clone());
    d.verbs = vec![writes(PUT), writes(LINK), walks];
    d.verb_marks = vec![(WALK, VerbMark::ReadBeside)];
    (d.clone(), LinkingPack(d))
}

fn node_kind(held: bool) -> KindDecl {
    let shape = Shape::Entity { document: None };
    if held {
        return KindDecl::new(KIND_HELD_NODE, TABLE_ENTITY, shape).read_by(ReaderRule::Holders);
    }
    let mut kind = KindDecl::new(KIND_NODE, TABLE_ENTITY, shape);
    kind.indexed.words = true;
    kind
}

fn edge_kind() -> KindDecl {
    let mut kind = KindDecl::new(KIND_EDGE, TABLE_EDGE, Shape::Table);
    kind.indexed.graph = true;
    kind
}

/// A node put by the Owner at `place`, its id made from `origin` (never from its `label`): its key.
pub fn node(vault: &mut Vault, origin: &str, label: &str, place: Place) -> RowKey {
    vault.owner(PUT, &(origin, label, false), place)
}

/// [`node`] of the kind that only its holders read; its first holder is the Owner, who writes it.
pub fn held_node(vault: &mut Vault, origin: &str, label: &str, place: Place) -> RowKey {
    vault.owner(PUT, &(origin, label, true), place)
}

/// The nodes `from` and `to` linked by the Owner with one edge at `place`: the edge's key.
pub fn link(vault: &mut Vault, from: &RowKey, to: &RowKey, place: Place) -> RowKey {
    let id = |node: &RowKey| Id::from_stored(&node.key).expect("a node's key is its id");
    vault.owner(LINK, &(EntityId(id(from)), EntityId(id(to))), place)
}

impl CompiledBody for LinkingPack {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let memory = core.memory();
        if *name == WALK {
            let EntityId(from) = decode(&args);
            let reached = memory.graph_walk(view, &[from], 2);
            return Ok(Answer {
                output: postcard::to_allocvec(&reached).expect("plain data"),
                ..Answer::default()
            });
        }
        let writer = memory.writer().expect("the act has a proved writer");
        let by = WriteContext { writer, at: cx.at };
        let (place, level) = (cx.place, level::PRIVATE);
        let (key, batch) = if *name == PUT {
            let (origin, label, held): (String, String, bool) = decode(&args);
            let new = NewEntity {
                origin: origin.into_bytes(),
                place,
                label,
                fields: Default::default(),
                level,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let (id, batch) = memory.put_entity(view, &node_kind(held), &by, new)?;
            (RowKey::by_id(TABLE_ENTITY, id.0), batch)
        } else {
            let (from, to): (EntityId, EntityId) = decode(&args);
            let new = NewEdge {
                from,
                to,
                relation: RELATION,
                weight: 1.0,
                place,
                level,
                written_from: Vec::new(),
            };
            let batch = memory.put_edge_in_batch(view, &edge_kind(), &by, new, &Batch::new())?;
            (edge_key(from, to, &RELATION), batch)
        };
        let output = postcard::to_allocvec(&key).expect("plain data");
        Ok(Answer {
            output,
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

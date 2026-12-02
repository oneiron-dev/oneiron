//! Need TASK-DEL (the owner's ruling for tasks: a leaf deletes at once, a parent offers "promote" or "the whole
//! subtree"): the delete or the erase of an entity of a kind that names its parent in one of its fields (an
//! entity of the same kind, by its id in hex) takes the caller's pick for its children. The field is the kind's
//! declaration; a kind that declares none is deleted and erased as before ([`crate::delete_with`],
//! [`crate::erase_taken_with`]).

use crate::index::Upkeep;
use crate::lineage::EraseStatement;
use crate::moves::{DeleteCause, delete_tree, erase_tree, no_such_row, put_entity_in};
use crate::shapes::WriteContext;
use crate::stored::Body;
use crate::{EntityBody, EntityId, TABLE_ENTITY, words};
use core_base::fingerprint::Id;
use core_base::register::{Refusal, Register};
use core_rows::store::{Batch, KindDecl, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What a delete or an erase of an entity with children does with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChildPick {
    /// The whole subtree goes with it, in the same commit: each row below is in the statement, judged as its own.
    Cascade,
    /// Each child's parent becomes the deleted one's parent, or none: the children are written again, not taken.
    Promote,
}

/// The entities of `parent`'s kind whose field `field` names `parent`, in key order. One scan of the entities.
pub fn children_of(view: &dyn View, parent: &RowKey, field: &str) -> Vec<RowKey> {
    Tree::of(view, parent, field).children
}

/// The delete of the entity at `key` ([`crate::delete_with`]) for a kind that names its parent in `field`. With no
/// child it is that delete, whatever the pick; with children and no pick it is refused
/// ([`words::CHILDREN_NEED_A_PICK`]). [`ChildPick::Cascade`]: every row below goes in the same batch and is in the
/// statement; [`ChildPick::Promote`]: the children are written again with the deleted one's parent (or none) and
/// are NOT in the statement: the caller judges them as writes of those rows ([`children_of`]).
/// It can NOT reach an entity of another kind, nor one that names no row of the subtree in `field`.
pub fn delete_with_children(view: &dyn View, kinds: &Register<KindDecl>, cx: &WriteContext, key: &RowKey, cause: DeleteCause, field: &str, pick: Option<ChildPick>) -> Result<(EraseStatement, Batch), Refusal> {
    let tree = Tree::of(view, key, field);
    match tree.pick(pick)? {
        None => delete_tree(view, Some(kinds), cx, key, cause, &[], |_, _| Ok(Batch::new())),
        Some(ChildPick::Cascade) => delete_tree(view, Some(kinds), cx, key, cause, &tree.below, |_, _| Ok(Batch::new())),
        Some(ChildPick::Promote) => delete_tree(view, Some(kinds), cx, key, cause, &[], |ix, taken| tree.promoted(view, kinds, ix, cx, taken)),
    }
}

/// The erase of the entity at `key` ([`crate::erase_taken_with`]) for a kind that names its parent in `field`,
/// with the same pick as [`delete_with_children`]: a cascade takes the rows below into the one erase case.
pub fn erase_with_children(view: &dyn View, kinds: &Register<KindDecl>, cx: &WriteContext, key: &RowKey, field: &str, pick: Option<ChildPick>) -> Result<(EraseStatement, Batch), Refusal> {
    let tree = Tree::of(view, key, field);
    match tree.pick(pick)? {
        None => erase_tree(view, Some(kinds), cx, key, &[], |_, _| Ok(Batch::new())),
        Some(ChildPick::Cascade) => erase_tree(view, Some(kinds), cx, key, &tree.below, |_, _| Ok(Batch::new())),
        Some(ChildPick::Promote) => erase_tree(view, Some(kinds), cx, key, &[], |ix, taken| tree.promoted(view, kinds, ix, cx, taken)),
    }
}

/// The rows below one entity, from one scan of the entities.
struct Tree<'a> {
    field: &'a str,
    /// The value of the deleted one's own field: the parent its children are handed to.
    above: Option<String>,
    children: Vec<RowKey>,
    /// The whole subtree below, each row once, children first.
    below: Vec<RowKey>,
}

impl<'a> Tree<'a> {
    fn of(view: &dyn View, parent: &RowKey, field: &'a str) -> Tree<'a> {
        let entity = |row: &core_rows::store::Row| row.body::<EntityBody>();
        let (Some(row), Some(_)) = (view.get(parent).filter(|_| parent.table == TABLE_ENTITY), Id::from_stored(&parent.key)) else {
            return Tree { field, above: None, children: Vec::new(), below: Vec::new() };
        };
        let mut by_parent: BTreeMap<String, Vec<RowKey>> = BTreeMap::new();
        for (key, child) in view.scan(&TABLE_ENTITY, &[]).into_iter().filter(|(_, child)| child.kind == row.kind) {
            if let Some(named) = entity(&child).and_then(|body| body.fields.get(field).cloned()) {
                by_parent.entry(named).or_default().push(RowKey::new(TABLE_ENTITY, key));
            }
        }
        let hex = |key: &RowKey| Id::from_stored(&key.key).map(|id| id.to_hex()).unwrap_or_default();
        let children = by_parent.get(&hex(parent)).cloned().unwrap_or_default();
        let (mut below, mut seen, mut next) = (Vec::new(), BTreeSet::from([parent.clone()]), children.clone());
        while let Some(at) = next.pop() {
            if seen.insert(at.clone()) {
                next.extend(by_parent.get(&hex(&at)).cloned().unwrap_or_default());
                below.push(at);
            }
        }
        Tree { field, above: entity(&row).and_then(|body| body.fields.get(field).cloned()), children, below }
    }

    /// `None` for a leaf (no pick is asked); the pick for a parent; refused for a parent with no pick.
    fn pick(&self, pick: Option<ChildPick>) -> Result<Option<ChildPick>, Refusal> {
        if self.children.is_empty() {
            return Ok(None);
        }
        let why = || format!("this entity has {} children: pick `cascade` (the whole subtree goes with it) or `promote` (its children are handed to its parent)", self.children.len());
        pick.map(Some).ok_or_else(|| Refusal::new(words::CHILDREN_NEED_A_PICK, why()))
    }

    /// Each child the statement does not take, written again with the deleted one's parent in the field (or none).
    fn promoted<'v>(&self, view: &'v dyn View, kinds: &Register<KindDecl>, ix: &mut Upkeep<'v>, cx: &WriteContext, taken: &EraseStatement) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        for child in self.children.iter().filter(|child| !taken.reach.iter().any(|r| r.key == **child)) {
            let row = view.get(child).ok_or_else(no_such_row)?;
            let not_an_entity = || Refusal::new(words::WRONG_SHAPE, "a child to promote is not an entity of a declared kind");
            let mut body = row.body::<EntityBody>().ok_or_else(not_an_entity)?;
            match &self.above {
                Some(above) => body.fields.insert(self.field.to_string(), above.clone()),
                None => body.fields.remove(self.field),
            };
            let (kind, id) = (kinds.get(&row.kind).ok_or_else(not_an_entity)?, Id::from_stored(&child.key).ok_or_else(not_an_entity)?);
            batch = batch.and(put_entity_in(view, ix, kind, cx, EntityId(id), row.place, &body, &[], None)?);
        }
        Ok(batch)
    }
}

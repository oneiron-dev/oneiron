//! A version saved before its definition had a document: an entity with the name as its label and the instructions as
//! its text, and a row of references beside it. It is read as it was written and nothing of it is ever changed; the
//! next save of its definition says in a document what it changes of it. And the bytes an admission is digested from,
//! which are those of the fields and the labels of the models, and the same for a version of either kind.

use super::projection::Content;
use super::read::Reads;
use super::{
    FormRow, encoded, entity_fields, form_key, labels_in, no_such_definition, stored, version_id,
};
use crate::forms::{Definition, DefinitionWithEntries, VersionRef};
use core_pack_api::ContentHash;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::read_entity;

/// One such version, whole, given only where the view gives its entity, its text and its row of references.
pub(super) fn read(reads: &Reads<'_>, made: &VersionRef) -> Result<Content, Refusal> {
    let missing = || no_such_definition(&made.definition);
    let id = version_id(made);
    let entity = read_entity(reads.view, &id);
    let entity = entity.filter(|(row, _)| row.place.is_inside(&reads.cx.place));
    let (_, entity) = entity.ok_or_else(missing)?;
    // The entity of a version of a document has no text of its own: its words are at the cut its row names.
    let form = form(reads, made)?;
    let form = Some(form)
        .filter(|form| form.cut.is_none())
        .ok_or_else(missing)?;
    let instructions = reads
        .memory
        .read_document(reads.view, id)
        .ok_or_else(missing)?;
    let field = |name: &str| entity.fields.get(name).cloned();
    let references = form.references;
    let labels = labels_in(&entity.fields, references.models.len())?;
    let fields = Definition {
        description: field(entity_fields::DESCRIPTION).unwrap_or_default(),
        voice: field(entity_fields::VOICE),
        persona_hole: field(entity_fields::PERSONA_HOLE),
        name: entity.label,
        instructions,
        skills: references.skills,
        connectors: references.connectors,
        models: references.models,
        seat: references.seat,
        bound: references.bound,
        dials: references.dials,
    };
    Ok(Content::of_text((fields, labels)))
}

/// The row beside a version's entity: who saved it and when, whichever kind it is of.
pub(super) fn form(reads: &Reads<'_>, made: &VersionRef) -> Result<FormRow, Refusal> {
    let row = reads.row(&form_key(made));
    stored(&row.ok_or_else(|| no_such_definition(&made.definition))?)
}

/// What an admission shows and names its agent by: the hash of a version's fields, in the bytes they always had, with the
/// labels of its models behind them where it has any.
pub(super) fn digest(fields: &DefinitionWithEntries) -> ContentHash {
    ContentHash::of(&encoded(fields))
}

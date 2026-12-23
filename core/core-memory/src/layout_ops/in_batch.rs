//! One save of a laid-out document written FROM a row the same act puts (row agent-saves-a-document-version): the
//! operations of a version name the row that stands for that version, which no act has written yet, so an erase of that
//! row reaches exactly them. Beside [`super::edit_layout`]: the same operations, the same one index entry, and the
//! sources read as `crate::source_in_batch` reads them for a plain row.

use super::line::Lines;
use super::{cut, declared};
use crate::body_moves::{IsShown, SideRows, entity_in, not_shown};
use crate::index::Upkeep;
use crate::lineage::{lineage_for, lineage_read_with_bands};
use crate::moves::document_entity;
use crate::shapes::{Source, WriteContext, entity_key};
use crate::source_in_batch::{SeesReading, read_in_batch};
use crate::text_ops::{Written, missing, scanned_once};
use crate::words;
use core_base::register::{Name, Refusal};
use core_rows::document::{DocumentId, Version};
use core_rows::layout::LayoutChange;
use core_rows::memory::LayoutOn;
use core_rows::scope::Place;
use core_rows::store::{Batch, KindDecl, RowKey, View};

/// What the door judges of its reader for one save, as it hands it to the moves of `crate::source_in_batch` one by one.
pub struct InBatch<'a> {
    pub side: SideRows<'a>,
    pub shown: IsShown<'a>,
    pub could_see: &'a dyn Fn(Option<&Name>, &Place) -> bool,
    pub sees_reading: SeesReading<'a>,
    /// True for a kind whose rows, put by the batch, the act may write from.
    pub own_kind: &'a dyn Fn(&Name) -> bool,
}

/// `changes` made on `on` in one batch, each operation written from `written_from`, which `batch` puts or `judged.shown`
/// gives (see `MemoryCalls::edit_layout_in_batch`). The answer holds the rows of this move alone.
#[allow(clippy::too_many_arguments)]
pub fn edit_layout_in_batch(
    view: &dyn View,
    judged: &InBatch<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    on: LayoutOn,
    changes: Vec<LayoutChange>,
    source: Source,
    written_from: &[RowKey],
    batch: &Batch,
) -> Result<(DocumentId, Version, Batch), Refusal> {
    crate::belief::source_fits_writer(cx.writer.class, source)?;
    let layout = declared(kind)?;
    // A new entity is drafted first, and all that follows reads it as it will stand. Its own index entry is used only
    // where nothing is laid out: every other is written once, below, with the words of the document.
    let mut own_entry = Upkeep::new(view);
    let (document, at, put) = match on {
        LayoutOn::Line(document, at) => (document, at, Batch::new()),
        LayoutOn::New(new) => {
            if new.document.is_some() {
                return Err(Refusal::new(
                    words::WRONG_SHAPE,
                    "an entity laid out as it is put says all its words in its blocks",
                ));
            }
            let (id, put) = entity_in(
                view,
                judged.side,
                &mut own_entry,
                judged.shown,
                judged.could_see,
                kind,
                cx,
                new,
                &|from| lineage_for(view, from),
            )?;
            if view.get(&entity_key(id)).is_some() {
                return Err(Refusal::new(
                    words::ROW_EXISTS,
                    "the entity stands already: save it at the version it stands at",
                ));
            }
            (DocumentId::head(id), Version::default(), put)
        }
    };
    let entity = document.entity;
    let key = entity_key(entity);
    let (reading, in_batch, plain) = read_in_batch(
        view,
        judged.side,
        judged.shown,
        judged.sees_reading,
        judged.own_kind,
        cx,
        &key,
        written_from,
        batch,
    )?;
    let given = |source: &RowKey| in_batch.contains(source) || (judged.shown)(source);
    if !written_from.iter().all(given) {
        return Err(not_shown());
    }
    let lineage = lineage_read_with_bands(&reading, written_from, &plain)?;
    let stands = Written::stamped(view, &put, cx.writer.id, cx.at);
    let (row, body) = document_entity(&stands, kind, entity)?;
    let once = &scanned_once(&stands, entity);
    let lines = Lines::of(once, entity, layout)?;
    let start = lines.start(document, &at).ok_or_else(missing)?;
    let mut making = cut::Making::new(&lines, cx, source, document, start);
    let characters = || crate::text_ops::read_at(once, document, None).map(|text| text.places);
    making.changes(changes, &characters)?;
    let (version, made) = making.finish(&at);
    let of = (&row, &body);
    let saved = cut::written(once, kind, cx, entity, of, Some(&lines), &made, &lineage);
    let nothing_laid_out = saved.wants.is_empty() && !put.wants.is_empty();
    let entry = if nothing_laid_out {
        own_entry.finish()
    } else {
        Batch::new()
    };
    Ok((document, version, put.and(saved).and(entry)))
}

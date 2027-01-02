//! The chunks of a document: its text cut at its headings and blank lines into pieces a search finds one by one,
//! each a row of its own (`import.chunk`: words and a vector).
//!
//! A chunk is named by its words: `{hash of its text}:{occurrence}` (its segment). So the chunk a new version of a
//! document shares with the one before is THE SAME ROW: its text is not written again, and what the index holds of
//! that text stands. Only the chunks whose words changed are born, and the ones no longer in the text are archived,
//! never erased. Which chunks a version holds, and in which order, is the list in that version's `import.landed`
//! row: the segment is looked up THERE. The row's own id is made from its item, the batch that first landed it and
//! its place in that version, never from its words (Memory's rule of ids: an erase must leave no fingerprint of
//! what it took).
//!
//! A chunk a new version keeps is put again with that version as one more of its sources: it is read where every
//! version that held it is read, and the erase of ANY of them takes it. So no erase of a document leaves a chunk
//! of its words behind.

use super::adapters::Given;
use super::{Act, ChunkRow, document_key, source_key};
use crate::kinds;
use crate::normalized::{bounded_pieces, content_hash_hex};
use crate::note_markdown::split_frontmatter;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{
    EntityBody, EntityId, KIND_LINEAGE, NewEntity, Source, TABLE_ENTITY, WriteContext,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, RowKey, Want};
use std::collections::{BTreeMap, BTreeSet};

/// The most bytes of text one chunk carries. A document's segments are cut at 64 KiB, which is a page: a vector
/// of that many words says little. 8 KiB is a section a reader takes in at once.
pub const CHUNK_MAX_BYTES: usize = 8 * 1024;
/// A ceiling in code on the chunks of one document (with `note_bytes` unset a page may be any length).
pub const CHUNKS_CEILING: usize = 1 << 16;

/// The fields of a chunk's Entity.
pub(crate) const FIELD_DOCUMENT: &str = "import.document";
pub(crate) const FIELD_SOURCE: &str = "import.source";
pub(crate) const FIELD_SEGMENT: &str = "import.segment";
pub(crate) const FIELD_ORDER: &str = "import.order";
pub(crate) const FIELD_HEADING: &str = "import.heading";
pub(crate) const FIELD_TAGS: &str = "import.tags";
pub(crate) const FIELD_PROJECT: &str = "import.project";
pub(crate) const FIELD_TYPE: &str = "type";
pub(crate) const FORM_CHUNK: &str = "chunk";

/// One chunk of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub text: String,
    /// The heading it stands under, as written (without its `#`); empty before the first heading.
    pub heading: String,
    /// `{hash of its text}:{occurrence}`; a unit longer than a chunk is pieces of the same kind.
    pub segment: String,
    pub hash: ContentHash,
}

/// The words of a unit that opens a section: an ATX heading (`#` to `######`, then a space) on its first line.
pub(crate) fn heading_text(unit: &str) -> Option<&str> {
    let line = unit.lines().next()?;
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent.min(3)..];
    let marks = rest.len() - rest.trim_start_matches('#').len();
    let after = &rest[marks..];
    ((1..=6).contains(&marks) && (after.is_empty() || after.starts_with([' ', '\t'])))
        .then(|| after.trim().trim_end_matches('#').trim_end())
}

/// A text cut into chunks of at most [`CHUNK_MAX_BYTES`]. A note's front matter is no chunk (it is the document's
/// fields). A heading opens a chunk, and the blocks under it join it while they fit; a block longer than a chunk
/// becomes pieces, each ending at a line or a word where it can. The same words under the same heading name the
/// same chunk in every version.
pub(crate) fn semantic_chunks(text: &str) -> Vec<Chunk> {
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let (_, body) = split_frontmatter(&text);
    let mut cut: Vec<(String, String)> = Vec::new();
    let (mut heading, mut under, mut current) = (String::new(), String::new(), String::new());
    // `bare`: the chunk being made holds headings alone so far (a heading right under a heading joins it).
    let (mut bare, mut fenced) = (true, false);
    fn flush(cut: &mut Vec<(String, String)>, under: &str, current: &mut String) {
        if !current.trim().is_empty() {
            cut.push((under.to_owned(), std::mem::take(current)));
        }
        current.clear();
    }
    for unit in body.split("\n\n").filter(|unit| !unit.trim().is_empty()) {
        let unit = unit.trim_matches('\n');
        let opened = (!fenced).then(|| heading_text(unit)).flatten();
        let only_headings = !fenced && unit.lines().all(|line| heading_text(line).is_some());
        if let Some(words) = opened {
            heading = words.to_owned();
        }
        let fences = unit.lines().filter(|line| {
            let line = line.trim_start();
            line.starts_with("```") || line.starts_with("~~~")
        });
        let toggles = fences.count() % 2 == 1;
        if (opened.is_some() && !bare) || current.len() + 2 + unit.len() > CHUNK_MAX_BYTES {
            flush(&mut cut, &under, &mut current);
            bare = true;
        }
        if unit.len() > CHUNK_MAX_BYTES {
            flush(&mut cut, &under, &mut current);
            for piece in bounded_pieces(unit, CHUNK_MAX_BYTES) {
                cut.push((heading.clone(), piece.to_owned()));
            }
            bare = true;
        } else {
            if current.is_empty() || opened.is_some() {
                under = heading.clone();
            }
            if !current.is_empty() {
                current.push_str("\n\n");
            }
            current.push_str(unit);
            bare &= only_headings;
        }
        fenced ^= toggles;
    }
    flush(&mut cut, &under, &mut current);
    let mut occurrences: BTreeMap<String, usize> = BTreeMap::new();
    cut.truncate(CHUNKS_CEILING);
    cut.into_iter()
        .map(|(heading, text)| {
            let digest = content_hash_hex(text.as_bytes());
            let occurrence = occurrences.entry(digest.clone()).or_insert(0);
            let segment = format!("{digest}:{occurrence}");
            *occurrence += 1;
            Chunk {
                hash: ContentHash::of(text.as_bytes()),
                heading,
                segment,
                text,
            }
        })
        .collect()
}

pub(crate) fn chunk_key(chunk: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, chunk)
}

/// What makes a chunk one of its own: its item, the batch that first landed it and its place among that
/// version's chunks. Never its words or a hash of them, and never its document: the next version of the document
/// holds the same chunk where its words stand unchanged. (The prefix is shorter than the shortest content Memory
/// looks for inside an origin, as the document's is.)
fn origin_of(item: Id, born: Id, ordinal: u32) -> Vec<u8> {
    [
        b"chunk/".as_slice(),
        &item.to_stored(),
        &born.to_stored(),
        &ordinal.to_be_bytes(),
    ]
    .concat()
}

fn stands(act: &Act, chunk: Id) -> bool {
    act.view
        .get(&chunk_key(chunk))
        .is_some_and(|row| row.kind == kinds::CHUNK)
}

/// The chunks that stand go from `from` to `to`: what only `from` holds is archived, and every chunk of `to` that is
/// in the archive comes back, also one `from` holds too (a retraction archived them all). A chunk an erase took
/// stays gone.
pub(super) fn move_chunks(
    act: &Act,
    writer: &WriteContext,
    from: &[ChunkRow],
    to: &[ChunkRow],
) -> Batch {
    let ids = |rows: &[ChunkRow]| rows.iter().map(|row| row.chunk).collect::<BTreeSet<Id>>();
    let (before, after) = (ids(from), ids(to));
    let mut batch = Batch::new();
    for chunk in before
        .difference(&after)
        .filter(|chunk| stands(act, **chunk))
    {
        if let Ok(archived) = act
            .core
            .memory()
            .archive(act.view, writer, &chunk_key(*chunk))
        {
            batch = batch.and(archived);
        }
    }
    for chunk in after.iter().filter(|chunk| !stands(act, **chunk)) {
        if let Ok(restored) = act
            .core
            .memory()
            .restore(act.view, writer, &chunk_key(*chunk))
        {
            batch = batch.and(restored);
        }
    }
    batch
}

/// What a chunk's lineage reads of the batch that puts its document: the document's row and that row's lineage,
/// never its text (a long page would be handed once for each of its chunks).
fn document_put(put: &Batch) -> Batch {
    let kept = put.wants.iter().filter(|want| {
        matches!(want, Want::Put(draft) if draft.key.table == TABLE_ENTITY || draft.key.table == KIND_LINEAGE)
    });
    kept.cloned().fold(Batch::new(), |batch, want| match want {
        Want::Put(draft) => batch.put(draft),
        _ => batch,
    })
}

/// The chunks of the document `put` puts (an Entity `document` of `item`, in that batch, by the batch `batch`), with
/// the batch that makes them stand. A chunk of `previous` that stands and whose words the text still holds is the
/// same row, put again with this document as one more source (its fields say the version it is of now); a chunk
/// whose words are new is born from the document and its source; the chunks of `previous` the text no longer holds
/// are archived.
#[allow(clippy::too_many_arguments)]
pub(super) fn put_chunks(
    act: &Act,
    writer: &WriteContext,
    source: Id,
    item: Id,
    document: Id,
    batch_id: Id,
    given: &Given,
    put: &Batch,
    previous: &[ChunkRow],
) -> Result<(Vec<ChunkRow>, Batch), Refusal> {
    let kind = act.kind(&kinds::CHUNK);
    let memory = act.core.memory();
    let put = &document_put(put);
    let mut batch = Batch::new();
    let mut rows = Vec::new();
    let kept: BTreeMap<&str, &ChunkRow> = previous
        .iter()
        .filter(|row| stands(act, row.chunk))
        .map(|row| (row.segment.as_str(), row))
        .collect();
    let tags = (!given.tags.is_empty())
        .then(|| serde_json::to_string(&given.tags).expect("tags encode: plain data"));
    for (order, chunk) in semantic_chunks(&given.text).into_iter().enumerate() {
        let (born, ordinal) = kept
            .get(chunk.segment.as_str())
            .map_or((batch_id, order as u32), |row| (row.born, row.ordinal));
        let label = if chunk.heading.is_empty() {
            given.title.clone()
        } else {
            chunk.heading.clone()
        };
        let mut fields: BTreeMap<String, String> = [
            (super::run::FIELD_FORM, FORM_CHUNK.to_owned()),
            (FIELD_DOCUMENT, hex::encode(&document.to_stored())),
            (super::run::FIELD_ITEM, hex::encode(&item.to_stored())),
            (FIELD_SOURCE, hex::encode(&source.to_stored())),
            (FIELD_SEGMENT, chunk.segment.clone()),
            (FIELD_ORDER, order.to_string()),
            (FIELD_HEADING, chunk.heading),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        for (name, value) in [
            (FIELD_TAGS, tags.as_ref()),
            (FIELD_PROJECT, given.project.as_ref()),
            (FIELD_TYPE, given.note_type.as_ref()),
        ] {
            if let Some(value) = value {
                fields.insert(name.to_owned(), value.clone());
            }
        }
        let new = NewEntity {
            origin: origin_of(item, born, ordinal),
            place: act.place,
            label,
            fields,
            level: level::PRIVATE,
            document: Some(chunk.text),
            source: Source::Imported,
            // Read where its document is read, and gone with its document's erase or its source's. A chunk put
            // again keeps the sources it had: every version that held it.
            written_from: vec![source_key(source), document_key(document)],
        };
        match memory.put_entity_in_batch(act.view, kind, writer, new, put) {
            Ok((EntityId(id), written)) => {
                batch = batch.and(written);
                rows.push(ChunkRow {
                    segment: chunk.segment,
                    hash: chunk.hash,
                    chunk: id,
                    born,
                    ordinal,
                });
            }
            // An erase closed the chunk's key: its words do not come back under it.
            Err(refusal) if super::run::PASSED_OVER.contains(&refusal.word.as_str()) => {}
            Err(refusal) => return Err(refusal),
        }
    }
    let left = move_chunks(act, writer, previous, &keep_standing(previous, &rows));
    Ok((rows, batch.and(left)))
}

/// `previous` cut to what `rows` holds too, then `rows`: the move from `previous` to it archives what left and
/// restores nothing (the chunks of `rows` stand or are put by the same batch).
fn keep_standing(previous: &[ChunkRow], rows: &[ChunkRow]) -> Vec<ChunkRow> {
    let kept: BTreeSet<Id> = rows.iter().map(|row| row.chunk).collect();
    previous
        .iter()
        .filter(|row| kept.contains(&row.chunk))
        .cloned()
        .collect()
}

/// A chunk's Entity as this act's view gives it, inside the call's place.
pub(super) fn chunk_body(act: &Act, chunk: Id) -> Option<EntityBody> {
    act.view
        .get(&chunk_key(chunk))
        .filter(|row| row.kind == kinds::CHUNK && row.place.is_inside(&act.place))
        .and_then(|row| row.read::<EntityBody>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<(String, String)> {
        semantic_chunks(text)
            .into_iter()
            .map(|chunk| (chunk.heading, chunk.text))
            .collect()
    }

    fn pair(heading: &str, text: &str) -> (String, String) {
        (heading.to_owned(), text.to_owned())
    }

    #[test]
    fn a_heading_opens_a_chunk_that_carries_its_words() {
        let text = concat!(
            "---\n",
            "title: Tides\n",
            "tags: [harbour]\n",
            "---\n",
            "Before any heading.\n\n",
            "# Tides\n\n",
            "The table hangs by the door.\n\n",
            "High water at six.\n\n",
            "## Boats ##\n\n",
            "The skiff is moored.\n",
        );
        assert_eq!(
            texts(text),
            [
                pair("", "Before any heading."),
                pair(
                    "Tides",
                    "# Tides\n\nThe table hangs by the door.\n\nHigh water at six."
                ),
                pair("Boats", "## Boats ##\n\nThe skiff is moored."),
            ]
        );
        assert_eq!(heading_text("#hashtag"), None);
        assert_eq!(heading_text("####### seven"), None);
        assert_eq!(
            heading_text("   ### Three spaces in"),
            Some("Three spaces in")
        );
        assert_eq!(heading_text("#"), Some(""));
    }

    #[test]
    fn a_heading_right_under_a_heading_joins_it_and_a_fenced_hash_opens_nothing() {
        let text = concat!(
            "# Harbour\n\n",
            "## Tides\n\n",
            "High water at six.\n\n",
            "```sh\n",
            "# not a heading\n\n",
            "# nor this\n",
            "```\n\n",
            "After the fence.\n",
        );
        assert_eq!(
            texts(text),
            [pair(
                "Tides",
                "# Harbour\n\n## Tides\n\nHigh water at six.\n\n```sh\n# not a heading\n\n# nor this\n```\n\nAfter the fence."
            )]
        );
    }

    #[test]
    fn a_long_section_is_cut_at_its_blocks_and_a_long_block_into_pieces_that_join_back() {
        let block = "word ".repeat(CHUNK_MAX_BYTES / 10);
        let section = format!("# Long\n\n{}", vec![block.trim_end(); 30].join("\n\n"));
        let chunks = semantic_chunks(&section);
        assert!(chunks.len() > 2);
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.text.len() <= CHUNK_MAX_BYTES && chunk.heading == "Long")
        );
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| chunk.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
            section
        );

        let long = "word ".repeat(CHUNK_MAX_BYTES);
        let pieces = semantic_chunks(&long);
        assert!(
            pieces.len() > 4
                && pieces
                    .iter()
                    .all(|piece| piece.text.len() <= CHUNK_MAX_BYTES)
        );
        assert_eq!(
            pieces
                .iter()
                .map(|piece| piece.text.as_str())
                .collect::<String>(),
            long.trim_end_matches('\n')
        );
    }

    #[test]
    fn a_chunk_is_named_by_its_words_so_an_edit_elsewhere_keeps_it() {
        let before =
            semantic_chunks("# A\n\nSame words.\n\n# B\n\nOld words.\n\n# A\n\nSame words.\n");
        let after = semantic_chunks(
            "# New first\n\nAdded.\n\n# A\n\nSame words.\n\n# B\n\nNew words.\n\n# A\n\nSame words.\n",
        );
        let named = |chunks: &[Chunk], n: usize| chunks[n].segment.clone();
        assert_eq!(
            named(&before, 0),
            named(&after, 1),
            "the unchanged chunk keeps its name"
        );
        assert_eq!(
            named(&before, 2),
            named(&after, 3),
            "and so does its second occurrence"
        );
        assert_ne!(
            named(&before, 0),
            named(&before, 2),
            "two chunks of the same words are two occurrences"
        );
        assert!(named(&before, 0).ends_with(":0") && named(&before, 2).ends_with(":1"));
        assert_ne!(
            named(&before, 1),
            named(&after, 2),
            "changed words are a new chunk"
        );
        assert_eq!(before[0].hash, ContentHash::of(b"# A\n\nSame words."));
        assert_eq!(
            semantic_chunks("\u{feff}# A\r\n\r\nSame words.\r\n"),
            semantic_chunks("# A\n\nSame words.\n"),
            "a byte-order mark and CRLF change no name"
        );
        assert!(
            semantic_chunks(" \n\n \n").is_empty()
                && semantic_chunks("---\ntitle: x\n---\n").is_empty()
        );
    }
}

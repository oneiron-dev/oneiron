//! The reads: sources, batches, items, a document with the stable ids of its segments, the turns of a history, and
//! the check of an archive. Every read is cut to the call's place; the view decides what the reader is given.

use super::chunk::{self, FIELD_HEADING, FIELD_PROJECT, FIELD_TAGS, FIELD_TYPE};
use super::run::{
    FIELD_FORM, FIELD_ITEM, FIELD_ORIGINAL, FIELD_ORIGINAL_LEN, FORM_LEAN_MODULE, FORM_TURNS,
};
use super::{Act, BatchRow, SourceRow, adapters, document_key, done, refuse};
use crate::forms::{
    ArchiveChecked, BatchSeen, ChunkSeen, ChunksSeen, DocumentSeen, FoundCall, ItemSeen, ItemState,
    OkfWritten, Pair, PairsSeen, Read, ReadAnswer, SegmentSeen, SourceSeen, Turn, TurnsSeen,
    UploadNamed, VersionSeen, VersionsSeen,
};
use crate::normalized::{cut_lean_module, docs_extraction_id, docs_semantic_segments};
use crate::okf_form::{OkfRow, bundle_zip};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{
    MessageBody, SessionBody, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody,
};
use core_pack_api::rows::memory::{
    ClaimBody, EdgeBody, EntityBody, EntityId, Filter, RecordBody, Seen, TABLE_CLAIM, TABLE_EDGE,
    TABLE_ENTITY, TABLE_RECORD, claim_of_key,
};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Row, RowKey};
use std::collections::BTreeMap;

/// A document's Entity as this act's view gives it, inside the call's place; one out of reach is not there.
fn document(act: &Act, id: Id) -> Result<(Row, EntityBody), Refusal> {
    let found = act
        .view
        .get(&document_key(id))
        .filter(|row| row.kind == kinds::DOCUMENT && row.place.is_inside(&act.place));
    match found.and_then(|row| Some((row.read::<EntityBody>()?, row))) {
        Some((body, row)) => Ok((row, body)),
        None => refuse(
            words::NO_SUCH_DOCUMENT,
            "no document with that id at this place",
        ),
    }
}

/// The tags an Entity of the pack's carries (`import.tags`: a JSON list).
pub(super) fn tags_of(body: &EntityBody) -> Vec<String> {
    let tags = body.fields.get(FIELD_TAGS);
    tags.and_then(|tags| serde_json::from_str(tags).ok())
        .unwrap_or_default()
}

/// A document landed from turns, with the stored form of its newest version's turns (its original's bytes).
pub(super) fn stored_of(act: &Act, id: Id) -> Result<(Row, EntityBody, Vec<u8>), Refusal> {
    let (row, body) = document(act, id)?;
    let original = (body
        .fields
        .get(FIELD_FORM)
        .is_some_and(|form| form == FORM_TURNS))
    .then(|| {
        Some((
            hex::decode::<32>(body.fields.get(FIELD_ORIGINAL)?)?,
            body.fields.get(FIELD_ORIGINAL_LEN)?.parse::<u64>().ok()?,
        ))
    })
    .flatten();
    let Some((hash, len)) = original else {
        return refuse(
            words::NO_SUCH_DOCUMENT,
            "that document was not landed from turns",
        );
    };
    let bytes = act.core.read_blob(
        act.view,
        &document_key(id),
        &BlobHash(hash),
        ByteRange { from: 0, len },
    )?;
    Ok((row, body, bytes))
}

/// The turns of a document landed from turns, each with its segment id and the model its side list states.
fn turns(act: &Act, id: Id) -> Result<(Row, Vec<Turn>), Refusal> {
    let (row, body, bytes) = stored_of(act, id)?;
    let stored = adapters::stored_turns(&bytes)?;
    let page = body
        .fields
        .get(FIELD_ITEM)
        .cloned()
        .unwrap_or_else(|| hex::encode(&id.to_stored()));
    let models = act
        .landed(id)
        .map(|landed| landed.models)
        .unwrap_or_default();
    Ok((row, adapters::restore_turns(stored, &page, models)))
}

/// A slash command the owner typed with its arguments (`/model <name>`, `/compact <words>`), which a history's
/// decoder lands as an owner's turn (`history/claude_code.rs`, `typed_command`): no answer to a reply, so an exchange
/// passes over it. A path (`/etc/hosts is wrong`) is words.
fn typed_command(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or("");
    first.len() > 1
        && first.starts_with('/')
        && first[1..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_:".contains(c))
}

/// The exchanges of a history: an owner's turn (`user`), the person's reply (the last `assistant` turn before the
/// owner speaks again) and the owner's next turn. A turn of anyone else (a delegating agent, a member) ends an
/// exchange without a next turn: the person's reply was not answered by the owner.
fn pairs(turns: &[Turn]) -> Vec<Pair> {
    let (mut pairs, mut asked, mut said): (Vec<Pair>, Option<&Turn>, Option<&Turn>) =
        (Vec::new(), None, None);
    let pair = |asked: &Turn, said: &Turn, next: Option<&Turn>| Pair {
        asked: asked.segment.clone(),
        said: said.segment.clone(),
        next: next.map(|next| next.segment.clone()),
        model: said.model.clone(),
    };
    for turn in turns {
        match turn.speaker.as_str() {
            "user" if typed_command(&turn.text) => {}
            "user" => {
                pairs.extend(
                    asked
                        .zip(said)
                        .map(|(asked, said)| pair(asked, said, Some(turn))),
                );
                (asked, said) = (Some(turn), None);
            }
            "assistant" => said = asked.map(|_| turn),
            _ => {
                pairs.extend(asked.zip(said).map(|(asked, said)| pair(asked, said, None)));
                (asked, said) = (None, None);
            }
        }
    }
    pairs.extend(asked.zip(said).map(|(asked, said)| pair(asked, said, None)));
    pairs
}

/// `import.read`.
pub(crate) fn read(act: &Act, args: Read) -> Result<Answer, Refusal> {
    let by_id = |rest: &[u8]| Id::from_stored(rest);
    let answer = match args {
        Read::Sources => ReadAnswer::Sources(
            act.own_under::<SourceRow>(&kinds::SOURCE, &[])
                .into_iter()
                .filter_map(|(key, row)| {
                    Some(SourceSeen {
                        source: by_id(&key)?,
                        adapter: row.adapter,
                        standing: row.standing,
                        state: row.state,
                    })
                })
                .collect(),
        ),
        Read::Batches { source } => ReadAnswer::Batches(
            act.own_under::<BatchRow>(&kinds::BATCH, &[])
                .into_iter()
                .filter(|(_, row)| source.is_none_or(|source| row.source == source))
                .filter_map(|(key, row)| {
                    Some(BatchSeen {
                        batch: by_id(&key)?,
                        source: row.source,
                        by: row.by,
                        at: row.at,
                        counts: row.counts,
                        complete: row.complete,
                        state: row.state,
                    })
                })
                .collect(),
        ),
        Read::Items { batch } => {
            let Some(stated) = act.own::<BatchRow>(&RowKey::by_id(kinds::BATCH, batch)) else {
                return refuse(words::NO_SUCH_BATCH, "no batch with that id at this place");
            };
            // The row an item became is named only while this reader's view gives it.
            let given = |document: Id| Some(document).filter(|id| act.stands(*id));
            let mut items = Vec::new();
            for (item, row) in act.ledger(stated.source) {
                if row.batch == batch {
                    // The batch wrote the item's row last: its state now.
                    items.push(ItemSeen {
                        item,
                        document: given(row.document),
                        state: row.state,
                        retracted_at: row.retracted_at,
                        gone_hash: row.gone_hash.map(|hash| hash.0),
                        sha256: act.landed(row.document).and_then(|landed| landed.sha256),
                    });
                } else if let Some(earlier) = row
                    .chain()
                    .into_iter()
                    .rev()
                    .find(|earlier| earlier.batch == batch)
                {
                    // An earlier batch of the item's: it stays the batch's item, so that the batch's counts match
                    // what it names. A later retraction put the same document away; a later version superseded it.
                    let retracted =
                        earlier.document == row.document && row.state == ItemState::Retracted;
                    items.push(ItemSeen {
                        item,
                        document: given(earlier.document),
                        state: if retracted {
                            ItemState::Retracted
                        } else {
                            ItemState::Superseded
                        },
                        retracted_at: row.retracted_at.filter(|_| retracted),
                        gone_hash: row.gone_hash.filter(|_| retracted).map(|hash| hash.0),
                        sha256: act
                            .landed(earlier.document)
                            .and_then(|landed| landed.sha256),
                    });
                }
            }
            ReadAnswer::Items(items)
        }
        Read::Document { document: id } => {
            let (row, body) = document(act, id)?;
            let Some(text) = act.core.memory().read_document(act.view, EntityId(id)) else {
                return refuse(words::NO_SUCH_DOCUMENT, "the document's text does not read");
            };
            // The stable part of a segment's id is the ITEM, not this version's document: an unchanged segment keeps
            // its id when another part of the page changes (old `ingest/docs_import.rs`: corpus, page, block).
            let page = body
                .fields
                .get(FIELD_ITEM)
                .cloned()
                .unwrap_or_else(|| hex::encode(&id.to_stored()));
            let form = body.fields.get(FIELD_FORM).map(String::as_str);
            let segments = if form == Some(FORM_LEAN_MODULE) {
                cut_lean_module("import", &page, &text)
                    .map_err(|_| {
                        Refusal::new(words::EXPORT_UNREADABLE, "cannot cut Lean declarations")
                    })?
                    .into_iter()
                    .map(|part| SegmentSeen {
                        id: part.decl_id,
                        heading: format!("{} {}", part.kind, part.qualified_name),
                        text: part.source_slice,
                    })
                    .collect()
            } else {
                docs_semantic_segments(&text)
                    .into_iter()
                    .map(|segment| SegmentSeen {
                        id: docs_extraction_id("import", &page, &segment.block),
                        heading: segment.heading,
                        text: segment.text,
                    })
                    .collect()
            };
            ReadAnswer::Document(DocumentSeen {
                document: id,
                of_turns: form == Some(FORM_TURNS),
                tags: tags_of(&body),
                project: body.fields.get(FIELD_PROJECT).cloned(),
                note_type: body.fields.get(FIELD_TYPE).cloned(),
                title: body.label,
                text,
                segments,
                imported_by: row.stamp.who,
                imported_at: row.stamp.when,
            })
        }
        // The chunks of the version that stands, in its order: the list is the landed row's, each chunk its own row.
        Read::Chunks { document: id } => {
            document(act, id)?;
            let listed = act.landed(id).map_or_else(Vec::new, |landed| landed.chunks);
            let chunks = listed.into_iter().zip(0u32..).filter_map(|(row, order)| {
                let body = chunk::chunk_body(act, row.chunk)?;
                let text = act
                    .core
                    .memory()
                    .read_document(act.view, EntityId(row.chunk))?;
                Some(ChunkSeen {
                    chunk: row.chunk,
                    document: id,
                    segment: row.segment,
                    heading: body.fields.get(FIELD_HEADING).cloned().unwrap_or_default(),
                    text,
                    order,
                })
            });
            ReadAnswer::Chunks(ChunksSeen {
                document: id,
                chunks: chunks.collect(),
            })
        }
        Read::Found { document: id } => {
            document(act, id)?;
            let under = [id.to_stored().as_slice(), super::FOUND_UNDER].concat();
            let found = act.own_under::<super::FoundRow>(&kinds::FOUND_CALL, &under);
            ReadAnswer::Found(
                found
                    .into_iter()
                    .map(|(_, row)| FoundCall {
                        turn: row.turn,
                        tool: row.tool,
                    })
                    .collect(),
            )
        }
        Read::Turns { document: id } => {
            let (row, turns) = turns(act, id)?;
            ReadAnswer::Turns(TurnsSeen {
                document: id,
                turns,
                imported_by: row.stamp.who,
                imported_at: row.stamp.when,
            })
        }
        Read::Pairs { document: id } => ReadAnswer::Pairs(PairsSeen {
            document: id,
            pairs: pairs(&turns(act, id)?.1),
        }),
        Read::Versions { document: id } => {
            let count = turns(act, id)?.1.len() as u32;
            let kept = act
                .landed(id)
                .map(|landed| landed.versions)
                .unwrap_or_default();
            // A document landed before versions were kept is its first version.
            let versions = if kept.is_empty() {
                vec![VersionSeen {
                    version: 1,
                    batch: None,
                    turns: count,
                }]
            } else {
                kept.into_iter()
                    .zip(1..)
                    .map(|(kept, version)| VersionSeen {
                        version,
                        batch: Some(kept.batch),
                        turns: kept.turns,
                    })
                    .collect()
            };
            ReadAnswer::Versions(VersionsSeen {
                document: id,
                versions,
            })
        }
    };
    done(&answer, Batch::new())
}

/// `import.archive.check`: the check of an uploaded archive before a byte of it is inflated.
pub(crate) fn archive_check(act: &Act, args: UploadNamed) -> Result<Answer, Refusal> {
    let (_, bytes) = act.upload_bytes(args.upload)?;
    let checked = adapters::checked(&bytes, act.archive_entries())?;
    let entries = checked
        .entries()
        .iter()
        .filter(|entry| !entry.directory)
        .count() as u32;
    done(
        &ArchiveChecked {
            entries,
            skipped: checked.skipped().len() as u32,
        },
        Batch::new(),
    )
}

/// A ceiling in code on the rows of one table of Memory's that one bundle holds.
pub const OKF_ROWS_CEILING: usize = 100_000;

/// `import.okf.write`: what the caller's view gives at the call's place, as an Open Knowledge Format bundle in one
/// zip. Each entity (with its document), record, claim, session, turn and message is one concept. An edge
/// links from its entity; a claim links to its subject and cites the rows it was written from.
pub(crate) fn okf_write(act: &Act) -> Result<Answer, Refusal> {
    let filter = Filter {
        inside: Some(act.place),
        ..Filter::default()
    };
    let rows_of = |table: &Name| -> Result<Vec<Seen>, Refusal> {
        let rows = act
            .core
            .memory()
            .read_rows(act.view, table, &filter, OKF_ROWS_CEILING + 1);
        if rows.len() > OKF_ROWS_CEILING {
            return refuse(
                words::OVER_CEILING,
                format!("one bundle holds at most {OKF_ROWS_CEILING} rows of {table}"),
            );
        }
        Ok(rows)
    };
    let row_of = |seen: &Seen, id: Id| OkfRow {
        kind: seen.row.kind.as_str().to_owned(),
        id: id.to_hex(),
        learned_at_s: seen.row.stamp.when.0 / 1000,
        ..OkfRow::default()
    };
    let mut links: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for edge in rows_of(&TABLE_EDGE)?
        .iter()
        .filter_map(|seen| seen.row.read::<EdgeBody>())
    {
        links
            .entry(edge.from.0.to_hex())
            .or_default()
            .push((edge.relation.as_str().replace('_', " "), edge.to.0.to_hex()));
    }
    let mut rows = Vec::new();
    for seen in rows_of(&TABLE_ENTITY)? {
        // A page is in the bundle once, as its document: its chunks are the same words again.
        if seen.row.kind == kinds::CHUNK {
            continue;
        }
        let (Some(id), Some(body)) = (
            Id::from_stored(&seen.key.key),
            seen.row.read::<EntityBody>(),
        ) else {
            continue;
        };
        let row = row_of(&seen, id);
        rows.push(OkfRow {
            title: Some(body.label),
            text: act.core.memory().read_document(act.view, EntityId(id)),
            fields: body.fields.into_iter().collect(),
            links: links.remove(&row.id).unwrap_or_default(),
            ..row
        });
    }
    for seen in rows_of(&TABLE_RECORD)? {
        let (Some(id), Some(body)) = (
            Id::from_stored(&seen.key.key),
            seen.row.read::<RecordBody>(),
        ) else {
            continue;
        };
        rows.push(OkfRow {
            text: Some(body.text),
            fields: body.fields.into_iter().collect(),
            ..row_of(&seen, id)
        });
    }
    for seen in rows_of(&TABLE_CLAIM)? {
        let (Some((_, claim)), Some(body)) =
            (claim_of_key(&seen.key), seen.row.read::<ClaimBody>())
        else {
            continue;
        };
        // What the claim was written from, as far as the view shows it: the form's citations.
        let cited = act
            .core
            .memory()
            .sources_of(act.view, &seen.key)
            .map(|sources| sources.shown)
            .unwrap_or_default();
        let citations = cited
            .iter()
            .filter_map(|key| {
                claim_of_key(key)
                    .map(|(_, claim)| claim.0)
                    .or_else(|| Id::from_stored(&key.key))
            })
            .map(|id| id.to_hex())
            .collect();
        rows.push(OkfRow {
            title: Some(body.predicate.as_str().to_owned()),
            text: Some(body.value),
            links: vec![("about".to_owned(), body.subject.0.to_hex())],
            citations,
            ..row_of(&seen, claim.0)
        });
    }
    // The keeper's keys end in the row's own stored id, after its conversation and (for a
    // message) turn. Use only the public forms, never the keeper's opaque `kept` bytes.
    let kept_id = |seen: &Seen| Id::from_stored(seen.key.key.last_chunk::<33>()?);
    for seen in rows_of(&TABLE_SESSION)? {
        let (Some(id), Ok(body)) = (kept_id(&seen), seen.row.read_in_form::<SessionBody>()) else {
            continue;
        };
        let conversation = ("conversation".to_owned(), body.conversation.0.to_hex());
        rows.push(OkfRow {
            fields: vec![conversation.clone()],
            links: vec![conversation],
            ..row_of(&seen, id)
        });
    }
    for seen in rows_of(&TABLE_TURN)? {
        let (Some(id), Ok(body)) = (kept_id(&seen), seen.row.read_in_form::<TurnBody>()) else {
            continue;
        };
        let conversation = ("conversation".to_owned(), body.conversation.0.to_hex());
        let session = ("session".to_owned(), body.session.0.to_hex());
        rows.push(OkfRow {
            text: (!body.text.is_empty()).then_some(body.text),
            fields: vec![
                ("author".to_owned(), body.author.to_hex()),
                conversation.clone(),
                session.clone(),
            ],
            links: vec![conversation, session],
            ..row_of(&seen, id)
        });
    }
    for seen in rows_of(&TABLE_MESSAGE)? {
        let (Some(id), Ok(body)) = (kept_id(&seen), seen.row.read_in_form::<MessageBody>()) else {
            continue;
        };
        let turn = ("turn".to_owned(), body.turn.0.to_hex());
        rows.push(OkfRow {
            text: Some(body.text),
            fields: vec![
                turn.clone(),
                ("conversation".to_owned(), body.conversation.0.to_hex()),
                ("order".to_owned(), body.order.to_string()),
            ],
            links: vec![turn],
            ..row_of(&seen, id)
        });
    }
    let Some(bundle) = bundle_zip(&rows, act.cx.at.0 / 1000) else {
        return refuse(
            words::OVER_CEILING,
            "the bundle is past what one archive holds",
        );
    };
    done(
        &OkfWritten {
            concepts: rows.len() as u32,
            bundle,
        },
        Batch::new(),
    )
}

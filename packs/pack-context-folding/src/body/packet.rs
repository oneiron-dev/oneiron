//! `fold.packet.put`: what a fork wrote down to be kept in the next fold of one log, a Memory entity whose document
//! is the text and whose sources are the rows the fork read. An erase of one of them takes the packet's words. The
//! packet carries the highest band of those rows (`band_of_rows`); one SEALED row refuses it.

use super::seat_sources::{band_of_rows, memory_sources_for_lineage};
use super::{Call, output, unreadable};
use crate::forms::{PacketArgs, PacketPut, SourceIdentity};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriterClass, entity_id,
};
use core_pack_api::rows::store::{Draft, RowKey};

fn prefix(run: Id) -> Vec<u8> {
    [b"fold.packet/".as_slice(), &run.to_stored()].concat()
}

pub(super) struct Packet {
    pub source: SourceIdentity,
    pub band: u8,
    pub text: String,
}

/// The index names candidates only. Re-read each entity and its document in this act,
/// with no gap for an erased packet or for one of another reader's.
pub(super) fn visible(call: &Call<'_>, run: Id) -> Vec<Packet> {
    let memory = call.core.memory();
    call.view
        .scan(&kinds::PENDING, &prefix(run))
        .into_iter()
        .filter_map(|(origin, link)| {
            if link.kind != kinds::PENDING || !link.place.is_inside(&call.cx.place) {
                return None;
            }
            let id = entity_id(&kinds::PACKET, &origin);
            let key = RowKey::by_id(TABLE_ENTITY, id.0);
            let row = call.view.get(&key)?;
            if row.kind != kinds::PACKET || row.place != link.place {
                return None;
            }
            let sources = memory.sources_of(call.view, &key)?;
            if sources.not_shown != 0 || sources.shown.is_empty() {
                return None;
            }
            let band = band_of_rows(call, sources.shown.iter().chain([&key])).ok()?;
            Some(Packet {
                band,
                source: SourceIdentity {
                    key,
                    version: row.version(),
                },
                text: memory.read_document(call.view, id)?,
            })
        })
        .collect()
}

pub(crate) fn packet_put(call: &Call<'_>, args: PacketArgs) -> Result<Answer, Refusal> {
    if args.read.is_empty() {
        return Err(Refusal::new(
            words::SOURCE_GONE,
            "a packet names the rows it was written from; this one names none",
        ));
    }
    let band = band_of_rows(call, &args.read)?;
    let lineage = memory_sources_for_lineage(call, args.run, &args.read)?;
    let writer = call.writer();
    // A packet is one of its own by the run it is for and the act that wrote it: never by its words.
    let mut origin = prefix(args.run);
    origin.extend_from_slice(&call.cx.act.to_stored());
    // Memory hashes an entity's origin. Keep that origin under its run in the private
    // pending table, with the same source visibility and erasure, never a second text.
    let link = Draft::in_form(
        RowKey::new(kinds::PENDING, origin.clone()),
        kinds::PENDING,
        call.cx.place,
        &(),
    )
    .map_err(|_| unreadable("the packet link"))?;
    // A person's words are their own statement; an agent's, a model's derivation.
    let source = if writer.writer.class == WriterClass::Human {
        Source::UserStated
    } else {
        Source::Generated
    };
    let new = NewEntity {
        origin,
        place: call.cx.place,
        label: "fold packet".into(),
        fields: Default::default(),
        level: band,
        document: Some(args.text),
        source,
        written_from: lineage.clone(),
    };
    let (EntityId(id), batch) =
        call.core
            .memory()
            .put_entity(call.view, call.kind(&kinds::PACKET), &writer, new)?;
    let batch = batch.and(call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::PENDING),
        &writer,
        link,
        &lineage,
    )?);
    Ok(Answer {
        output: output(&PacketPut {
            key: RowKey::by_id(TABLE_ENTITY, id),
        }),
        batch,
        ..Answer::default()
    })
}

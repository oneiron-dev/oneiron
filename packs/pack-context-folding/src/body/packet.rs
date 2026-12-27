//! `fold.packet.put`: what a fork wrote down to be kept in the next fold of one log, a Memory entity whose document
//! is the text and whose sources are the rows the fork read. An erase of one of them takes the packet's words. The
//! packet carries the highest band of those rows (`band_of_rows`); one SEALED row refuses it.

use super::seat_sources::band_of_rows;
use super::{Call, output};
use crate::forms::{PacketArgs, PacketPut};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriterClass};
use core_pack_api::rows::store::RowKey;

pub(crate) fn packet_put(call: &Call<'_>, args: PacketArgs) -> Result<Answer, Refusal> {
    if args.read.is_empty() {
        return Err(Refusal::new(words::SOURCE_GONE, "a packet names the rows it was written from; this one names none"));
    }
    let band = band_of_rows(call, &args.read)?;
    let writer = call.writer();
    // A packet is one of its own by the run it is for and the act that wrote it: never by its words.
    let origin = [b"fold.packet/".as_slice(), &args.run.to_stored(), &call.cx.act.to_stored()].concat();
    // A person's words are their own statement; an agent's, a model's derivation.
    let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Generated };
    let new = NewEntity { origin, place: call.cx.place, label: "fold packet".into(), fields: Default::default(), level: band, document: Some(args.text), source, written_from: args.read };
    let (EntityId(id), batch) = call.core.memory().put_entity(call.view, call.kind(&kinds::PACKET), &writer, new)?;
    Ok(Answer { output: output(&PacketPut { key: RowKey::by_id(TABLE_ENTITY, id) }), batch, ..Answer::default() })
}

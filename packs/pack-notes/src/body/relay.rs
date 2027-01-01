//! A stop has one parent: a real plan, written as the Agent. Its evidence
//! inherits the parent readers in the same Memory batch.
use super::{
    Act,
    note::{fields_of, hangs_on, note_key},
    writes::NoteWrite,
    wrote,
};
use crate::forms::{RelayEvidence, RelayKind, RelayStopArgs, RelayStopped};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Source, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, RowKey};

fn key(note: Id) -> RowKey {
    hangs_on(kinds::RELAY_EVIDENCE, note, "/relay")
}

pub(super) fn evidence(act: &Act, note: Id) -> Option<RelayEvidence> {
    act.view.get(&key(note))?.read_in_form().ok()
}

pub(super) fn stop(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    let denied = || Refusal::new(words::RELAY_DENIED, "no such relay access");
    let (owner, grant, replay, args): (Id, Id, Option<Id>, &[u8]) =
        postcard::from_bytes(input).map_err(|_| denied())?;
    if act.writer().class != WriterClass::Agent {
        return Err(denied());
    }
    if let Some(note) = replay {
        return wrote(&RelayStopped { note }, Batch::new());
    }
    let args: RelayStopArgs = postcard::from_bytes(args).map_err(|_| denied())?;
    let write = NoteWrite {
        origin: act.origin_of(None),
        place: act.cx.place,
        title: "paused".into(),
        text: "The Owner paused the lead by relay.".into(),
        fields: fields_of("plan", &["wake-pause".into()], &[], &Default::default(), None),
        source: Source::Observed,
        written_from: Vec::new(),
    };
    let (note, batch) = act.put_note(&kinds::NOTE, write)?;
    let evidence = RelayEvidence {
        kind: RelayKind::Stop,
        actor: act.cx.actor.id,
        owner,
        binding: args.binding,
        grant,
        call: act.cx.act,
        source: args.source,
    };
    let draft = Draft::in_form(key(note), kinds::RELAY_EVIDENCE, act.cx.place, &evidence)
        .map_err(|_| denied())?;
    let linked = act.core.memory().put_table_row_in_batch(
        act.view,
        act.kind(&kinds::RELAY_EVIDENCE),
        &act.write_context(),
        draft,
        &[note_key(note)],
        &batch,
    )?;
    wrote(&RelayStopped { note }, batch.and(linked))
}

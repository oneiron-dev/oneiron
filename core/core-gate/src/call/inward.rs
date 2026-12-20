//! Both inward verbs consume the same vault-local event. Keep a digest, not
//! a second copy of the words. Only the Gate makes the pack's private input.
use super::{Judged, ReadState, relay::denied};
use crate::kinds::RELAY_SOURCE;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

pub(super) fn writes(judged: &Judged) -> bool {
    matches!(
        (judged.owner.as_str(), judged.verb.name.as_str()),
        ("talk", "talk.relay.say" | "talk.relay.press") | ("notes", "notes.relay_stop")
    )
}

#[derive(Serialize, Deserialize)]
struct Source {
    route: String,
    id: String,
    at: Moment,
}

fn source_key(source: &Source) -> RowKey {
    let id = Id::of(
        Purpose::new("gate.relay.source"),
        &[source.route.as_bytes(), source.id.as_bytes()],
    );
    RowKey::by_id(RELAY_SOURCE, id)
}

#[derive(Deserialize)]
pub(super) struct Event {
    pub binding: Id,
    pub room: Id,
    source: Source,
}

fn bad_source() -> Refusal {
    Refusal::new(
        Name::new("relay.bad_source"),
        "expected a route, event id and time",
    )
}

impl Event {
    pub(super) fn read(judged: &Judged) -> Result<Self, Refusal> {
        let (event, rest) =
            postcard::take_from_bytes::<Self>(&judged.input.args).map_err(|_| bad_source())?;
        let end = match judged.verb.name.as_str() {
            "talk.relay.say" => {
                postcard::take_from_bytes::<&str>(rest)
                    .map_err(|_| bad_source())?
                    .1
            }
            "talk.relay.press" => {
                let (_, rest) = postcard::take_from_bytes::<Id>(rest).map_err(|_| bad_source())?;
                postcard::take_from_bytes::<&str>(rest)
                    .map_err(|_| bad_source())?
                    .1
            }
            "notes.relay_stop" => rest,
            _ => return Err(denied()),
        };
        if !end.is_empty()
            || event.source.route.trim().is_empty()
            || event.source.id.trim().is_empty()
        {
            return Err(bad_source());
        }
        Ok(event)
    }

    pub(super) fn route(&self) -> &str {
        &self.source.route
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    room: Id,
    digest: Id,
    effect: Id,
}

// The complete typed request includes the binding, room, source time and payload.
// Neither the signing key, nor the fresh call or its recording time participate.
fn digest(
    verb: &Name,
    actor: Id,
    owner: Id,
    grant: Id,
    place: Place,
    args: &[u8],
) -> Result<Id, Refusal> {
    let scope = postcard::to_allocvec(&(actor, owner, grant, place)).map_err(|_| denied())?;
    Ok(Id::of(
        Purpose::new("gate.relay.request"),
        &[verb.as_str().as_bytes(), &scope, args],
    ))
}

pub(super) struct Delivery {
    room: Id,
    key: RowKey,
    digest: Id,
    place: Place,
    replay: Option<(Id, Id)>,
    pub input: Vec<u8>,
}

impl Delivery {
    // Called only after checking the caller, exact Grant, membership and route.
    pub(super) fn prepare(
        read: &ReadState,
        judged: &Judged,
        event: Event,
        owner: Id,
        grant: Id,
    ) -> Result<Self, Refusal> {
        let key = source_key(&event.source);
        let place = judged.input.place;
        let args = &judged.input.args;
        let digest = digest(
            &judged.verb.name,
            judged.for_whom.id,
            owner,
            grant,
            place,
            args,
        )?;
        let replay = if let Some(row) = read.snapshot.get(&key) {
            let kept: Kept = row.read_in_form().map_err(|_| denied())?;
            if kept.digest != digest || row.place != place || kept.room != event.room {
                return Err(Refusal::new(
                    Name::new("relay.source_conflict"),
                    "source already used",
                ));
            }
            Some((kept.effect, row.version()))
        } else {
            None
        };
        let input = postcard::to_allocvec(&(owner, grant, replay.map(|r| r.0), args))
            .map_err(|_| denied())?;
        Ok(Self {
            room: event.room,
            key,
            digest,
            place,
            replay,
            input,
        })
    }

    // Joined to the very same commit as the parent's rows and receipt.
    pub(super) fn remember(self, output: &[u8], body: &Batch) -> Result<Batch, Refusal> {
        let Ok((effect, [])) = postcard::take_from_bytes::<Id>(output) else {
            return Err(denied());
        };
        if let Some((first, version)) = self.replay {
            if effect != first || !body.is_empty() {
                return Err(denied());
            }
            return Ok(Batch::new().expect(self.key, Expected::Version(version)));
        }
        if body.wants.is_empty() {
            return Err(denied());
        }
        let kept = Kept {
            room: self.room,
            digest: self.digest,
            effect,
        };
        let draft = Draft::in_form(self.key.clone(), RELAY_SOURCE, self.place, &kept)
            .map_err(|_| denied())?;
        Ok(Batch::new().expect(self.key, Expected::Absent).put(draft))
    }
}

#[derive(Serialize, Deserialize)]
enum Kind {
    Stop,
}

#[derive(Serialize, Deserialize)]
struct Evidence {
    kind: Kind,
    actor: Id,
    owner: Id,
    binding: Id,
    grant: Id,
    call: Id,
    source: Source,
}

// A Grant is a condition of the original commit, not a lease on the pause.
// Match that commit's receipt, parent and evidence and the exact event it consumed.
fn stop_proof(
    view: &dyn View,
    receipt: &crate::types::Receipt,
    key: &RowKey,
    note: &core_rows::store::Row,
) -> Option<()> {
    let body: core_rows::memory::EntityBody = note.read()?;
    if body.label != "paused" || note.kind.as_str() != "notes.note" {
        return None;
    }
    let kind = Name::new("notes.relay.evidence");
    let linked = RowKey::new(kind.clone(), [key.key.as_slice(), b"/relay"].concat());
    let row = view.get(&linked)?;
    if row.kind != kind
        || row.place != note.place
        || row.stamp != note.stamp
        || !receipt.changed.contains(&linked)
    {
        return None;
    }
    let proof: Evidence = row.read_in_form().ok()?;
    if receipt.call.0 != proof.call
        || receipt.actor.id != proof.actor
        || receipt.under != [proof.grant]
    {
        return None;
    }
    let source = source_key(&proof.source);
    let guard = view.get(&source)?;
    let kept: Kept = guard.read_in_form().ok()?;
    let args = postcard::to_allocvec(&(proof.binding, kept.room, proof.source)).ok()?;
    let request = digest(
        &receipt.verb,
        proof.actor,
        proof.owner,
        proof.grant,
        note.place,
        &args,
    )
    .ok()?;
    (guard.kind == RELAY_SOURCE
        && guard.place == note.place
        && guard.stamp == note.stamp
        && receipt.changed.contains(&source)
        && kept.effect == Id::from_stored(&key.key)?
        && kept.digest == request)
        .then_some(())
}

pub(super) fn control(
    view: &dyn View,
    key: &RowKey,
    note: &core_rows::store::Row,
    owners: &[Id],
) -> Option<()> {
    let receipt = crate::commit::read_receipt(view, &crate::types::ReceiptId(note.stamp.basis))?;
    if receipt.end != crate::types::ReceiptEnd::Applied
        || receipt.place != note.place
        || receipt.actor.id != note.stamp.who
        || receipt.actor != receipt.for_whom
        || receipt.outer.is_some()
        || receipt.carried.is_some()
        || !receipt.changed.contains(key)
    {
        return None;
    }
    if receipt.verb.as_str() == "notes.relay_stop" {
        stop_proof(view, &receipt, key, note)
    } else {
        // The act that actually wrote this tagged note must be the Owner's own.
        owners.contains(&receipt.actor.id).then_some(())
    }
}

//! A slot is current data, not another file version. A signal lives only in this body.

use super::{Act, done, refuse, under};
use crate::forms::*;
use crate::{kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use std::collections::VecDeque;

fn validate_name(name: &str) -> Result<(), Refusal> {
    if (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        Ok(())
    } else {
        Err(refuse(
            words::SLOT_INVALID,
            "expected 1 to 64 characters from [A-Za-z0-9._-]",
        ))
    }
}

fn validate_json(json: &str) -> Result<(), Refusal> {
    serde_json::from_str::<serde_json::Value>(json)
        .map(|_| ())
        .map_err(|_| refuse(words::SLOT_INVALID, "expected valid JSON"))
}

fn slot_key(artifact: &RowKey, slot: &str) -> RowKey {
    under(kinds::DATA_SLOT, artifact, &[b"/slot/", slot.as_bytes()])
}

fn read_slot(row: Row) -> Result<DataSlotSeen, Refusal> {
    row.read_in_form()
        .map_err(|_| refuse(words::UNREADABLE, "unreadable data slot"))
}

impl Act<'_> {
    fn slot(&self, artifact: &RowKey, name: &str) -> Result<Option<DataSlotSeen>, Refusal> {
        validate_name(name)?;
        let seen = self
            .view
            .get(&slot_key(artifact, name))
            .map(read_slot)
            .transpose()?;
        // The prefix carries the source's key bytes, not its table. Check the full identity too.
        if seen
            .as_ref()
            .is_some_and(|s| &s.artifact != artifact || s.slot != name)
        {
            return Err(refuse(
                words::UNREADABLE,
                "data slot does not match its key",
            ));
        }
        Ok(seen)
    }

    pub(super) fn data_set(&self, args: DataSetArgs) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&args.artifact)?;
        validate_json(&args.value_json)?;
        let rev = self.slot(&args.artifact, &args.slot)?.map_or(0, |s| s.rev);
        if args.expect_rev.is_some_and(|expected| expected != rev) {
            return Err(refuse(
                words::SLOT_CONFLICT,
                "the slot revision did not match",
            ));
        }
        let seen = DataSlotSeen {
            artifact: args.artifact,
            slot: args.slot,
            rev: rev
                .checked_add(1)
                .ok_or_else(|| refuse(words::SLOT_CONFLICT, "slot revision exhausted"))?,
            updated_at: self.cx.at,
            updated_by: self.cx.actor.id,
            value_json: args.value_json,
        };
        let key = slot_key(&seen.artifact, &seen.slot);
        let draft = Draft::in_form(key, kinds::DATA_SLOT, artifact.place, &seen)
            .map_err(|_| refuse(words::UNREADABLE, "cannot encode data slot"))?;
        // Memory expects the row as it stood in this view (including absence) at commit.
        let batch = self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::DATA_SLOT),
            &self.writer().0,
            draft,
            std::slice::from_ref(&seen.artifact),
        )?;
        Ok(done(&seen, batch).ending_in(receipts::DATA_SET))
    }

    pub(super) fn data_get(&self, args: DataGetArgs) -> Result<Answer, Refusal> {
        self.artifact(&args.artifact)?;
        let slot = self.slot(&args.artifact, &args.slot)?;
        Ok(done(&slot, Batch::new()))
    }

    pub(super) fn data_list(&self, args: DataListArgs) -> Result<Answer, Refusal> {
        self.artifact(&args.artifact)?;
        let prefix = slot_key(&args.artifact, "");
        let mut slots = Vec::new();
        for (_, row) in self.view.scan(&prefix.table, &prefix.key) {
            let seen = read_slot(row)?;
            if seen.artifact == args.artifact {
                slots.push(seen);
            }
        }
        slots.sort_unstable_by(|a, b| a.slot.cmp(&b.slot));
        Ok(done(&DataSlotList { slots }, Batch::new()))
    }
}

/// Bound the entire body, not just one artifact. Keep only the last signal per channel,
/// oldest first. A cursor belongs to one (place, artifact), never to the whole body.
const SIGNAL_CAPACITY: usize = 256;

#[derive(Default)]
pub(super) struct Signals(VecDeque<(Place, EphemeralSignal)>);

impl Signals {
    fn at<'a>(
        &'a self,
        place: Place,
        artifact: &'a RowKey,
    ) -> impl DoubleEndedIterator<Item = &'a EphemeralSignal> {
        self.0.iter().filter_map(move |(at, signal)| {
            (*at == place && &signal.artifact == artifact).then_some(signal)
        })
    }

    fn publish(&mut self, place: Place, at: Moment, args: BroadcastArgs) -> BroadcastAck {
        let seq = self
            .at(place, &args.artifact)
            .next_back()
            .map_or(1, |s| s.seq + 1);
        self.0.retain(|(here, old)| {
            *here != place || old.artifact != args.artifact || old.channel != args.channel
        });
        if self.0.len() == SIGNAL_CAPACITY {
            self.0.pop_front();
        }
        let signal = EphemeralSignal {
            artifact: args.artifact.clone(),
            channel: args.channel.clone(),
            seq,
            at,
            payload_json: args.payload_json,
        };
        self.0.push_back((place, signal));
        BroadcastAck {
            artifact: args.artifact,
            channel: args.channel,
            seq,
            at,
        }
    }

    fn read(&self, place: Place, args: &PresenceArgs) -> PresenceRead {
        let latest_seq = self
            .at(place, &args.artifact)
            .next_back()
            .map_or(0, |s| s.seq);
        let signals = self
            .at(place, &args.artifact)
            .filter(|s| args.channel.as_ref().is_none_or(|name| name == &s.channel))
            .filter(|s| args.since_seq.is_none_or(|seq| s.seq > seq))
            .cloned()
            .collect();
        PresenceRead {
            signals,
            latest_seq,
        }
    }
}

impl Act<'_> {
    pub(super) fn broadcast(&self, args: BroadcastArgs) -> Result<Answer, Refusal> {
        self.artifact(&args.artifact)?;
        validate_name(&args.channel)?;
        validate_json(&args.payload_json)?;
        let ack =
            self.body
                .signals
                .lock()
                .expect("signals")
                .publish(self.cx.place, self.cx.at, args);
        Ok(done(&ack, Batch::new()))
    }

    pub(super) fn presence(&self, args: PresenceArgs) -> Result<Answer, Refusal> {
        self.artifact(&args.artifact)?;
        if let Some(channel) = &args.channel {
            validate_name(channel)?;
        }
        let read = self
            .body
            .signals
            .lock()
            .expect("signals")
            .read(self.cx.place, &args);
        Ok(done(&read, Batch::new()))
    }
}

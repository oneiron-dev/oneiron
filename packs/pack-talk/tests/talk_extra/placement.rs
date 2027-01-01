//! The guarded wake protocol uses framed bytes in both directions.
use crate::laboratory::*;
use core_gate::types::CallAnswer;
use pack_talk::forms::WakeArgs;
use pack_talk::placed::{Action, Claim, GuardedWake, Outcome, encode_read_args, encode_take_args};
use pack_talk::{keys, verbs};
use serde_json::json;

pub fn ended(at: u64, turn: Option<Id>, repo: Option<&str>) -> Outcome {
    Outcome::Ended {
        started_ms: at,
        ended_ms: at,
        empty_tree: true,
        complete: true,
        turn,
        repo: repo.map(Into::into),
    }
}

pub fn claim_for(place: Place, read: &GuardedWake, name: &str) -> Claim {
    let clock = read.line.clock.as_ref().unwrap();
    Claim {
        place,
        prior: read.line.takes,
        token: clock.due_token.clone().unwrap(),
        entry: None,
        control: clock.stop_revision.clone(),
        revision: read.revision,
        win: win(name),
    }
}

impl Lab {
    pub fn place_carrier(&mut self, lead: LetIn, carrier: LetIn, authority: &str) {
        let world = self.room.place.world.to_hex();
        let entry = json!({"room": self.room.id, "lead": lead.person, "carrier": carrier.person,
            "workload": id("workload"), "authority": id(authority)});
        self.set(keys::WAKE_PLACEMENT, json!({ (world): entry }));
    }

    pub fn guarded_read(&mut self, carrier: LetIn, args: &WakeArgs) -> GuardedWake {
        let bytes = encode_read_args(args);
        let answer = self.call_raw(self.room.place, Some(carrier.key), verbs::WAKE_READ, bytes);
        decode(&done(answer, &verbs::WAKE_READ).0)
    }

    pub fn guarded_take(&mut self, carrier: LetIn, args: &WakeArgs, action: &Action) -> CallAnswer {
        let bytes = encode_take_args(args, action);
        self.call_raw(self.room.place, Some(carrier.key), verbs::WAKE_TAKE, bytes)
    }
}

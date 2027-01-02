use super::{AgentSeat, CliReply, DoorSession, Id, Place, Value, json, read};
use pack_agent_dispatch::forms::{AdvanceRequest, AdvanceWake};
use pack_talk::forms::{End, Posted};

#[derive(Clone, Copy)]
pub struct Room {
    pub id: Id,
    pub place: Place,
}

impl Room {
    pub fn new(door: &DoorSession<'_>, place: Place) -> Self {
        let made = door.owner_call_done("scope.make_room", Some(place), Value::Null);
        Self {
            id: read(&made["output"]),
            place,
        }
    }

    pub fn add(self, door: &DoorSession<'_>, seat: &AgentSeat, history: &str) {
        let args = json!({"room":self.id,"who":seat.person,"history":history,"role":null});
        door.owner_call_done("scope.add_to_room", Some(self.place), args);
    }

    pub fn post(
        self,
        door: &DoorSession<'_>,
        head: Option<Id>,
        thread: Option<Id>,
        end: End,
        words: &[&str],
    ) -> Posted {
        let parts: Vec<_> = words.iter().map(|text| json!({"text":text})).collect();
        let args = json!({
            "placing":{"room":self.id,"head":head,"thread":thread,"addressed":[]},
            "parts":parts,"end":end,
        });
        read(&door.owner_call_done("talk.turn.post", Some(self.place), args)["output"])
    }

    pub fn request(self, turn: Id, expected: u64) -> AdvanceRequest {
        AdvanceRequest {
            wake: AdvanceWake::Room {
                room: self.id,
                turn,
            },
            expected,
            facet_id: None,
        }
    }

    pub fn advance(
        self,
        door: &DoorSession<'_>,
        seat: &AgentSeat,
        turn: Id,
        expected: u64,
        name: &str,
    ) -> CliReply {
        door.cli_advance_stdin(seat, self.place, &self.request(turn, expected), Some(name))
    }
}

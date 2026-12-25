//! The threads of a room of a served [`Home`]. Each turn is said at a later moment than whatever was done before it, so a
//! test of a thread's state owns the order:
//!
//! ```text
//! let room = home.room_at(&home.place, &[&mia]);
//! let root = home.says_in(&room, None, "Is the gate painted?").turn;
//! let answer = home.says_in(&room, Some(&root), "On Friday.");
//! let place = home.private_thread(&room, &[&mia]);
//! home.replies_again(&root, &answer.turn, 10_000);
//! ```

use crate::holds;
use crate::program::{Home, Seat, now_ms, read, wait_for, world};
use crate::sessions::Room;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::store::{Row, RowKey};
use core_store::{Change, Op};
use serde_json::{Value, json};

/// An id as a row holds it.
type Stored = [u8; 33];

/// A turn that was said, and its moment.
#[derive(Clone, Debug)]
pub struct Said {
    pub turn: Value,
    pub at: u64,
}

/// What `talk.turn.post` is told of a reply of these words in the thread that hangs on the trunk turn `root`.
pub fn reply(room: &Room, root: &Value, words: &str) -> Value {
    json!({
        "placing": {
            "room": room.id, "thread": root, "head": root, "answers": null, "addressed": [],
            "once_for": null, "continues": null, "regenerates": null, "started_session": null,
        },
        "parts": [{"text": words, "quote": null}],
        "end": "Complete",
    })
}

/// The moment of a done act, once the clock has passed it: whatever is done next is later.
#[track_caller]
pub fn passed(done: &Value) -> u64 {
    let at = read(&done["receipt"]["at"]);
    wait_for("the clock to pass the act", || {
        (now_ms() > at).then_some(())
    });
    at
}

/// These bytes with the id `to` wherever they hold `from`.
fn renamed(bytes: &[u8], from: Stored, to: Stored) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    while let Some(at) = bytes.windows(from.len()).position(|held| held == from) {
        bytes[at..at + to.len()].copy_from_slice(&to);
    }
    bytes
}

impl Home {
    /// The Owner says these words in the room: on its trunk, or in the thread that hangs on the turn `root`.
    #[track_caller]
    pub fn says_in(&self, room: &Room, root: Option<&Value>, words: &str) -> Said {
        let post = match root {
            Some(root) => reply(room, root, words),
            None => self.post_at(&room.place, &room.id, words, json!([])),
        };
        let done = self.owner_act(&room.place, "talk.turn.post", post);
        Said {
            turn: done["output"]["turn"].clone(),
            at: passed(&done),
        }
    }

    /// A private thread of the room with these seats in it, who read all of it: the place of its own it stands at.
    pub fn private_thread(&self, room: &Room, seats: &[&Seat]) -> Value {
        let place = world();
        let thread = self.owner_at(&place, "scope.start_thread", room.id.clone());
        for seat in seats {
            let joins = json!({"thread": thread, "who": seat.id, "history": "Full"});
            self.owner_at(&place, "scope.add_to_thread", joins);
        }
        place
    }

    /// The reply stands so many times more in the thread that hangs on `root`, each time under an id of its own: its row
    /// is copied below the Gate, and with it those that the room's index keeps of it under `root`. A read of the thread
    /// finds the copies; they have no words, and no page of the room tells of them. Said at the door, the replies that a
    /// test of a ceiling needs take a quarter of an hour. A pack that hears turns hears each copy made after its
    /// install.
    pub fn replies_again(&mut self, root: &Value, reply: &Value, times: usize) {
        const A_CHANGE: usize = 4_096;
        let [root, reply] = [root, reply].map(|turn| read::<Id>(turn).to_stored());
        let again = |n: usize| {
            let mut id = reply;
            id[25..].copy_from_slice(&n.to_be_bytes());
            id
        };
        self.stop();
        let (store, mut writer) = self.machine.closed_store_with_writer();
        let own: Vec<(RowKey, Row)> = store
            .snapshot()
            .raw_rows()
            .filter(|(key, _)| holds(&key.key, &reply))
            .filter(|(key, _)| key.table == TABLE_TURN || holds(&key.key, &root))
            .collect();
        for from in (0..times).step_by(A_CHANGE) {
            let copies = (from..times.min(from + A_CHANGE)).flat_map(|n| {
                own.iter().map(move |(key, row)| Op::Put {
                    key: RowKey::new(key.table.clone(), renamed(&key.key, reply, again(n))),
                    row: Row {
                        body: renamed(&row.body, reply, again(n)),
                        ..row.clone()
                    },
                })
            });
            let change = Change {
                expects: Vec::new(),
                ops: copies.collect(),
            };
            writer.apply(change).expect("the copies are put");
        }
        drop((store, writer));
        self.open();
    }
}

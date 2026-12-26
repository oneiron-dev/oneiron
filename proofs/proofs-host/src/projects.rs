//! Projects of a served [`Home`], each started as the app starts one: a card proposed to the Owner, its birth signed
//! by a device of his, and the home room the start answers. [`Projects`] is a [`Home`] with that device and with
//! stand-in residents:
//!
//! ```text
//! let home = Projects::with(&["talk"]);
//! let [lead, builder] = ["lead", "builder"].map(|name| home.stand_in(name));
//! let p = home.starts("the house", "a house to live in", &lead, &[&home.root()]);
//! home.member_at(&lead, &p.place);
//! let card = home.card("the roof", "keep the rain out", &builder, &[&p.id]);
//! let c = home.confirms(&card, home.proposes(&lead, &p.place, &card));
//! ```
//!
//! No model runs: a resident is a key and what the Owner gives it. Every step is a verb called at a door.

use crate::program::{Home, Seat, definition, note, output, read, tagged, with};
use crate::seats::raw;
use core_checkin::{Mode, Subject, Whom, classes};
use core_gate::core_body::part_a::project::{REVISE, Revised, START, StartInput};
use core_pack_api::decls::setting::place_key;
use core_people::PersonId;
use core_project::moves::{Card, CardState, birth_of_with_home_room, root_id, scope_home_room_of};
use core_project::{CardId, Revision, SignedRevision, normalized};
use core_secret::{KeyHandle, Keystore};
use serde_json::{Map, Value, json};
use std::ops::{Deref, DerefMut};

/// A project as its card stated it and its start answered it.
#[derive(Clone, Debug)]
pub struct Project {
    pub id: Value,
    /// Its home room.
    pub room: Value,
    /// The place of its own rows, in the home's world.
    pub place: Value,
    pub card: Value,
}

/// A home whose projects' seats never ask, with a device of the Owner's that signs their revisions.
pub struct Projects {
    home: Home,
    /// The Owner at his device.
    pub device: Seat,
}

impl Deref for Projects {
    type Target = Home;
    fn deref(&self) -> &Home {
        &self.home
    }
}

impl DerefMut for Projects {
    fn deref_mut(&mut self) -> &mut Home {
        &mut self.home
    }
}

impl Projects {
    /// A new vault with these packs installed, and with those that make a resident.
    pub fn with(packs: &[&str]) -> Projects {
        let home = Home::with(&[&["notes", "agentdef"][..], packs].concat());
        home.never_ask();
        let seats = Subject::Class(classes::MEMBER_ADD);
        home.mode(seats, Whom::Everyone, Mode::NeverAsk);
        let device = home.owner_key("device");
        Projects { home, device }
    }

    /// A resident with a key of its own, who holds no Grant yet.
    pub fn stand_in(&self, name: &str) -> Seat {
        let fields = definition(&["memory.read"], json!([]));
        self.resident(name, with(&fields, json!({ "name": name })))
            .0
    }

    /// The id of the vault's root project.
    pub fn root(&self) -> Value {
        json!(root_id(read(self.first_person())))
    }

    /// A card for a project of this name, goal and lead under these parents. The Owner sits on its board.
    pub fn card(&self, name: &str, goal: &str, lead: &Seat, parents: &[&Value]) -> Value {
        json!({
            "name": name, "goal": {"goal": goal, "why": null}, "lead": lead.id,
            "board": [self.first_person()], "members": [], "parents": parents,
            "world": self.place["world"], "slice": {"places": null, "powers": null},
        })
    }

    /// The door's answer to `who`, who proposes the card to the Owner in `place`.
    pub fn proposes(&self, who: &Seat, place: &Value, card: &Value) -> Value {
        let proposal = json!({"card": card, "shown_to": self.first_person()});
        self.call_as(who, place, "project.propose", proposal)
    }

    /// The Owner confirms the card as `proposed`, the door's answer, says that it was proposed: his device signs the
    /// birth, and the project starts.
    #[track_caller]
    pub fn confirms(&self, card: &Value, proposed: Value) -> Project {
        self.confirms_at(&self.place, card, proposed)
    }

    /// Like [`Projects::confirms`], starting the project in `world_place`.
    #[track_caller]
    pub fn confirms_at(&self, world_place: &Value, card: &Value, proposed: Value) -> Project {
        let receipt = proposed["result"]["receipt"].clone();
        let id: CardId = read(&output(proposed));
        let owner: PersonId = read(self.first_person());
        let stored = Card {
            card: id,
            shown_to: owner,
            proposer: read(&receipt["actor"]["id"]),
            proposed: read(card),
            at: read(&receipt["at"]),
            state: CardState::Open,
        };
        let birth = birth_of_with_home_room(&stored, scope_home_room_of(&stored, owner));
        let place = json!(birth.place);
        let start = StartInput {
            card: id,
            signed: Some(signed(&self.device, birth)),
        };
        let call = json!({"verb": START, "place": world_place, "args_raw": raw(&start)});
        let started = output(self.tell_as(&self.device, call));
        Project {
            id: started["project"].clone(),
            room: started["home_room"].clone(),
            place,
            card: card.clone(),
        }
    }

    /// A project of the Owner's own card.
    #[track_caller]
    pub fn starts(&self, name: &str, goal: &str, lead: &Seat, parents: &[&Value]) -> Project {
        self.starts_in(&self.place, name, goal, lead, parents)
    }

    /// Like [`Projects::starts`], in `world_place` (e.g. `self.root_project().place` for the root's world).
    #[track_caller]
    pub fn starts_in(
        &self,
        world_place: &Value,
        name: &str,
        goal: &str,
        lead: &Seat,
        parents: &[&Value],
    ) -> Project {
        let card = with(
            &self.card(name, goal, lead, parents),
            json!({ "world": world_place["world"] }),
        );
        self.confirms_at(
            world_place,
            &card,
            self.proposes(&self.device, world_place, &card),
        )
    }

    /// A finished turn of `who` in the project's home room, addressed to these people, written with `verb`
    /// (`talk.turn.post`, or `talk.turn.job_end` for the end of a job).
    #[track_caller]
    pub fn says(&self, who: &Seat, project: &Project, verb: &str, words: &str, to: &[&Seat]) {
        let newest = json!({"room": project.room, "after": null, "rows": 1});
        let head = self.owner_at(&project.place, "talk.read.room", newest)["head"].take();
        let to: Vec<Value> = to.iter().map(|seat| json!({"Person": seat.id})).collect();
        let placing = json!({
            "room": project.room, "thread": null, "head": head, "answers": null, "addressed": to,
            "once_for": null, "continues": null, "regenerates": null, "started_session": null,
        });
        let turn = json!({
            "placing": placing, "parts": [{"text": words, "quote": null}], "end": "Complete",
        });
        output(self.call_as(who, &project.place, verb, turn));
    }

    /// The clock of leads runs in each of these projects: its limits are set, and the Owner has it resumed.
    pub fn clocks(&self, projects: &[&Project]) {
        let limits = tagged(&json!({"gap_s": 1, "per_hour": 8, "deadline_s": 120}));
        let limited = |project: &&Project| (place_key(&read(&project.place)), limits.clone());
        let places: Map<String, Value> = projects.iter().map(limited).collect();
        self.set("talk.wake.clock", json!({ "Map": places }));
        for project in projects {
            let resumed = note("observation", "resumed", "resumed", &["wake-pause"]);
            self.owner_at(&project.place, "notes.create", resumed);
        }
    }

    /// What the clock is told of this lead in the project's home room: `talk.wake.read`.
    pub fn wake_of(&self, project: &Project, lead: &Seat) -> Value {
        let asked = json!({"room": project.room, "lead": lead.id, "page": 64});
        self.owner_at(&project.place, "talk.wake.read", asked)
    }

    /// Every signed revision stored for `project`, read while the home is closed and reopened.
    pub fn history(&mut self, project: &Project) -> Vec<SignedRevision> {
        let id: core_project::ProjectId = read(&project.id);
        self.home.stop();
        let revisions = {
            let store = self.home.machine.closed_store();
            core_project::read::history(&store.snapshot(), id)
        };
        self.home.open();
        revisions
    }
}

impl Home {
    /// The vault's root project, which no card started.
    pub fn root_project(&self) -> Project {
        let id = json!(root_id(read(self.first_person())));
        let now = self.owner_at(&Value::Null, "project.draft_revision", id.clone());
        Project {
            id,
            room: now["home_room"].clone(),
            place: now["place"].clone(),
            card: Value::Null,
        }
    }

    /// The door's answer to `who`, who signs this change of the project as it stands. The Owner's door drafts it, so
    /// that also one who holds no seat gets as far as the revision.
    pub fn revises(
        &self,
        who: &Seat,
        project: &Project,
        change: impl FnOnce(&mut Revision),
    ) -> Value {
        let draft = self.owner_at(&project.place, "project.draft_revision", project.id.clone());
        let mut next: Revision = read(&draft);
        change(&mut next);
        next.seats = normalized(&next.seats);
        let revised = Revised::Signed(signed(who, next));
        let call = json!({"verb": REVISE, "place": project.place, "args_raw": raw(&revised)});
        self.tell_as(who, call)
    }
}

/// The body signed by the seat with its own key.
fn signed(who: &Seat, body: Revision) -> SignedRevision {
    let keys = Keystore::read(&who.folder).expect("the seat's keys");
    let key = KeyHandle(who.key().public().id());
    SignedRevision::sign(body, read(&who.id), &keys, &key).expect("the seat holds its key")
}

//! The Owner's word on the wakes of a place (a note `paused` or `resumed`): on a place he wakes by hand the newest word
//! stands; on one he enrolled for the clock (`talk.wake.clock`) wakes run only while his resume is the last decision.

mod laboratory;

use core_gate::core_body::part_a::memory::DELETE;
use core_pack_api::rows::memory::TABLE_ENTITY;
use laboratory::*;
use pack_notes::forms::{NoteNamed, NoteState};
use pack_notes::verbs::ARCHIVE;
use pack_talk::forms::*;
use pack_talk::{keys, verbs};
use serde_json::json;

const DUE: &str = "due now: the wake the lead set: check the totals";

struct Clock {
    lab: Lab,
    lead: LetIn,
    carrier: LetIn,
}

impl Clock {
    fn open() -> Clock {
        let mut lab = Lab::open();
        let (lead, carrier) = (lab.lead("lead"), lab.carrier("carrier"));
        Clock { lab, lead, carrier }
    }
    /// The lead sets a wake whose time has come.
    fn timer(&mut self) -> Id {
        let text = "the next wake's reason: check the totals";
        self.lab
            .note(Some(self.lead.key), "wake not before 1", &["wake"], text)
    }
    /// Every read and take says `paused` and takes nothing, also in a vault opened anew.
    fn shut(&mut self) {
        for line in [
            self.lab.wake(Some(self.carrier.key), self.lead.person.0),
            self.lab.take(Some(self.carrier.key), self.lead.person.0),
        ] {
            assert_eq!((line.line.as_str(), line.taken), ("paused", false));
        }
        self.lab.vault.reopen();
        assert_eq!(self.lab.wake(None, self.lead.person.0).line, "paused");
    }
    fn resume(&mut self) -> WakeClock {
        let note = self.lab.say_wakes(None, "resumed");
        let clock = self
            .lab
            .wake(Some(self.carrier.key), self.lead.person.0)
            .clock
            .unwrap();
        assert_eq!(clock.stop_revision, note.to_hex());
        clock
    }
    fn archive(&mut self, note: Id) {
        let named: NoteNamed = of_json(json!({ "note": note }));
        let _: NoteState = self.lab.done(None, ARCHIVE, &named);
    }
}

#[test]
fn clock_controls() {
    let mut c = Clock::open();
    c.lab.enrol(73, 9);
    c.timer();
    c.shut();
    // The clock is the Owner's Setting alone.
    let clock = setting(&json!({}));
    for who in [c.lead, c.carrier] {
        let set = c
            .lab
            .vault
            .set_signed(Some(who.key), keys::WAKE_CLOCK, clock.clone());
        assert_eq!(word(set).as_str(), "grant.missing_power");
    }
    let running = c.resume();
    assert_eq!(
        (running.gap_s, running.per_hour, running.deadline_s),
        (73, 9, 300)
    );
    let elsewhere = c.lab.make_room(world("elsewhere"));
    let home = c.lab.enter(elsewhere);
    assert!(c.lab.wake(None, c.lead.person.0).clock.is_none());
    c.lab.enter(home);

    // His pause holds, also archived, and also under a resume of the lead's.
    let pause = c.lab.say_wakes(None, "paused");
    c.shut();
    c.archive(pause);
    c.shut();
    c.lab.say_wakes(None, "paused");
    c.lab.say_wakes(Some(c.lead.key), "resumed");
    c.shut();
    let again = c.resume();
    assert_ne!(again.stop_revision, running.stop_revision);
    assert_eq!(again.due_token, running.due_token, "the same wake is due");
    let took = c.lab.take(Some(c.carrier.key), c.lead.person.0);
    assert_eq!(
        (took.line.as_str(), took.takes),
        ("taken: the wake the lead set: check the totals", 1)
    );
    assert_eq!(took.clock, Some(again));
    let quiet = c.lab.take(Some(c.carrier.key), c.lead.person.0);
    assert!(!quiet.taken && quiet.clock.unwrap().due_token.is_none());

    // Each turn and each timer makes another token, while the line stays the room's.
    let mut tokens = std::collections::BTreeSet::new();
    for n in 0..4 {
        match n {
            0 | 1 => drop(c.lab.post(None, c.lab.to(&[]), "the same answer")),
            _ => drop(c.timer()),
        }
        let read = c.lab.wake(Some(c.carrier.key), c.lead.person.0);
        assert_eq!(read.line, "due now: an answer in the room");
        tokens.insert(read.clock.unwrap().due_token.unwrap());
    }
    assert_eq!(tokens.len(), 4);
    c.lab.set(keys::WAKE_CLOCK, json!({}));
    assert!(
        c.lab
            .wake(Some(c.carrier.key), c.lead.person.0)
            .clock
            .is_none()
    );
}

#[test]
fn manual_wake_survives_unrelated_note_removal() {
    let mut c = Clock::open();
    let ledger = [1, 2].map(|_| {
        c.lab.note(
            Some(c.lead.key),
            "the totals",
            &["ledger"],
            "the totals of the week",
        )
    });
    let remove = |c: &mut Clock, note: Id| {
        let row = RowKey::by_id(TABLE_ENTITY, note);
        c.lab.owner_placed(DELETE, c.lab.room.place, &row);
    };
    c.timer();
    c.lab.say_wakes(None, "paused");
    c.shut();
    c.lab.say_wakes(Some(c.lead.key), "resumed");
    c.shut();
    c.lab.say_wakes(None, "resumed");
    remove(&mut c, ledger[0]);
    let read = c.lab.wake(Some(c.carrier.key), c.lead.person.0);
    assert_eq!((read.line.as_str(), read.clock), (DUE, None));
    assert!(c.lab.take(Some(c.carrier.key), c.lead.person.0).taken);

    // Enrolled, his resume must be the last decision: a removal shuts the place until he resumes it.
    c.lab.enrol(73, 9);
    c.timer();
    c.resume();
    remove(&mut c, ledger[1]);
    c.shut();
    c.resume();
    assert_eq!(c.lab.wake(Some(c.carrier.key), c.lead.person.0).line, DUE);
    let args = c.lab.wake_args(c.lead.person.0);
    let powerless = c.lab.refused(Some(c.lead.key), verbs::WAKE_TAKE, &args);
    assert_eq!(powerless.as_str(), "grant.missing_power");
}

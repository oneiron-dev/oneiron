//! A world whose wakes the Owner has placed (`talk.wake.placement`) is woken by one carrier through the guarded read and
//! take: one claim wins and holds the place's slot until it is finished, within the Owner's gap and starts an hour.

use super::laboratory::*;
use super::lane_stored_read_makes_wake_due::watch_only_wake;
use core_gate::types::CallAnswer;
use pack_talk::forms::*;
use pack_talk::placed::*;
use pack_talk::{keys, kinds, verbs, words};
use serde_json::json;

struct Placed {
    lab: Lab,
    lead: LetIn,
    carrier: LetIn,
}

fn win(name: &str) -> Win {
    let [order, key, machine, generation, session] =
        ["order", "key", "machine", "generation", "session"].map(|of| id(&format!("{name} {of}")));
    Win {
        order,
        key,
        machine,
        generation,
        session,
    }
}

fn ended(at: u64, turn: Option<Id>, repo: Option<&str>) -> Outcome {
    Outcome::Ended {
        started_ms: at,
        ended_ms: at,
        empty_tree: true,
        complete: true,
        turn,
        repo: repo.map(Into::into),
    }
}

impl Placed {
    fn open(per_hour: u64) -> Placed {
        let mut lab = Lab::open();
        lab.vault.machine.at(1_000_000);
        let (lead, carrier) = (lab.lead("lead"), lab.carrier("carrier"));
        lab.enrol(60, per_hour);
        lab.say_wakes(None, "resumed");
        let mut placed = Placed { lab, lead, carrier };
        placed.place("one");
        placed
    }

    fn place(&mut self, authority: &str) {
        let world = self.lab.room.place.world.to_hex();
        let entry = json!({"room": self.lab.room.id, "lead": self.lead.person, "carrier": self.carrier.person,
            "workload": id("workload"), "authority": id(authority)});
        self.lab
            .set(keys::WAKE_PLACEMENT, json!({ (world): entry }));
    }

    fn turn(&mut self) {
        self.lab.post(None, self.lab.to(&[]), "for the lead");
    }

    fn read(&mut self) -> GuardedWake {
        let args = encode_read_args(&self.lab.wake_args(self.lead.person.0));
        let (at, key) = (self.lab.room.place, Some(self.carrier.key));
        let answer = self.lab.call_raw(at, key, verbs::WAKE_READ, args);
        decode(&done(answer, &verbs::WAKE_READ).0)
    }

    fn take(&mut self, who: LetIn, action: Action) -> CallAnswer {
        let args = encode_take_args(&self.lab.wake_args(self.lead.person.0), &action);
        let at = self.lab.room.place;
        self.lab.call_raw(at, Some(who.key), verbs::WAKE_TAKE, args)
    }

    /// The claim a carrier makes of what it read.
    fn claim(&self, read: &GuardedWake, name: &str) -> Claim {
        let clock = read.line.clock.as_ref().unwrap();
        Claim {
            place: self.lab.room.place,
            prior: read.line.takes,
            token: clock.due_token.clone().unwrap(),
            entry: None,
            control: clock.stop_revision.clone(),
            revision: read.revision,
            win: win(name),
        }
    }

    fn claimed(&mut self, claim: Claim) -> CallAnswer {
        self.take(self.carrier, Action::Claim(claim))
    }

    fn won(&mut self, name: &str) -> GuardedWake {
        let read = self.read();
        assert!(read.admitted, "{read:?}");
        let claim = self.claim(&read, name);
        decode(&done(self.claimed(claim), &verbs::WAKE_TAKE).0)
    }

    fn finish(&mut self, name: &str, outcome: Outcome) -> CallAnswer {
        let win = win(name);
        self.take(self.carrier, Action::Finish(Finish { win, outcome }))
    }

    /// The place starts nothing now: the read says so and a claim is refused, in a vault opened anew.
    fn shut_at(&mut self, at: u64) {
        self.lab.vault.reopen();
        self.lab.vault.machine.at(at);
        let read = self.read();
        assert!(!read.admitted, "at {at}: {read:?}");
        let claim = self.claim(&read, "shut out");
        assert_eq!(word(self.claimed(claim)), words::SHAPE_REFUSED);
    }
}

#[test]
fn one_conditional_take_wins() {
    let mut p = Placed::open(3);
    p.turn();
    let read = p.read();
    let (a, b) = (p.claim(&read, "a"), p.claim(&read, "b"));

    // Nobody else claims, a claim of another state of the wake wins nothing, and the plain take is shut.
    let other = p.lab.carrier("another carrier");
    assert_eq!(
        word(p.take(other, Action::Claim(a.clone()))),
        words::SHAPE_REFUSED
    );
    let args = p.lab.wake_args(p.lead.person.0);
    let plain = p.lab.refused(Some(p.carrier.key), verbs::WAKE_TAKE, &args);
    assert_eq!(plain, words::SHAPE_REFUSED);
    let changed = |change: fn(&mut Claim)| {
        let mut claim = a.clone();
        change(&mut claim);
        claim
    };
    for wrong in [
        changed(|c| c.prior += 1),
        changed(|c| c.token.push('0')),
        changed(|c| c.entry = Some("plan".into())),
        changed(|c| c.control.push('0')),
        changed(|c| c.revision = id("another revision")),
        changed(|c| c.place = world("elsewhere")),
    ] {
        assert_eq!(word(p.claimed(wrong)), words::SHAPE_REFUSED);
    }

    // Two claims of one reading: the one that commits second is refused, then and later.
    let kept = p.lab.steps.keep_aside(verbs::WAKE_TAKE);
    assert_eq!(word(p.claimed(a.clone())), KEPT_ASIDE);
    let (output, receipt) = done(p.claimed(b), &verbs::WAKE_TAKE);
    let won: GuardedWake = decode(&output);
    assert_eq!(
        (won.line.taken, won.line.takes, won.active),
        (true, 1, Some(win("b")))
    );
    let (room, lead) = (p.lab.room, p.lead.person.0);
    for key in [mark_key(room.id, Some(lead)), slot_key(room.place.world)] {
        assert!(
            receipt.changed.contains(&key),
            "one commit writes the mark and the slot"
        );
    }
    kept.commit();
    assert_eq!(word(p.claimed(a.clone())), core_gate::words::STALE);
    assert_eq!(word(p.claimed(a)), words::SHAPE_REFUSED);
    assert_eq!(p.lab.wake(None, lead).takes, 1);

    // Only the win that holds the slot frees it, once.
    p.turn();
    assert_eq!(word(p.finish("a", Outcome::NotSent)), words::SHAPE_REFUSED);
    let unknown: GuardedWake = decode(&done(p.finish("b", Outcome::Unknown), &verbs::WAKE_TAKE).0);
    assert_eq!((unknown.active, unknown.admitted), (Some(win("b")), false));
    let freed: GuardedWake = decode(&done(p.finish("b", Outcome::NotSent), &verbs::WAKE_TAKE).0);
    assert_eq!((freed.active, freed.admitted), (None, true));
    assert_eq!(word(p.finish("b", Outcome::NotSent)), words::SHAPE_REFUSED);
    assert_eq!(p.lab.rows(&kinds::WAKE_SLOT).len(), 1);

    // A placement the Owner changed is another revision; one that names no carrier of the room places nothing.
    let before = p.read();
    p.place("two");
    let stale = p.claim(&before, "c");
    assert_eq!(word(p.claimed(stale)), words::SHAPE_REFUSED);
    p.lab.leave(p.carrier);
    assert_eq!(word(p.finish("b", Outcome::NotSent)), words::SHAPE_REFUSED);
}

#[test]
fn place_limits_survive_a_new_client() {
    let mut p = Placed::open(2);
    p.turn();
    p.won("one");
    p.turn();
    // Busy, however long: no time takes a slot away.
    p.shut_at(p.lab.vault.now() + 600_000);
    let turn = p.lab.post(Some(p.lead.key), p.lab.to(&[]), "done").turn;
    let start = p.lab.vault.now();
    let commit = "a".repeat(40);
    for wrong in [
        ended(start + 1_000_000, None, None),
        ended(start, Some(id("no turn")), None),
        ended(start, None, Some("main")),
    ] {
        assert_eq!(word(p.finish("one", wrong)), words::SHAPE_REFUSED);
    }
    done(
        p.finish("one", ended(start, Some(turn), Some(&commit))),
        &verbs::WAKE_TAKE,
    );

    // The gap after a start, and then the starts of one hour.
    p.shut_at(start + 59_000);
    p.lab.vault.machine.at(start + 60_000);
    p.won("two");
    let second = p.lab.vault.now();
    done(
        p.finish("two", ended(second, None, None)),
        &verbs::WAKE_TAKE,
    );
    p.turn();
    p.shut_at(second + 60_000);
    p.shut_at(start + 3_599_000);
    p.lab.vault.machine.at(start + 3_600_000);
    assert_eq!(p.won("three").line.takes, 3);
}

#[test]
fn watch_only_due_wake_emits_guarded_due_token_and_allows_claim() {
    let (lab, lead, carrier) = watch_only_wake();
    let mut p = Placed { lab, lead, carrier };
    p.place("one");
    let read = p.read();
    assert_eq!(read.line.line, "due now: the watch inbox came due");
    assert_eq!(read.line.watch_ids.len(), 1);
    assert!(read.line.clock.as_ref().unwrap().due_token.is_some());

    let claim = p.claim(&read, "watch");
    let won: GuardedWake = decode(&done(p.claimed(claim), &verbs::WAKE_TAKE).0);
    assert!(won.line.taken);
    assert_eq!(won.active, Some(win("watch")));
    assert_eq!(won.line.watch_ids, read.line.watch_ids);
    assert!(p.read().line.watch_ids.is_empty());
}

#[test]
fn guarded_wake_finish_accepts_lead_turn_completed_by_continuation() {
    let mut p = Placed::open(2);
    p.turn();
    p.won("one");
    let lead = Some(p.lead.key);
    let first = half(p.lab.to(&[]), "begun");
    let turn = p.lab.post_with(lead, verbs::TURN_POST, &first).turn;
    let outcome = ended(p.lab.vault.now(), Some(turn), None);
    assert_eq!(word(p.finish("one", outcome.clone())), words::SHAPE_REFUSED);

    let more = TurnPlacing {
        continues: Some(turn),
        ..placing(p.lab.room.id, None)
    };
    assert_eq!(p.lab.post(lead, more, "finished").turn, turn);
    let answer = p.finish("one", outcome.clone());
    let finished: GuardedWake = decode(&done(answer, &verbs::WAKE_TAKE).0);
    assert_eq!(finished.active, None);
    assert_eq!(finished.last_complete.unwrap().outcome, outcome);
}

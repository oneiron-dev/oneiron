//! Row `m3-take-owner-words-first`: the one take of a mixed room is for the Owner's words to its lead.
//! Every step goes through the Gate, two turns a page; the carrier holds the wake's two powers alone.

use crate::history::mark_key;
use crate::laboratory::*;
use crate::placement::claim_for;
use pack_talk::forms::{WakeLine, WakeMark, names};
use pack_talk::placed::{Action, GuardedWake};
use pack_talk::{declaration, powers, verbs, words};

const WORDS: &str = "the same words, whoever writes them";
const OWNERS: &str = "the Owner's words in the room";
const ANSWER: &str = "an answer in the room";
const JOB_END: &str = "a job's end in the room";
const TIMER: &str = "the wake the lead set: count the pages";
const FAR: &str = "wake not before 4102444800";

fn token(wake: &WakeLine) -> &str {
    let clock = wake.clock.as_ref().expect("the clock runs");
    clock.due_token.as_deref().expect("work is due")
}

struct House {
    lab: Lab,
    lead: LetIn,
    peer: LetIn,
    carrier: LetIn,
}

impl House {
    fn open() -> Self {
        let mut lab = Lab::open();
        let lead = lab.person("lead");
        let peer = lab.person("peer");
        let carrier = lab.agent("carrier", &[powers::WAKE_READ, powers::WAKE_TAKE]);
        lab.enrol(30, 20);
        lab.say_wakes(None, "resumed");
        Self {
            lab,
            lead,
            peer,
            carrier,
        }
    }

    fn note(&mut self, title: &str, tags: &[&str]) -> Id {
        self.lab.vault.machine.later(1_000);
        self.lab
            .note(None, title, tags, "the next wake's reason: count the pages")
    }

    fn owner(&mut self, to: &[Id]) -> Id {
        self.lab.post(None, self.lab.to(to), WORDS).turn
    }

    fn by(&mut self, who: LetIn) -> Id {
        self.lab.say(Some(who.key), WORDS).turn
    }

    fn job_end(&mut self) -> Id {
        self.lab
            .post_with(None, verbs::TURN_JOB_END, &turn(self.lab.to(&[]), WORDS))
            .turn
    }

    fn wake(&mut self, verb: Name, lead: LetIn, expect_entry: Option<String>) -> WakeLine {
        let mut args = self.lab.wake_args(lead.person.0);
        args.page = Some(2);
        args.expect_entry = expect_entry;
        self.lab.done(Some(self.carrier.key), verb, &args)
    }

    fn read(&mut self, lead: LetIn) -> WakeLine {
        self.wake(verbs::WAKE_READ, lead, None)
    }

    fn take(&mut self, lead: LetIn, reason: &str) -> (WakeLine, WakeMark) {
        let read = self.read(lead);
        assert_eq!(
            (read.line, read.taken),
            (format!("due now: {reason}"), false)
        );
        let taken = self.wake(verbs::WAKE_TAKE, lead, read.entry.clone());
        assert_eq!(
            (taken.line.as_str(), taken.taken),
            (format!("taken: {reason}").as_str(), true)
        );
        assert_eq!(taken.takes, read.takes + 1);
        assert_eq!(
            (taken.rows, &taken.clock, &taken.entry),
            (read.rows, &read.clock, &read.entry)
        );
        let mark = self.mark(lead);
        assert_eq!(
            (mark.takes, mark.by),
            (taken.takes, self.carrier.person.0),
            "one take, the carrier's"
        );
        (taken, mark)
    }

    /// The lead's mark as stored, in the form it always had. The vault is closed and opened for it.
    fn mark(&mut self, lead: LetIn) -> WakeMark {
        let key = mark_key(self.lab.room.id, Some(lead.person.0));
        let rows = self.lab.vault.rows_and_reopen();
        let (_, row) = rows.into_iter().find(|(k, _)| *k == key).expect("a mark");
        let mark: WakeMark = decode(&row.body);
        let form = (
            mark.read_on,
            mark.wake,
            &mark.took,
            mark.by,
            mark.at,
            mark.takes,
        );
        assert_eq!(row.body, raw(&form));
        mark
    }

    fn quiet(&mut self, lead: LetIn, line: &str, mark: &WakeMark) {
        for verb in [verbs::WAKE_READ, verbs::WAKE_TAKE] {
            let got = self.wake(verb, lead, None);
            assert_eq!(
                (got.line.as_str(), got.taken, got.takes),
                (line, false, mark.takes)
            );
        }
        assert_eq!(self.mark(lead), *mark);
    }
}

// Words addressed to one lead count as ordinary room turns for another.
fn mixed(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let plain = house.by(peer);
    let to_peer = house.owner(&[peer.person.0]);
    let own = house.by(lead);
    let before = house.read(lead);
    assert_eq!(before.line, format!("due now: {ANSWER}"));

    let to_lead = house.owner(&[lead.person.0]);
    let after = house.read(lead);
    assert_eq!(after.line, format!("due now: {OWNERS}"));
    assert_ne!(token(&after), token(&before));

    let to_all = house.owner(&[]);
    let incomplete = half(house.lab.to(&[lead.person.0]), WORDS);
    house.lab.post_with(None, verbs::TURN_POST, &incomplete);
    let job = house.job_end();
    let timer = house.note("wake not before 1", &["wake", "wake-entry:plan"]);

    let (taken, mark) = house.take(lead, OWNERS);
    assert_eq!(taken.entry.as_deref(), Some("plan"));
    assert_eq!(taken.rows, 9, "seven turns, the resume and the timer");
    assert_eq!(mark.took, [to_lead, to_all, plain, to_peer, job, timer]);
    assert_eq!(mark.read_on.unwrap().turn, job);
    assert_eq!((mark.wake, mark.takes), (Some(timer), 1));
    house.quiet(lead, "nothing due", &mark);

    let (_, other) = house.take(peer, OWNERS);
    assert_eq!(other.took, [to_peer, to_all, own, to_lead, job, timer]);
    house.quiet(peer, "nothing due", &other);
    assert_eq!(house.mark(lead), mark, "the peer's take is not the lead's");
}

fn no_choice(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let (job, plain) = (house.job_end(), house.by(peer));
    let timer = house.note("wake not before 1", &["wake"]);
    assert_eq!(house.take(lead, ANSWER).1.took, [job, plain, timer]);
    let (plain, job) = (house.by(peer), house.job_end());
    assert_eq!(house.take(lead, JOB_END).1.took, [plain, job]);

    let (one, two) = (house.owner(&[]), house.owner(&[lead.person.0]));
    let timer = house.note("wake not before 1", &["wake"]);
    assert_eq!(house.take(lead, ANSWER).1.took, [one, two, timer]);
    let timer = house.note("wake not before 1", &["wake"]);
    let (_, spent) = house.take(lead, TIMER);
    assert_eq!(spent.took, [timer]);

    // A pause hides the choice and takes nothing. A timer still to come outlives the take.
    house.note(FAR, &["wake"]);
    let (plain, his) = (house.by(peer), house.owner(&[]));
    house.note("paused", &["wake-pause"]);
    house.quiet(lead, "paused", &spent);
    house.note("resumed", &["wake-pause"]);
    let (_, mark) = house.take(lead, OWNERS);
    assert_eq!(mark.took, [his, plain]);
    assert_eq!(mark.wake, Some(timer));
    house.quiet(lead, "not before 4102444800: count the pages", &mark);
}

// Truncation of the summary must never redeliver an omitted turn.
fn beyond_the_summary(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let plain: Vec<Id> = (0..66).map(|_| house.by(peer)).collect();
    let his = house.owner(&[lead.person.0]);
    let (_, mark) = house.take(lead, OWNERS);
    assert_eq!(mark.took, [&[his], &plain[..63]].concat());
    assert_eq!(mark.read_on.unwrap().turn, his);
    house.quiet(lead, "not before 4102444800: count the pages", &mark);
    let page = house.lab.page(Some(lead.key));
    assert_eq!(page.next_after, None);
    let ids = crate::history::turn_ids(&page.turns);
    assert!(ids.ends_with(&[&plain[..], &[his]].concat()));
    assert!(
        page.turns
            .iter()
            .rev()
            .take(plain.len() + 1)
            .all(|turn| turn.messages.iter().any(|message| message.text.is_some()))
    );
}

/// A placed world's claim stores the same choice, and one made before his words came is not theirs.
fn placed(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    house.lab.place_carrier(lead, house.carrier, "authority");
    let mut args = house.lab.wake_args(lead.person.0);
    args.page = Some(2);
    let read = |house: &mut House| {
        let read = house.lab.guarded_read(house.carrier, &args);
        Action::Claim(claim_for(house.lab.room.place, &read, "win"))
    };
    let plain = house.by(peer);
    let early = read(house);
    let his = house.owner(&[lead.person.0]);
    let late = house.lab.guarded_take(house.carrier, &args, &early);
    assert_eq!(word(late), words::SHAPE_REFUSED);

    let claim = read(house);
    let answer = house.lab.guarded_take(house.carrier, &args, &claim);
    let won: GuardedWake = decode(&done(answer, &verbs::WAKE_TAKE).0);
    assert_eq!(won.line.line, format!("taken: {OWNERS}"));
    assert_eq!(house.mark(lead).took, [his, plain]);
}

#[test]
fn owner_wake_batch() {
    let talk = declaration();
    core_pack::validate(&talk).unwrap();
    for (name, power, writes) in [
        (verbs::WAKE_READ, powers::WAKE_READ, false),
        (verbs::WAKE_TAKE, powers::WAKE_TAKE, true),
    ] {
        let verb = talk.verbs.iter().find(|v| v.name == name).unwrap();
        assert_eq!(
            (&verb.input, &verb.output),
            (&names::WAKE_ARGS, &names::WAKE_LINE)
        );
        assert_eq!((&verb.power, verb.is_write()), (&power, writes));
    }
    let mut house = House::open();
    mixed(&mut house);
    no_choice(&mut house);
    beyond_the_summary(&mut house);
    placed(&mut house);
}

//! A watch rule of the Owner's Setting `talk.watch.rules` makes a lead's wake due by the samples its one reader makes of
//! a note's count (`talk.watch.sample`): once for each episode or civil slot, and never by a bare call.

use super::laboratory::entity_writer::{Entity, EntityWriter};
use super::laboratory::*;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_talk::forms::*;
use pack_talk::{keys, kinds, powers, verbs, words};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const PUT: Name = Name::new("notes.put");

struct Lane {
    lab: Lab,
    carrier: LetIn,
    reader: LetIn,
    lead: LetIn,
}

impl Lane {
    fn open() -> Lane {
        let notes = EntityWriter::of("notes", Name::new("notes.note"));
        let mut lab = Lab::with(
            pack_talk::declaration(),
            Build::default().with_pack(notes.0.clone(), notes),
        );
        Lane {
            // It holds no power to read: the core's check of the room's roster answers for it.
            carrier: lab.agent("carrier", &[powers::WAKE_READ, powers::WAKE_TAKE]),
            reader: lab.agent("reader", &[powers::WATCH_SAMPLE, READ]),
            lead: lab.person("lead"),
            lab,
        }
    }

    fn rule(&self, name: &str, threshold: i64, fields: Value) -> Value {
        let mut rule = json!({
            "rule": name, "read": "notes.note.count", "world": self.lab.room.place.world,
            "facet": "*", "relationship": "*", "project": "*", "room": self.lab.room.id,
            "lead": self.lead.person, "reader": self.reader.person, "revision": 1,
            "threshold": threshold, "duration_ms": 0, "slot_ms": 0,
        });
        let own = rule.as_object_mut().unwrap();
        own.extend(fields.as_object().unwrap().clone());
        rule
    }

    /// The Owner's note `origin` with this count: a sample of it as the rule's reader makes it.
    fn note(&mut self, rule: &str, origin: &str, tag: &str, count: i64) -> Sample {
        let field = |name: &str, value: String| (name.to_string(), value);
        let entity = Entity {
            origin: format!("note:{origin}").into(),
            label: origin.into(),
            fields: [field("tags", tag.into()), field("count", count.to_string())].into(),
            text: String::new(),
        };
        let subject: Id = self.lab.done(None, PUT, &entity);
        let row = &self.lab.rows(&TABLE_ENTITY)[&RowKey::by_id(TABLE_ENTITY, subject)];
        Sample {
            rule: rule.into(),
            revision: 1,
            cut: row.stamp.when.0,
            subject,
            values: BTreeMap::from([("count".into(), count)]),
            versions: vec![row.version()],
        }
    }

    fn sampled(&mut self, who: LetIn, sample: &Sample) -> bool {
        let told: Sampled = self.lab.done(Some(who.key), verbs::WATCH_SAMPLE, sample);
        told.accepted
    }

    /// A note at this count, sampled.
    fn count(&mut self, rule: &str, origin: &str, count: i64) -> Sample {
        let sample = self.note(rule, origin, "", count);
        assert!(self.sampled(self.reader, &sample));
        sample
    }

    fn read(&mut self) -> WakeLine {
        self.lab.wake(Some(self.carrier.key), self.lead.person.0)
    }

    fn take(&mut self) -> CallAnswer {
        let args = self.lab.wake_args(self.lead.person.0);
        self.lab
            .call(Some(self.carrier.key), verbs::WAKE_TAKE, &args)
    }

    fn quiet(&mut self) -> bool {
        let read = self.read();
        read.line == "nothing due" && read.watch_ids.is_empty()
    }
}

/// A resumed clock with one sampled hit and no timer or room turn.
pub(super) fn watch_only_wake() -> (Lab, LetIn, LetIn) {
    let mut lane = Lane::open();
    lane.lab.enrol(60, 2);
    lane.note("", "resumed", "wake-pause", 0);
    let rule = lane.rule("inbox", 3, json!({}));
    lane.lab.set(keys::WATCH_RULES, json!([rule]));
    lane.count("inbox", "waiting", 5);
    (lane.lab, lane.lead, lane.carrier)
}

#[test]
fn lane_piece() {
    let mut lane = Lane::open();
    let reader = lane.reader;
    let good = lane.note("inbox", "a", "", 5);
    assert!(!lane.sampled(reader, &good), "no rule, no sample");
    let inbox = lane.rule("inbox", 3, json!({}));
    let wide = lane.rule("wide", 3, json!({"world": id("another world")}));
    let torn = lane.rule("torn", 3, json!({"slot_ms": "none"}));
    lane.lab.set(keys::WATCH_RULES, json!([inbox, wide, torn]));

    // A sample that is not the rule's own is not taken and writes nothing.
    let sample = |change: fn(&mut Sample)| {
        let mut sample = good.clone();
        change(&mut sample);
        sample
    };
    let intruder = lane.lab.agent("intruder", &[powers::WATCH_SAMPLE, READ]);
    assert!(!lane.sampled(intruder, &good));
    for wrong in [
        sample(|s| s.revision = 2),
        sample(|s| s.rule = "wide".into()),
        sample(|s| s.rule = "torn".into()),
        sample(|s| s.cut += 1_000_000),
        sample(|s| s.cut -= 1),
        sample(|s| s.versions.clear()),
        sample(|s| s.subject = id("no note")),
        sample(|s| s.values = [("count".into(), 6)].into()),
    ] {
        assert!(!lane.sampled(reader, &wrong), "{wrong:?}");
    }
    assert!(lane.quiet() && lane.lab.rows(&kinds::WATCH_HIT).is_empty());

    // Two notes over the threshold are two hits, and one take spends both. Sampled again, the episode is not due again.
    assert!(lane.sampled(reader, &good));
    lane.count("inbox", "b", 7);
    let read = lane.read();
    assert_eq!(read.line, "due now: the watch inbox came due");
    assert_eq!(read.watch_ids.len(), 2);
    lane.lab.leave(reader);
    assert!(lane.quiet(), "its reader is out of the room");
    lane.lab.join(reader);
    let took: WakeLine = decode(&done(lane.take(), &verbs::WAKE_TAKE).0);
    assert_eq!((took.taken, took.watch_ids), (true, read.watch_ids));
    assert!(lane.sampled(reader, &good) && lane.quiet());

    // Below the threshold the episode ends; the next one is due once, also of two takes read at once.
    lane.count("inbox", "a", 1);
    let anew = lane.count("inbox", "a", 9);
    assert_eq!(lane.read().watch_ids.len(), 1);
    let kept = lane.lab.steps.keep_aside(verbs::WAKE_TAKE);
    assert_eq!(word(lane.take()), KEPT_ASIDE);
    done(lane.take(), &verbs::WAKE_TAKE);
    kept.commit();
    assert_eq!(word(lane.take()), core_gate::words::STALE);
    assert!(lane.sampled(reader, &anew) && lane.quiet());

    // A rule with a duration: due once the count has held for it, with no other sample.
    let slow = lane.rule("slow", 100, json!({"duration_ms": 60_000}));
    let daily = lane.rule("daily", 1_000, json!({"slot_ms": 60_000}));
    lane.lab.set(keys::WATCH_RULES, json!([slow, daily]));
    lane.count("slow", "queue", 150);
    assert!(lane.quiet());
    lane.lab.vault.machine.later(61_000);
    assert_eq!(lane.read().line, "due now: the watch slow came due");
    lane.count("slow", "queue", 50);
    assert!(lane.quiet());

    // A rule with a civil slot, paused through three of them: one present hit after the resume.
    lane.note("", "paused", "wake-pause", 0);
    let sample = lane.count("daily", "backlog", 2_000);
    for _ in 0..3 {
        assert_eq!(lane.read().line, "paused");
        lane.lab.vault.machine.later(60_000);
        assert!(lane.sampled(reader, &sample));
    }
    lane.note("", "resumed", "wake-pause", 0);
    let read = lane.read();
    assert_eq!(read.line, "due now: the watch daily came due");
    assert_eq!(read.watch_ids.len(), 1);
}

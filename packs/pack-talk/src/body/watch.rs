//! A lead's wake made due by a stored read (row lane-stored-read-makes-wake-due).
//!
//! The Owner's Risky Setting `talk.watch.rules` is a list of rules, each a map that holds these
//! keys: its unique name (`rule`), the one typed saved read it watches (`read`,
//! `notes.note.count`), its exact target (the place's `world`, `facet`, `relationship` and
//! `project`, an axis `*` for whole or a 66-hex id, and the `room` and `lead` whose wake it makes
//! due), its restricted `reader`, its `revision`, and its predicate: a count of at least
//! `threshold` held for `duration_ms` of vault time, one hit for each episode (`slot_ms` 0) or for
//! each civil slot of `slot_ms`. An entry that is not whole, or whose name another entry bears, is
//! no rule. A rule's rows are keyed by its identity over every field, so a rule changed in any way
//! (retargeted, another reader, another revision) finds nothing it watched before.
//!
//! Only a rule's reader makes a wake due, by an attested sample of its read at the rule's exact
//! place (`talk.watch.sample`), never by a bare call: the sample is checked against the rule and
//! its revision, the place, the reader's own direct call and its membership of the room now (the
//! core's scoped roster read; for a caller it gives none, the core's check of the room's roster
//! for the pack that keeps the conversations), and the live note at the place: its version, its
//! count, and the sample's cut, the vault time in milliseconds the read was cut at, which falls
//! between that version's write and the call. An episode is one run of samples at or above the
//! threshold, held since the cut of its first; it makes a hit due once it has held for
//! `duration_ms` of vault time: the hit of that episode (`slot_ms` 0) or of the civil slot of the
//! moment. A sample keeps the hit due at its call in `talk.watch.hit`, once for each (rule,
//! subject, episode or civil slot), and a newer one replaces the subject's older ones.
//! `talk.wake.read` and `talk.wake.take` name in `watch_ids` the hits due at their own call, each
//! checked again, one at most for each subject, so a pause that spans many slots leaves one present
//! hit; a take spends them under the compare of the lead's mark. No turn is written and no clock is
//! kept: every time is the vault's.

use super::{Call, done, refuse};
use crate::forms::{Sample, Sampled, WakeArgs};
use crate::kept_forms::conversation_row_key;
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, InnerCall, READ_ROSTER};
use core_pack_api::{ScopeRoster, ScopeRosterQuery};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The one typed saved read a rule may watch: the count of one note.
const READ: &str = "notes.note.count";
/// The kind of the note a sample is about (the pack `notes`).
const NOTE: Name = Name::new("notes.note");
/// The read's one typed value, the note's field of that name.
const COUNT: &str = "count";
/// The keys a rule's map must hold, each of its type.
const FIELDS: [&str; 13] = [
    "rule",
    "read",
    "world",
    "facet",
    "relationship",
    "project",
    "room",
    "lead",
    "reader",
    "revision",
    "threshold",
    "duration_ms",
    "slot_ms",
];
const RULE: Purpose = Purpose::new("talk.watch.rule");
const HIT: Purpose = Purpose::new("talk.watch.hit");
/// After a rule's and a subject's ids: the subject's last sample.
const SEEN: &[u8] = b"/seen";
/// After a rule's and a subject's ids: a hit, then its episode or slot (8 bytes, big-endian).
const HITS: &[u8] = b"/hit/";

/// One rule of `talk.watch.rules`, read whole.
struct Rule {
    name: String,
    place: Place,
    room: Id,
    lead: Id,
    reader: Id,
    revision: u64,
    threshold: i64,
    duration_ms: u64,
    slot_ms: u64,
}

impl Rule {
    /// The rule's identity over every field.
    fn id(&self) -> Id {
        let whole = (
            &self.name,
            READ,
            self.place,
            self.room,
            self.lead,
            self.reader,
        );
        let predicate = (
            self.revision,
            self.threshold,
            self.duration_ms,
            self.slot_ms,
        );
        Id::of(
            RULE,
            &[&postcard::to_allocvec(&(whole, predicate)).expect("plain data")],
        )
    }

    /// The episode or civil slot whose hit is due at `at`, the count having held since `since`;
    /// `None` before `duration_ms` has passed. Slot 0: one hit an episode, keyed by its start.
    fn due_slot(&self, since: Moment, at: Moment) -> Option<u64> {
        let held = at.0.saturating_sub(since.0) >= self.duration_ms;
        held.then(|| at.0.checked_div(self.slot_ms).unwrap_or(since.0))
    }

    /// Every row of the rule, under the room's conversation key.
    fn prefix(&self) -> Vec<u8> {
        let conversation = conversation_row_key(self.room).key;
        [conversation.as_slice(), b"/watch/", &self.id().to_stored()].concat()
    }

    /// The row of `subject` that `tail` names.
    fn key(&self, subject: Id, tail: &[u8]) -> RowKey {
        let key = [self.prefix().as_slice(), &subject.to_stored(), tail].concat();
        RowKey::new(kinds::WATCH_HIT, key)
    }

    /// The row of `subject`'s hit of `slot`.
    fn hit_key(&self, subject: Id, slot: u64) -> RowKey {
        self.key(subject, &[HITS, &slot.to_be_bytes()].concat())
    }

    /// The id `watch_ids` names `subject`'s hit of `slot` by: one for each rule, subject and slot.
    fn hit_id(&self, subject: Id, slot: u64) -> Id {
        let parts: [&[u8]; 3] = [
            &self.id().to_stored(),
            &subject.to_stored(),
            &slot.to_be_bytes(),
        ];
        Id::of(HIT, &parts)
    }
}

/// A subject's last sample: its cut, the versions it was read from, its count, and since when, in
/// vault time, the count has held the threshold: the cut of the episode's first sample (`None`: it
/// does not hold it).
#[derive(Serialize, Deserialize)]
struct Seen {
    cut: u64,
    versions: Vec<Id>,
    count: i64,
    since: Option<Moment>,
}

/// One hit: its id, as `watch_ids` names it, when it came due, and whether a take spent it.
#[derive(Serialize, Deserialize)]
struct Hit {
    id: Id,
    at: Moment,
    taken: bool,
}

/// The rules in force: every entry that reads whole, and none whose name another entry bears.
fn rules(cx: &ActContext) -> Vec<Rule> {
    let Some(Value::List(entries)) = cx.settings.get(&keys::WATCH_RULES) else {
        return Vec::new();
    };
    let mut bearers: BTreeMap<&str, usize> = BTreeMap::new();
    for name in entries.iter().filter_map(name_of) {
        *bearers.entry(name).or_default() += 1;
    }
    let once = |entry: &&Value| name_of(entry).is_some_and(|name| bearers[name] == 1);
    entries.iter().filter(once).filter_map(rule_of).collect()
}

/// The name an entry bears, whether or not it reads whole as a rule.
fn name_of(entry: &Value) -> Option<&str> {
    match entry {
        Value::Map(fields) => match fields.get("rule") {
            Some(Value::Text(name)) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// One entry as a rule: a map holding every key of a rule, each of its type.
fn rule_of(entry: &Value) -> Option<Rule> {
    let Value::Map(fields) = entry else {
        return None;
    };
    let whole = FIELDS.iter().all(|key| fields.contains_key(*key));
    let text = |key: &str| match fields.get(key) {
        Some(Value::Text(text)) => Some(text.as_str()),
        _ => None,
    };
    let int = |key: &str| match fields.get(key) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    let count = |key: &str| int(key).and_then(|n| u64::try_from(n).ok());
    let id = |key: &str| text(key).and_then(id_of);
    let axis = |key: &str| match text(key)? {
        "*" => Some(Axis::Whole),
        other => id_of(other).map(Axis::One),
    };
    let read = text("read") == Some(READ);
    let name = text("rule").filter(|name| whole && read && !name.is_empty())?;
    Some(Rule {
        name: name.to_owned(),
        place: Place {
            world: id("world")?,
            facet: axis("facet")?,
            relationship: axis("relationship")?,
            project: axis("project")?,
        },
        room: id("room")?,
        lead: id("lead")?,
        reader: id("reader")?,
        revision: count("revision")?,
        threshold: int("threshold")?,
        duration_ms: count("duration_ms")?,
        slot_ms: count("slot_ms")?,
    })
}

/// An id from its 66 lowercase hex digits.
fn id_of(text: &str) -> Option<Id> {
    Id::from_stored(&hex::decode::<33>(text)?)
}

/// `talk.watch.sample`: one sample of a rule's read, taken only when it is the rule's own (the
/// module's words); one that is not is answered `accepted: false` and writes nothing. `current` is
/// the revision of the rule the sample names, 0 when there is no such rule.
pub(crate) fn sample(call: &Call<'_>, sample: Sample) -> Result<Answer, Refusal> {
    let rule = rules(call.cx)
        .into_iter()
        .find(|rule| rule.name == sample.rule);
    let current = rule.as_ref().map_or(0, |rule| rule.revision);
    let batch = match rule.filter(|rule| attested(call, rule, &sample)) {
        Some(rule) => kept(call, &rule, &sample)?,
        None => None,
    };
    let sampled = Sampled {
        accepted: batch.is_some(),
        current,
    };
    Ok(done(&sampled, batch.unwrap_or_else(Batch::new)))
}

/// The sample is the rule's own: of its revision, made by its reader's own call (no body's) at the
/// rule's exact place, read from the live note at the place as it stands (`Note::read_by`); and the
/// reader is in the room now.
fn attested(call: &Call<'_>, rule: &Rule, sample: &Sample) -> bool {
    let actor = call.cx.actor;
    let by_the_reader = actor.kind == HolderKind::Person && actor.id == rule.reader;
    sample.revision == rule.revision
        && call.cx.place == rule.place
        && by_the_reader
        && !call.core.called_by_a_body()
        && live(call, sample.subject).is_some_and(|note| note.read_by(sample, call.cx.at))
        && in_now(
            call,
            room_roster(call, rule.room).as_ref(),
            rule.room,
            rule.reader,
        )
}

/// What a sample writes: the subject's last sample, and the hit of its episode or civil slot once
/// the count has held the threshold for `duration_ms` of vault time, since the cut of the episode's
/// first sample, at this call. `None`: the sample holds no count, and nothing is written.
fn kept(call: &Call<'_>, rule: &Rule, sample: &Sample) -> Result<Option<Batch>, Refusal> {
    let at = call.cx.at;
    let key = rule.key(sample.subject, SEEN);
    let stored = call.view.get(&key);
    let unreadable = || {
        refuse(
            words::INPUT_UNREADABLE,
            "a watch's row does not read back".into(),
        )
    };
    let before: Option<Seen> = match &stored {
        Some(row) => Some(read_back(row).ok_or_else(unreadable)?),
        None => None,
    };
    let Some(&count) = sample.values.get(COUNT) else {
        return Ok(None);
    };
    let held_since = before.and_then(|seen| seen.since);
    let since = (count >= rule.threshold).then(|| held_since.unwrap_or(Moment(sample.cut)));
    let versions = sample.versions.clone();
    let seen = Seen {
        cut: sample.cut,
        versions,
        count,
        since,
    };
    let batch = Batch::new()
        .expect(key.clone(), expected(stored.as_ref()))
        .put(Draft::of(key, kinds::WATCH_HIT, call.cx.place, &seen));
    Ok(Some(
        match since.and_then(|since| rule.due_slot(since, at)) {
            Some(slot) => hit(call, rule, sample.subject, slot, batch),
            None => batch,
        },
    ))
}

/// The batch with the hit of `slot`, written once: a slot already kept, spent or not, is not
/// written again, and the subject's hits of earlier slots go, so it has one present hit at most.
fn hit(call: &Call<'_>, rule: &Rule, subject: Id, slot: u64, batch: Batch) -> Batch {
    let key = rule.hit_key(subject, slot);
    if call.view.get(&key).is_some() {
        return batch;
    }
    let earlier = call
        .view
        .scan(&kinds::WATCH_HIT, &rule.key(subject, HITS).key);
    let batch = earlier.into_iter().fold(batch, |batch, (old, row)| {
        let old = RowKey::new(kinds::WATCH_HIT, old);
        batch
            .expect(old.clone(), Expected::Version(row.version()))
            .delete(old)
    });
    let hit = Hit {
        id: rule.hit_id(subject, slot),
        at: call.cx.at,
        taken: false,
    };
    batch.expect(key.clone(), Expected::Absent).put(Draft::of(
        key,
        kinds::WATCH_HIT,
        call.cx.place,
        &hit,
    ))
}

/// The hits a wake read or take finds due; `rows`: the watch's rows it read.
#[derive(Default)]
pub(crate) struct Due {
    hits: Vec<Found>,
    rule: Option<String>,
    pub(crate) rows: u64,
}

/// A hit due: its row's key, place and version as it was read (`Expected::Absent`: no sample or
/// take has written it yet), and the hit.
struct Found {
    key: RowKey,
    place: Place,
    expected: Expected,
    hit: Hit,
}

impl Due {
    /// What the wake's line says of the hits, when there are any: the first rule's name.
    pub(crate) fn reason(&self) -> Option<String> {
        self.rule
            .as_ref()
            .map(|rule| format!("the watch {rule} came due"))
    }

    pub(crate) fn ids(&self) -> Vec<Id> {
        self.hits.iter().map(|found| found.hit.id).collect()
    }

    /// The take's batch with every hit spent, each expected as it was read: of two takes at once,
    /// one commits and the other is refused, as by the lead's mark, so a hit is spent once.
    pub(crate) fn spend(self, batch: Batch) -> Batch {
        self.hits.into_iter().fold(batch, |batch, found| {
            let spent = Hit {
                taken: true,
                ..found.hit
            };
            let draft = Draft::of(found.key.clone(), kinds::WATCH_HIT, found.place, &spent);
            batch.expect(found.key, found.expected).put(draft)
        })
    }
}

/// The hits due for `args.lead` in `args.room` at the act's place, none while the wake is paused:
/// of each rule in force that names the room, the lead and this exact place, whose reader is in
/// the room now (`in_now`, for this act's caller), the present hits.
pub(crate) fn due(call: &Call<'_>, args: &WakeArgs, paused: bool) -> Due {
    if paused {
        return Due::default();
    }
    let mut due = Due::default();
    let mut roster = None;
    let place = call.cx.place;
    let named =
        |rule: &Rule| rule.room == args.room && rule.lead == args.lead && rule.place == place;
    for rule in rules(call.cx).into_iter().filter(named) {
        let rule_id = rule.id();
        let prefix = [
            conversation_row_key(rule.room).key.as_slice(),
            b"/watch/",
            &rule_id.to_stored(),
        ]
        .concat();
        let rows = call.view.scan(&kinds::WATCH_HIT, &prefix);
        due.rows += rows.len() as u64;
        let found = present(call, &rule, rule_id, &prefix, rows);
        if found.is_empty() {
            continue;
        }
        let people = roster.get_or_insert_with(|| room_roster(call, args.room));
        if in_now(call, people.as_ref(), args.room, rule.reader) {
            due.rule.get_or_insert(rule.name);
            due.hits.extend(found);
        }
    }
    due
}

/// The rule's present hits, one at most for each subject it has sampled (`due_now`), in the order
/// of the subjects' ids.
fn present(
    call: &Call<'_>,
    rule: &Rule,
    rule_id: Id,
    prefix: &[u8],
    rows: Vec<(Vec<u8>, Row)>,
) -> Vec<Found> {
    let mut seen: BTreeMap<Id, Seen> = BTreeMap::new();
    let mut kept: BTreeMap<Vec<u8>, Row> = BTreeMap::new();
    for (key, row) in rows {
        let Some((subject, tail)) = key.strip_prefix(prefix).and_then(subject_of) else {
            continue;
        };
        if tail == SEEN {
            seen.extend(read_back(&row).map(|last| (subject, last)));
        } else {
            kept.insert(key, row);
        }
    }
    seen.into_iter()
        .filter_map(|(subject, last)| due_now(call, rule, rule_id, prefix, subject, &last, &kept))
        .collect()
}

/// The hit of `subject` due at this act's vault time: once the episode its last sample holds has
/// held the threshold for `duration_ms`, the hit of that episode or of the civil slot of now, while
/// that sample still reads the live note at this place as it stands. None when a take spent it or
/// its row does not read back; one no sample has written yet is spent as absent.
fn due_now(
    call: &Call<'_>,
    rule: &Rule,
    rule_id: Id,
    prefix: &[u8],
    subject: Id,
    last: &Seen,
    kept: &BTreeMap<Vec<u8>, Row>,
) -> Option<Found> {
    let slot = rule.due_slot(last.since?, call.cx.at)?;
    let key = RowKey::new(
        kinds::WATCH_HIT,
        [prefix, &subject.to_stored(), HITS, &slot.to_be_bytes()].concat(),
    );
    match kept.get(&key.key) {
        None => {
            live_version(call, subject).filter(|version| last.versions == [*version])?;
            let parts: [&[u8]; 3] = [
                &rule_id.to_stored(),
                &subject.to_stored(),
                &slot.to_be_bytes(),
            ];
            let hit = Hit {
                id: Id::of(HIT, &parts),
                at: call.cx.at,
                taken: false,
            };
            Some(Found {
                key,
                place: call.cx.place,
                expected: Expected::Absent,
                hit,
            })
        }
        Some(row) => {
            let hit = read_back::<Hit>(row).filter(|hit| !hit.taken)?;
            live_version(call, subject).filter(|version| last.versions == [*version])?;
            Some(Found {
                key,
                place: row.place,
                expected: Expected::Version(row.version()),
                hit,
            })
        }
    }
}

/// A watch key's subject, and what follows it.
fn subject_of(tail: &[u8]) -> Option<(Id, &[u8])> {
    let (subject, rest) = tail.split_at_checked(33)?;
    Some((Id::from_stored(subject)?, rest))
}

/// A live note as it stands: its version, when that version was written, and its count (`None`
/// when its field `count` holds no whole number).
struct Note {
    version: Id,
    written: Moment,
    count: Option<i64>,
}

impl Note {
    /// The sample was read from this note as it stands: of its version alone, of its count alone,
    /// at a cut in vault time no earlier than the version's write and no later than `at`.
    fn read_by(&self, sample: &Sample, at: Moment) -> bool {
        let values = self
            .count
            .map(|count| BTreeMap::from([(COUNT.to_owned(), count)]));
        sample.versions == [self.version]
            && values.is_some_and(|values| sample.values == values)
            && (self.written.0..=at.0).contains(&sample.cut)
    }
}

/// Version of a live note `subject` at the act's exact place without decoding its `EntityBody`.
fn live_version(call: &Call<'_>, subject: Id) -> Option<Id> {
    let key = RowKey::by_id(TABLE_ENTITY, subject);
    let row = call.core.memory().read_row(call.view, &key)?;
    (row.kind == NOTE && row.place == call.cx.place).then(|| row.version())
}

/// The live note `subject` at the act's exact place, as Memory gives it through the act's view:
/// `None` for a note not there, archived, not shown, or at another place.
fn live(call: &Call<'_>, subject: Id) -> Option<Note> {
    let key = RowKey::by_id(TABLE_ENTITY, subject);
    let row = call.core.memory().read_row(call.view, &key)?;
    let count = row
        .read::<EntityBody>()
        .and_then(|body| body.fields.get(COUNT)?.parse().ok());
    (row.kind == NOTE && row.place == call.cx.place).then(|| Note {
        version: row.version(),
        written: row.stamp.when,
        count,
    })
}

/// The room's people as the core's scoped roster read gives them to this act's caller, who must be
/// in the room now (or be its Owner) and hold the power to read; `None` when it gives none.
fn room_roster(call: &Call<'_>, room: Id) -> Option<ScopeRoster> {
    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let args = postcard::to_allocvec(&query).expect("plain data");
    call.view.inner_read();
    match call.core.call_verb(
        &READ_ROSTER,
        &ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(bytes) => postcard::from_bytes::<Option<ScopeRoster>>(&bytes).ok()?,
        _ => None,
    }
}

/// Whether `who` is in `room` now: by the core's roster read when it gives this act's caller one.
/// When it gives none, as to a carrier, whose Grant holds no power to read (`tools/m3/carrier.sh`),
/// by the core's check of the room's roster for the pack that keeps the conversations, at the act's
/// place, which must find the caller in the room as well, as the roster read would.
fn in_now(call: &Call<'_>, roster: Option<&ScopeRoster>, room: Id, who: Id) -> bool {
    let Some(roster) = roster else {
        let caller = call.cx.actor.person_id();
        return caller.is_some_and(|me| call.core.room_has_member(room, me))
            && call.core.room_has_member(room, who);
    };
    roster.member(&who).is_some_and(|member| member.in_now)
}

/// A watch row's body read back whole.
fn read_back<T: DeserializeOwned>(row: &Row) -> Option<T> {
    match postcard::take_from_bytes(&row.body) {
        Ok((value, [])) if row.kind == kinds::WATCH_HIT => Some(value),
        _ => None,
    }
}

fn expected(row: Option<&Row>) -> Expected {
    row.map_or(Expected::Absent, |row| Expected::Version(row.version()))
}

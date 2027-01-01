//! Gate supplies a narrowed view. Memory owns record writes, index changes and archiving.

use crate::declaration::{DAY_MS, declaration};
use crate::forms::{
    ArchiveArgs, ArchiveOutput, DigestArgs, DigestSeen, FindArgs, ListArgs, NoteFound, NoteSeen,
    PutArgs, PutOutput,
};
use crate::{HOOK_ANNOTATE_LENGTH, JOB_DIGEST_COUNT, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    Filter, MemoryCalls, NewRecord, Query, RecordBody, RecordId, Seen, Source, TABLE_RECORD,
    WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Phase, Pin,
    read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestRow {
    pub day: u64,
    pub count: u64,
    pub counted_through: Moment,
}

/// Postcard places are prefix-free. Big-endian days keep a place's rows in day order.
pub fn digest_key(place: &Place, day: u64) -> RowKey {
    let mut key = place_prefix(place);
    key.extend_from_slice(&day.to_be_bytes());
    RowKey::new(kinds::TABLE_DIGEST, key)
}

fn place_prefix(place: &Place) -> Vec<u8> {
    postcard::to_allocvec(place).expect("a place encodes: every field is plain data")
}

pub fn day_of(at: Moment) -> u64 {
    at.0 / DAY_MS
}

#[derive(Clone, Debug)]
pub struct NotesBody {
    declaration: Declaration,
    pin: Pin,
}

impl NotesBody {
    pub fn new() -> NotesBody {
        let declaration = declaration();
        let pin = declaration.pin();
        NotesBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for NotesBody {
    fn default() -> NotesBody {
        NotesBody::new()
    }
}

// OPEN[S1-Q3] The host installs this body alongside its declaration.
impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls)
        -> Result<Answer, Refusal>
    {
        let call = Call { declaration: &self.declaration, cx, view, memory: core.memory() };
        if name == &JOB_DIGEST_COUNT {
            return Ok(call.count_digest());
        }
        // TRIAL[notes-12] Gate sends a complete ActInput frame for the declared verbs.
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name)
            .ok_or_else(|| no_such_entry(name))?;
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &verbs::PUT {
            call.put(decode(name, &args)?)
        } else if name == &verbs::ARCHIVE {
            call.archive(decode(name, &args)?)
        } else if name == &verbs::LIST {
            Ok(call.list(decode(name, &args)?))
        } else if name == &verbs::FIND {
            Ok(call.find(decode(name, &args)?))
        } else if name == &verbs::DIGEST_READ {
            let _: DigestArgs = decode(name, &args)?;
            Ok(call.digest_read())
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, point: &HookPoint)
        -> Result<Vec<HookOutcome>, Refusal>
    {
        if hook != &HOOK_ANNOTATE_LENGTH {
            return Err(no_such_entry(hook));
        }
        let unreadable = || Refusal::new(words::HOOK_POINT_UNREADABLE,
            format!("the hook {hook} reads the result of {} only", verbs::PUT));
        if point.verb != verbs::PUT || point.phase != Phase::After {
            return Err(unreadable());
        }
        let put: PutOutput = point.result.as_deref()
            .and_then(|r| postcard::from_bytes(r).ok()).ok_or_else(unreadable)?;
        Ok(vec![HookOutcome::Annotate(format!("note of {} bytes", put.bytes))])
    }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE,
        format!("the arguments of {verb} do not read as its input form")))
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the notes pack has no verb, job or hook {name}"))
}

fn answer(value: &impl Serialize, batch: Batch) -> Answer {
    let output = postcard::to_allocvec(value).expect("an output form encodes: every field is plain data");
    Answer { output, batch, ..Answer::default() }
}

fn note_seen(key: &RowKey, row: &Row) -> Option<NoteSeen> {
    let note = Id::from_stored(&key.key)?;
    let text = row.read::<RecordBody>()?.text;
    Some(NoteSeen { note, text, written: row.stamp.when, writer: row.stamp.who })
}

fn newest(a: &NoteSeen, b: &NoteSeen) -> std::cmp::Ordering {
    b.written.cmp(&a.written).then_with(|| a.note.cmp(&b.note))
}

// TRIAL[notes-2] Memory sees the same Gate-narrowed view as the pack.
struct Call<'a> {
    declaration: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    memory: &'a dyn MemoryCalls,
}

impl Call<'_> {
    fn setting_int(&self, name: &Name) -> i64 {
        let key = self.declaration.keys.iter().find(|k| &k.name == name)
            .expect("notes declares both numeric settings");
        // SG-2 uses the strictest value for an unreadable setting and the default for absence.
        self.cx.settings.get(name).unwrap_or(&key.default).as_int()
            .or_else(|| key.strictest.as_int()).expect("an integer setting has an integer bound")
    }

    fn write_context(&self) -> WriteContext {
        // TRIAL[notes-13] The actor may be an agent, so Memory receives the lower trust class.
        let writer = Writer { id: self.cx.actor.id, class: WriterClass::Agent };
        WriteContext { writer, at: self.cx.at }
    }

    fn put(&self, args: PutArgs) -> Result<Answer, Refusal> {
        if args.text.trim().is_empty() {
            return Err(Refusal::new(words::NOTE_EMPTY, "a note has some text"));
        }
        let bytes = args.text.len() as u64;
        let cap = self.setting_int(&keys::MAX_BYTES);
        if !i64::try_from(bytes).is_ok_and(|b| b <= cap) {
            return Err(Refusal::new(words::NOTE_TOO_LONG,
                format!("the note has {bytes} bytes; the cap in force is {cap}")));
        }
        let new = NewRecord {
            place: self.cx.place,
            text: args.text,
            fields: BTreeMap::new(),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: self.cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::NOTE)
            .expect("the declaration this body is made from always holds the kind notes.note");
        let (id, batch) = self.memory.put_record(self.view, kind, &self.write_context(), new)?;
        Ok(answer(&PutOutput { note: id.0, bytes }, batch))
    }

    fn archive(&self, args: ArchiveArgs) -> Result<Answer, Refusal> {
        let key = record_key(RecordId(args.note));
        self.memory.read_row(self.view, &key)
            .filter(|row| row.kind == kinds::NOTE && row.place.is_inside(&self.cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_NOTE, "no note with that id is shown at this place"))?;
        // TRIAL[notes-10] Memory's archive mark applies on this machine only.
        let batch = self.memory.archive(self.view, &self.write_context(), &key)?;
        Ok(answer(&ArchiveOutput { note: args.note }, batch))
    }

    fn notes(&self, inside: Option<Place>) -> Vec<Seen> {
        let filter = Filter { kinds: vec![kinds::NOTE], inside, written: Window::ALWAYS };
        self.memory.read_rows(self.view, &TABLE_RECORD, &filter, 0)
    }

    fn page(&self, mut notes: Vec<impl Serialize>, asked: Option<u32>) -> Answer {
        let count = asked.map(i64::from).unwrap_or_else(|| self.setting_int(&keys::DEFAULT_COUNT));
        notes.truncate(usize::try_from(count.max(0)).unwrap_or(usize::MAX));
        answer(&notes, Batch::new())
    }

    fn list(&self, args: ListArgs) -> Answer {
        let mut notes: Vec<_> = self.notes(Some(self.cx.place)).into_iter()
            .filter_map(|s| note_seen(&s.key, &s.row)).collect();
        notes.sort_by(newest);
        self.page(notes, args.count)
    }

    // CHOICE[C71] Gate narrows before scoring. The pack ranks only the returned hits.
    // TRIAL[notes-7] All record kinds share one table, so cut the page after filtering hits.
    // TRIAL[notes-19] Gate must admit the corresponding index entries for this search.
    fn find(&self, args: FindArgs) -> Answer {
        let query = Query { words: Some(args.words), tables: vec![TABLE_RECORD], ..Query::default() };
        let mut found: Vec<_> = self.memory.plain_search(self.view, &query).into_iter()
            .filter(|f| f.row.kind == kinds::NOTE && f.row.place.is_inside(&self.cx.place))
            .filter_map(|f| note_seen(&f.hit.row, &f.row).map(|note| NoteFound { note, score: f.hit.score }))
            .collect();
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| newest(&a.note, &b.note)));
        self.page(found, args.count)
    }

    fn digests(&self, at: Option<Place>) -> impl Iterator<Item = (Vec<u8>, Row, DigestRow)> {
        let prefix = at.as_ref().map(place_prefix).unwrap_or_default();
        self.view.scan(&kinds::TABLE_DIGEST, &prefix).into_iter()
            .filter(move |(_, row)| row.kind == kinds::DIGEST && at.is_none_or(|place| row.place == place))
            .filter_map(|(key, row)| {
                let digest = row.read()?;
                Some((key, row, digest))
            })
    }

    fn digest_read(&self) -> Answer {
        let seen: Vec<_> = self.digests(Some(self.cx.place))
            .map(|(_, _, d)| DigestSeen { day: d.day, count: d.count })
            .collect();
        answer(&seen, Batch::new())
    }

    fn count_digest(&self) -> Answer {
        // TRIAL[notes-11] A stamp older than a place's cursor will never be counted.
        let mut cursor = BTreeMap::new();
        let mut held = BTreeMap::new();
        for (key, row, digest) in self.digests(None) {
            let through = cursor.entry(row.place).or_insert(Moment(0));
            *through = (*through).max(digest.counted_through);
            held.insert(key, (row, digest.count));
        }
        // TRIAL[notes-9] A job runs at the vault's log place. Its Grant bounds the view.
        let mut counts: BTreeMap<_, u64> = BTreeMap::new();
        for seen in self.notes(None) {
            let place = seen.row.place;
            let when = seen.row.stamp.when;
            let from = cursor.get(&place).copied().unwrap_or(Moment(0));
            if (from..self.cx.at).contains(&when) {
                *counts.entry((place, day_of(when))).or_default() += 1;
            }
        }
        let mut batch = Batch::new();
        let mut counted = 0u64;
        for ((place, day), n) in counts {
            counted += n;
            let key = digest_key(&place, day);
            let (expected, before) = match held.get(&key.key) {
                Some((row, count)) => (Expected::Version(row.version()), *count),
                None => (Expected::Absent, 0),
            };
            let digest = DigestRow { day, count: before + n, counted_through: self.cx.at };
            batch = batch.expect(key.clone(), expected).put(Draft::of(key, kinds::DIGEST, place, &digest));
        }
        answer(&counted, batch)
    }
}

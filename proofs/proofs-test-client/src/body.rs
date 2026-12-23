//! The compiled body of the notes pack (DESIGN.md 4.6, the fourth form; 4.7: a body does not write).
//!
//! Every entry is called by the Gate with one context, a view of one moment and the input's
//! arguments, and answers with output bytes and a `Batch`. A read answers an empty batch. The
//! power was judged before the body runs; the body checks none (DESIGN.md 4.3 item 2).
//!
//! It reaches Memory through the contract (`CoreCalls::memory`): Memory's reads behind the Gate's narrowed
//! view, and Memory's own moves for a record's put and its archive. What the reader may see is the view's to
//! decide; the body cuts only to the call's place.

use crate::declaration::{DAY_MS, DEFAULT_COUNT, declaration};
use crate::forms::{
    ArchiveArgs, ArchiveOutput, DigestArgs, DigestSeen, FindArgs, ListArgs, NoteFound, NoteSeen, PutArgs, PutOutput,
};
use crate::{HOOK_ANNOTATE_LENGTH, JOB_DIGEST_COUNT, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
// TRIAL[notes-2]: the context hands no scope value; the body reads through Memory's narrowed door (handed over by the contract), which trusts the Gate's view (memory-21), and no longer makes a stand-in scope of its own.
use core_pack_api::rows::memory::{
    Filter, MemoryCalls, NewRecord, Query, RecordBody, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Phase, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The body of a digest row: how many notes were written at the row's place on `day`, as counted
/// so far, and the moment the job counted through. The latest `counted_through` of a place's rows
/// is where the next run counts on from: the job keeps no state outside its declared rows
/// (DESIGN.md 4.3, "A pack may not rely on ... state held by the process").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestRow {
    pub day: u64,
    pub count: u64,
    pub counted_through: Moment,
}

/// The key of a digest row: the place first, so the digests of one place are one prefix, then the
/// day, so they read in day order. Postcard's encoding of a place is prefix-free (each field ends
/// where its own encoding ends), so one place's prefix never takes in another place's rows.
pub fn digest_key(place: &Place, day: u64) -> RowKey {
    let mut key = place_prefix(place);
    key.extend_from_slice(&day.to_be_bytes());
    RowKey::new(kinds::TABLE_DIGEST, key)
}

fn place_prefix(place: &Place) -> Vec<u8> {
    postcard::to_allocvec(place).expect("a place encodes: every field is plain data")
}

/// The day of a moment: whole days since 1 January 1970 on the recording clock.
pub fn day_of(at: Moment) -> u64 {
    at.0 / DAY_MS
}

/// The compiled body. It holds its own declaration, so its kinds and the defaults of its keys are
/// read from the one source the core carries the pack by.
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

    fn note_kind(&self) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|k| k.name == kinds::NOTE)
            .expect("the declaration this body is made from always holds the kind notes.note")
    }

    /// A whole-number Setting from the values in force the Gate handed in. A value that does not
    /// read as a number counts as the key's strictest (SG-2); a key not handed in reads as its default.
    fn setting_int(&self, cx: &ActContext, key: &Name, fallback: i64) -> i64 {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key);
        match cx.settings.get(key) {
            Some(v) => v.as_int().or_else(|| decl.and_then(|k| k.strictest.as_int())),
            None => decl.and_then(|k| k.default.as_int()),
        }
        .unwrap_or(fallback)
    }

    fn count(&self, cx: &ActContext, asked: Option<u32>) -> usize {
        let n = match asked {
            Some(n) => i64::from(n),
            None => self.setting_int(cx, &keys::DEFAULT_COUNT, DEFAULT_COUNT),
        };
        usize::try_from(n.max(0)).unwrap_or(usize::MAX)
    }

    /// `notes.note.put`: a record of Memory's shape at the call's place, by Memory's own move, so
    /// its word index entries land in the same batch.
    fn put(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PutArgs) -> Result<Answer, Refusal> {
        if args.text.trim().is_empty() {
            return Err(Refusal::new(words::NOTE_EMPTY, "a note has some text"));
        }
        let bytes = args.text.len() as u64;
        let cap = self.setting_int(cx, &keys::MAX_BYTES, i64::MAX);
        if i64::try_from(bytes).map_or(true, |b| b > cap) {
            return Err(Refusal::new(words::NOTE_TOO_LONG, format!("the note has {bytes} bytes; the cap in force is {cap}")));
        }
        let new = NewRecord {
            place: cx.place,
            text: args.text,
            fields: BTreeMap::new(),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            // One note per act: a repeat of the same act meets the note it wrote and is refused.
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let (id, batch) = memory.put_record(view, self.note_kind(), &write_context(cx), new)?;
        Ok(Answer { output: encode(&PutOutput { note: id.0, bytes }), batch, waits_on: None, ..Answer::default() })
    }

    /// `notes.note.archive`: Memory's archive mark on a note the caller sees at the call's place.
    fn archive(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ArchiveArgs) -> Result<Answer, Refusal> {
        let key = record_key(RecordId(args.note));
        let no_such = || Refusal::new(words::NO_SUCH_NOTE, "no note with that id is shown at this place");
        let row = memory.read_row(view, &key).ok_or_else(no_such)?;
        if row.kind != kinds::NOTE || !row.place.is_inside(&cx.place) {
            return Err(no_such());
        }
        // TRIAL[notes-10]: Memory's archive mark stays on one machine, so the archive holds only here; on every other machine the note is still listed and found.
        let batch = memory.archive(view, &write_context(cx), &key)?;
        Ok(Answer { output: encode(&ArchiveOutput { note: args.note }), batch, waits_on: None, ..Answer::default() })
    }

    /// `notes.note.list`: the newest notes the caller sees inside the call's place.
    fn list(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ListArgs) -> Result<Answer, Refusal> {
        let mut seen = self.notes_seen(cx, view, memory);
        seen.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.note.cmp(&b.note)));
        seen.truncate(self.count(cx, args.count));
        Ok(Answer { output: encode(&seen), batch: Batch::new(), waits_on: None, ..Answer::default() })
    }

    /// The notes inside the call's place, as the narrowed view gives them: archived, deleted,
    /// erased and sealed notes are not among them.
    fn notes_seen(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls) -> Vec<NoteSeen> {
        let filter = Filter { kinds: vec![kinds::NOTE], inside: Some(cx.place), written: Window::ALWAYS };
        memory
            .read_rows(view, &TABLE_RECORD, &filter, 0)
            .into_iter()
            .filter_map(|s| note_seen(&s.key, &s.row))
            .collect()
    }

    /// `notes.note.find`: the core's plain search over the index rows the view gives, narrowed
    /// before any score; the body keeps the hits that are notes inside the call's place and ranks
    /// only those: by score, then the newest first.
    // CHOICE[C71]: the core narrows a search before any cut, count or score; the pack ranks only what it is handed.
    // TRIAL[notes-19]: the Gate's view gives a pack's body no index row (gate-g3-27), so this search finds nothing in a real vault; it is exact only once the view gives index rows by `index::entry_admitted` (memory-21).
    fn find(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: FindArgs) -> Result<Answer, Refusal> {
        let n = self.count(cx, args.count);
        // Every pack's records share Memory's record table, so the query cannot name one kind: it
        // asks without a cut and the notes are picked from the hits.
        // TRIAL[notes-7]: `Query::tables` filters by table and every record kind shares `memory.record`; the cut is the body's, after the hits of other kinds are dropped.
        let query = Query {
            words: Some(args.words),
            vector: None,
            vector_space: None,
            tables: vec![TABLE_RECORD],
            limit: 0,
            inside: Vec::new(),
        };
        let mut found: Vec<NoteFound> = memory
            .plain_search(view, &query)
            .into_iter()
            .filter(|f| f.row.kind == kinds::NOTE && f.row.place.is_inside(&cx.place))
            .filter_map(|f| note_seen(&f.hit.row, &f.row).map(|note| NoteFound { note, score: f.hit.score }))
            .collect();
        found.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| b.note.written.cmp(&a.note.written))
                .then_with(|| a.note.note.cmp(&b.note.note))
        });
        found.truncate(n);
        Ok(Answer { output: encode(&found), batch: Batch::new(), waits_on: None, ..Answer::default() })
    }

    /// `notes.digest.read`: the digests at the call's place, in day order.
    fn digest_read(&self, cx: &ActContext, view: &dyn View, _args: DigestArgs) -> Result<Answer, Refusal> {
        let seen: Vec<DigestSeen> = view
            .scan(&kinds::TABLE_DIGEST, &place_prefix(&cx.place))
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::DIGEST && row.place == cx.place)
            .filter_map(|(_, row)| row.read::<DigestRow>())
            .map(|d| DigestSeen { day: d.day, count: d.count })
            .collect();
        Ok(Answer { output: encode(&seen), batch: Batch::new(), waits_on: None, ..Answer::default() })
    }

    /// The job `notes.digest.count`: for each place of a note the view gives, the notes written
    /// from that place's last count up to the run's moment, added to the digest row of each note's
    /// day. A place with nothing new gets no row. Its output is how many notes it counted.
    ///
    /// The context's place is not a bound: the Gate fires a pack's job at the vault's own place (a
    /// world no note sits in), and what the job may count is its Grant's reach, which the view
    /// applies. Every row it writes is keyed by the place of the notes it counts.
    ///
    /// The window ends at the run's moment and the next run starts there, so a note is counted
    /// once, if the Gate takes the view at the run's moment and stamps every later commit no
    /// earlier (one recording clock that only goes forward).
    // TRIAL[notes-11]: the cursor is a moment of the stamps; a note that arrives from another machine with a stamp older than the cursor is never counted.
    fn count_digest(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls) -> Result<Answer, Refusal> {
        let mut cursor: BTreeMap<Place, Moment> = BTreeMap::new();
        let mut held: BTreeMap<RowKey, (Row, DigestRow)> = BTreeMap::new();
        for (key, row) in view.scan(&kinds::TABLE_DIGEST, b"") {
            if row.kind != kinds::DIGEST {
                continue;
            }
            let Some(digest) = row.read::<DigestRow>() else { continue };
            let through = cursor.entry(row.place).or_insert(Moment(0));
            *through = (*through).max(digest.counted_through);
            held.insert(RowKey::new(kinds::TABLE_DIGEST, key), (row, digest));
        }
        // TRIAL[notes-9]: a job declares no power and no place; the Gate fires it at the vault's log place, so the count is bounded by the view (the pack's Grant), not by the context's place.
        let filter = Filter { kinds: vec![kinds::NOTE], inside: None, written: Window::ALWAYS };
        let mut counts: BTreeMap<(Place, u64), u64> = BTreeMap::new();
        for seen in memory.read_rows(view, &TABLE_RECORD, &filter, 0) {
            let when = seen.row.stamp.when;
            let from = cursor.get(&seen.row.place).copied().unwrap_or(Moment(0));
            if when >= from && when < cx.at {
                *counts.entry((seen.row.place, day_of(when))).or_default() += 1;
            }
        }
        let mut batch = Batch::new();
        let mut counted = 0u64;
        for ((place, day), n) in counts {
            counted += n;
            let key = digest_key(&place, day);
            let (expected, before) = match held.get(&key) {
                Some((row, digest)) => (Expected::Version(row.version()), digest.count),
                None => (Expected::Absent, 0),
            };
            let digest = DigestRow { day, count: before + n, counted_through: cx.at };
            batch = batch.expect(key.clone(), expected).put(Draft::of(key, kinds::DIGEST, place, &digest));
        }
        Ok(Answer { output: encode(&counted), batch, waits_on: None, ..Answer::default() })
    }
}

impl Default for NotesBody {
    fn default() -> NotesBody {
        NotesBody::new()
    }
}

// OPEN[S1-Q3]: answer A built (compiled code in a crate of its own); under B these entries cross to an organ and the declaration is unchanged.
impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    // The input is the core's whole frame (`core_pack_api::ActInput`), as the Gate hands it: the verb's
    // own form is its `args`, read off the frame as the verb's declaration says.
    // TRIAL[notes-12]: the contract does not say whether `input` is the whole frame or its `args`; the Gate hands the frame, so the body reads it with `core_pack_api::read_input`.
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::PUT {
            self.put(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::ARCHIVE {
            self.archive(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::LIST {
            self.list(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::FIND {
            self.find(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::DIGEST_READ {
            self.digest_read(cx, view, self.args_of(name, cx, input)?)
        } else if name == &JOB_DIGEST_COUNT {
            self.count_digest(cx, view, memory)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The hook after `put` annotates the receipt with the note's length, read from put's own result.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_ANNOTATE_LENGTH {
            return Err(no_such_entry(hook));
        }
        let unreadable = || Refusal::new(words::HOOK_POINT_UNREADABLE, format!("the hook {hook} reads the result of {} only", verbs::PUT));
        if point.verb != verbs::PUT || point.phase != Phase::After {
            return Err(unreadable());
        }
        let put: PutOutput = point.result.as_deref().and_then(|r| postcard::from_bytes(r).ok()).ok_or_else(unreadable)?;
        Ok(vec![HookOutcome::Annotate(format!("note of {} bytes", put.bytes))])
    }
}

/// What Memory's write is told of the writer: the proved actor, as an agent.
// TRIAL[notes-13]: the context does not say whether the person is a human or an agent, and Memory's write needs it; every note is written as an agent's (the lower trust).
fn write_context(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Agent }, at: cx.at }
}

fn note_seen(key: &RowKey, row: &Row) -> Option<NoteSeen> {
    let note = Id::from_stored(&key.key)?;
    let body = row.read::<RecordBody>()?;
    Some(NoteSeen { note, text: body.text, written: row.stamp.when, writer: row.stamp.who })
}

impl NotesBody {
    /// The verb's own form: the frame read as the verb's declaration says (a place where the verb
    /// acts at the call's place is refused by the core's word), then its `args` as the form.
    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the notes pack has no verb, job or hook {name}"))
}

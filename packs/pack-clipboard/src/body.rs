// PORTED FROM crates/oneiron/src/clipboard/intake.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/clipboard/erase.rs @ fc850abbb26
//! The compiled body of the clipboard pack. A body does not write: every entry answers a batch the Gate applies.
//! It cuts every read to the call's place and ranks only what the narrowed view gives.

use crate::cleanup::{self, ClipMeta, Policy};
use crate::declaration::declaration;
use crate::forms::{CaptureArgs, Captured, Cleaned, ClipFound, ClipPosition, ClipSeen, FindArgs, ListArgs, RemoveArgs, Removed};
use crate::{JOB_CLEANUP, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    Filter, MemoryCalls, NewRecord, Query, RecordBody, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The field of a clip's record that holds the copying machine's time (old `KEY_COPIED_AT`).
pub const FIELD_COPIED_AT_MS: &str = "copied_at_ms";

/// The generic transient mark: it says neither who made the copy nor that it is private (old `TRANSIENT_TYPE`).
pub const TRANSIENT_MARK: &str = "org.nspasteboard.TransientType";

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct ClipboardBody {
    declaration: Declaration,
    pin: Pin,
}

impl ClipboardBody {
    pub fn new() -> ClipboardBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ClipboardBody { declaration, pin }
    }

    fn clip_kind(&self) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| k.name == kinds::CLIP).expect("the declaration holds clipboard.clip")
    }

    /// A key's value in force; a key not handed in reads as its default, a value of the wrong type as its strictest.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("every key the body reads is declared");
        match cx.settings.get(key) {
            Some(v) if core_pack_api::decls::setting::ValueType::of(v) == decl.value_type || *v == Value::Absent => v.clone(),
            Some(_) => decl.strictest.clone(),
            None => decl.default.clone(),
        }
    }

    fn flag(&self, cx: &ActContext, key: &Name) -> bool {
        self.setting(cx, key).as_bool().unwrap_or(false)
    }

    /// `clipboard.capture`: one ordinary text copy becomes one clip at the call's place. A copy with a private mark
    /// is refused and writes nothing; the same text copied twice is two clips (the record's origin is the act).
    fn capture(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: CaptureArgs) -> Result<Answer, Refusal> {
        if !self.flag(cx, &keys::CAPTURE) {
            return Err(Refusal::new(words::CAPTURE_OFF, format!("capture is off; the Setting {} turns it on", keys::CAPTURE)));
        }
        let private_marks = self.setting(cx, &keys::PRIVATE_MARKS);
        let private_marks: Vec<&str> = private_marks.as_list().unwrap_or(&[]).iter().filter_map(Value::as_text).collect();
        if is_private(&args.marks, &private_marks, self.flag(cx, &keys::TRANSIENT_IS_PRIVATE)) {
            return Err(Refusal::new(
                words::PRIVATE_COPY,
                format!("the copy carries a private mark ({} and {}); no clip is written", keys::PRIVATE_MARKS, keys::TRANSIENT_IS_PRIVATE),
            ));
        }
        let new = NewRecord {
            place: cx.place,
            text: args.text,
            fields: BTreeMap::from([(FIELD_COPIED_AT_MS.to_owned(), args.copied_at_ms.to_string())]),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
        };
        let (id, batch) = memory.put_record(view, self.clip_kind(), &write_context(cx), new)?;
        Ok(Answer { output: encode(&Captured { clip: id.0 }), batch, ..Answer::default() })
    }

    /// Every clip row the view gives inside the call's place (none: the job's reach), readable or not.
    fn clip_rows(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, inside_call: bool) -> Vec<(RowKey, Row)> {
        let filter = Filter { kinds: vec![kinds::CLIP], inside: inside_call.then_some(cx.place), written: Window::ALWAYS };
        memory.read_rows(view, &TABLE_RECORD, &filter, 0).into_iter().map(|s| (s.key, s.row)).collect()
    }

    /// `clipboard.list`: the newest clips strictly before `before`, in the core's order. A clip whose value cannot
    /// be read is left out (old: skipped as malformed). Zero asks for none.
    fn list(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ListArgs) -> Result<Answer, Refusal> {
        let mut seen: Vec<ClipSeen> = self.clip_rows(cx, view, memory, true).iter().filter_map(|(k, r)| clip_seen(k, r)).collect();
        seen.sort_by(|a, b| b.position.cmp(&a.position));
        let seen: Vec<ClipSeen> =
            seen.into_iter().filter(|c| args.before.is_none_or(|before| c.position < before)).take(args.limit as usize).collect();
        Ok(Answer { output: encode(&seen), ..Answer::default() })
    }

    /// `clipboard.find`: the core's plain search, the hits that are clips inside the call's place, by score then newest.
    fn find(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: FindArgs) -> Result<Answer, Refusal> {
        let query = Query { words: Some(args.words), vector: None, vector_space: None, tables: vec![TABLE_RECORD], limit: 0 };
        let mut found: Vec<ClipFound> = memory
            .plain_search(view, &query)
            .into_iter()
            .filter(|f| f.row.kind == kinds::CLIP && f.row.place.is_inside(&cx.place))
            .filter_map(|f| clip_seen(&f.hit.row, &f.row).map(|clip| ClipFound { clip, score: f.hit.score }))
            .collect();
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| b.clip.position.cmp(&a.clip.position)));
        found.truncate(args.limit as usize);
        Ok(Answer { output: encode(&found), ..Answer::default() })
    }

    /// `clipboard.remove`: one clip, a span of copy times `[from, before)`, or all, at the call's place, through the
    /// core's delete. A clip whose value cannot be read can still be removed by its id or by "all"; a span reads the
    /// copy time and so takes only clips whose time can be read. Each delete expects the row as read: a clip written
    /// since is not deleted behind the caller's back (old: "Clipboard selection changed").
    fn remove(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: RemoveArgs) -> Result<Answer, Refusal> {
        let chosen: Vec<(RowKey, Row)> = match args {
            RemoveArgs::Clip { clip } => {
                let key = record_key(RecordId(clip));
                memory.read_row(view, &key).filter(|r| r.kind == kinds::CLIP && r.place.is_inside(&cx.place)).map(|r| (key, r)).into_iter().collect()
            }
            RemoveArgs::Span { from_ms, before_ms } => self
                .clip_rows(cx, view, memory, true)
                .into_iter()
                .filter(|(_, r)| copied_at_ms(r).is_some_and(|at| at >= from_ms && at < before_ms))
                .collect(),
            RemoveArgs::All => self.clip_rows(cx, view, memory, true),
        };
        let (removed, batch) = delete_rows(&chosen);
        Ok(Answer { output: encode(&Removed { removed }), batch, ..Answer::default() })
    }

    /// The job `clipboard.cleanup`: the person's switches over the clips the pack's Grant reaches, oldest first by
    /// the core's order, from the one view of this act (one snapshot: a change of the keys cannot fall in the
    /// middle of a pass, it is the next pass's). It deletes through the core's delete.
    // NEED[G159]: the machine's free room is not handed to a job, so the disk arm has no deficit; and no verb drops
    // this machine's copy only, so `clipboard.cleanup.delete_at_once` false cannot be honoured on low disk yet.
    fn cleanup(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls) -> Result<Answer, Refusal> {
        let rows: Vec<(RowKey, Row)> = self.clip_rows(cx, view, memory, !cx.is_own_act_of(&crate::PACK));
        let metas: Vec<ClipMeta> = rows
            .iter()
            .filter_map(|(k, r)| {
                let clip = Id::from_stored(&k.key)?;
                let text_bytes = r.read::<RecordBody>().map_or(0, |b| b.text.len() as u64);
                Some(ClipMeta { position: ClipPosition { written: r.stamp.when, clip }, text_bytes })
            })
            .collect();
        let policy = Policy {
            size_bytes: self.setting(cx, &keys::CLEANUP_SIZE_BYTES).as_int().map(|n| n.max(0) as u64),
            age_days: self.setting(cx, &keys::CLEANUP_AGE_DAYS).as_int().map(|n| n.max(0) as u64),
            low_disk: self.flag(cx, &keys::CLEANUP_LOW_DISK),
            low_disk_free_bytes: self.setting(cx, &keys::CLEANUP_LOW_DISK_FREE_BYTES).as_int().map_or(0, |n| n.max(0) as u64),
        };
        let selection = cleanup::select(&metas, &policy, cx.at, None);
        let chosen: Vec<(RowKey, Row)> =
            selection.clips.iter().filter_map(|c| rows.iter().find(|(k, _)| Id::from_stored(&k.key).as_ref() == Some(c)).cloned()).collect();
        let (deleted, batch) = delete_rows(&chosen);
        let cleaned = Cleaned { deleted, dropped_here: Vec::new(), selected_text_bytes: selection.text_bytes };
        Ok(Answer { output: encode(&cleaned), batch, ..Answer::default() })
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`.
    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
    }
}

/// Whether a copy goes the private way (old `classify_private_copy` and the watcher's match): a private mark wins
/// over the transient mark; a copy marked only as transient is private when `transient_is_private`; no known mark
/// is ordinary.
pub fn is_private(marks: &[String], private_marks: &[&str], transient_is_private: bool) -> bool {
    if marks.iter().any(|m| private_marks.contains(&m.as_str())) {
        return true;
    }
    marks.iter().any(|m| m == TRANSIENT_MARK) && transient_is_private
}

/// Deletes each row, expecting it as read; answers the clips' ids in the order given.
fn delete_rows(rows: &[(RowKey, Row)]) -> (Vec<Id>, Batch) {
    let mut batch = Batch::new();
    let mut ids = Vec::new();
    for (key, row) in rows {
        if let Some(id) = Id::from_stored(&key.key) {
            ids.push(id);
        }
        batch = batch.expect(key.clone(), Expected::Version(row.version())).delete(key.clone());
    }
    (ids, batch)
}

fn copied_at_ms(row: &Row) -> Option<u64> {
    row.read::<RecordBody>()?.fields.get(FIELD_COPIED_AT_MS)?.parse().ok()
}

fn clip_seen(key: &RowKey, row: &Row) -> Option<ClipSeen> {
    let clip = Id::from_stored(&key.key)?;
    let body = row.read::<RecordBody>()?;
    let copied_at_ms = body.fields.get(FIELD_COPIED_AT_MS)?.parse().ok()?;
    Some(ClipSeen { clip, text: body.text, copied_at_ms, position: ClipPosition { written: row.stamp.when, clip }, machine: row.stamp.machine })
}

// TRIAL[notes-13] as in the notes pack: the context does not say whether the person is a human or an agent.
fn write_context(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Agent }, at: cx.at }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the clipboard pack has no verb, job or hook {name}"))
}

impl Default for ClipboardBody {
    fn default() -> ClipboardBody {
        ClipboardBody::new()
    }
}

impl CompiledBody for ClipboardBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::CAPTURE {
            self.capture(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::LIST {
            self.list(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::FIND {
            self.find(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::REMOVE {
            self.remove(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &JOB_CLEANUP {
            self.cleanup(cx, view, memory)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The pack declares no hook.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

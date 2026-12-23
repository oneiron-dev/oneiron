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
use core_pack_api::decls::grant::powers::DELETE;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    Filter, MemoryCalls, NewRecord, Query, RecordBody, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The field of a clip's record that holds the copying machine's time (old `KEY_COPIED_AT`).
pub const FIELD_COPIED_AT_MS: &str = "copied_at_ms";

/// The generic transient mark: it says neither who made the copy nor that it is private (old `TRANSIENT_TYPE`).
pub const TRANSIENT_MARK: &str = "org.nspasteboard.TransientType";

/// The most type marks one capture may carry. A ceiling that bounds the loop over what a caller sent, set high (a
/// pasteboard hands a few dozen): it keeps the process alive, it is no policy.
pub const MARKS_CEILING: usize = 1_024;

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

    /// A key's value in force, as the core hands it (the core hands the strictest for a row that does not read); a
    /// key not handed in reads as its default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("every key the body reads is declared");
        cx.settings.get(key).cloned().unwrap_or_else(|| decl.default.clone())
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration holds the pack's two kinds")
    }

    fn flag(&self, cx: &ActContext, key: &Name) -> bool {
        self.setting(cx, key).as_bool().unwrap_or(false)
    }

    /// `clipboard.capture`: one ordinary text copy becomes one clip at the call's place, sealed from everyone else
    /// (`level::SEALED`: "a sealed row is sealed from everyone else, and the Owner opens it") and recorded as observed,
    /// not as a model's text. A copy with a private mark is refused and writes nothing; the same text copied twice is
    /// two clips (the record's origin is the act).
    fn capture(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: CaptureArgs) -> Result<Answer, Refusal> {
        if !self.flag(cx, &keys::CAPTURE) {
            return Err(Refusal::new(words::CAPTURE_OFF, format!("capture is off; the Setting {} turns it on", keys::CAPTURE)));
        }
        if args.marks.len() > MARKS_CEILING {
            return Err(Refusal::new(
                words::TOO_MANY_MARKS,
                format!("the copy carries {} marks; one capture takes at most {MARKS_CEILING} (the ceiling MARKS_CEILING)", args.marks.len()),
            ));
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
            source: Source::Observed,
            level: level::SEALED,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let (id, batch) = memory.put_record(view, self.kind(&kinds::CLIP), &write_context(cx), new)?;
        Ok(Answer { output: encode(&Captured { clip: id.0 }), batch, ..Answer::default() })
    }

    /// Every clip row the view gives inside the call's place (none: the job's reach), readable or not.
    fn clip_rows(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, inside_call: bool) -> Vec<(RowKey, Row)> {
        let filter = Filter { kinds: vec![kinds::CLIP], inside: inside_call.then_some(cx.place), written: Window::ALWAYS };
        memory.read_rows(view, &TABLE_RECORD, &filter, 0).into_iter().map(|s| (s.key, s.row)).collect()
    }

    /// `clipboard.list`: the newest clips strictly before `before`, by the recording clock of the machine each
    /// capture was applied on, then the clip's id. A clip whose value cannot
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
        let query = Query {
            words: Some(args.words),
            vector: None,
            vector_space: None,
            tables: vec![TABLE_RECORD],
            limit: 0,
            inside: Vec::new(),
        };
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
    /// copy time and so takes only clips whose time can be read. Each clip is deleted by the core's own verb
    /// (`memory.delete`) at the call's place, as an act inside this one. The job's `asked` row never stops a remove:
    /// its delete is called, and a clip whose delete waits on a word is answered in `waiting`. A clip whose `asked`
    /// row this same caller wrote is answered in `waiting` with no second call. A delete the core refuses does not
    /// end the call: the clip is answered in `refused` and the rest goes on.
    fn remove(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: RemoveArgs) -> Result<Answer, Refusal> {
        let memory = core.memory();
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
        let Deletes { deleted, waiting, refused, batch } = self.delete_each(cx, view, core, chosen, |_| cx.place, AfterAHeld::GoOn)?;
        Ok(Answer { output: encode(&Removed { removed: deleted, waiting, refused }), batch, ..Answer::default() })
    }

    /// The job `clipboard.cleanup`: the person's switches over the clips the pack's Grant reaches, oldest first by
    /// the recording clock of the machine each capture was applied on, from the one view of this act. Its own batch
    /// removes nothing: every removal is the core's `memory.delete` as an act inside this one, judged by the Gate
    /// under the delete's own class. A clip whose value or copy time does not read is left out (old
    /// intake.rs:122-131 and 193-196: it never entered the rows the old clean-up selected from). A clip with an
    /// `asked` row is not asked about again and covers no part of the size target: the clips behind it are chosen.
    // NEED[G159]: the machine's free room is not handed to a job, so the disk arm has no deficit and does nothing.
    fn cleanup(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        let mut readable: BTreeMap<Id, (RowKey, Row)> = BTreeMap::new();
        let mut metas: Vec<ClipMeta> = Vec::new();
        for (key, row) in self.clip_rows(cx, view, memory, !cx.is_own_act_of(&crate::PACK)) {
            let (Some(clip), Some(body)) = (Id::from_stored(&key.key), row.read::<RecordBody>().filter(|body| copied_at(body).is_some())) else { continue };
            let asked = view.get(&asked_key(&key)).is_some();
            metas.push(ClipMeta { position: ClipPosition { written: row.stamp.when, clip }, text_bytes: body.text.len() as u64, asked });
            readable.insert(clip, (key, row));
        }
        // A negative number is no size and no age: it reads as absent, the arm off.
        let whole = |key: &Name| self.setting(cx, key).as_int().and_then(|n| u64::try_from(n).ok());
        let policy = Policy {
            size_bytes: whole(&keys::CLEANUP_SIZE_BYTES),
            age_days: whole(&keys::CLEANUP_AGE_DAYS),
            low_disk: self.flag(cx, &keys::CLEANUP_LOW_DISK),
            low_disk_free_bytes: whole(&keys::CLEANUP_LOW_DISK_FREE_BYTES).unwrap_or(0),
        };
        let selection = cleanup::select(&metas, &policy, cx.at, None);
        // One pass over the selection, oldest first; it holds no clip the job already asked about.
        let chosen: Vec<(RowKey, Row)> = selection.clips.iter().filter_map(|clip| readable.remove(clip)).collect();
        // Each clip is deleted at its own place: the job's act sits at the vault, and the clip where it was copied.
        let Deletes { deleted, batch, .. } = self.delete_each(cx, view, core, chosen, |row| row.place, AfterAHeld::Stop)?;
        let cleaned = Cleaned { deleted, dropped_here: Vec::new(), selected_text_bytes: selection.text_bytes };
        Ok(Answer { output: encode(&cleaned), batch, ..Answer::default() })
    }

    /// Deletes each clip by the core's verb `memory.delete`, in the order given. A held delete is not waited on (as
    /// mail's fetch forgets a copy): it lands by itself after the word. Waiting would run this act again on a view
    /// without the clips it deleted, its inner calls would no longer match, and the Gate refuses that
    /// (`gate.call_id_reused`). A held clip gets a row `<id>/asked` beside it unless it has one (no content; written
    /// from the clip, so it is read by the clip's readers and goes with the clip); the batch holds those rows and
    /// nothing else. A refused delete is gathered and the loop goes on; the call ends in that refusal only when
    /// nothing was deleted and nothing waits, so no clip that is gone or asked about is dropped from the answer.
    fn delete_each(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, chosen: Vec<(RowKey, Row)>, place_of: impl Fn(&Row) -> Place, after_a_held: AfterAHeld) -> Result<Deletes, Refusal> {
        let mut out = Deletes::default();
        let mut first_refusal = None;
        for (key, row) in chosen {
            // A record's key is its id. No chosen row is passed over: the delete is called whatever its key reads as.
            let clip = Id::from_stored(&key.key);
            // The caller's own earlier ask for this clip stands: no second ask. Another caller's ask stops nothing.
            if view.get(&asked_key(&key)).is_some_and(|asked| asked.stamp.who == cx.actor.id) {
                out.waiting.extend(clip);
                continue;
            }
            let args = postcard::to_allocvec(&key).expect("a row's key encodes: plain data");
            match core.call_verb(&DELETE, &ActInput { place: Some(place_of(&row)), args, ..ActInput::default() }.encode()) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => out.deleted.extend(clip),
                InnerCall::Held(held) => {
                    out.waiting.extend(clip);
                    if view.get(&asked_key(&key)).is_none() {
                        let asked = Draft::of(asked_key(&key), kinds::DELETE_ASKED, row.place, &held.0);
                        let rows = core.memory().put_table_row(view, self.kind(&kinds::DELETE_ASKED), &write_context(cx), asked, std::slice::from_ref(&key))?;
                        out.batch = std::mem::take(&mut out.batch).and(rows);
                    }
                    if after_a_held == AfterAHeld::Stop {
                        break;
                    }
                }
                InnerCall::Refused(refusal) => {
                    out.refused.extend(clip);
                    first_refusal.get_or_insert(refusal);
                }
            }
        }
        match first_refusal {
            Some(refusal) if out.deleted.is_empty() && out.waiting.is_empty() => Err(refusal),
            _ => Ok(out),
        }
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

/// How the deletes of one call ended: the clips deleted, the clips whose delete waits on a word, the clips whose
/// delete the core refused, and the batch of the `asked` rows.
#[derive(Default)]
struct Deletes {
    deleted: Vec<Id>,
    waiting: Vec<Id>,
    refused: Vec<Id>,
    batch: Batch,
}

/// What a call does after one of its deletes is held: a person's remove goes on to the next clip; the job stops,
/// so that one firing asks about one clip.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterAHeld {
    GoOn,
    Stop,
}

/// The key of a clip's "delete asked" row: the clip's stored id, then `/asked`, so it goes with the clip.
fn asked_key(clip: &RowKey) -> RowKey {
    RowKey::new(kinds::TABLE_DELETE_ASKED, [clip.key.as_slice(), b"/asked"].concat())
}

fn copied_at(body: &RecordBody) -> Option<u64> {
    body.fields.get(FIELD_COPIED_AT_MS)?.parse().ok()
}

fn copied_at_ms(row: &Row) -> Option<u64> {
    copied_at(&row.read::<RecordBody>()?)
}

fn clip_seen(key: &RowKey, row: &Row) -> Option<ClipSeen> {
    let clip = Id::from_stored(&key.key)?;
    let body = row.read::<RecordBody>()?;
    let copied_at_ms = copied_at(&body)?;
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
            self.remove(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &JOB_CLEANUP {
            self.cleanup(cx, view, core)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The pack declares no hook.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

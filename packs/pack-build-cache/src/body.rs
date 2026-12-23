// PORTED FROM crates/oneiron/src/build_cache.rs (compare, get and put) @ fc850abbb26
//! The body: four verbs. A body proposes rows; the Gate writes them. It runs no step (CHOICE[BCACHE-3]). A result
//! is a record of Memory's, written from the commits that name its inputs.

use crate::forms::{Fence, InputValue, KeyOutput, LookupArgs, LookupOutput, OutputFile, OutputRead, ReapiDigest, RemoveArgs, RemoveOutput, ResultSeen, Step, StoreArgs, StoreOutput, StoredOutput};
use crate::reapi::{self, StepFault};
use crate::{declaration, keys, kinds, values, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers::DELETE_OWN;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{MemoryCalls, NewRecord, RecordBody, RecordId, Source, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::KindDecl;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// The kind of the commit that names a step's inputs: a row of the pack `code-history`.
// NAMES[code-history]: `code.commit` (brief code-history, section 2); no names file yet.
const KIND_COMMIT: Name = Name::new("code.commit");

/// The field of a result's record that holds the step's key as text (`<hex of the hash>-<size>`).
const FIELD_KEY: &str = "key";
/// The field that holds the result in the stored form by name, as lowercase hex (a record's fields are text).
const FIELD_RESULT: &str = "result";

/// What a result's record holds beside its text (the output paths). The record is a row of Memory's: the view
/// narrows it as every record (its place, its level, the readers of the commits it was written from), an erase of
/// one of those commits or of the record itself takes it with its lineage and its large bytes, and its id is the
/// result's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResultRow {
    pub(crate) key: ReapiDigest,
    pub(crate) outputs: Vec<StoredOutput>,
    pub(crate) exit_code: i32,
    pub(crate) log: Option<(BlobHash, u64)>,
    pub(crate) run: Id,
    pub(crate) run_tree: Id,
    pub(crate) fence: Fence,
}

impl ResultRow {
    /// Two results are the same when they made the same files with the same exit (BCACHE-I5).
    fn same_outputs(&self, other: &ResultRow) -> bool {
        self.exit_code == other.exit_code && self.outputs.iter().map(|o| (&o.path, o.sha256)).eq(other.outputs.iter().map(|o| (&o.path, o.sha256)))
    }
}

/// The compiled body of the build cache. It holds its own declaration and keeps no state.
#[derive(Clone, Debug)]
pub struct BuildCacheBody {
    declaration: Declaration,
    pin: Pin,
}

impl BuildCacheBody {
    pub fn new() -> BuildCacheBody {
        let declaration = declaration();
        let pin = declaration.pin();
        BuildCacheBody { declaration, pin }
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read")))
    }
}

impl Default for BuildCacheBody {
    fn default() -> Self {
        Self::new()
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not an entry of the build cache"))
}

fn step_invalid(fault: StepFault) -> Refusal {
    Refusal::new(words::STEP_INVALID, fault.to_string())
}

/// An answer whose receipt ends in `word`, a receipt word of the pack's.
fn answer<T: Serialize>(output: &T, batch: Batch, word: Name) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data encodes"), batch, ..Answer::default() }.ending_in(word))
}

/// A step's key as the text a record's field holds.
pub(crate) fn key_text(key: &ReapiDigest) -> String {
    format!("{}-{}", key.to_hex(), key.size_bytes)
}

/// The fields of a result's record.
pub(crate) fn fields_of(row: &ResultRow) -> Result<BTreeMap<String, String>, Refusal> {
    let stored = form::encode(row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the result does not encode"))?;
    Ok([(FIELD_KEY.to_owned(), key_text(&row.key)), (FIELD_RESULT.to_owned(), hex::encode(&stored))].into())
}

fn commits_of(step: &Step) -> Vec<RowKey> {
    step.inputs.iter().filter_map(|i| match &i.value {
        InputValue::Commit(row) => Some(row.clone()),
        InputValue::Digest(_) | InputValue::Root(_) => None,
    }).collect()
}

/// One record listed under `key`: the result it holds. Only the records under the key asked are read and checked
/// (old `BuildCache::get`: one keyed read, and only an absent row is a miss): one that does not read, that names no
/// key or another key than the one it is listed under, whose result does not read through the strict reader or is
/// not of that key (old `verify_action_key`), or whose outputs are out of order is answered
/// `buildcache.result_corrupt` with its id, never dropped in silence and never removed here (`buildcache.remove`
/// clears it). A record that stands under another key is never read by this lookup and cannot fail it.
pub(crate) fn admitted(key: &ReapiDigest, at: &RowKey, row: &Row) -> Result<ResultRow, Refusal> {
    let corrupt = |why: &str| Refusal::new(words::RESULT_CORRUPT, format!("the result {} {why}", hex::encode(&at.key)));
    let body = row.read::<RecordBody>().ok_or_else(|| corrupt("does not read"))?;
    if body.fields.get(FIELD_KEY) != Some(&key_text(key)) {
        return Err(corrupt("names no key, or another key than the one it is listed under"));
    }
    let stored = body.fields.get(FIELD_RESULT).and_then(|text| hex::decode_vec(text)).ok_or_else(|| corrupt("does not read"))?;
    let result: ResultRow = form::decode(&stored).map_err(|_| corrupt("does not read"))?;
    if &result.key != key {
        return Err(corrupt("stands under a key that is not its own"));
    }
    if !canonical(&result) {
        return Err(corrupt("holds outputs out of order or an output path that is not valid"));
    }
    Ok(result)
}

/// What the key of a row of ids begins with is made from: the place and the step's key.
const RESULT_IDS_AT: Purpose = Purpose::new("buildcache.result_ids");

/// What the key of every row of ids under `key` at `place` begins with.
fn ids_prefix(place: &Place, key: &ReapiDigest) -> [u8; 33] {
    let place = postcard::to_allocvec(place).expect("plain data encodes");
    Id::of(RESULT_IDS_AT, &[&place, &key.hash, &key.size_bytes.to_le_bytes()]).to_stored()
}

/// The key of the row that lists one result under `key` at `place`: the prefix, then the result's id as a part.
/// The row holds nothing else: no content, and no body that could fail to read. Each key is one record's alone,
/// never written again: a store after an erase lists its NEW record at a new key, outside the key the erase shut.
fn ids_row(place: &Place, key: &ReapiDigest, result: &Id) -> RowKey {
    RowKey::new(kinds::RESULT_IDS, [&ids_prefix(place, key)[..], b"/", hex::encode(&result.to_stored()).as_bytes()].concat())
}

/// The ids listed under `key` at `place`, in key order: ONE read, of the rows whose key begins with the place and
/// the key (none: a miss). No other result of the place is read.
fn listed(view: &dyn View, place: &Place, key: &ReapiDigest) -> Vec<Id> {
    let id_of = |at: &[u8]| hex::decode_vec(std::str::from_utf8(at.get(34..)?).ok()?).and_then(|id| Id::from_stored(&id));
    let rows = view.scan(&kinds::RESULT_IDS, &ids_prefix(place, key)).into_iter();
    rows.filter(|(_, row)| row.kind == kinds::RESULT_IDS && row.place == *place).filter_map(|(at, _)| id_of(&at)).collect()
}

/// The records among `ids` that the act is shown at its place: Memory's read of each, which the view has narrowed
/// (a reader who is not shown a commit a result was written from is not given the result). An id whose record is
/// gone (erased or deleted by the core's own verbs) or is not shown reads as nothing.
fn records_of(memory: &dyn MemoryCalls, view: &dyn View, place: &Place, ids: &[Id]) -> Vec<(RowKey, Row)> {
    let shown = |at: RowKey| memory.read_row(view, &at).filter(|row| row.kind == kinds::RESULT && row.place == *place).map(|row| (at, row));
    ids.iter().filter_map(|id| shown(record_key(RecordId(*id)))).collect()
}

/// The proved writer of the act with its true class; until the door answers it, the proved actor as an outside one.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
}

/// The id of the result a record holds: the record's own id.
fn result_of(at: &RowKey) -> Id {
    Id::from_stored(&at.key).expect("a record's key is its stored id")
}

/// The old decoder's last checks of a row: its outputs strictly in path order, each path a valid output path.
fn canonical(row: &ResultRow) -> bool {
    row.outputs.windows(2).all(|p| p[0].path < p[1].path) && row.outputs.iter().all(|o| reapi::output_path_valid(&o.path))
}

fn reuse_any(cx: &ActContext) -> bool {
    matches!(cx.settings.get(&keys::REUSE), Some(Value::Name(n)) if *n == values::REUSE_ANY)
}

impl CompiledBody for BuildCacheBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::KEY {
            let step: Step = self.args(name, cx, input)?;
            Ok(Answer { output: postcard::to_allocvec(&KeyOutput { key: reapi::key_of(&step).map_err(step_invalid)? }).expect("plain data encodes"), ..Answer::default() })
        } else if name == &verbs::STORE {
            self.store(cx, view, self.args(name, cx, input)?, core)
        } else if name == &verbs::LOOKUP {
            // A caller built against the form before `log` was added at its end sends three fields: read as no log asked.
            let before = |refusal| self.args::<(ReapiDigest, Option<Id>, Option<OutputRead>)>(name, cx, input).map(|(key, run_tree, read)| LookupArgs { key, run_tree, read, log: None }).map_err(|_| refusal);
            lookup(cx, view, self.args(name, cx, input).or_else(before)?, core)
        } else if name == &verbs::REMOVE {
            remove(cx, view, self.args(name, cx, input)?, core)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

impl BuildCacheBody {
    /// Keeps what one run made, as a row of that run's own. Immutable: the same run handing in the same outputs
    /// again is answered the row that stands and writes nothing (`written` false). Another run's equal or unequal
    /// outputs are kept beside it (CHOICE[BCACHE-4]): no caller is answered another run's row, so the undo of a
    /// store never removes one, and every storer keeps a result it can itself read.
    fn store(&self, cx: &ActContext, view: &dyn View, args: StoreArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let key = reapi::key_of(&args.step).map_err(step_invalid)?;
        let declared = reapi::declared_outputs(&args.step).map_err(step_invalid)?;
        let mut files: Vec<&OutputFile> = args.outputs.iter().collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        if let Some(pair) = files.windows(2).find(|p| p[0].path == p[1].path) {
            return Err(Refusal::new(words::OUTPUT_UNDECLARED, format!("the output {:?} is handed in twice", pair[0].path)));
        }
        if let Some(file) = files.iter().find(|f| declared.binary_search(&f.path.as_str()).is_err()) {
            return Err(Refusal::new(words::OUTPUT_UNDECLARED, format!("result contains undeclared output path {:?}", file.path)));
        }
        let mut outputs = Vec::with_capacity(files.len());
        for file in &files {
            let blob = core.stage_blob(&file.bytes)?;
            outputs.push(StoredOutput { path: file.path.clone(), sha256: Sha256::digest(&file.bytes).into(), size_bytes: file.bytes.len() as u64, blob });
        }
        let log = if args.log.is_empty() { None } else { Some((core.stage_blob(&args.log)?, args.log.len() as u64)) };
        let commits = commits_of(&args.step);
        // An input named as a commit is a commit row the act is shown, never any row: else a result would be reused
        // by other callers on the strength of a row that names no inputs.
        if let Some(c) = commits.iter().find(|c| view.get(c).is_none_or(|row| row.kind != KIND_COMMIT)) {
            return Err(Refusal::new(words::STEP_INVALID, format!("the input named as a commit is not a {KIND_COMMIT} row here: {}", c.table)));
        }
        let row = ResultRow { key, outputs, exit_code: args.exit_code, log, run: args.run, run_tree: args.run_tree, fence: args.fence };
        let count = row.outputs.len() as u32;
        // A corrupt record under the key stops no store: it is answered at the lookup and cleared by a remove.
        // The repeat is this caller's own record (its stamp): the run's id is a caller's word, and another caller
        // who names the same run is not answered a record it did not write.
        let ids = listed(view, &cx.place, &key);
        let repeats = |at: &RowKey, stored: &Row| stored.stamp.who == cx.actor.id && admitted(&key, at, stored).is_ok_and(|r| r.run == row.run && r.same_outputs(&row));
        if let Some((at, _)) = records_of(core.memory(), view, &cx.place, &ids).iter().find(|(at, stored)| repeats(at, stored)) {
            return answer(&StoreOutput { key, result: result_of(at), outputs: count, written: false }, Batch::new(), words::STORED);
        }
        let new = NewRecord {
            place: cx.place,
            text: row.outputs.iter().map(|o| o.path.as_str()).collect::<Vec<_>>().join("\n"),
            fields: fields_of(&row)?,
            source: Source::ToolOutput,
            level: level::PRIVATE,
            written_from: commits,
            // What makes a result's record one of its own: the key and the act that stores it (the Gate's id of
            // this act, the same when the act runs again). Every store that writes is a record of its own, so a
            // result that was removed is stored again by the same run or by a new one: the removed record's id,
            // which Memory keeps out for good, is never asked for again.
            origin: [&key.hash[..], &cx.act.to_stored()].concat(),
        };
        let (RecordId(result), mut batch) = core.memory().put_record(view, self.kind(&kinds::RESULT), &writer(cx, core), new)?;
        let at = record_key(RecordId(result));
        for hash in row.outputs.iter().map(|o| o.blob).chain(row.log.map(|(h, _)| h)) {
            batch = batch.use_blob(at.clone(), hash);
        }
        // The result's row of ids, written from the record this batch puts: its readers are the record's (and those
        // of the commits the record was written from), and a delete or an erase of the record takes it in the same
        // commit. Its key is this record's alone, so two stores of one key at once, on one machine or on two, each
        // add a row and neither loses the other's.
        let listing = Draft::new(ids_row(&cx.place, &key, &result), kinds::RESULT_IDS, cx.place, Vec::new());
        let listing = core.memory().put_table_row_in_batch(view, self.kind(&kinds::RESULT_IDS), &writer(cx, core), listing, &[at], &batch)?;
        answer(&StoreOutput { key, result, outputs: count, written: true }, batch.and(listing), words::STORED)
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration holds its two kinds")
    }
}

/// The Gate's one word for large bytes a shown row names and this machine cannot hand out.
const NO_SUCH_LARGE_BYTES: Name = Name::new("gate.no_such_large_bytes");

/// The result for a key. A caller is served the result its own act stored (the row's stamp, which the Gate wrote)
/// and, with `buildcache.reuse` at `any` as it starts, every result it is shown. That a fence was proved and which run
/// tree asks are a caller's words and open nothing (need BCACHE-N4). A key with unequal results is `differs`: none of
/// them is used by another caller. No bytes are opened but the stretches asked for.
fn lookup(cx: &ActContext, view: &dyn View, args: LookupArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let mut seen = Vec::new();
    for (at, stored) in records_of(core.memory(), view, &cx.place, &listed(view, &cx.place, &args.key)) {
        let result = admitted(&args.key, &at, &stored)?;
        seen.push((at, stored, result));
    }
    let differ = |rows: &[&(RowKey, Row, ResultRow)]| rows.windows(2).any(|p| !p[0].2.same_outputs(&p[1].2));
    let all: Vec<_> = seen.iter().collect();
    let own: Vec<_> = seen.iter().filter(|(_, stored, _)| stored.stamp.who == cx.actor.id).collect();
    let served = if !own.is_empty() && !differ(&own) {
        own[0]
    } else if differ(&all) {
        return answer(&LookupOutput::Differs { results: seen.iter().map(|(at, _, _)| result_of(at)).collect() }, Batch::new(), words::DIFFERS);
    } else if let (true, Some(first)) = (reuse_any(cx), all.first()) {
        first
    } else {
        return answer(&LookupOutput::Missed, Batch::new(), words::MISSED);
    };
    let (at, _, row) = served;
    // The row is shown and names these bytes: the Gate's word then says they are not on this machine (need G108).
    // Every other refusal (a stretch past the end) is passed on as it is.
    let read = |hash: &BlobHash, from: u64, len: u64| {
        core.read_blob(view, at, hash, ByteRange { from, len }).map_err(|refusal| match refusal.word == NO_SUCH_LARGE_BYTES {
            true => Refusal::new(words::BYTES_NOT_HERE, "the result stands and those bytes of it are not on this machine"),
            false => refusal,
        })
    };
    let bytes = match &args.read {
        Some(asked) => {
            let o = row.outputs.iter().find(|o| o.path == asked.path).ok_or_else(|| Refusal::new(words::NO_SUCH_RESULT, format!("the result has no output {:?}", asked.path)))?;
            Some(read(&o.blob, asked.from, asked.len)?)
        }
        None => None,
    };
    let log = match (args.log, row.log) {
        (Some(asked), Some((hash, _))) => read(&hash, asked.from, asked.len)?,
        _ => Vec::new(),
    };
    let log_bytes = row.log.map_or(0, |(_, len)| len);
    let seen = ResultSeen { result: result_of(at), outputs: row.outputs.clone(), exit_code: row.exit_code, log, run: row.run, run_tree: row.run_tree, fence: row.fence.clone(), bytes, log_bytes };
    answer(&LookupOutput::Hit(seen), Batch::new(), words::HIT)
}

/// Takes the caller's OWN result away in ONE inner act, the core's `memory.delete_own` judged for the caller: the
/// record goes with its lineage, its large bytes and its row of ids (written from it) in that act's one commit, and
/// this act's own batch is empty. Another storer's result is refused by that delete, `gate.not_own_row`; the Owner
/// deletes it with the core's `memory.delete`, which takes its row of ids too. A record shown at the act's place that
/// is not listed under the key asked is answered as one that is not there. A record that is not shown (gone, or out
/// of the act's reach) is asked of the delete all the same: the act run again after its delete was applied (a hold
/// confirmed) is handed that delete's answer and answers `removed` as it did; any other is refused there as no row.
/// A record that does not read as a result is taken all the same: this is how a corrupt one is cleared.
fn remove(cx: &ActContext, view: &dyn View, args: RemoveArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let at = record_key(RecordId(args.result));
    let no_such = || Refusal::new(words::NO_SUCH_RESULT, "no such result under this key at this place");
    if core.memory().read_row(view, &at).is_some() && !listed(view, &cx.place, &args.key).contains(&args.result) {
        return Err(no_such());
    }
    // The rows the delete takes, named for its ask (landing 61): the record and its row of ids. A yes takes them only
    // as they stood at the ask; one put or deleted in between ends the remove `gate.envelope_changed`. The same rows
    // are named on every run of this act, so the act run again after the yes finds the same held delete.
    let binds = vec![at.clone(), ids_row(&cx.place, &args.key, &args.result)];
    let input = ActInput { place: Some(cx.place), args: postcard::to_allocvec(&at).expect("a row's key encodes"), binds, ..ActInput::default() }.encode();
    match core.call_verb(&DELETE_OWN, &input) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => answer(&RemoveOutput { removed: 1 }, Batch::new(), words::REMOVED),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(refusal) if [NO_SUCH_ROW, NOT_SHOWN, NAMED_ROW_NOT_SEEN].contains(&refusal.word) => Err(no_such()),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// The words of the core's delete for a row that is not there, or not shown to the act, and the Gate's for a named
/// row the act's view does not give: each is answered as a result that is not there, telling nothing of the row.
const NO_SUCH_ROW: Name = Name::new("memory.no_such_row");
const NOT_SHOWN: Name = Name::new("memory.not_shown");
const NAMED_ROW_NOT_SEEN: Name = Name::new("gate.named_row_not_seen");

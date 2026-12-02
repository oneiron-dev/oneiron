// PORTED FROM crates/oneiron/src/build_cache.rs (compare, get and put) @ fc850abbb26
//! The body: four verbs. A body proposes rows; the Gate writes them. It runs no step (CHOICE[BCACHE-3]). A result
//! is a record of Memory's, written from the commits that name its inputs.

use crate::forms::{Fence, InputValue, KeyOutput, LookupArgs, LookupOutput, OutputFile, OutputRead, ReapiDigest, RemoveArgs, RemoveOutput, ResultSeen, Step, StoreArgs, StoreOutput, StoredOutput};
use crate::reapi::{self, StepFault};
use crate::{declaration, keys, kinds, values, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers::DELETE;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{Filter, MemoryCalls, NewRecord, RecordBody, RecordId, Seen, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Row, RowKey, View};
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

/// One record of the kind, asked under `key`: the result it holds, or `None` when it stands under another key. Only
/// an absent row is a miss (old `BuildCache::get`): a record that does not read, that cannot say its key, whose
/// result does not read through the strict reader or is not of the key its field names (old `verify_action_key`),
/// or whose outputs are out of order is answered `buildcache.result_corrupt` with its id, never dropped in silence
/// and never removed here (`buildcache.remove` clears it).
pub(crate) fn admitted(key: &ReapiDigest, at: &RowKey, row: &Row) -> Result<Option<ResultRow>, Refusal> {
    let corrupt = |why: &str| Refusal::new(words::RESULT_CORRUPT, format!("the result {} {why}", hex::encode(&at.key)));
    let body = row.read::<RecordBody>().ok_or_else(|| corrupt("does not read"))?;
    match body.fields.get(FIELD_KEY) {
        None => return Err(corrupt("names no key")),
        Some(stands_under) if *stands_under != key_text(key) => return Ok(None),
        Some(_) => {}
    }
    let stored = body.fields.get(FIELD_RESULT).and_then(|text| hex::decode_vec(text)).ok_or_else(|| corrupt("does not read"))?;
    let result: ResultRow = form::decode(&stored).map_err(|_| corrupt("does not read"))?;
    if &result.key != key {
        return Err(corrupt("stands under a key that is not its own"));
    }
    if !canonical(&result) {
        return Err(corrupt("holds outputs out of order or an output path that is not valid"));
    }
    Ok(Some(result))
}

/// The results under one key at `place` or inside it that the act is shown: Memory's read of the kind, which the
/// view has narrowed (a reader who is not shown a commit a result was written from is not given the result).
// NEED[BCACHE-N6]: a read of one kind's records by a field's exact value; until then every result at the place is read.
fn results_seen(memory: &dyn MemoryCalls, view: &dyn View, place: &Place, key: &ReapiDigest) -> Result<Vec<(RowKey, Row, ResultRow)>, Refusal> {
    let filter = Filter { kinds: vec![kinds::RESULT], inside: Some(*place), ..Filter::default() };
    let mut seen = Vec::new();
    for Seen { key: at, row } in memory.read_rows(view, &TABLE_RECORD, &filter, 0) {
        if let Some(result) = admitted(key, &at, &row)? {
            seen.push((at, row, result));
        }
    }
    Ok(seen)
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
        let stands = results_seen(core.memory(), view, &cx.place, &key).unwrap_or_default();
        if let Some((at, _, _)) = stands.iter().find(|(_, stored, r)| stored.stamp.who == cx.actor.id && r.run == row.run && r.same_outputs(&row)) {
            return answer(&StoreOutput { key, result: result_of(at), outputs: count, written: false }, Batch::new(), words::STORED);
        }
        let new = NewRecord {
            place: cx.place,
            text: row.outputs.iter().map(|o| o.path.as_str()).collect::<Vec<_>>().join("\n"),
            fields: fields_of(&row)?,
            source: Source::ToolOutput,
            level: level::PRIVATE,
            written_from: commits,
            origin: origin(&cx.actor.id, &row),
        };
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::RESULT).expect("the declaration holds its one kind");
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
        let (RecordId(result), mut batch) = core.memory().put_record(view, kind, &writer, new)?;
        let at = record_key(RecordId(result));
        for hash in row.outputs.iter().map(|o| o.blob).chain(row.log.map(|(h, _)| h)) {
            batch = batch.use_blob(at.clone(), hash);
        }
        answer(&StoreOutput { key, result, outputs: count, written: true }, batch, words::STORED)
    }
}

/// What makes a result's record one of its own: who handed it in (the proved actor), the key, the run that made it
/// and the digest of the hashes of its outputs with the exit (never the content itself). Two callers who name one
/// run do not meet in one record.
fn origin(storer: &Id, row: &ResultRow) -> Vec<u8> {
    let made: Vec<u8> = row.outputs.iter().flat_map(|o| o.sha256).chain(row.exit_code.to_le_bytes()).collect();
    [&storer.to_stored()[..], &row.key.hash, &row.run.to_stored(), &Sha256::digest(made)].concat()
}

/// The Gate's one word for large bytes a shown row names and this machine cannot hand out.
const NO_SUCH_LARGE_BYTES: Name = Name::new("gate.no_such_large_bytes");

/// The result for a key. A caller is served the result its own act stored (the row's stamp, which the Gate wrote);
/// with `buildcache.reuse` at `any`, every result it is shown. That a fence was proved and which run tree asks are
/// a caller's words and open nothing (need BCACHE-N4). A key with unequal results is `differs`: none of them is
/// used by another caller. No bytes are opened but the stretches asked for.
fn lookup(cx: &ActContext, view: &dyn View, args: LookupArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let seen = results_seen(core.memory(), view, &cx.place, &args.key)?;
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

/// Takes one result away by the core's own delete (`memory.delete`, an act inside this one, judged for the caller):
/// the record goes with its lineage and its large bytes. A result out of the act's reach (another place, or a commit
/// of its inputs the act is not shown: the view does not give it) is answered as one that is not there. A record
/// that does not read is taken all the same: this is how a corrupt one is cleared.
fn remove(cx: &ActContext, view: &dyn View, args: RemoveArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let at = record_key(RecordId(args.result));
    let no_such = || Refusal::new(words::NO_SUCH_RESULT, "no such result at this place");
    let row = core.memory().read_row(view, &at).filter(|row| row.kind == kinds::RESULT && row.place.is_inside(&cx.place)).ok_or_else(no_such)?;
    if row.read::<RecordBody>().is_some_and(|body| body.fields.get(FIELD_KEY).is_some_and(|key| *key != key_text(&args.key))) {
        return Err(no_such());
    }
    let input = ActInput { place: Some(row.place), args: postcard::to_allocvec(&at).expect("a row's key encodes"), ..ActInput::default() }.encode();
    match core.call_verb(&DELETE, &input) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => answer(&RemoveOutput { removed: 1 }, Batch::new(), words::REMOVED),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

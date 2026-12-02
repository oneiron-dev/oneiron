// PORTED FROM crates/oneiron/src/build_cache.rs (compare, get and put) @ fc850abbb26
//! The body: four verbs. A body proposes rows; the Gate writes them. It runs no step (CHOICE[BCACHE-3]).

use crate::forms::{Fence, InputValue, KeyOutput, LookupArgs, LookupOutput, OutputFile, ReapiDigest, RemoveArgs, RemoveOutput, ResultSeen, Step, StoreArgs, StoreOutput, StoredOutput};
use core_pack_api::rows::scope::Place;
use crate::reapi::{self, StepFault};
use crate::{PURPOSE_RESULT, declaration, keys, kinds, values, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};


/// The kind of the commit that names a step's inputs: a row of the pack `code-history`.
// NAMES[code-history]: `code.commit` (brief code-history, section 2); no names file yet.
const KIND_COMMIT: Name = Name::new("code.commit");

/// The prefix of every result row's key: the step's key as text.
const KEY_PREFIX: &str = "reapi/";

/// The stored form of one result (`Draft::in_form`). Content: paths and the log's bytes hang on this row, which
/// names the commit of its inputs as its source (Memory's lineage), so the commit's erase takes it with its bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResultRow {
    pub(crate) id: Id,
    pub(crate) key: ReapiDigest,
    pub(crate) outputs: Vec<StoredOutput>,
    pub(crate) exit_code: i32,
    pub(crate) log: Option<(BlobHash, u64)>,
    pub(crate) run: Id,
    pub(crate) run_tree: Id,
    pub(crate) fence: Fence,
    /// The commits its inputs name (its sources); empty: its inputs are not a named commit.
    pub(crate) commits: Vec<RowKey>,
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

/// The rows of one key: `reapi/<hex>-<size>/`, then the result's id.
fn key_prefix(key: &ReapiDigest) -> Vec<u8> {
    format!("{KEY_PREFIX}{}-{}/", key.to_hex(), key.size_bytes).into_bytes()
}

pub(crate) fn row_key(key: &ReapiDigest, result: &Id) -> RowKey {
    let mut bytes = key_prefix(key);
    bytes.extend_from_slice(result.to_hex().as_bytes());
    RowKey::new(kinds::RESULT, bytes)
}

fn commits_of(step: &Step) -> Vec<RowKey> {
    step.inputs.iter().filter_map(|i| match &i.value {
        InputValue::Commit(row) => Some(row.clone()),
        InputValue::Digest(_) | InputValue::Root(_) => None,
    }).collect()
}

/// The results under one key at `place` or inside it, as the view gives them. Only an absent row is a miss (old
/// `BuildCache::get`): a row that does not read through the strict reader, that stands under a key which is not
/// its own (old `verify_action_key`) or whose outputs are out of order is answered `buildcache.result_corrupt`,
/// never dropped in silence and never removed here. A result one of whose commits the act is not shown is no hit.
pub(crate) fn results_seen(view: &dyn View, place: &Place, key: &ReapiDigest) -> Result<Vec<(RowKey, Row, ResultRow)>, Refusal> {
    let mut seen = Vec::new();
    for (k, row) in view.scan(&kinds::RESULT, &key_prefix(key)) {
        if row.kind != kinds::RESULT || !row.place.is_inside(place) {
            continue;
        }
        let at = RowKey::new(kinds::RESULT, k);
        let corrupt = |why: &str| Refusal::new(words::RESULT_CORRUPT, format!("the result row {} {why}", String::from_utf8_lossy(&at.key)));
        let result = row.read_in_form::<ResultRow>().map_err(|_| corrupt("does not read"))?;
        if &result.key != key || at != row_key(key, &result.id) {
            return Err(corrupt("stands under a key that is not its own"));
        }
        if !canonical(&result) {
            return Err(corrupt("holds outputs out of order or an output path that is not valid"));
        }
        if result.commits.iter().all(|c| view.get(c).is_some()) {
            seen.push((at, row, result));
        }
    }
    Ok(seen)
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
            lookup(cx, view, self.args(name, cx, input)?, core)
        } else if name == &verbs::REMOVE {
            remove(cx, view, self.args(name, cx, input)?)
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
        let result = result_id(&key, &args.run, &outputs, args.exit_code);
        let at = row_key(&key, &result);
        let row = ResultRow { id: result, key, outputs, exit_code: args.exit_code, log, run: args.run, run_tree: args.run_tree, fence: args.fence, commits };
        let count = row.outputs.len() as u32;
        if view.get(&at).is_some_and(|stands| stands.kind == kinds::RESULT && stands.place.is_inside(&cx.place)) {
            return answer(&StoreOutput { key, result, outputs: count, written: false }, Batch::new(), words::STORED);
        }
        let draft = Draft::in_form(at.clone(), kinds::RESULT, cx.place, &row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the result does not encode"))?;
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::RESULT).expect("the declaration holds its one kind");
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
        let mut batch = core.memory().put_table_row(view, kind, &writer, draft, &row.commits)?;
        for hash in row.outputs.iter().map(|o| o.blob).chain(row.log.map(|(h, _)| h)) {
            batch = batch.use_blob(at.clone(), hash);
        }
        answer(&StoreOutput { key, result, outputs: count, written: true }, batch, words::STORED)
    }
}

/// A result's id: a fingerprint of the key, the run that made it and the digest of its outputs (never content).
fn result_id(key: &ReapiDigest, run: &Id, outputs: &[StoredOutput], exit_code: i32) -> Id {
    let made: Vec<u8> = outputs.iter().flat_map(|o| o.sha256).chain(exit_code.to_le_bytes()).collect();
    Id::of(PURPOSE_RESULT, &[&key.hash, &run.to_stored(), &Sha256::digest(made)])
}

/// The Gate's one word for large bytes a shown row names and this machine cannot hand out.
const NO_SUCH_LARGE_BYTES: Name = Name::new("gate.no_such_large_bytes");

/// The result for a key. A caller is served the result its own act stored (the row's stamp, which the Gate wrote);
/// with `buildcache.reuse` at `any`, every result it is shown. That a fence was proved and which run tree asks are
/// a caller's words and open nothing (need BCACHE-N4). A key with unequal results is `differs`: none of them is
/// used by another caller. No bytes are opened but the stretches asked for.
fn lookup(cx: &ActContext, view: &dyn View, args: LookupArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let seen = results_seen(view, &cx.place, &args.key)?;
    let differ = |rows: &[&(RowKey, Row, ResultRow)]| rows.windows(2).any(|p| !p[0].2.same_outputs(&p[1].2));
    let all: Vec<_> = seen.iter().collect();
    let own: Vec<_> = seen.iter().filter(|(_, stored, _)| stored.stamp.who == cx.actor.id).collect();
    let served = if !own.is_empty() && !differ(&own) {
        own[0]
    } else if differ(&all) {
        return answer(&LookupOutput::Differs { results: seen.iter().map(|(_, _, r)| r.id).collect() }, Batch::new(), words::DIFFERS);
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
    let seen = ResultSeen { result: row.id, outputs: row.outputs.clone(), exit_code: row.exit_code, log, run: row.run, run_tree: row.run_tree, fence: row.fence.clone(), bytes, log_bytes };
    answer(&LookupOutput::Hit(seen), Batch::new(), words::HIT)
}

/// Takes one result away; its bytes go with the last row that uses them. A result out of the act's reach (another
/// place, or a commit of its inputs the act is not shown) is answered as one that is not there. A row that does
/// not read is taken all the same: this is how a corrupt row is cleared.
fn remove(cx: &ActContext, view: &dyn View, args: RemoveArgs) -> Result<Answer, Refusal> {
    let at = row_key(&args.key, &args.result);
    let hidden = |row: &Row| row.read_in_form::<ResultRow>().is_ok_and(|r| r.commits.iter().any(|c| view.get(c).is_none()));
    match view.get(&at) {
        Some(row) if row.kind == kinds::RESULT && row.place.is_inside(&cx.place) && !hidden(&row) => answer(&RemoveOutput { removed: 1 }, Batch::new().delete(at), words::REMOVED),
        _ => Err(Refusal::new(words::NO_SUCH_RESULT, "no such result at this place")),
    }
}

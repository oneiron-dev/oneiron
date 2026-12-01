// PORTED FROM crates/oneiron/src/build_cache.rs (compare, get and put) @ fc850abbb26
//! The body: four verbs. A body proposes rows; the Gate writes them. It runs no step (CHOICE[BCACHE-3]).

use crate::forms::{Fence, InputValue, KeyOutput, LookupArgs, LookupOutput, OutputFile, ReapiDigest, RemoveArgs, RemoveOutput, ResultSeen, Step, StoreArgs, StoreOutput, StoredOutput};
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
struct ResultRow {
    id: Id,
    key: ReapiDigest,
    outputs: Vec<StoredOutput>,
    exit_code: i32,
    log: Option<(BlobHash, u64)>,
    run: Id,
    run_tree: Id,
    fence: Fence,
    /// The commits its inputs name (its sources); empty: its inputs are not a named commit.
    commits: Vec<RowKey>,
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

fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data encodes"), batch, ..Answer::default() })
}

/// The rows of one key: `reapi/<hex>-<size>/`, then the result's id.
fn key_prefix(key: &ReapiDigest) -> Vec<u8> {
    format!("{KEY_PREFIX}{}-{}/", key.to_hex(), key.size_bytes).into_bytes()
}

fn row_key(key: &ReapiDigest, result: &Id) -> RowKey {
    let mut bytes = key_prefix(key);
    bytes.extend_from_slice(result.to_hex().as_bytes());
    RowKey::new(kinds::RESULT, bytes)
}

fn commits_of(step: &Step) -> Vec<RowKey> {
    step.inputs.iter().filter_map(|i| match &i.value {
        InputValue::Commit(row) => Some(row.clone()),
        InputValue::Digest(_) => None,
    }).collect()
}

/// The results stored under one key that this act may see: at the call's place or inside it, read through the
/// strict reader, whose own key is the key asked (old `verify_action_key`), and whose every source the act's view
/// gives (a reader who may not see one input gets no hit). A row that does not pass is not served and not removed.
fn results_seen(view: &dyn View, cx: &ActContext, key: &ReapiDigest) -> Vec<(RowKey, ResultRow)> {
    view.scan(&kinds::RESULT, &key_prefix(key))
        .into_iter()
        .filter(|(_, row): &(Vec<u8>, Row)| row.kind == kinds::RESULT && row.place.is_inside(&cx.place))
        .filter_map(|(k, row)| Some((RowKey::new(kinds::RESULT, k), row.read_in_form::<ResultRow>().ok()?)))
        .filter(|(k, r)| &r.key == key && *k == row_key(key, &r.id) && canonical(r) && r.commits.iter().all(|c| view.get(c).is_some()))
        .collect()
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
            answer(&KeyOutput { key: reapi::key_of(&step).map_err(step_invalid)? }, Batch::new())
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
    /// Keeps what one run made. Immutable: the same outputs under a key already stored answer the result that
    /// stands (first writer wins); unequal outputs are kept beside it (CHOICE[BCACHE-4]).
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
        let id = result_id(&key, &args.run, &outputs, args.exit_code);
        let row = ResultRow { id, key, outputs, exit_code: args.exit_code, log, run: args.run, run_tree: args.run_tree, fence: args.fence, commits };
        if let Some((_, stands)) = results_seen(view, cx, &key).into_iter().find(|(_, r)| r.same_outputs(&row)) {
            return answer(&StoreOutput { key, result: stands.id, outputs: row.outputs.len() as u32 }, Batch::new());
        }
        let result = row.id;
        let at = row_key(&key, &result);
        let draft = Draft::in_form(at.clone(), kinds::RESULT, cx.place, &row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the result does not encode"))?;
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::RESULT).expect("the declaration holds its one kind");
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
        let mut batch = core.memory().put_table_row(view, kind, &writer, draft, &row.commits)?;
        for hash in row.outputs.iter().map(|o| o.blob).chain(row.log.map(|(h, _)| h)) {
            batch = batch.use_blob(at.clone(), hash);
        }
        answer(&StoreOutput { key, result, outputs: row.outputs.len() as u32 }, batch)
    }
}

/// A result's id: a fingerprint of the key, the run that made it and the digest of its outputs (never content).
fn result_id(key: &ReapiDigest, run: &Id, outputs: &[StoredOutput], exit_code: i32) -> Id {
    let made: Vec<u8> = outputs.iter().flat_map(|o| o.sha256).chain(exit_code.to_le_bytes()).collect();
    Id::of(PURPOSE_RESULT, &[&key.hash, &run.to_stored(), &Sha256::digest(made)])
}

/// The result for a key. Another caller's result is used only when its inputs are a named commit and its fence was
/// proved (`buildcache.reuse`); a key with unequal results is `differs` and none of them is used by another caller.
fn lookup(cx: &ActContext, view: &dyn View, args: LookupArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let seen = results_seen(view, cx, &args.key);
    let differs = seen.windows(2).any(|p| !p[0].1.same_outputs(&p[1].1));
    let own = |r: &ResultRow| args.run_tree == Some(r.run_tree);
    let usable = |r: &ResultRow| own(r) || (!differs && (reuse_any(cx) || (!r.commits.is_empty() && r.fence.proved)));
    let Some((at, row)) = seen.iter().find(|(_, r)| own(r)).or_else(|| seen.iter().find(|(_, r)| usable(r))) else {
        return answer(&if differs { LookupOutput::Differs } else { LookupOutput::Missed }, Batch::new());
    };
    // Only a result whose every output's bytes are here is served (the old admission of a dangling version).
    let not_here = |_| Refusal::new(words::BYTES_NOT_HERE, "the result stands and its output bytes are not on this machine");
    for o in &row.outputs {
        core.read_blob(view, at, &o.blob, ByteRange { from: 0, len: o.size_bytes.min(1) }).map_err(not_here)?;
    }
    let log = match row.log {
        Some((hash, len)) => core.read_blob(view, at, &hash, ByteRange { from: 0, len }).map_err(not_here)?,
        None => Vec::new(),
    };
    let bytes = match &args.read {
        Some(read) => {
            let o = row.outputs.iter().find(|o| o.path == read.path).ok_or_else(|| Refusal::new(words::NO_SUCH_RESULT, format!("the result has no output {:?}", read.path)))?;
            Some(core.read_blob(view, at, &o.blob, ByteRange { from: read.from, len: read.len })?)
        }
        None => None,
    };
    let seen = ResultSeen { result: row.id, outputs: row.outputs.clone(), exit_code: row.exit_code, log, run: row.run, run_tree: row.run_tree, fence: row.fence.clone(), bytes };
    answer(&LookupOutput::Hit(seen), Batch::new())
}

/// Takes one result away; its bytes go with the last row that uses them. A result out of the act's reach is
/// answered as one that is not there.
fn remove(cx: &ActContext, view: &dyn View, args: RemoveArgs) -> Result<Answer, Refusal> {
    let at = row_key(&args.key, &args.result);
    match view.get(&at) {
        Some(row) if row.kind == kinds::RESULT && row.place.is_inside(&cx.place) => answer(&RemoveOutput { removed: 1 }, Batch::new().delete(at)),
        _ => Err(Refusal::new(words::NO_SUCH_RESULT, "no such result at this place")),
    }
}

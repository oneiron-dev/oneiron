// PORTED FROM crates/oneiron/src/store/contract_oracle/storage.rs @ fc850abbb26
//! The contract of a repository at one tree: its public names, its schemas and the outputs of its declared
//! commands; and the differences between two trees.
//! Rules over values: no row, no view, no clock and no Setting inside. The files of a tree are handed in by path.
// The pure parts of the old `store/contract_oracle/` (`storage.rs` capture, compare, `schema_bytes_diff`, `schema_diff`,
// and the types of `oneiron-store`'s `contract_oracle/types.rs`). The two readers of source wait for the lead's word
// on the grammars (see `rust_public_names`).

use crate::declaration::{FAILS_ON_CHANGED_COMMAND_OUTPUT, FAILS_ON_CHANGED_SCHEMA, FAILS_ON_REMOVED_PUBLIC_NAME};
use core_pack_api::base::fingerprint::FileHasher;
use std::collections::{BTreeMap, BTreeSet};

/// The largest schema file the oracle reads (the old limit, 8 MiB).
const SCHEMA_LIMIT: usize = 8 * 1024 * 1024;

/// What a repository declares as its contract (a part of its plan of checks).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContractSpec {
    /// Crate name to the path of its root file.
    pub rust_crates: BTreeMap<String, String>,
    /// Module name to the path of its entry file.
    pub js_modules: BTreeMap<String, String>,
    /// Schema name to the path of its file.
    pub schemas: BTreeMap<String, String>,
    /// The names of the command outputs that are contracts.
    pub outputs: BTreeSet<String>,
}

/// What a declared command printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
}

/// The contract at one tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContractSnapshot {
    pub public_names: BTreeSet<String>,
    /// Exported paths whose target the walk could not reach: a record of the gap, never a refusal.
    pub unresolved_exports: BTreeSet<String>,
    /// Schema name to its canonical form (JSON, keys sorted), for the comparison by meaning.
    pub schemas: BTreeMap<String, Vec<u8>>,
    /// Schema name to the exact bytes of its file, for the comparison by bytes.
    pub schema_bytes: BTreeMap<String, Vec<u8>>,
    pub outputs: BTreeMap<String, CommandOutput>,
}

/// One difference between the contract of a baseline and of a candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContractDiff {
    /// `removed_public_name`: a public name of the baseline is not in the candidate.
    RemovedPublicName { name: String },
    /// `changed_schema`: a schema differs by meaning at this JSON pointer.
    SchemaDrift { contract: String, pointer: String },
    /// `changed_command_output`: a declared command's output differs.
    OutputDrift { contract: String },
    /// A schema file differs by bytes alone, first at this offset: reported, and it fails nothing.
    SchemaBytesDrift { contract: String, offset: u64 },
}

/// The public names of one source reader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicNames {
    pub names: BTreeSet<String>,
    pub unresolved: BTreeSet<String>,
}

/// The ceilings of a walk over source files, handed in: a walk past one refuses and says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkBounds {
    pub module_depth: usize,
    pub files: usize,
}

/// The syntactically public names of a Rust crate, inline and external modules and aliases included. Restricted
/// visibility is private. A glob export and a custom module path fail closed. An explicit re-export carries its
/// defining type's members under the exported path.
///
/// NOT PORTED YET: the old reader parses with a syntax tree library (tree-sitter and its Rust grammar), which is not
/// in this workspace; whether `code-history` brings the same grammar is a question for the lead. Until then the
/// reader fails closed: a declared crate makes the capture refuse (a check that could not run), never a pass.
pub fn rust_public_names(files: &BTreeMap<String, Vec<u8>>, crate_name: &str, root_file: &str, bounds: WalkBounds) -> Result<PublicNames, String> {
    let _ = (files, root_file, bounds);
    Err(format!("the public names of the Rust crate {crate_name:?} cannot be read yet: the reader of Rust source is not ported"))
}

/// The public names of a JavaScript module from its entry file, ES and CommonJS exports followed through
/// relative requests inside the tree.
///
/// NOT PORTED YET, for the reason `rust_public_names` gives (tree-sitter and its JavaScript grammar): fails closed.
pub fn js_public_names(files: &BTreeMap<String, Vec<u8>>, entry_name: &str, entry: &str, bounds: WalkBounds) -> Result<PublicNames, String> {
    let _ = (files, entry, bounds);
    Err(format!("the public names of the JavaScript module {entry_name:?} cannot be read yet: the reader of JavaScript source is not ported"))
}

/// The contract at one tree: the public names of every declared crate and module, every declared schema, and the
/// outputs handed in, which must be all and only the declared ones.
pub fn capture(spec: &ContractSpec, files: &BTreeMap<String, Vec<u8>>, outputs: BTreeMap<String, CommandOutput>, bounds: WalkBounds) -> Result<ContractSnapshot, String> {
    if !outputs.keys().eq(spec.outputs.iter()) {
        return Err("all and only declared command outputs must be observed".to_owned());
    }
    let mut snapshot = ContractSnapshot { outputs, ..ContractSnapshot::default() };
    for (name, path) in &spec.rust_crates {
        let surface = rust_public_names(files, name, path, bounds)?;
        snapshot.public_names.extend(surface.names);
        snapshot.unresolved_exports.extend(surface.unresolved);
    }
    for (name, path) in &spec.js_modules {
        let surface = js_public_names(files, name, path, bounds)?;
        snapshot.public_names.extend(surface.names);
        snapshot.unresolved_exports.extend(surface.unresolved);
    }
    for (name, path) in &spec.schemas {
        let bytes = files.get(&tree_path(path)?).ok_or_else(|| format!("the contract schema {path:?} is not in the tree"))?;
        if bytes.len() > SCHEMA_LIMIT {
            return Err("schema exceeds oracle limit".to_owned());
        }
        snapshot.schemas.insert(name.clone(), canonical_schema(bytes)?);
        snapshot.schema_bytes.insert(name.clone(), bytes.clone());
    }
    Ok(snapshot)
}

/// A declared path as the tree's files are keyed, by the old resolver's rule (`safe_path`): nonempty, no backslash, no
/// NUL, relative, every part a plain name; an inner `.` part and a repeated `/` fall away as the old path walk drops
/// them; a leading `.` part and any `..` part refuse.
fn tree_path(relative: &str) -> Result<String, String> {
    let refuse = || format!("contract path {relative:?} must be a relative file path");
    if relative.is_empty() || relative.contains(['\\', '\0']) || relative.starts_with('/') || relative.split('/').next() == Some(".") {
        return Err(refuse());
    }
    let mut parts = Vec::new();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(refuse()),
            name => parts.push(name),
        }
    }
    Ok(parts.join("/"))
}

/// The canonical form of a schema file (JSON, keys sorted), for the comparison by meaning: the file read as a JSON
/// value and written again (the value's objects are sorted maps).
fn canonical_schema(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let schema: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "contract schema is invalid JSON".to_owned())?;
    serde_json::to_vec(&schema).map_err(|_| "contract schema is invalid JSON".to_owned())
}

/// Every difference of `candidate` against `baseline`, in a stable order: removed names, then schemas, then outputs.
///
/// The old comparison ran over the names in the baseline's spec; the snapshot carries every declared schema and
/// output (`capture` refuses any other), so the baseline snapshot's own keys are that spec. A missing observation is
/// a difference, never a green partial check.
pub fn compare(baseline: &ContractSnapshot, candidate: &ContractSnapshot) -> Vec<ContractDiff> {
    let mut diffs: Vec<ContractDiff> =
        baseline.public_names.difference(&candidate.public_names).map(|name| ContractDiff::RemovedPublicName { name: name.clone() }).collect();
    let schema_names: BTreeSet<&String> = baseline.schemas.keys().chain(baseline.schema_bytes.keys()).collect();
    for name in schema_names {
        schema_diff(name, baseline.schemas.get(name), candidate.schemas.get(name), &mut diffs);
        schema_bytes_diff(name, baseline.schema_bytes.get(name).map(Vec::as_slice), candidate.schema_bytes.get(name).map(Vec::as_slice), &mut diffs);
    }
    for (name, before) in &baseline.outputs {
        if candidate.outputs.get(name) != Some(before) {
            diffs.push(ContractDiff::OutputDrift { contract: name.clone() });
        }
    }
    diffs
}

/// A difference of a schema by meaning: the two values walked together, every differing JSON pointer named (keys of
/// both sides in sorted order, `~` and `/` escaped). A side that is not JSON (never one `capture` made) differs at the
/// root.
fn schema_diff(name: &str, before: Option<&Vec<u8>>, after: Option<&Vec<u8>>, diffs: &mut Vec<ContractDiff>) {
    if before == after {
        return;
    }
    let read = |bytes: Option<&Vec<u8>>| bytes.map(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok());
    match (read(before), read(after)) {
        (Some(None), _) | (_, Some(None)) => diffs.push(ContractDiff::SchemaDrift { contract: name.to_owned(), pointer: String::new() }),
        (left, right) => value_diff(name, "", left.flatten().as_ref(), right.flatten().as_ref(), diffs),
    }
}

/// The old walk over two JSON values. Its depth is the parser's own nesting limit.
fn value_diff(name: &str, pointer: &str, before: Option<&serde_json::Value>, after: Option<&serde_json::Value>, diffs: &mut Vec<ContractDiff>) {
    if before == after {
        return;
    }
    if let (Some(serde_json::Value::Object(left)), Some(serde_json::Value::Object(right))) = (before, after) {
        let keys: BTreeSet<&String> = left.keys().chain(right.keys()).collect();
        for key in keys {
            let escaped = key.replace('~', "~0").replace('/', "~1");
            value_diff(name, &format!("{pointer}/{escaped}"), left.get(key), right.get(key), diffs);
        }
    } else {
        diffs.push(ContractDiff::SchemaDrift { contract: name.to_owned(), pointer: pointer.to_owned() });
    }
}

/// The byte-equality check (FIX 9766): any change of a schema file's bytes is a difference, beside the structural
/// ones, at the first byte where the two differ (the shorter length when one is the other's prefix).
fn schema_bytes_diff(name: &str, before: Option<&[u8]>, after: Option<&[u8]>, diffs: &mut Vec<ContractDiff>) {
    if before == after {
        return;
    }
    let (left, right) = (before.unwrap_or_default(), after.unwrap_or_default());
    let offset = left.iter().zip(right).position(|(l, r)| l != r).unwrap_or(left.len().min(right.len()));
    diffs.push(ContractDiff::SchemaBytesDrift { contract: name.to_owned(), offset: u64::try_from(offset).unwrap_or(u64::MAX) });
}

/// Whether `diffs` fail the contract check under `fails_on` (the value of `queue.contract.fails_on`). A
/// difference of bytes alone fails nothing.
pub fn fails(diffs: &[ContractDiff], fails_on: &[String]) -> bool {
    diffs.iter().any(|diff| {
        let word = match diff {
            ContractDiff::RemovedPublicName { .. } => FAILS_ON_REMOVED_PUBLIC_NAME,
            ContractDiff::SchemaDrift { .. } => FAILS_ON_CHANGED_SCHEMA,
            ContractDiff::OutputDrift { .. } => FAILS_ON_CHANGED_COMMAND_OUTPUT,
            ContractDiff::SchemaBytesDrift { .. } => return false,
        };
        fails_on.iter().any(|named| named == word)
    })
}

/// The digest of a snapshot (the core's `fingerprint::file_hash` over its canonical bytes).
///
/// The canonical bytes: every field in declaration order; a set or map writes its count, then its entries in their
/// sorted order; every text and byte string writes its length (8 bytes, little-endian) before itself. Two snapshots
/// meet only when every field is equal.
pub fn snapshot_digest(snapshot: &ContractSnapshot) -> [u8; 32] {
    fn put(hasher: &mut FileHasher, bytes: &[u8]) {
        hasher.update(&(bytes.len() as u64).to_le_bytes()).update(bytes);
    }
    fn count(hasher: &mut FileHasher, n: usize) {
        hasher.update(&(n as u64).to_le_bytes());
    }
    let mut hasher = FileHasher::new();
    put(&mut hasher, b"queue.contract.snapshot:v1");
    for set in [&snapshot.public_names, &snapshot.unresolved_exports] {
        count(&mut hasher, set.len());
        set.iter().for_each(|name| put(&mut hasher, name.as_bytes()));
    }
    for map in [&snapshot.schemas, &snapshot.schema_bytes] {
        count(&mut hasher, map.len());
        map.iter().for_each(|(name, bytes)| {
            put(&mut hasher, name.as_bytes());
            put(&mut hasher, bytes);
        });
    }
    count(&mut hasher, snapshot.outputs.len());
    for (name, output) in &snapshot.outputs {
        put(&mut hasher, name.as_bytes());
        hasher.update(&output.status.to_le_bytes());
        put(&mut hasher, &output.stdout);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: WalkBounds = WalkBounds { module_depth: 8, files: 64 };

    fn output(status: i32, stdout: &str) -> CommandOutput {
        CommandOutput { status, stdout: stdout.as_bytes().to_vec() }
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    fn snapshot(public: &[&str], schema: &[u8], outputs: &[(&str, CommandOutput)]) -> ContractSnapshot {
        ContractSnapshot {
            public_names: names(public),
            unresolved_exports: BTreeSet::new(),
            schemas: BTreeMap::from([("config".to_owned(), b"{\"a\":1}".to_vec())]),
            schema_bytes: BTreeMap::from([("config".to_owned(), schema.to_vec())]),
            outputs: outputs.iter().map(|(name, out)| ((*name).to_owned(), out.clone())).collect(),
        }
    }

    /// Every difference in the old order: removed names, then each schema (meaning, then bytes), then outputs. A
    /// name the candidate adds is no difference; a missing observation is one, never a green partial check.
    #[test]
    fn compare_names_every_difference_in_the_old_order() {
        let baseline = snapshot(&["lib::a", "lib::b"], b"{\"a\":1}", &[("api", output(0, "v1")), ("cli", output(0, "x"))]);
        let mut candidate = snapshot(&["lib::b", "lib::new"], b"{\"a\":1}", &[("api", output(0, "v2"))]);
        candidate.schemas.insert("config".to_owned(), b"{\"a\":2}".to_vec());
        assert_eq!(
            compare(&baseline, &candidate),
            vec![
                ContractDiff::RemovedPublicName { name: "lib::a".to_owned() },
                ContractDiff::SchemaDrift { contract: "config".to_owned(), pointer: "/a".to_owned() },
                ContractDiff::OutputDrift { contract: "api".to_owned() },
                ContractDiff::OutputDrift { contract: "cli".to_owned() },
            ]
        );
        assert_eq!(compare(&baseline, &baseline), Vec::new());
        let mut status = baseline.clone();
        status.outputs.insert("api".to_owned(), output(1, "v1"));
        assert_eq!(compare(&baseline, &status), vec![ContractDiff::OutputDrift { contract: "api".to_owned() }]);
    }

    /// FIX 9766: a change of a schema file's bytes alone (whitespace, key order) is reported at the first differing
    /// byte and fails nothing under any `fails_on`; a missing file reports at offset 0.
    #[test]
    fn a_schema_change_of_bytes_alone_is_reported_and_fails_nothing() {
        let baseline = snapshot(&[], b"{\"a\":1}", &[]);
        let candidate = snapshot(&[], b"{\"a\": 1}", &[]);
        let diffs = compare(&baseline, &candidate);
        assert_eq!(diffs, vec![ContractDiff::SchemaBytesDrift { contract: "config".to_owned(), offset: 5 }]);
        let every = [FAILS_ON_REMOVED_PUBLIC_NAME, FAILS_ON_CHANGED_SCHEMA, FAILS_ON_CHANGED_COMMAND_OUTPUT].map(str::to_owned);
        assert!(!fails(&diffs, &every));
        let longer = snapshot(&[], b"{\"a\":1}\n", &[]);
        assert_eq!(compare(&baseline, &longer), vec![ContractDiff::SchemaBytesDrift { contract: "config".to_owned(), offset: 7 }]);
        let mut missing = baseline.clone();
        missing.schemas.clear();
        missing.schema_bytes.clear();
        assert_eq!(
            compare(&baseline, &missing),
            vec![
                ContractDiff::SchemaDrift { contract: "config".to_owned(), pointer: String::new() },
                ContractDiff::SchemaBytesDrift { contract: "config".to_owned(), offset: 0 },
            ]
        );
    }

    /// A schema read by meaning: key order and spacing are no drift of meaning; each differing pointer is named,
    /// with `~` and `/` escaped; invalid JSON refuses the capture.
    #[test]
    fn a_schema_is_compared_by_meaning_at_each_pointer() {
        let spec = ContractSpec { schemas: BTreeMap::from([("config".to_owned(), "schema.json".to_owned())]), ..ContractSpec::default() };
        let at = |text: &str| capture(&spec, &BTreeMap::from([("schema.json".to_owned(), text.as_bytes().to_vec())]), BTreeMap::new(), BOUNDS);
        let baseline = at(r#"{"b":{"x/y":1,"k~":[1]},"a":true}"#).expect("valid JSON");
        assert_eq!(baseline.schemas["config"], br#"{"a":true,"b":{"k~":[1],"x/y":1}}"#.to_vec());
        let reordered = at(r#"{"a": true, "b": {"k~": [1], "x/y": 1}}"#).expect("valid JSON");
        assert!(compare(&baseline, &reordered).iter().all(|diff| matches!(diff, ContractDiff::SchemaBytesDrift { .. })));
        let changed = at(r#"{"a":true,"b":{"x/y":2,"k~":[2]},"c":null}"#).expect("valid JSON");
        let pointers: Vec<String> = compare(&baseline, &changed)
            .into_iter()
            .filter_map(|diff| match diff {
                ContractDiff::SchemaDrift { pointer, .. } => Some(pointer),
                _ => None,
            })
            .collect();
        assert_eq!(pointers, vec!["/b/k~0", "/b/x~1y", "/c"]);
        assert_eq!(at("{not json"), Err("contract schema is invalid JSON".to_owned()));
    }

    /// `queue.contract.fails_on` names which kinds fail; a kind it does not name is reported and fails nothing.
    #[test]
    fn fails_follows_the_kinds_fails_on_names() {
        let removed = [ContractDiff::RemovedPublicName { name: "x".to_owned() }];
        let schema = [ContractDiff::SchemaDrift { contract: "s".to_owned(), pointer: "/a".to_owned() }];
        let out = [ContractDiff::OutputDrift { contract: "o".to_owned() }];
        let only = |word: &str| vec![word.to_owned()];
        assert!(fails(&removed, &only(FAILS_ON_REMOVED_PUBLIC_NAME)));
        assert!(!fails(&removed, &only(FAILS_ON_CHANGED_SCHEMA)));
        assert!(fails(&schema, &only(FAILS_ON_CHANGED_SCHEMA)));
        assert!(!fails(&schema, &only(FAILS_ON_CHANGED_COMMAND_OUTPUT)));
        assert!(fails(&out, &only(FAILS_ON_CHANGED_COMMAND_OUTPUT)));
        assert!(!fails(&out, &[]));
        assert!(!fails(&[], &only(FAILS_ON_REMOVED_PUBLIC_NAME)));
    }

    /// The outputs are all and only the declared ones; a schema path is a plain relative path of the tree; a
    /// schema past the old 8 MiB limit refuses. The readers that are not ported refuse; they never pass.
    #[test]
    fn capture_refuses_what_the_old_capture_refused() {
        let spec = ContractSpec { outputs: names(&["api"]), ..ContractSpec::default() };
        let files = BTreeMap::new();
        let ok = capture(&spec, &files, BTreeMap::from([("api".to_owned(), output(0, "v1"))]), BOUNDS).expect("all and only the declared");
        assert_eq!(ok.outputs.len(), 1);
        for outputs in [BTreeMap::new(), BTreeMap::from([("api".to_owned(), output(0, "")), ("other".to_owned(), output(0, ""))])] {
            assert_eq!(capture(&spec, &files, outputs, BOUNDS), Err("all and only declared command outputs must be observed".to_owned()));
        }
        for path in ["", "/abs.json", "./s.json", "a/../s.json", "a\\s.json"] {
            let spec = ContractSpec { schemas: BTreeMap::from([("s".to_owned(), path.to_owned())]), ..ContractSpec::default() };
            assert!(capture(&spec, &files, BTreeMap::new(), BOUNDS).expect_err(path).contains("relative file path"), "{path}");
        }
        assert_eq!(tree_path("a//b/./c.json"), Ok("a/b/c.json".to_owned()));
        let spec = ContractSpec { schemas: BTreeMap::from([("s".to_owned(), "s.json".to_owned())]), ..ContractSpec::default() };
        assert!(capture(&spec, &files, BTreeMap::new(), BOUNDS).expect_err("missing").contains("not in the tree"));
        let big = BTreeMap::from([("s.json".to_owned(), vec![b' '; SCHEMA_LIMIT + 1])]);
        assert_eq!(capture(&spec, &big, BTreeMap::new(), BOUNDS), Err("schema exceeds oracle limit".to_owned()));
        let rust = ContractSpec { rust_crates: BTreeMap::from([("lib".to_owned(), "src/lib.rs".to_owned())]), ..ContractSpec::default() };
        assert!(capture(&rust, &files, BTreeMap::new(), BOUNDS).is_err());
        let js = ContractSpec { js_modules: BTreeMap::from([("m".to_owned(), "index.js".to_owned())]), ..ContractSpec::default() };
        assert!(capture(&js, &files, BTreeMap::new(), BOUNDS).is_err());
    }

    /// Equal snapshots, equal digest; a change of any one field, another digest; a name moved between two sets or
    /// split across two names is never the same bytes.
    #[test]
    fn the_snapshot_digest_follows_every_field() {
        let base = snapshot(&["a", "b"], b"{}", &[("api", output(0, "v1"))]);
        let digest = snapshot_digest(&base);
        assert_eq!(digest, snapshot_digest(&base.clone()));
        let changes: [fn(&mut ContractSnapshot); 7] = [
            |s| {
                s.public_names.insert("c".to_owned());
            },
            |s| {
                s.unresolved_exports.insert("a".to_owned());
            },
            |s| drop(s.schemas.insert("config".to_owned(), b"{}".to_vec())),
            |s| drop(s.schema_bytes.insert("config".to_owned(), b"{ }".to_vec())),
            |s| drop(s.outputs.insert("api".to_owned(), output(1, "v1"))),
            |s| drop(s.outputs.insert("api".to_owned(), output(0, "v2"))),
            |s| {
                s.public_names = names(&["ab"]);
            },
        ];
        for (index, change) in changes.iter().enumerate() {
            let mut changed = base.clone();
            change(&mut changed);
            assert_ne!(snapshot_digest(&changed), digest, "change {index}");
        }
        let mut moved = base.clone();
        moved.public_names.remove("b");
        moved.unresolved_exports.insert("b".to_owned());
        assert_ne!(snapshot_digest(&moved), digest);
    }
}

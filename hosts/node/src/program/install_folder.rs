//! `oneiron [--as <folder>] install --from <folder>`: loads and validates a local pack folder
//! (Hub `declaration.json` layout or canonical `PACK.md` layout) under strict folder containment,
//! uploads its pinned sandboxed code and declared files via `artifacts.upload`, and installs the
//! canonical `Declaration` via `pack.install` idempotently. Installed takers receive shipped
//! skills and lenses through hubs, from the same verified bytes.

use crate::door::{self, OwnKey};
use core_base::hex;
use core_base::register::Name;
use core_gate_bodies::core_body::part_a::pack::{CatalogueEntry, CatalogueListing, LIST_CATALOGUE};
use core_pack::catalogue::PackState;
use core_pack_api::agents::AgentBrought;
use core_pack_api::declaration::{
    Access, ActPowerDecl, BodyForm, Callers, ContentHash, Declaration, EffectDecl,
    FORM_DEPTH_LIMIT, FieldDecl, FileDecl, FormDecl, FormShape, GrantAsked, HookDecl,
    InstallConsent, InstallPreview, InstallScreen, KeyValue, MoneyOut, OutputPlacement, Pin,
    PlaceFrom, PortCall, PortDecl, PortOperation, ReplaceTarget, RiskyAsked, RolePreset, ShownTo,
    SwitchOffAsk, TrustAsked, Undo, VerbDecl, Version, Words, WorkDecl,
};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::secret::SealedFormatDecl;
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, RefusesWork, Restore, SetBy,
    Sync as SettingSync, Value as SettingValue, ValueType,
};
use core_pack_api::rows::layout::DocumentLayout;
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{
    DocumentForm, FromOwnArchive, Indexed, KindDecl, OverLive, ReaderRule, Shape, Travel,
    WrittenApart,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{IsTerminal, Read};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

const WASM_ENTRY: &str = "body/module.wasm";

/// Canonicalized pack folder root. No path outside this directory can be read.
#[derive(Clone, Debug)]
struct ContainedRoot(PathBuf);

/// A validated plain relative path inside a [`ContainedRoot`]: no empty segments, no `.` or `..`,
/// no backslash, no NUL, no leading slash, and no Windows drive prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ContainedRelPath {
    raw: String,
    segments: Vec<String>,
}

/// One inert file blob verified against the pack's folder and pin hashes, ready to upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UploadBlob {
    pub(crate) rel_path: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) hash: ContentHash,
}

/// A pack folder loaded under strict containment, hash-verified, and validated by
/// `core_pack::validate::validate`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoadedPack {
    pub(crate) decl: Declaration,
    /// Keep every declared path, even when several paths share one upload hash.
    pub(crate) uploads: Vec<UploadBlob>,
}

impl ContainedRoot {
    fn open(folder: &Path) -> Result<Self, String> {
        let root = fs::canonicalize(folder)
            .map_err(|e| format!("cannot open pack folder {}: {e}", folder.display()))?;
        let meta = fs::metadata(&root)
            .map_err(|e| format!("cannot stat pack folder {}: {e}", root.display()))?;
        if !meta.is_dir() {
            return Err(format!("pack folder {} is not a directory", root.display()));
        }
        Ok(Self(root))
    }

    fn resolve_file(
        &self,
        rel: &ContainedRelPath,
        must_exist: bool,
    ) -> Result<Option<PathBuf>, String> {
        let mut cur = self.0.clone();
        let last_idx = rel.segments.len() - 1;
        for (idx, seg) in rel.segments.iter().enumerate() {
            cur.push(seg);
            let meta = match fs::symlink_metadata(&cur) {
                Ok(meta) => meta,
                Err(e) if !must_exist && e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(None);
                }
                Err(e) => return Err(format!("cannot inspect {}: {e}", rel.raw)),
            };
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "symlink not allowed inside pack folder: {}",
                    rel.raw
                ));
            }
            if idx < last_idx {
                if !meta.is_dir() {
                    return Err(format!("path component is not a directory: {}", rel.raw));
                }
            } else if !meta.is_file() {
                return Err(format!("path is not a regular file: {}", rel.raw));
            }
            let canon = fs::canonicalize(&cur)
                .map_err(|e| format!("cannot canonicalize {}: {e}", rel.raw))?;
            if !canon.starts_with(&self.0) {
                return Err(format!("path escapes pack folder: {}", rel.raw));
            }
            cur = canon;
        }
        Ok(Some(cur))
    }

    fn exists_file(&self, rel: &ContainedRelPath) -> Result<bool, String> {
        Ok(self.resolve_file(rel, false)?.is_some())
    }

    fn read_bytes(&self, rel: &ContainedRelPath) -> Result<Vec<u8>, String> {
        let canon = self
            .resolve_file(rel, true)?
            .ok_or_else(|| format!("missing file in pack folder: {}", rel.raw))?;
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        opts.custom_flags(libc::O_NOFOLLOW);
        let mut file = opts
            .open(&canon)
            .map_err(|e| format!("cannot read {}: {e}", rel.raw))?;
        let meta = file
            .metadata()
            .map_err(|e| format!("cannot stat {}: {e}", rel.raw))?;
        if !meta.is_file() {
            return Err(format!("path is not a regular file: {}", rel.raw));
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        file.read_to_end(&mut bytes)
            .map_err(|e| format!("cannot read {}: {e}", rel.raw))?;
        Ok(bytes)
    }
}

impl ContainedRelPath {
    fn parse(raw: &str) -> Result<Self, String> {
        if raw.is_empty() {
            return Err("relative path must not be empty".into());
        }
        if raw.starts_with('/') || raw.contains(['\\', '\0']) {
            return Err(format!("invalid relative path: {raw:?}"));
        }
        let mut segments = Vec::new();
        for seg in raw.split('/') {
            if matches!(seg, "" | "." | "..") {
                return Err(format!("invalid relative path segment in {raw:?}"));
            }
            if seg.len() >= 2
                && seg.as_bytes()[0].is_ascii_alphabetic()
                && seg.as_bytes()[1] == b':'
            {
                return Err(format!(
                    "drive prefix not allowed in relative path: {raw:?}"
                ));
            }
            segments.push(seg.to_owned());
        }
        if !Path::new(raw)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(format!("non-normal component in relative path: {raw:?}"));
        }
        Ok(Self {
            raw: raw.to_owned(),
            segments,
        })
    }
}

/// Loads, hash-verifies, and validates a local pack folder without touching the door.
pub(crate) fn load_pack_folder(folder: &Path) -> Result<LoadedPack, String> {
    let root = ContainedRoot::open(folder)?;
    let decl_json_path = ContainedRelPath::parse("declaration.json")?;
    let pack_md_path = ContainedRelPath::parse("PACK.md")?;

    let (decl, uploads) = if root.exists_file(&decl_json_path)? {
        let bytes = root.read_bytes(&decl_json_path)?;
        let text = String::from_utf8(bytes)
            .map_err(|e| format!("declaration.json is not valid UTF-8: {e}"))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| format!("declaration.json is not valid JSON: {e}"))?;
        let (decl, mut uploads) = parse_hub_declaration(&root, &value)?;
        if matches!(decl.body, BodyForm::Wasm { .. }) {
            uploads.push(UploadBlob {
                rel_path: decl_json_path.raw,
                hash: ContentHash::of(text.as_bytes()),
                bytes: text.into_bytes(),
            });
        }
        (decl, uploads)
    } else if root.exists_file(&pack_md_path)? {
        let bytes = root.read_bytes(&pack_md_path)?;
        let text =
            String::from_utf8(bytes).map_err(|e| format!("PACK.md is not valid UTF-8: {e}"))?;
        parse_canonical_pack_md(&root, &text)?
    } else {
        return Err(format!(
            "pack folder {} contains neither declaration.json nor PACK.md",
            folder.display()
        ));
    };

    core_pack::validate::validate(&decl).map_err(|r| format!("{}: {}", r.word, r.why))?;

    Ok(LoadedPack { decl, uploads })
}

fn parse_canonical_pack_md(
    root: &ContainedRoot,
    text: &str,
) -> Result<(Declaration, Vec<UploadBlob>), String> {
    let manifest =
        core_pack::manifest::parse(text).map_err(|r| format!("{}: {}", r.word, r.why))?;
    let decl = manifest.declaration;
    let mut uploads = Vec::new();
    let mut declared_by_hash = BTreeMap::new();

    for file in &decl.files {
        let rel = ContainedRelPath::parse(&file.path)?;
        let bytes = root.read_bytes(&rel)?;
        if bytes.len() as u64 != file.len {
            return Err(format!(
                "declared file {} length mismatch: expected {}, got {}",
                file.path,
                file.len,
                bytes.len()
            ));
        }
        let actual = ContentHash::of(&bytes);
        if actual != file.hash {
            return Err(format!(
                "declared file {} hash mismatch: expected {}, got {}",
                file.path,
                hex::encode(&file.hash.0),
                hex::encode(&actual.0)
            ));
        }
        declared_by_hash.insert(actual, file.path.clone());
        uploads.push(UploadBlob {
            rel_path: file.path.clone(),
            bytes,
            hash: actual,
        });
    }

    let (code, candidates): (_, &[&str]) = match decl.body {
        BodyForm::Sandboxed { code } => (code, &["body/index.ts", "body/index.js"]),
        BodyForm::Wasm { module } => (module, &[WASM_ENTRY]),
        _ => return Ok((decl, uploads)),
    };
    if !declared_by_hash.contains_key(&code) {
        let mut mismatch: Option<String> = None;
        let mut found = None;
        for &cand in candidates {
            let rel = ContainedRelPath::parse(cand)?;
            if !root.exists_file(&rel)? {
                continue;
            }
            let bytes = root.read_bytes(&rel)?;
            let actual = ContentHash::of(&bytes);
            if actual == code {
                found = Some(UploadBlob {
                    rel_path: cand.to_owned(),
                    bytes,
                    hash: actual,
                });
                break;
            }
            mismatch = Some(format!(
                "{cand} hash mismatch: expected {}, got {}",
                hex::encode(&code.0),
                hex::encode(&actual.0)
            ));
        }
        let Some(entry_blob) = found else {
            return Err(mismatch.unwrap_or_else(|| {
                format!(
                    "sandboxed entry file matching code pin {} not found in pack folder",
                    hex::encode(&code.0)
                )
            }));
        };
        uploads.insert(0, entry_blob);
    }

    Ok((decl, uploads))
}

fn parse_hub_declaration(
    root: &ContainedRoot,
    value: &Value,
) -> Result<(Declaration, Vec<UploadBlob>), String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "declaration.json must be a JSON object".to_owned())?;

    let name_str = obj
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "declaration.json: missing string field `name`".to_owned())?;
    let name = Name::parse(name_str)
        .map_err(|e| format!("declaration.json: invalid pack name {name_str:?}: {e}"))?;
    let version = parse_version(
        obj.get("version")
            .ok_or_else(|| "declaration.json: missing field `version`".to_owned())?,
    )?;

    let mut decl = Declaration::new(name, version);
    if let Some(intent) = obj.get("intent").filter(|v| !v.is_null()) {
        let text = intent
            .as_str()
            .ok_or_else(|| "declaration.json: `intent` must be a string".to_owned())?;
        decl.intent = Some(text.to_owned());
    }

    let mut uploads = Vec::new();
    if let Some(body) = obj.get("body").filter(|v| !v.is_null()) {
        let (body_form, entry_blob) = parse_hub_body(root, body)?;
        decl.body = body_form;
        if let Some(blob) = entry_blob {
            uploads.push(blob);
        }
    }

    if let Some(kinds) = opt_array(obj, "kinds")? {
        for item in kinds {
            decl.kinds.push(parse_hub_kind(item)?);
        }
    }
    if let Some(effects) = opt_array(obj, "effects")? {
        for item in effects {
            decl.effects.push(parse_hub_effect(item)?);
        }
    }
    if let Some(verbs) = opt_array(obj, "verbs")? {
        for item in verbs {
            decl.verbs.push(parse_hub_verb(item)?);
        }
    }

    decl.keys = parse_hub_keys_and_settings(obj)?;

    if let Some(grant_asked) = obj.get("grant_asked").filter(|v| !v.is_null()) {
        decl.grant_asked = parse_hub_grant_asked(grant_asked)?;
    }
    if let Some(words) = obj.get("words").filter(|v| !v.is_null()) {
        decl.words = parse_hub_words(words)?;
    }
    if let Some(ports_offered) = opt_array(obj, "ports_offered")? {
        for item in ports_offered {
            decl.ports_offered.push(parse_hub_port_decl(item)?);
        }
    }
    if let Some(ports_filled) = opt_array(obj, "ports_filled")? {
        decl.ports_filled = parse_name_list(ports_filled, "ports_filled")?;
    }
    if let Some(jobs) = opt_array(obj, "jobs")? {
        for item in jobs {
            let job: JobDecl = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid job: {e}"))?;
            decl.jobs.push(job);
        }
    }
    if let Some(hears) = opt_array(obj, "hears")? {
        decl.hears = parse_name_list(hears, "hears")?;
    }
    if let Some(brings) = opt_array(obj, "brings")? {
        for item in brings {
            decl.brings.push(parse_hub_pin(item)?);
        }
    }
    if let Some(agents) = opt_array(obj, "agents")? {
        for item in agents {
            decl.agents.push(parse_hub_agent(item)?);
        }
    }

    parse_optional_canonical_fields(obj, &mut decl)?;

    if let Some(files) = opt_array(obj, "files")? {
        for item in files {
            let (file_decl, blob) = parse_hub_file(root, item)?;
            decl.files.push(file_decl);
            uploads.push(blob);
        }
    }
    if let Some(forms) = obj.get("forms").filter(|v| !v.is_null()) {
        decl.forms = parse_hub_forms(forms)?;
    }

    Ok((decl, uploads))
}

fn parse_optional_canonical_fields(
    obj: &Map<String, Value>,
    decl: &mut Declaration,
) -> Result<(), String> {
    if let Some(values) = opt_array(obj, "values")? {
        for item in values {
            let kv: KeyValue = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid key value: {e}"))?;
            decl.values.push(kv);
        }
    }
    if let Some(hooks) = opt_array(obj, "hooks")? {
        for item in hooks {
            let hook: HookDecl = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid hook: {e}"))?;
            decl.hooks.push(hook);
        }
    }
    if let Some(trust) = obj.get("trust_asked").filter(|v| !v.is_null()) {
        decl.trust_asked = serde_json::from_value::<TrustAsked>(trust.clone())
            .map_err(|e| format!("declaration.json: invalid trust_asked: {e}"))?;
    }
    if let Some(replaces) = opt_array(obj, "replaces")? {
        for item in replaces {
            let target: ReplaceTarget = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid replaces entry: {e}"))?;
            decl.replaces.push(target);
        }
    }
    if let Some(switches_off) = opt_array(obj, "switches_off")? {
        for item in switches_off {
            let ask: SwitchOffAsk = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid switches_off entry: {e}"))?;
            decl.switches_off.push(ask);
        }
    }
    let risky = obj
        .get("risky_asked")
        .or_else(|| obj.get("switches_asked"))
        .filter(|v| !v.is_null());
    if let Some(risky) = risky {
        let arr = risky
            .as_array()
            .ok_or_else(|| "declaration.json: risky_asked must be an array".to_owned())?;
        for item in arr {
            let ask: RiskyAsked = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid risky_asked entry: {e}"))?;
            decl.risky_asked.push(ask);
        }
    }
    if let Some(work) = opt_array(obj, "work")? {
        for item in work {
            let w: WorkDecl = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid work entry: {e}"))?;
            decl.work.push(w);
        }
    }
    if let Some(sealed) = opt_array(obj, "sealed_formats")? {
        for item in sealed {
            let fmt: SealedFormatDecl = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid sealed_formats entry: {e}"))?;
            decl.sealed_formats.push(fmt);
        }
    }
    if let Some(act_powers) = opt_array(obj, "act_powers")? {
        for item in act_powers {
            let ap: ActPowerDecl = serde_json::from_value(item.clone())
                .map_err(|e| format!("declaration.json: invalid act_powers entry: {e}"))?;
            decl.act_powers.push(ap);
        }
    }
    Ok(())
}

fn opt_array<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<Option<&'a Vec<Value>>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(arr)) => Ok(Some(arr)),
        Some(_) => Err(format!("declaration.json: `{key}` must be an array")),
    }
}

fn parse_version(val: &Value) -> Result<Version, String> {
    if let Some(text) = val.as_str() {
        let parts: Vec<u32> = text
            .split('.')
            .map(|p| {
                if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                    p.parse().ok()
                } else {
                    None
                }
            })
            .collect::<Option<_>>()
            .ok_or_else(|| format!("invalid version {text:?}: expected major.minor.patch"))?;
        match parts[..] {
            [major, minor, patch] => Ok(Version::new(major, minor, patch)),
            _ => Err(format!(
                "invalid version {text:?}: expected major.minor.patch"
            )),
        }
    } else {
        serde_json::from_value::<Version>(val.clone()).map_err(|e| format!("invalid version: {e}"))
    }
}

fn parse_hub_body(
    root: &ContainedRoot,
    body: &Value,
) -> Result<(BodyForm, Option<UploadBlob>), String> {
    if let Some(s) = body.as_str() {
        return match s.to_ascii_lowercase().as_str() {
            "none" => Ok((BodyForm::None, None)),
            other => Err(format!("unsupported body.form: {other:?}")),
        };
    }
    let obj = body
        .as_object()
        .ok_or_else(|| "declaration.json: `body` must be an object or \"none\"".to_owned())?;
    let form = obj.get("form").and_then(Value::as_str).unwrap_or("none");
    match form.to_ascii_lowercase().as_str() {
        "none" => Ok((BodyForm::None, None)),
        kind @ ("sandboxed" | "wasm") => {
            let wasm = kind == "wasm";
            let (default_entry, pin_field) = if wasm {
                (WASM_ENTRY, "module")
            } else {
                ("body/index.ts", "code")
            };
            let entry = obj
                .get("entry")
                .filter(|v| !v.is_null())
                .map(|v| {
                    v.as_str()
                        .ok_or_else(|| "body.entry must be a string".to_owned())
                })
                .transpose()?
                .unwrap_or(default_entry);
            let rel = ContainedRelPath::parse(entry)?;
            let entry_bytes = root.read_bytes(&rel)?;
            let code = ContentHash::of(&entry_bytes);
            if let Some(expected_val) = obj.get("content_hash_sha256").filter(|v| !v.is_null()) {
                let expected = expected_val
                    .as_str()
                    .ok_or_else(|| "body.content_hash_sha256 must be a hex string".to_owned())?;
                let label = "body.content_hash_sha256";
                if wasm {
                    verify_file_sha256_or_content_hash(expected, &entry_bytes, code, label)?;
                } else {
                    verify_hex_code_hash(expected, code, label)?;
                }
            }
            if let Some(value) = obj.get(pin_field).filter(|v| !v.is_null()) {
                let expected = parse_content_hash(value, &format!("body.{pin_field}"))?;
                if expected != code {
                    return Err(format!(
                        "body.{pin_field} mismatch: expected {}, got {}",
                        hex::encode(&expected.0),
                        hex::encode(&code.0)
                    ));
                }
            }
            let body = if wasm {
                BodyForm::Wasm { module: code }
            } else {
                BodyForm::Sandboxed { code }
            };
            Ok((
                body,
                Some(UploadBlob {
                    rel_path: entry.to_owned(),
                    bytes: entry_bytes,
                    hash: code,
                }),
            ))
        }
        other => Err(format!("unsupported body.form: {other:?}")),
    }
}

fn verify_hex_code_hash(expected: &str, actual: ContentHash, label: &str) -> Result<(), String> {
    let actual_hex = hex::encode(&actual.0);
    if expected != actual_hex {
        return Err(format!(
            "{label} mismatch: expected {expected}, got {actual_hex}"
        ));
    }
    Ok(())
}

fn parse_content_hash(val: &Value, label: &str) -> Result<ContentHash, String> {
    match val {
        Value::String(s) => hex::decode::<32>(s)
            .map(ContentHash)
            .ok_or_else(|| format!("{label} must be 64 lowercase hex characters")),
        Value::Array(arr) if arr.len() == 32 => {
            let mut out = [0u8; 32];
            for (slot, item) in out.iter_mut().zip(arr) {
                let byte = item
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| format!("{label} byte array contains non-byte value"))?;
                *slot = byte;
            }
            Ok(ContentHash(out))
        }
        _ => Err(format!(
            "{label} must be a 64-char hex string or 32-byte array"
        )),
    }
}

fn verify_file_sha256_or_content_hash(
    expected: &str,
    bytes: &[u8],
    actual: ContentHash,
    label: &str,
) -> Result<(), String> {
    let blake3_hex = hex::encode(&actual.0);
    let sha256 = ring::digest::digest(&ring::digest::SHA256, bytes);
    let sha256_hex = hex::encode(sha256.as_ref());
    if expected == blake3_hex || expected == sha256_hex {
        Ok(())
    } else {
        Err(format!(
            "{label} hash mismatch: expected {expected}, got {blake3_hex}"
        ))
    }
}

fn parse_hub_file(root: &ContainedRoot, item: &Value) -> Result<(FileDecl, UploadBlob), String> {
    let (path, expected_len, expected_sha256, expected_hash) = match item {
        Value::String(s) => (s.as_str(), None, None, None),
        Value::Object(map) => {
            let path = map
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "files entry missing string `path`".to_owned())?;
            let len = map
                .get("len")
                .filter(|v| !v.is_null())
                .map(|v| {
                    v.as_u64()
                        .ok_or_else(|| format!("files[{path}].len must be a non-negative integer"))
                })
                .transpose()?;
            let sha256 = map
                .get("sha256")
                .filter(|v| !v.is_null())
                .map(|v| {
                    v.as_str()
                        .ok_or_else(|| format!("files[{path}].sha256 must be a string"))
                })
                .transpose()?;
            let hash = map.get("hash").filter(|v| !v.is_null());
            (path, len, sha256, hash)
        }
        _ => return Err("files entry must be a string path or object".into()),
    };

    let rel = ContainedRelPath::parse(path)?;
    let bytes = root.read_bytes(&rel)?;
    let actual = ContentHash::of(&bytes);

    if let Some(len) = expected_len
        && bytes.len() as u64 != len
    {
        return Err(format!(
            "file {path} length mismatch: expected {len}, got {}",
            bytes.len()
        ));
    }
    if let Some(hash_val) = expected_hash {
        let expected = parse_content_hash(hash_val, &format!("files[{path}].hash"))?;
        if expected != actual {
            return Err(format!(
                "file {path} hash mismatch: expected {}, got {}",
                hex::encode(&expected.0),
                hex::encode(&actual.0)
            ));
        }
    }
    if let Some(sha256) = expected_sha256 {
        verify_file_sha256_or_content_hash(
            sha256,
            &bytes,
            actual,
            &format!("files[{path}].sha256"),
        )?;
    }

    let decl = FileDecl::of(path, &bytes);
    let blob = UploadBlob {
        rel_path: path.to_owned(),
        bytes,
        hash: actual,
    };
    Ok((decl, blob))
}

fn parse_hub_effect(item: &Value) -> Result<EffectDecl, String> {
    if let Some(s) = item.as_str() {
        let name = Name::parse(s).map_err(|e| format!("invalid effect name {s:?}: {e}"))?;
        return Ok(EffectDecl {
            name,
            guarded: false,
        });
    }
    let obj = item
        .as_object()
        .ok_or_else(|| "effect entry must be an object or name string".to_owned())?;
    let name = parse_required_name(obj, "name", "effect")?;
    let guarded = obj.get("guarded").and_then(Value::as_bool).unwrap_or(false);
    Ok(EffectDecl { name, guarded })
}

fn parse_hub_kind(item: &Value) -> Result<KindDecl, String> {
    let obj = item
        .as_object()
        .ok_or_else(|| "kind entry must be an object".to_owned())?;
    let raw_name = obj
        .get("name")
        .or_else(|| obj.get("table"))
        .and_then(Value::as_str)
        .ok_or_else(|| "kind entry missing `name` or `table`".to_owned())?;
    let name = Name::parse(raw_name).map_err(|e| format!("invalid kind name {raw_name:?}: {e}"))?;
    let explicit_table = obj
        .get("table")
        .filter(|v| !v.is_null())
        .map(|v| {
            let s = v
                .as_str()
                .ok_or_else(|| format!("kind {name}: `table` must be a string"))?;
            Name::parse(s).map_err(|e| format!("kind {name}: invalid table {s:?}: {e}"))
        })
        .transpose()?;

    let readers = match obj.get("reader_rule").or_else(|| obj.get("readers")) {
        None | Some(Value::Null) => ReaderRule::Undeclared,
        Some(v) => parse_reader_rule(v)?,
    };

    let (shape, default_table) = parse_kind_shape(
        obj.get("shape"),
        obj.get("document"),
        &name,
        explicit_table.as_ref(),
        readers,
    )?;
    let table = explicit_table.unwrap_or(default_table);
    let mut kind = KindDecl::new(name, table, shape);
    kind.readers = readers;

    if let Some(travel) = obj.get("travel").filter(|v| !v.is_null()) {
        kind.travel = serde_json::from_value::<Travel>(travel.clone())
            .map_err(|e| format!("kind {}: invalid travel: {e}", kind.name))?;
    }
    if let Some(over_live) = obj.get("over_live").filter(|v| !v.is_null()) {
        kind.over_live = serde_json::from_value::<OverLive>(over_live.clone())
            .map_err(|e| format!("kind {}: invalid over_live: {e}", kind.name))?;
    }
    if let Some(archive) = obj.get("from_own_archive").filter(|v| !v.is_null()) {
        kind.from_own_archive = serde_json::from_value::<FromOwnArchive>(archive.clone())
            .map_err(|e| format!("kind {}: invalid from_own_archive: {e}", kind.name))?;
    }
    if let Some(erased) = opt_array(obj, "erased_with")? {
        kind.erased_with = parse_name_list(erased, "kind.erased_with")?;
    }
    if let Some(open_form) = obj.get("open_form").and_then(Value::as_str) {
        kind.open_form = Name::parse(open_form)
            .map_err(|e| format!("kind {}: invalid open_form {open_form:?}: {e}", kind.name))?;
    }
    if let Some(indexed) = obj.get("indexed").filter(|v| !v.is_null()) {
        kind.indexed = serde_json::from_value::<Indexed>(indexed.clone())
            .map_err(|e| format!("kind {}: invalid indexed: {e}", kind.name))?;
    }
    if let Some(goes_with) = opt_array(obj, "goes_with")? {
        kind.goes_with = parse_name_list(goes_with, "kind.goes_with")?;
    }
    if let Some(writers) = opt_array(obj, "writer_admission")? {
        kind.writer_admission = parse_name_list(writers, "kind.writer_admission")?;
    }
    if let Some(layout) = obj.get("document_layout").filter(|v| !v.is_null()) {
        kind.document_layout = Some(
            serde_json::from_value::<DocumentLayout>(layout.clone())
                .map_err(|e| format!("kind {}: invalid document_layout: {e}", kind.name))?,
        );
    }
    if let Some(frozen) = obj.get("frozen_versions").and_then(Value::as_bool) {
        kind.frozen_versions = frozen;
    }
    if let Some(wa) = obj.get("written_apart").filter(|v| !v.is_null()) {
        kind.written_apart = serde_json::from_value::<WrittenApart>(wa.clone())
            .map_err(|e| format!("kind {}: invalid written_apart: {e}", kind.name))?;
    }

    Ok(kind)
}

fn parse_kind_shape(
    shape_val: Option<&Value>,
    doc_val: Option<&Value>,
    kind_name: &Name,
    explicit_table: Option<&Name>,
    readers: ReaderRule,
) -> Result<(Shape, Name), String> {
    let Some(val) = shape_val.filter(|v| !v.is_null()) else {
        return Ok((Shape::Table, kind_name.clone()));
    };
    if let Some(s) = val.as_str() {
        return match s.to_ascii_lowercase().as_str() {
            "table" => Ok((Shape::Table, kind_name.clone())),
            "entity" => {
                let document = parse_optional_document_form(doc_val)?;
                Ok((Shape::Entity { document }, TABLE_ENTITY))
            }
            "record" => Ok((Shape::Record, TABLE_RECORD)),
            "claim" => Ok((Shape::Claim, TABLE_CLAIM)),
            "log" => {
                let table_shaped = matches!(
                    readers,
                    ReaderRule::AnyoneInThePlace | ReaderRule::ReadersOfSources
                ) || explicit_table.is_some_and(|t| *t != TABLE_RECORD);
                if table_shaped {
                    Ok((Shape::Table, kind_name.clone()))
                } else {
                    Ok((Shape::Record, TABLE_RECORD))
                }
            }
            other => Err(format!("kind {kind_name}: unknown shape {other:?}")),
        };
    }
    let shape: Shape = serde_json::from_value(val.clone())
        .map_err(|e| format!("kind {kind_name}: invalid shape: {e}"))?;
    let default_table = match shape {
        Shape::Table => kind_name.clone(),
        Shape::Entity { .. } => TABLE_ENTITY,
        Shape::Record => TABLE_RECORD,
        Shape::Claim => TABLE_CLAIM,
    };
    Ok((shape, default_table))
}

fn parse_optional_document_form(val: Option<&Value>) -> Result<Option<DocumentForm>, String> {
    let Some(val) = val.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let s = val
        .as_str()
        .ok_or_else(|| "kind document form must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "text" => Ok(Some(DocumentForm::Text)),
        "grid" => Ok(Some(DocumentForm::Grid)),
        "tree" => Ok(Some(DocumentForm::Tree)),
        other => Err(format!("unknown document form: {other:?}")),
    }
}

fn parse_reader_rule(val: &Value) -> Result<ReaderRule, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "reader_rule must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "undeclared" => Ok(ReaderRule::Undeclared),
        "anyoneintheplace" | "anyone_in_the_place" => Ok(ReaderRule::AnyoneInThePlace),
        "subjectandowner" | "subject_and_owner" => Ok(ReaderRule::SubjectAndOwner),
        "readersofsources" | "readers_of_sources" => Ok(ReaderRule::ReadersOfSources),
        "holders" => Ok(ReaderRule::Holders),
        other => Err(format!("unknown reader_rule: {other:?}")),
    }
}

fn parse_hub_verb(item: &Value) -> Result<VerbDecl, String> {
    let obj = item
        .as_object()
        .ok_or_else(|| "verb entry must be an object".to_owned())?;
    let name = parse_required_name(obj, "name", "verb")?;
    let input = parse_optional_name(
        obj.get("input_form").or_else(|| obj.get("input")),
        &format!("verb {name}.input_form"),
    )?
    .unwrap_or_else(|| Name::new("pack.nothing"));
    let output = parse_optional_name(
        obj.get("output_form").or_else(|| obj.get("output")),
        &format!("verb {name}.output_form"),
    )?
    .unwrap_or_else(|| Name::new("pack.nothing"));

    let effects = match opt_array(obj, "effects")? {
        Some(arr) => parse_name_list(arr, &format!("verb {name}.effects"))?,
        None => Vec::new(),
    };

    let access = parse_verb_access(obj, &name)?;
    let mut verb = match access {
        Access::Read => VerbDecl::read(name.clone(), input, output),
        Access::Write { class, undo } => {
            VerbDecl::write(name.clone(), input, output, class, undo, &effects)
        }
    };
    if verb.effects.is_empty() && !effects.is_empty() {
        verb.effects = effects;
    }

    if let Some(place_val) = obj.get("place").filter(|v| !v.is_null()) {
        verb.place = parse_place_from(place_val)?;
    }
    if let Some(power) = parse_optional_name(obj.get("power"), &format!("verb {name}.power"))? {
        verb.power = power;
    }
    if let Some(callers_val) = obj.get("callers").filter(|v| !v.is_null()) {
        verb.callers = parse_callers(callers_val)?;
    }
    if let Some(losses_arr) = opt_array(obj, "losses")? {
        for loss_val in losses_arr {
            verb.losses.push(parse_loss(loss_val)?);
        }
    }
    if let Some(shows_to) = obj.get("shows_to").filter(|v| !v.is_null()) {
        verb.shows_to = serde_json::from_value::<ShownTo>(shows_to.clone())
            .map_err(|e| format!("verb {name}: invalid shows_to: {e}"))?;
    }
    if let Some(money) = obj.get("money").filter(|v| !v.is_null()) {
        verb.money = Some(
            serde_json::from_value::<MoneyOut>(money.clone())
                .map_err(|e| format!("verb {name}: invalid money: {e}"))?,
        );
    }
    if let Some(flag) = obj.get("answer_not_kept").and_then(Value::as_bool) {
        verb.answer_not_kept = flag;
    }
    if let Some(flag) = obj.get("reads_recipients").and_then(Value::as_bool) {
        verb.reads_recipients = flag;
    }
    if let Some(ports) = opt_array(obj, "ports")? {
        for port in ports {
            verb.ports.push(
                serde_json::from_value::<PortCall>(port.clone())
                    .map_err(|e| format!("verb {name}: invalid port call: {e}"))?,
            );
        }
    }
    if let Some(on_outcome) =
        parse_optional_name(obj.get("on_outcome"), &format!("verb {name}.on_outcome"))?
    {
        verb.on_outcome = Some(on_outcome);
    }
    if let Some(fills) = obj.get("fills").filter(|v| !v.is_null()) {
        verb.fills = Some(
            serde_json::from_value::<PortCall>(fills.clone())
                .map_err(|e| format!("verb {name}: invalid fills: {e}"))?,
        );
    }
    if let Some(logged_in) =
        parse_optional_name(obj.get("logged_in"), &format!("verb {name}.logged_in"))?
    {
        verb.logged_in = Some(logged_in);
    }
    if let Some(placement) = obj.get("output_placement").filter(|v| !v.is_null()) {
        verb.output_placement = Some(if let Some(tag) = placement.as_str() {
            OutputPlacement::from_tag(tag)
        } else {
            serde_json::from_value::<OutputPlacement>(placement.clone())
                .map_err(|e| format!("verb {name}: invalid output_placement: {e}"))?
        });
    }

    Ok(verb)
}

fn parse_verb_access(obj: &Map<String, Value>, verb_name: &Name) -> Result<Access, String> {
    let Some(val) = obj.get("access").filter(|v| !v.is_null()) else {
        return Ok(Access::Read);
    };
    if let Some(s) = val.as_str() {
        return match s.to_ascii_lowercase().as_str() {
            "read" => Ok(Access::Read),
            "write" => {
                let class = parse_verb_class(obj.get("class"), verb_name)?;
                let undo = parse_verb_undo(obj.get("undo"), obj.get("undo_by_verb"), verb_name)?;
                Ok(Access::Write { class, undo })
            }
            other => Err(format!("verb {verb_name}: unknown access {other:?}")),
        };
    }
    serde_json::from_value::<Access>(val.clone())
        .map_err(|e| format!("verb {verb_name}: invalid access: {e}"))
}

fn parse_verb_class(val: Option<&Value>, verb_name: &Name) -> Result<Name, String> {
    let Some(val) = val.filter(|v| !v.is_null()) else {
        return Ok(classes::REVERSIBLE_WORK);
    };
    let s = val
        .as_str()
        .ok_or_else(|| format!("verb {verb_name}: `class` must be a string"))?;
    if s.contains('.') {
        Name::parse(s).map_err(|e| format!("verb {verb_name}: invalid class {s:?}: {e}"))
    } else {
        let full = format!("checkin.class.{}", s.to_ascii_lowercase());
        Name::parse(&full).map_err(|e| format!("verb {verb_name}: invalid class {s:?}: {e}"))
    }
}

fn parse_verb_undo(
    undo_val: Option<&Value>,
    undo_by_verb_val: Option<&Value>,
    verb_name: &Name,
) -> Result<Undo, String> {
    if let Some(by_verb) = undo_by_verb_val.filter(|v| !v.is_null()) {
        let s = by_verb
            .as_str()
            .ok_or_else(|| format!("verb {verb_name}: `undo_by_verb` must be a string"))?;
        let verb = Name::parse(s)
            .map_err(|e| format!("verb {verb_name}: invalid undo_by_verb {s:?}: {e}"))?;
        return Ok(Undo::ByVerb { verb });
    }
    let Some(val) = undo_val.filter(|v| !v.is_null()) else {
        return Ok(Undo::Unstated);
    };
    if let Some(s) = val.as_str() {
        return match s.to_ascii_lowercase().as_str() {
            "one_way" | "oneway" => Ok(Undo::OneWay),
            "unstated" => Ok(Undo::Unstated),
            "by_verb" | "byverb" => Err(format!(
                "verb {verb_name}: undo=\"by_verb\" requires `undo_by_verb`"
            )),
            _ if s.contains('.') => {
                let verb = Name::parse(s)
                    .map_err(|e| format!("verb {verb_name}: invalid undo {s:?}: {e}"))?;
                Ok(Undo::ByVerb { verb })
            }
            other => Err(format!("verb {verb_name}: unknown undo {other:?}")),
        };
    }
    if let Some(map) = val.as_object() {
        if let Some(by_verb) = map.get("by_verb").and_then(Value::as_str) {
            let verb = Name::parse(by_verb)
                .map_err(|e| format!("verb {verb_name}: invalid undo.by_verb {by_verb:?}: {e}"))?;
            return Ok(Undo::ByVerb { verb });
        }
        if let Some(within) = map.get("by_verb_within").and_then(Value::as_object) {
            let verb = parse_required_name(within, "verb", "undo.by_verb_within")?;
            let window = parse_required_name(within, "window", "undo.by_verb_within")?;
            return Ok(Undo::ByVerbWithin { verb, window });
        }
    }
    serde_json::from_value::<Undo>(val.clone())
        .map_err(|e| format!("verb {verb_name}: invalid undo: {e}"))
}

fn parse_place_from(val: &Value) -> Result<PlaceFrom, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "verb `place` must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "call" => Ok(PlaceFrom::Call),
        "input" => Ok(PlaceFrom::Input),
        other => Err(format!("unknown verb place: {other:?}")),
    }
}

fn parse_callers(val: &Value) -> Result<Callers, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "verb `callers` must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "holders_of_power" | "holdersofpower" | "power" => Ok(Callers::HoldersOfPower),
        "subject_own" | "subjectown" => Ok(Callers::SubjectOwn),
        "by_item_holder_rule" | "byitemholderrule" => Ok(Callers::ByItemHolderRule),
        "core_only" | "coreonly" => Ok(Callers::CoreOnly),
        other => Err(format!("unknown verb callers: {other:?}")),
    }
}

fn parse_loss(val: &Value) -> Result<Loss, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "verb loss must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "data_with_no_copy" | "datawithnocopy" => Ok(Loss::DataWithNoCopy),
        "money_leaving" | "moneyleaving" => Ok(Loss::MoneyLeaving),
        "secret_leaving" | "secretleaving" => Ok(Loss::SecretLeaving),
        "owner_locked_out" | "ownerlockedout" => Ok(Loss::OwnerLockedOut),
        other => Err(format!("unknown loss: {other:?}")),
    }
}

fn parse_hub_keys_and_settings(obj: &Map<String, Value>) -> Result<Vec<KeyDecl>, String> {
    let mut out = Vec::new();
    let mut from_keys = BTreeSet::new();

    if let Some(keys) = opt_array(obj, "keys")? {
        for item in keys {
            let decl = parse_hub_key(item)?;
            from_keys.insert(decl.name.clone());
            out.push(decl);
        }
    }

    match obj.get("settings") {
        None | Some(Value::Null) => {}
        Some(Value::Array(settings)) => {
            for item in settings {
                let decl = parse_hub_key(item)?;
                if !from_keys.contains(&decl.name) {
                    out.push(decl);
                }
            }
        }
        Some(Value::Object(map)) => {
            for (k, v) in map {
                let name = Name::parse(k).map_err(|e| format!("invalid setting key {k:?}: {e}"))?;
                if from_keys.contains(&name) {
                    continue;
                }
                let default = parse_setting_value(v, None)?;
                out.push(KeyDecl::new(
                    name,
                    default.clone(),
                    default,
                    CompareRule::NotComparable,
                ));
            }
        }
        Some(_) => return Err("declaration.json: `settings` must be an array or object".into()),
    }

    Ok(out)
}

fn parse_hub_key(item: &Value) -> Result<KeyDecl, String> {
    let obj = item
        .as_object()
        .ok_or_else(|| "key/setting entry must be an object".to_owned())?;
    let name = parse_required_name(obj, "name", "key")?;
    let value_type = obj
        .get("value_type")
        .filter(|v| !v.is_null())
        .map(parse_value_type)
        .transpose()?;
    let raw_default = obj
        .get("default")
        .or_else(|| obj.get("value"))
        .ok_or_else(|| format!("key {name}: missing `value` or `default`"))?;
    let default = parse_setting_value(raw_default, value_type)?;
    let rule = match obj.get("compare_rule").or_else(|| obj.get("rule")) {
        None | Some(Value::Null) => CompareRule::NotComparable,
        Some(v) => parse_compare_rule(v)?,
    };
    let strictest = match obj.get("strictest").filter(|v| !v.is_null()) {
        Some(v) => parse_setting_value(v, value_type)?,
        None => default_strictest_for(&default, rule),
    };
    let mut key = KeyDecl::new(name.clone(), default, strictest, rule);
    if let Some(vt) = value_type {
        key.value_type = vt;
    }
    if let Some(set_by) = obj.get("set_by").filter(|v| !v.is_null()) {
        key.set_by = parse_set_by(set_by)?;
    }
    if let Some(places_arr) = opt_array(obj, "places")?
        && !places_arr.is_empty()
    {
        key.places = places_arr
            .iter()
            .map(parse_place_kind)
            .collect::<Result<Vec<_>, _>>()?;
    }
    if let Some(row_kinds) = opt_array(obj, "row_kinds")? {
        key.row_kinds = parse_name_list(row_kinds, &format!("key {name}.row_kinds"))?;
    }
    if let Some(restore) = obj.get("restore").filter(|v| !v.is_null()) {
        key.restore = serde_json::from_value::<Restore>(restore.clone())
            .map_err(|e| format!("key {name}: invalid restore: {e}"))?;
    }
    if let Some(sync) = obj.get("sync").filter(|v| !v.is_null()) {
        key.sync = serde_json::from_value::<SettingSync>(sync.clone())
            .map_err(|e| format!("key {name}: invalid sync: {e}"))?;
    }
    if let Some(absent) = obj.get("absent").filter(|v| !v.is_null()) {
        key.absent = Some(
            serde_json::from_value::<AbsentEnd>(absent.clone())
                .map_err(|e| format!("key {name}: invalid absent: {e}"))?,
        );
    }
    if let Some(refuses) = obj.get("refuses_work").filter(|v| !v.is_null()) {
        key.refuses_work = Some(
            serde_json::from_value::<RefusesWork>(refuses.clone())
                .map_err(|e| format!("key {name}: invalid refuses_work: {e}"))?,
        );
    }
    if let Some(flag) = obj.get("map_holds_names").and_then(Value::as_bool) {
        key.map_holds_names = flag;
    }
    Ok(key)
}

fn parse_value_type(val: &Value) -> Result<ValueType, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "key value_type must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "bool" | "boolean" => Ok(ValueType::Bool),
        "int" | "integer" => Ok(ValueType::Int),
        "text" | "string" => Ok(ValueType::Text),
        "name" => Ok(ValueType::Name),
        "list" => Ok(ValueType::List),
        "map" => Ok(ValueType::Map),
        "absent" => Ok(ValueType::Absent),
        other => Err(format!("unknown key value_type: {other:?}")),
    }
}

fn parse_setting_value(val: &Value, hint: Option<ValueType>) -> Result<SettingValue, String> {
    if let Value::Object(map) = val
        && map.len() == 1
        && let Some((tag, _)) = map.iter().next()
        && matches!(
            tag.as_str(),
            "Bool" | "Int" | "Text" | "Name" | "List" | "Map"
        )
        && let Ok(parsed) = serde_json::from_value::<SettingValue>(val.clone())
    {
        return Ok(parsed);
    }
    match val {
        Value::Bool(b) => Ok(SettingValue::Bool(*b)),
        Value::Number(n) => {
            let i = n
                .as_i64()
                .or_else(|| n.as_u64().and_then(|u| i64::try_from(u).ok()))
                .ok_or_else(|| format!("setting integer out of i64 range: {n}"))?;
            Ok(SettingValue::Int(i))
        }
        Value::String(s) => {
            if hint == Some(ValueType::Absent) && s.eq_ignore_ascii_case("absent") {
                return Ok(SettingValue::Absent);
            }
            if hint == Some(ValueType::Name) {
                let name =
                    Name::parse(s).map_err(|e| format!("invalid Name setting value {s:?}: {e}"))?;
                return Ok(SettingValue::Name(name));
            }
            Ok(SettingValue::Text(s.clone()))
        }
        Value::Array(items) => {
            let list = items
                .iter()
                .map(|v| parse_setting_value(v, None))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(SettingValue::List(list))
        }
        Value::Object(map) => {
            let mut out = BTreeMap::new();
            for (k, v) in map {
                out.insert(k.clone(), parse_setting_value(v, None)?);
            }
            Ok(SettingValue::Map(out))
        }
        Value::Null => Ok(SettingValue::Absent),
    }
}

fn parse_compare_rule(val: &Value) -> Result<CompareRule, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "key compare_rule must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "smallerisstricter" | "smaller_is_stricter" | "lower" => Ok(CompareRule::SmallerIsStricter),
        "largerisstricter" | "larger_is_stricter" | "higher" => Ok(CompareRule::LargerIsStricter),
        "falseisstricter" | "false_is_stricter" => Ok(CompareRule::FalseIsStricter),
        "trueisstricter" | "true_is_stricter" => Ok(CompareRule::TrueIsStricter),
        "subsetisstricter" | "subset_is_stricter" => Ok(CompareRule::SubsetIsStricter),
        "supersetisstricter" | "superset_is_stricter" => Ok(CompareRule::SupersetIsStricter),
        "subsetperentryisstricter" | "subset_per_entry_is_stricter" | "each" => {
            Ok(CompareRule::SubsetPerEntryIsStricter)
        }
        "notcomparable" | "not_comparable" | "none" => Ok(CompareRule::NotComparable),
        "orderednevermerged" | "ordered_never_merged" => Ok(CompareRule::OrderedNeverMerged),
        other => Err(format!("unknown compare_rule: {other:?}")),
    }
}

fn default_strictest_for(default: &SettingValue, rule: CompareRule) -> SettingValue {
    match rule {
        CompareRule::FalseIsStricter => SettingValue::Bool(false),
        CompareRule::TrueIsStricter => SettingValue::Bool(true),
        CompareRule::SmallerIsStricter => match default {
            SettingValue::Int(n) => SettingValue::Int((*n).min(0)),
            other => other.clone(),
        },
        CompareRule::SubsetIsStricter => SettingValue::List(Vec::new()),
        CompareRule::SubsetPerEntryIsStricter => SettingValue::Map(BTreeMap::new()),
        CompareRule::LargerIsStricter
        | CompareRule::SupersetIsStricter
        | CompareRule::NotComparable
        | CompareRule::OrderedNeverMerged => default.clone(),
    }
}

fn parse_set_by(val: &Value) -> Result<SetBy, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "key set_by must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "normal" => Ok(SetBy::Normal),
        "risky" | "owner" => Ok(SetBy::Risky),
        other => Err(format!("unknown set_by: {other:?}")),
    }
}

fn parse_place_kind(val: &Value) -> Result<PlaceKind, String> {
    let s = val
        .as_str()
        .ok_or_else(|| "key place kind must be a string".to_owned())?;
    match s.to_ascii_lowercase().as_str() {
        "vault" => Ok(PlaceKind::Vault),
        "project" => Ok(PlaceKind::Project),
        "person" => Ok(PlaceKind::Person),
        "machine" => Ok(PlaceKind::Machine),
        "item" => Ok(PlaceKind::Item),
        "row" => Ok(PlaceKind::Row),
        "personatrow" | "person_at_row" => Ok(PlaceKind::PersonAtRow),
        "circle" => Ok(PlaceKind::Circle),
        other => Err(format!("unknown place kind: {other:?}")),
    }
}

fn parse_hub_grant_asked(val: &Value) -> Result<GrantAsked, String> {
    let powers = match val {
        Value::Array(arr) => parse_name_list(arr, "grant_asked")?,
        Value::Object(map) => match opt_array(map, "powers")? {
            Some(arr) => parse_name_list(arr, "grant_asked.powers")?,
            None => Vec::new(),
        },
        _ => return Err("grant_asked must be an object `{powers: [...]}` or array".into()),
    };
    Ok(GrantAsked {
        powers: powers.into_iter().collect(),
    })
}

fn parse_hub_words(val: &Value) -> Result<Words, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "words must be a JSON object".to_owned())?;
    let mut words = Words::default();
    if let Some(arr) = opt_array(obj, "purposes")? {
        words.purposes = parse_name_list(arr, "words.purposes")?;
    }
    if let Some(arr) = opt_array(obj, "receipt_words")? {
        words.receipt_words = parse_name_list(arr, "words.receipt_words")?;
    }
    if let Some(arr) = opt_array(obj, "error_words")? {
        words.error_words = parse_name_list(arr, "words.error_words")?;
    }
    match obj.get("role_presets") {
        None | Some(Value::Null) => {}
        Some(Value::Array(arr)) => {
            for item in arr {
                let entry = item
                    .as_object()
                    .ok_or_else(|| "role_presets entry must be an object".to_owned())?;
                let role_str = entry
                    .get("role")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "role_presets entry missing `role`".to_owned())?;
                let role = parse_role_name(role_str)?;
                let powers = match opt_array(entry, "powers")? {
                    Some(p) => parse_name_list(p, "role_presets.powers")?,
                    None => Vec::new(),
                };
                words.role_presets.push(RolePreset { role, powers });
            }
        }
        Some(Value::Object(map)) => {
            for (role_str, val) in map {
                let role = parse_role_name(role_str)?;
                let arr = val.as_array().ok_or_else(|| {
                    format!("words.role_presets.{role_str} must be an array of powers")
                })?;
                let powers = parse_name_list(arr, &format!("words.role_presets.{role_str}"))?;
                words.role_presets.push(RolePreset { role, powers });
            }
        }
        Some(_) => return Err("words.role_presets must be an array or object".into()),
    }
    Ok(words)
}

fn parse_role_name(raw: &str) -> Result<Name, String> {
    match raw.to_ascii_lowercase().as_str() {
        "owner" => Ok(roles::OWNER),
        "deputy" => Ok(roles::DEPUTY),
        "admin" => Ok(roles::ADMIN),
        "steward" => Ok(roles::STEWARD),
        "member" => Ok(roles::MEMBER),
        "delegate" => Ok(roles::DELEGATE),
        "guest" => Ok(roles::GUEST),
        other => Err(format!("unknown role preset: {other:?}")),
    }
}

fn parse_hub_port_decl(item: &Value) -> Result<PortDecl, String> {
    if let Ok(port) = serde_json::from_value::<PortDecl>(item.clone()) {
        return Ok(port);
    }
    let obj = item
        .as_object()
        .ok_or_else(|| "ports_offered entry must be an object".to_owned())?;
    let name = parse_required_name(obj, "name", "port")?;
    let input = parse_optional_name(
        obj.get("input_form").or_else(|| obj.get("input")),
        &format!("port {name}.input"),
    )?
    .unwrap_or_else(|| Name::new("pack.nothing"));
    let output = parse_optional_name(
        obj.get("output_form").or_else(|| obj.get("output")),
        &format!("port {name}.output"),
    )?
    .unwrap_or_else(|| Name::new("pack.nothing"));
    let mut port = PortDecl::new(name.clone(), input, output);
    if let Some(ops) = opt_array(obj, "operations")? {
        for op in ops {
            port.operations.push(
                serde_json::from_value::<PortOperation>(op.clone())
                    .map_err(|e| format!("port {name}: invalid operation: {e}"))?,
            );
        }
    }
    Ok(port)
}

fn parse_hub_pin(item: &Value) -> Result<Pin, String> {
    if let Ok(pin) = serde_json::from_value::<Pin>(item.clone()) {
        return Ok(pin);
    }
    let obj = item
        .as_object()
        .ok_or_else(|| "brings entry must be a Pin object".to_owned())?;
    let name = parse_required_name(obj, "name", "brings")?;
    let version = parse_version(
        obj.get("version")
            .ok_or_else(|| format!("brings[{name}]: missing version"))?,
    )?;
    let hash = parse_content_hash(
        obj.get("hash")
            .ok_or_else(|| format!("brings[{name}]: missing hash"))?,
        &format!("brings[{name}].hash"),
    )?;
    Ok(Pin {
        name,
        version,
        hash,
    })
}

fn parse_hub_agent(item: &Value) -> Result<AgentBrought, String> {
    if let Ok(agent) = serde_json::from_value::<AgentBrought>(item.clone()) {
        return Ok(agent);
    }
    let obj = item
        .as_object()
        .ok_or_else(|| "agents entry must be an object".to_owned())?;
    let name = parse_required_name(obj, "name", "agent")?;
    let label = obj
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or(name.as_str())
        .to_owned();
    let definition = obj
        .get("definition")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("agent {name}: missing string `definition`"))?
        .to_owned();
    let grant = if let Some(g) = obj.get("grant").filter(|v| !v.is_null()) {
        parse_hub_grant_asked(g)?
    } else if let Some(powers) = obj.get("powers").filter(|v| !v.is_null()) {
        parse_hub_grant_asked(powers)?
    } else {
        GrantAsked::default()
    };
    Ok(AgentBrought {
        name,
        label,
        definition,
        grant,
    })
}

fn parse_hub_forms(val: &Value) -> Result<Vec<FormDecl>, String> {
    match val {
        Value::Array(arr) => {
            let mut known = BTreeSet::new();
            for item in arr {
                if let Some(n) = item.get("name").and_then(Value::as_str)
                    && let Ok(parsed) = Name::parse(n)
                {
                    known.insert(parsed);
                }
            }
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                if let Ok(canonical) = serde_json::from_value::<FormDecl>(item.clone()) {
                    out.push(canonical);
                    continue;
                }
                let obj = item
                    .as_object()
                    .ok_or_else(|| "forms array entry must be an object".to_owned())?;
                let name = parse_required_name(obj, "name", "form")?;
                let shape_val = obj
                    .get("shape")
                    .ok_or_else(|| format!("form {name}: missing `shape`"))?;
                let shape = parse_hub_form_shape(shape_val, &known, 0)?;
                out.push(FormDecl { name, shape });
            }
            Ok(out)
        }
        Value::Object(map) => {
            let mut known = BTreeSet::new();
            for key in map.keys() {
                let name = Name::parse(key)
                    .map_err(|e| format!("forms: invalid form name {key:?}: {e}"))?;
                known.insert(name);
            }
            let mut out = Vec::with_capacity(map.len());
            for (key, spec) in map {
                let name = Name::parse(key)
                    .map_err(|e| format!("forms: invalid form name {key:?}: {e}"))?;
                let shape = parse_hub_form_shape(spec, &known, 0)?;
                out.push(FormDecl { name, shape });
            }
            Ok(out)
        }
        _ => Err("declaration.json: `forms` must be an array or object map".into()),
    }
}

fn parse_hub_form_shape(
    spec: &Value,
    known_forms: &BTreeSet<Name>,
    depth: usize,
) -> Result<FormShape, String> {
    if depth >= FORM_DEPTH_LIMIT {
        return Err(format!(
            "form shape exceeds maximum nesting depth {FORM_DEPTH_LIMIT}"
        ));
    }
    match spec {
        Value::Null => Ok(FormShape::Nothing),
        Value::String(s) => parse_hub_type_str(s, known_forms, depth),
        Value::Object(map) => {
            let mut fields = Vec::with_capacity(map.len());
            for (raw_name, field_spec) in map {
                let (name, optional_suffix) = match raw_name.strip_suffix('?') {
                    Some(trimmed) => (trimmed.to_owned(), true),
                    None => (raw_name.clone(), false),
                };
                let mut shape = parse_hub_form_shape(field_spec, known_forms, depth + 1)?;
                if optional_suffix && !matches!(shape, FormShape::Optional(_)) {
                    shape = FormShape::Optional(Box::new(shape));
                }
                fields.push(FieldDecl { name, shape });
            }
            Ok(FormShape::Record(fields))
        }
        Value::Array(items) => {
            if items.len() == 1 {
                let inner = parse_hub_form_shape(&items[0], known_forms, depth + 1)?;
                Ok(FormShape::List(Box::new(inner)))
            } else {
                let parts = items
                    .iter()
                    .map(|item| parse_hub_form_shape(item, known_forms, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(FormShape::Tuple(parts))
            }
        }
        _ => Err(format!("unsupported form shape spec: {spec}")),
    }
}

fn parse_hub_type_str(
    raw: &str,
    known_forms: &BTreeSet<Name>,
    depth: usize,
) -> Result<FormShape, String> {
    if depth >= FORM_DEPTH_LIMIT {
        return Err(format!(
            "form shape exceeds maximum nesting depth {FORM_DEPTH_LIMIT}"
        ));
    }
    let s = strip_outer_parens(raw.trim());

    let union_parts = split_top_level(s, '|');
    if union_parts.len() > 1 {
        let non_null: Vec<&str> = union_parts
            .iter()
            .copied()
            .filter(|p| !matches!(p.trim(), "null" | "None" | "none" | "Nothing" | "nothing"))
            .collect();
        if non_null.len() == 1 && non_null.len() < union_parts.len() {
            let inner = parse_hub_type_str(non_null[0], known_forms, depth + 1)?;
            return Ok(FormShape::Optional(Box::new(inner)));
        }
        if non_null.is_empty() {
            return Ok(FormShape::Nothing);
        }
        let cases = union_parts
            .iter()
            .map(|p| {
                let trimmed = p.trim().trim_matches('"').trim_matches('\'');
                FieldDecl {
                    name: trimmed.to_owned(),
                    shape: FormShape::Nothing,
                }
            })
            .collect();
        return Ok(FormShape::OneOf(cases));
    }

    if let Some(inner) = s.strip_suffix('?') {
        let shape = parse_hub_type_str(inner, known_forms, depth + 1)?;
        return Ok(FormShape::Optional(Box::new(shape)));
    }
    if let Some(inner) = s.strip_suffix("[]") {
        let shape = parse_hub_type_str(inner, known_forms, depth + 1)?;
        return Ok(FormShape::List(Box::new(shape)));
    }
    if let Some(inner) = strip_generic(s, &["Array", "Vec", "List"]) {
        let shape = parse_hub_type_str(inner, known_forms, depth + 1)?;
        return Ok(FormShape::List(Box::new(shape)));
    }
    if let Some(inner) = strip_generic(s, &["Option", "Optional"]) {
        let shape = parse_hub_type_str(inner, known_forms, depth + 1)?;
        return Ok(FormShape::Optional(Box::new(shape)));
    }
    if let Some(inner) = strip_generic(s, &["Record", "Map"]) {
        let args = split_top_level(inner, ',');
        if args.len() == 2 {
            let key = parse_hub_type_str(args[0], known_forms, depth + 1)?;
            let value = parse_hub_type_str(args[1], known_forms, depth + 1)?;
            return Ok(FormShape::Map {
                key: Box::new(key),
                value: Box::new(value),
            });
        }
    }

    match s {
        "null" | "nothing" | "Nothing" | "unit" | "()" | "void" => Ok(FormShape::Nothing),
        "bool" | "boolean" | "Bool" | "Boolean" => Ok(FormShape::Bool),
        "u8" | "U8" => Ok(FormShape::U8),
        "u16" | "U16" => Ok(FormShape::U16),
        "u32" | "U32" => Ok(FormShape::U32),
        "u64" | "U64" | "Moment" | "moment" | "usize" | "timestamp" => Ok(FormShape::U64),
        "u128" | "U128" => Ok(FormShape::U128),
        "i8" | "I8" => Ok(FormShape::I8),
        "i16" | "I16" => Ok(FormShape::I16),
        "i32" | "I32" | "int" | "integer" => Ok(FormShape::I32),
        "i64" | "I64" | "isize" => Ok(FormShape::I64),
        "i128" | "I128" => Ok(FormShape::I128),
        "f32" | "F32" | "float" => Ok(FormShape::F32),
        "f64" | "F64" | "number" | "double" => Ok(FormShape::F64),
        "string" | "String" | "str" | "text" | "Text" | "Id" | "id" | "Name" | "name" | "Place"
        | "place" => Ok(FormShape::Text),
        "bytes" | "Bytes" | "BlobHash" | "ContentHash" => Ok(FormShape::Bytes),
        "object" | "Record" => Ok(FormShape::Record(Vec::new())),
        _ => {
            if let Ok(name) = Name::parse(s)
                && known_forms.contains(&name)
            {
                Ok(FormShape::Form(name))
            } else {
                Ok(FormShape::Text)
            }
        }
    }
}

fn strip_outer_parens(mut s: &str) -> &str {
    loop {
        if let Some(inner) = s.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            let mut depth = 0usize;
            let mut wraps_all = true;
            for ch in inner.chars() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        if depth == 0 {
                            wraps_all = false;
                            break;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
            if wraps_all && depth == 0 {
                s = inner.trim();
                continue;
            }
        }
        return s;
    }
}

fn strip_generic<'a>(s: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    for prefix in prefixes {
        if let Some(rest) = s.strip_prefix(prefix)
            && let Some(inner) = rest.strip_prefix('<').and_then(|t| t.strip_suffix('>'))
        {
            return Some(inner.trim());
        }
    }
    None
}

fn split_top_level(s: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth_angle = 0usize;
    let mut depth_paren = 0usize;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '<' => depth_angle += 1,
            '>' => depth_angle = depth_angle.saturating_sub(1),
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            c if c == sep && depth_angle == 0 && depth_paren == 0 => {
                parts.push(s[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(s[start..].trim());
    parts
}

fn parse_required_name(obj: &Map<String, Value>, key: &str, ctx: &str) -> Result<Name, String> {
    let raw = obj
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{ctx}: missing string field `{key}`"))?;
    Name::parse(raw).map_err(|e| format!("{ctx}: invalid `{key}` {raw:?}: {e}"))
}

fn parse_optional_name(val: Option<&Value>, ctx: &str) -> Result<Option<Name>, String> {
    let Some(val) = val.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw = val
        .as_str()
        .ok_or_else(|| format!("{ctx} must be a string"))?;
    Name::parse(raw)
        .map(Some)
        .map_err(|e| format!("{ctx}: invalid name {raw:?}: {e}"))
}

fn parse_name_list(arr: &[Value], ctx: &str) -> Result<Vec<Name>, String> {
    arr.iter()
        .map(|v| {
            let s = v
                .as_str()
                .ok_or_else(|| format!("{ctx} must contain strings"))?;
            Name::parse(s).map_err(|e| format!("{ctx}: invalid name {s:?}: {e}"))
        })
        .collect()
}

fn media_type_for_path(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("ts" | "mts" | "cts") => "text/typescript",
        Some("js" | "mjs" | "cjs") => "text/javascript",
        Some("json") => "application/json",
        Some("md" | "markdown") => "text/markdown",
        Some("txt") => "text/plain",
        Some("html" | "htm") => "text/html",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// CLI entrypoint for `oneiron [--as <folder>] install --from <folder>`.
pub(crate) fn install_from_folder(as_folder: Option<&str>, folder: &Path) -> ExitCode {
    let loaded = match load_pack_folder(folder) {
        Ok(loaded) => loaded,
        Err(why) => {
            eprintln!("install --from: {why}");
            return ExitCode::from(1);
        }
    };
    let key = match super::open_caller_key(as_folder) {
        Ok(key) => key,
        Err(code) => return code,
    };
    let Some(at) = door::found_door() else {
        return super::no_door();
    };

    let listing = match check_catalogue(&at, key.as_ref(), &loaded.decl) {
        Ok(Some(listing)) => listing,
        Ok(None) => return ExitCode::SUCCESS,
        Err(code) => return code,
    };

    let mut seen_hashes = BTreeSet::new();
    for blob in &loaded.uploads {
        if seen_hashes.insert(blob.hash)
            && let Err(code) = upload_blob(&at, key.as_ref(), &loaded.decl.name, blob)
        {
            return code;
        }
    }

    install_declaration(&at, key.as_ref(), &loaded, &listing)
}

fn door_call(at: &Path, key: Option<&OwnKey>, params: &Value) -> Result<Value, ExitCode> {
    let params_text = params.to_string();
    match key {
        Some(key) => door::call_as(at, key, &params_text).map(|(answer, _)| answer),
        None => door::ask_raw(at, "call", &params_text),
    }
    .map_err(|e| {
        eprintln!("host.door: {e}");
        ExitCode::from(1)
    })
}

fn refusal_word(answer: &Value) -> &str {
    answer
        .pointer("/error/data/word")
        .and_then(Value::as_str)
        .or_else(|| answer.pointer("/error/message").and_then(Value::as_str))
        .unwrap_or("unknown")
}

fn fetch_catalogue(at: &Path, key: Option<&OwnKey>) -> Result<CatalogueListing, ExitCode> {
    let params = json!({
        "verb": LIST_CATALOGUE.as_str(),
        "args": Value::Null,
    });
    let answer = door_call(at, key, &params)?;
    if answer.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        let word = refusal_word(&answer);
        eprintln!("pack.list_catalogue: refused ({word})");
        return Err(ExitCode::from(1));
    }
    if let Some(raw) = answer
        .pointer("/result/output_raw")
        .and_then(Value::as_str)
        .and_then(hex::decode_vec)
        && let Ok((listing, [])) = postcard::take_from_bytes::<CatalogueListing>(&raw)
    {
        return Ok(listing);
    }
    if let Some(output) = answer.pointer("/result/output")
        && let Ok(listing) = serde_json::from_value::<CatalogueListing>(output.clone())
    {
        return Ok(listing);
    }
    eprintln!("pack.list_catalogue: unreadable catalogue output");
    Err(ExitCode::from(1))
}

fn installed<'a>(listing: &'a CatalogueListing, name: &str) -> Option<&'a CatalogueEntry> {
    listing.packs.iter().find(|p| {
        p.name.as_str() == name && !matches!(p.state, PackState::Absent | PackState::Removed)
    })
}

/// Return the catalogue for a new installation, or None for an exact re-install.
fn check_catalogue(
    at: &Path,
    key: Option<&OwnKey>,
    decl: &Declaration,
) -> Result<Option<CatalogueListing>, ExitCode> {
    let listing = fetch_catalogue(at, key)?;
    let Some(entry) = installed(&listing, decl.name.as_str()) else {
        return Ok(Some(listing));
    };
    let expected_pin = decl.pin();
    if entry.pin_in_force.as_ref() == Some(&expected_pin) {
        println!("{}: already installed ({})", decl.name, decl.version);
        return Ok(None);
    }
    let in_force = match &entry.pin_in_force {
        Some(pin) if pin.version == decl.version => {
            format!("{} ({})", pin.version, pin.hash.short())
        }
        Some(pin) => pin.version.to_string(),
        None => "unknown".to_owned(),
    };
    println!("{}: in force in another version ({in_force})", decl.name);
    Err(ExitCode::from(1))
}

#[derive(Deserialize)]
struct UploadedWire {
    _file: core_base::fingerprint::Id,
    _version: u64,
    hash: core_rows::store::BlobHash,
    _bytes: u64,
    _new_version: bool,
}

fn extract_uploaded_hash(answer: &Value) -> Option<ContentHash> {
    if let Some(hash_val) = answer.pointer("/result/output/hash")
        && let Ok(hash) = parse_content_hash(hash_val, "artifacts.upload.hash")
    {
        return Some(hash);
    }
    let raw = answer
        .pointer("/result/output_raw")
        .and_then(Value::as_str)
        .and_then(hex::decode_vec)?;
    let (wire, []) = postcard::take_from_bytes::<UploadedWire>(&raw).ok()? else {
        return None;
    };
    Some(ContentHash(wire.hash.0))
}

fn upload_blob(
    at: &Path,
    key: Option<&OwnKey>,
    pack: &Name,
    blob: &UploadBlob,
) -> Result<(), ExitCode> {
    let params = json!({
        "verb": "artifacts.upload",
        "args": {
            "file": Value::Null,
            "name": format!("{pack}/{}", blob.rel_path),
            "media_type": media_type_for_path(&blob.rel_path),
            "bytes": blob.bytes,
            "fork_from": Value::Null,
            "made_from": Value::Null,
        }
    });
    let answer = door_call(at, key, &params)?;
    match answer.pointer("/result/answer").and_then(Value::as_str) {
        Some("done") => {
            let Some(returned) = extract_uploaded_hash(&answer) else {
                eprintln!("{pack}: artifacts.upload returned no verifiable hash");
                return Err(ExitCode::from(1));
            };
            if returned != blob.hash {
                eprintln!(
                    "{pack}: uploaded hash mismatch for {} (expected {}, got {})",
                    blob.rel_path,
                    hex::encode(&blob.hash.0),
                    hex::encode(&returned.0)
                );
                return Err(ExitCode::from(1));
            }
            Ok(())
        }
        Some("held") => {
            eprintln!("{pack}: upload held ({})", blob.rel_path);
            Err(ExitCode::from(1))
        }
        _ => {
            let word = refusal_word(&answer);
            eprintln!("{pack}: upload refused ({word})");
            Err(ExitCode::from(1))
        }
    }
}

fn install_declaration(
    at: &Path,
    key: Option<&OwnKey>,
    loaded: &LoadedPack,
    listing: &CatalogueListing,
) -> ExitCode {
    let decl = &loaded.decl;
    let decl_bytes = decl.encode();
    let decl_hex = hex::encode(&decl_bytes);

    if !std::io::stdin().is_terminal() && decl.overrides().next().is_none() {
        let params = json!({
            "verb": core_pack::verbs::INSTALL.as_str(),
            "args_raw": decl_hex,
        });
        let answer = match door_call(at, key, &params) {
            Ok(answer) => answer,
            Err(code) => return code,
        };
        return finish_install(at, key, loaded, listing, &answer);
    }

    let preview = InstallPreview {
        declaration: decl_bytes,
        package: None,
        rollback: None,
        receipt_requested: true,
    };
    let preview_args = core_pack_api::rows::form::encode(&preview).expect("plain install preview");
    let preview_params = json!({
        "verb": core_pack_api::AGENTS_BROUGHT.as_str(),
        "args_raw": hex::encode(&preview_args),
    });
    let preview_answer = match door_call(at, key, &preview_params) {
        Ok(answer) => answer,
        Err(code) => return code,
    };
    let Some(output) = preview_answer
        .pointer("/result/output_raw")
        .and_then(Value::as_str)
        .and_then(hex::decode_vec)
    else {
        let word = refusal_word(&preview_answer);
        eprintln!("{}: refused ({word})", decl.name);
        return ExitCode::from(1);
    };
    let Ok((screen, [])) = postcard::take_from_bytes::<InstallScreen>(&output) else {
        return super::bad("the install preview is unreadable");
    };
    if !screen
        .impact
        .as_ref()
        .is_some_and(|impact| impact.pin == decl.pin())
    {
        return super::bad("the pack changed; review it again");
    }
    eprintln!(
        "{}",
        serde_json::to_string_pretty(&screen).expect("plain install screen")
    );
    eprintln!("Approve [y], decline [n], or share this card for companion discussion [d]?");
    let mut choice = String::new();
    if let Err(e) = std::io::stdin().read_line(&mut choice) {
        return super::bad(&e.to_string());
    }
    match choice.trim() {
        "y" | "approve" => {
            let yes = InstallConsent {
                preview,
                approved: screen.approval(),
            };
            let bytes = core_pack_api::rows::form::encode(&yes).expect("plain consent");
            let install_params = json!({
                "verb": core_pack::verbs::INSTALL.as_str(),
                "args_raw": hex::encode(&bytes),
            });
            let answer = match door_call(at, key, &install_params) {
                Ok(answer) => answer,
                Err(code) => return code,
            };
            finish_install(at, key, loaded, listing, &answer)
        }
        "d" | "discuss" => {
            println!("{}", json!({"answer": "discuss", "card": screen}));
            ExitCode::SUCCESS
        }
        _ => {
            println!("{}", json!({"answer": "declined"}));
            ExitCode::from(1)
        }
    }
}

fn finish_install(
    at: &Path,
    key: Option<&OwnKey>,
    loaded: &LoadedPack,
    listing: &CatalogueListing,
    answer: &Value,
) -> ExitCode {
    let decl = &loaded.decl;
    match answer.pointer("/result/answer").and_then(Value::as_str) {
        Some("done") => {
            println!("{}: installed", decl.name);
            match take_shipped(at, key, loaded, listing) {
                Ok(()) => ExitCode::SUCCESS,
                Err(code) => code,
            }
        }
        Some("held") => {
            eprintln!("{}: held", decl.name);
            ExitCode::from(1)
        }
        _ => {
            let word = refusal_word(answer);
            if word == core_pack::words::ALREADY_INSTALLED.as_str() {
                match check_catalogue(at, key, decl) {
                    Ok(None) => return ExitCode::SUCCESS,
                    Err(code) => return code,
                    Ok(Some(_)) => {}
                }
            }
            eprintln!("{}: refused ({word})", decl.name);
            ExitCode::from(1)
        }
    }
}

#[derive(serde::Serialize)]
struct MemberFile<'a> {
    path: &'a str,
    content: &'a [u8],
}

fn take_shipped(
    at: &Path,
    key: Option<&OwnKey>,
    loaded: &LoadedPack,
    listing: &CatalogueListing,
) -> Result<(), ExitCode> {
    let pack = &loaded.decl.name;
    let members = core_pack::members::shipped_members(&loaded.decl).map_err(|why| {
        eprintln!("{pack}: invalid shipped files: {why}");
        ExitCode::from(1)
    })?;
    if installed(listing, "hubs").is_none() {
        return Ok(());
    }
    let blobs: BTreeMap<_, _> = loaded
        .uploads
        .iter()
        .map(|blob| (blob.rel_path.as_str(), blob.bytes.as_slice()))
        .collect();
    for member in members {
        let taker = match member.folder.as_str() {
            "skills" => "skills",
            "lenses" => "lens",
            _ => continue,
        };
        if installed(listing, taker).is_none() {
            continue;
        }
        let mut files = Vec::with_capacity(member.files.len());
        for entry in &member.files {
            let path = entry.file.path.as_str();
            let Some(&content) = blobs.get(path) else {
                eprintln!("{pack}: missing shipped file {path}");
                return Err(ExitCode::from(1));
            };
            if ContentHash::of(content) != entry.file.hash {
                eprintln!("{pack}: hash mismatch for shipped file {path}");
                return Err(ExitCode::from(1));
            }
            files.push(MemberFile {
                path: &entry.rel_path,
                content,
            });
        }
        // Like pack.install, use the caller's key and the door's vault place.
        let params = json!({
            "verb": "hubs.take_shipped",
            "args": {
                "pack": pack,
                "folder": member.folder,
                "member": member.name,
                "files": files,
            },
        });
        let answer = door_call(at, key, &params)?;
        let why = match answer.pointer("/result/answer").and_then(Value::as_str) {
            Some("done") => continue,
            Some("held") => "held".to_owned(),
            _ => format!("refused ({})", refusal_word(&answer)),
        };
        eprintln!(
            "{pack}: hubs.take_shipped {why} for {}/{}",
            member.folder, member.name
        );
        return Err(ExitCode::from(1));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Forms;
    use tempfile::TempDir;

    fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(full, bytes).expect("write file");
    }

    #[test]
    fn up2b_both_layouts_keep_verified_bytes_for_every_shipped_path() {
        let dir = TempDir::new().expect("pack folder");
        let paths = [
            ("skills/triage/SKILL.md", b"triage".as_slice()),
            ("lenses/queue/queue.lens.json", b"{}"),
            ("skills/triage/notes.txt", b"shared"),
            ("lenses/queue/notes.txt", b"shared"),
        ];
        let files: Vec<_> = paths
            .iter()
            .map(|(path, bytes)| FileDecl::of(path, bytes))
            .collect();
        for (path, bytes) in paths {
            write_file(dir.path(), path, bytes);
        }
        let md = format!(
            "---\nname: demo-pack\nversion: 1.0.0\ndescription: Triage.\nfiles: {}\n---\n",
            json!(files)
        );
        let hub = json!({"name": "demo-pack", "version": "1.0.0", "files": files});
        for (layout, manifest) in [("PACK.md", md), ("declaration.json", hub.to_string())] {
            write_file(dir.path(), layout, manifest.as_bytes());
            let loaded = load_pack_folder(dir.path()).expect(layout);
            assert_eq!(loaded.decl.files.len(), paths.len());
            for (path, bytes) in paths {
                let blob = loaded
                    .uploads
                    .iter()
                    .find(|b| b.rel_path == path)
                    .expect(path);
                assert_eq!(blob.bytes, bytes, "{layout}: {path}");
                assert_eq!(blob.hash, ContentHash::of(bytes));
            }
        }
    }

    #[test]
    fn b7_parse_hub_declaration_json_and_verifies_entry_hash() {
        let dir = TempDir::new().expect("tempdir");
        let entry_src = br#"
            const { subject, before, after } = JSON.parse(input);
            finish({ id: "rec-1", recorded_at: 42, changed: before !== after, subject });
        "#;
        let entry_hash = ContentHash::of(entry_src);
        let entry_hex = hex::encode(&entry_hash.0);
        let guide_bytes = b"# Correction record skill\nRecord every edit.\n";
        let guide_hash = ContentHash::of(guide_bytes);
        let guide_hex = hex::encode(&guide_hash.0);

        write_file(dir.path(), "body/index.ts", entry_src);
        write_file(dir.path(), "skills/record/SKILL.md", guide_bytes);
        write_file(dir.path(), "PACK.md", b"# Correction Record\nProse.\n");

        let decl_json = json!({
            "name": "correction-record",
            "version": "1.2.0",
            "intent": "Records factual corrections made after a model answer.",
            "body": {
                "form": "sandboxed",
                "entry": "body/index.ts",
                "content_hash_sha256": entry_hex,
            },
            "kinds": [
                {
                    "name": "correction-record.entry",
                    "table": "correction-record.entry",
                    "shape": "Table",
                    "reader_rule": "AnyoneInThePlace",
                },
                {
                    "name": "correction-record.item",
                    "shape": "Entity",
                },
                {
                    "name": "correction-record.event",
                    "shape": "Log",
                },
            ],
            "effects": [
                { "name": "correction-record.write", "guarded": false },
            ],
            "verbs": [
                {
                    "name": "correction-record.record",
                    "access": "write",
                    "input_form": "correction-record.record_in",
                    "output_form": "correction-record.record_out",
                    "class": "checkin.class.reversible_work",
                    "place": "call",
                    "power": "correction-record.record",
                    "undo_by_verb": "correction-record.retract",
                    "effects": ["correction-record.write"],
                    "callers": "holders_of_power",
                    "losses": [],
                },
                {
                    "name": "correction-record.retract",
                    "access": "write",
                    "input_form": "correction-record.retract_in",
                    "output_form": "correction-record.retract_out",
                    "class": "reversible_work",
                    "undo": "one_way",
                    "effects": ["correction-record.write"],
                },
                {
                    "name": "correction-record.list",
                    "access": "read",
                    "input_form": "correction-record.list_in",
                    "output_form": "correction-record.list_out",
                },
            ],
            "keys": [
                {
                    "name": "correction-record.max_entries",
                    "value": 500,
                    "compare_rule": "smaller_is_stricter",
                    "set_by": "normal",
                    "places": ["vault", "project"],
                }
            ],
            "settings": [
                {
                    "name": "correction-record.max_entries",
                    "value": 999,
                    "compare_rule": "smaller_is_stricter",
                    "set_by": "normal",
                    "places": ["vault"],
                },
                {
                    "name": "correction-record.capture_enabled",
                    "value": true,
                    "compare_rule": "false_is_stricter",
                    "set_by": "risky",
                    "places": ["vault"],
                }
            ],
            "grant_asked": {
                "powers": ["memory.read"],
            },
            "words": {
                "purposes": ["correction-record.id"],
                "receipt_words": ["correction-record.recorded"],
                "error_words": ["correction-record.empty"],
                "role_presets": {
                    "member": ["correction-record.list", "correction-record.record"],
                    "delegate": ["correction-record.list"],
                },
            },
            "files": [
                {
                    "path": "skills/record/SKILL.md",
                    "len": guide_bytes.len(),
                    "sha256": guide_hex,
                }
            ],
            "forms": {
                "correction-record.record_in": {
                    "subject": "Id",
                    "before": "string",
                    "after": "string",
                    "reason": "string|null",
                    "tags": "string[]",
                    "extra": "UnknownCustomStruct",
                },
                "correction-record.record_out": {
                    "id": "Id",
                    "recorded_at": "Moment",
                    "changed": "boolean",
                    "subject": "string",
                },
                "correction-record.retract_in": { "id": "Id" },
                "correction-record.retract_out": { "ok": "boolean" },
                "correction-record.list_in": { "limit": "U64|null" },
                "correction-record.list_out": { "count": "U64" },
            },
        });
        write_file(
            dir.path(),
            "declaration.json",
            serde_json::to_vec_pretty(&decl_json)
                .expect("serialize")
                .as_slice(),
        );

        let loaded = load_pack_folder(dir.path()).expect("valid hub pack folder");
        core_pack::validate::validate(&loaded.decl).expect("valid declaration");
        assert_eq!(loaded.decl.name.as_str(), "correction-record");
        assert_eq!(loaded.decl.version, Version::new(1, 2, 0));
        assert_eq!(loaded.decl.body, BodyForm::Sandboxed { code: entry_hash });
        assert_eq!(loaded.decl.kinds.len(), 3);
        assert_eq!(loaded.decl.verbs.len(), 3);
        // `keys` takes precedence and `settings` deduplicates `max_entries`, keeping `capture_enabled`.
        assert_eq!(loaded.decl.keys.len(), 2);
        assert_eq!(loaded.decl.keys[0].default, SettingValue::Int(500));
        assert_eq!(loaded.decl.keys[1].set_by, SetBy::Risky);
        assert_eq!(loaded.decl.files.len(), 1);
        assert_eq!(loaded.uploads.len(), 2);

        // Verify host declared-form validation accepts valid JSON for our mapped shorthand forms.
        let core = core_gate::tables::core_decl().expect("core decl");
        let forms = Forms::of(&core, &[], &[]);
        forms.register_declaration(&loaded.decl);
        let sample_in = json!({
            "subject": "claim-1",
            "before": "old",
            "after": "new",
            "reason": null,
            "tags": ["factual"],
            "extra": "ok",
        });
        let encoded_args = forms
            .args(
                &Name::new("correction-record.record"),
                &sample_in.to_string(),
                None,
            )
            .expect("registered verb")
            .expect("valid declared args");
        assert!(!encoded_args.is_empty());

        // Refusal on tampered content_hash_sha256.
        let mut bad_hash = decl_json.clone();
        bad_hash["body"]["content_hash_sha256"] = json!("0".repeat(64));
        write_file(
            dir.path(),
            "declaration.json",
            serde_json::to_vec(&bad_hash).expect("serialize").as_slice(),
        );
        let err = load_pack_folder(dir.path()).unwrap_err();
        assert!(err.contains("mismatch"), "{err}");

        // Refusal on declared file len mismatch.
        let mut bad_len = decl_json.clone();
        bad_len["files"][0]["len"] = json!(999_999);
        write_file(
            dir.path(),
            "declaration.json",
            serde_json::to_vec(&bad_len).expect("serialize").as_slice(),
        );
        let err = load_pack_folder(dir.path()).unwrap_err();
        assert!(err.contains("length mismatch"), "{err}");

        // Refusal on unsupported body.form.
        let mut bad_form = decl_json;
        bad_form["body"]["form"] = json!("compiled");
        write_file(
            dir.path(),
            "declaration.json",
            serde_json::to_vec(&bad_form).expect("serialize").as_slice(),
        );
        let err = load_pack_folder(dir.path()).unwrap_err();
        assert!(err.contains("unsupported body.form"), "{err}");
    }

    #[test]
    fn b7_parse_canonical_pack_md_and_verifies_code_hash() {
        let dir = TempDir::new().expect("tempdir");
        let entry_src = b"const { x } = JSON.parse(input); finish({ doubled: x * 2 });\n";
        let code = ContentHash::of(entry_src);
        let note_bytes = b"reference note\n";

        let mut decl = Declaration::new(Name::new("sample-canonical"), Version::new(1, 0, 0));
        decl.body = BodyForm::Sandboxed { code };
        decl.verbs.push(VerbDecl::read(
            Name::new("sample-canonical.double"),
            Name::new("sample-canonical.in"),
            Name::new("sample-canonical.out"),
        ));
        decl.files.push(FileDecl::of("notes/ref.txt", note_bytes));

        let Value::Object(fields) = serde_json::to_value(&decl).expect("json") else {
            panic!("declaration is a map");
        };
        let mut md = String::from("---\ndescription: A canonical sandboxed pack.\n");
        for (k, v) in fields {
            let line = match k.as_str() {
                "name" => decl.name.to_string(),
                "version" => decl.version.to_string(),
                _ => v.to_string(),
            };
            md.push_str(&format!("{k}: {line}\n"));
        }
        md.push_str("---\n\n# Sample Canonical\n");

        write_file(dir.path(), "PACK.md", md.as_bytes());
        write_file(dir.path(), "notes/ref.txt", note_bytes);

        // Missing entry file is refused.
        let err = load_pack_folder(dir.path()).unwrap_err();
        assert!(err.contains("not found"), "{err}");

        // Tampered entry bytes are refused.
        write_file(dir.path(), "body/index.ts", b"finish({ doubled: 0 });\n");
        let err = load_pack_folder(dir.path()).unwrap_err();
        assert!(err.contains("hash mismatch"), "{err}");

        // Matching entry file succeeds and collects entry + declared file.
        write_file(dir.path(), "body/index.ts", entry_src);
        let loaded = load_pack_folder(dir.path()).expect("canonical pack loads");
        assert_eq!(loaded.decl.pin(), decl.pin());
        assert_eq!(loaded.uploads.len(), 2);
        assert_eq!(loaded.uploads[0].hash, code);

        // Tampered declared file is refused.
        write_file(dir.path(), "notes/ref.txt", b"changed note!\n\n");
        let err = load_pack_folder(dir.path()).unwrap_err();
        assert!(err.contains("mismatch"), "{err}");
    }

    #[test]
    fn b7_refuses_symlink_and_path_traversal_outside_folder() {
        for bad in [
            "",
            ".",
            "..",
            "../secret.ts",
            "body/../index.ts",
            "/etc/passwd",
            "body\\index.ts",
            "body/\0index.ts",
            "C:index.ts",
            "C:/index.ts",
            "body//index.ts",
            "body/index.ts/",
        ] {
            assert!(
                ContainedRelPath::parse(bad).is_err(),
                "path {bad:?} must be refused"
            );
        }

        let outside = TempDir::new().expect("outside");
        write_file(outside.path(), "secret.ts", b"finish('escaped');");

        let dir = TempDir::new().expect("pack dir");
        write_file(dir.path(), "body/index.ts", b"finish(1);");

        // Relative traversal in body.entry is refused.
        let traversal_decl = json!({
            "name": "escape-test",
            "version": "1.0.0",
            "body": { "form": "sandboxed", "entry": "../secret.ts" },
            "verbs": [{ "name": "escape-test.run", "access": "read" }],
        });
        write_file(
            dir.path(),
            "declaration.json",
            serde_json::to_vec(&traversal_decl)
                .expect("json")
                .as_slice(),
        );
        assert!(load_pack_folder(dir.path()).is_err());

        // Absolute path in body.entry is refused.
        let abs_decl = json!({
            "name": "escape-test",
            "version": "1.0.0",
            "body": {
                "form": "sandboxed",
                "entry": outside.path().join("secret.ts").to_string_lossy(),
            },
            "verbs": [{ "name": "escape-test.run", "access": "read" }],
        });
        write_file(
            dir.path(),
            "declaration.json",
            serde_json::to_vec(&abs_decl).expect("json").as_slice(),
        );
        assert!(load_pack_folder(dir.path()).is_err());

        // Symlink file pointing outside pack folder is refused.
        #[cfg(unix)]
        {
            let sym_dir = TempDir::new().expect("sym dir");
            fs::create_dir_all(sym_dir.path().join("body")).expect("mkdir");
            std::os::unix::fs::symlink(
                outside.path().join("secret.ts"),
                sym_dir.path().join("body/index.ts"),
            )
            .expect("symlink file");
            let sym_decl = json!({
                "name": "escape-test",
                "version": "1.0.0",
                "body": { "form": "sandboxed", "entry": "body/index.ts" },
                "verbs": [{ "name": "escape-test.run", "access": "read" }],
            });
            write_file(
                sym_dir.path(),
                "declaration.json",
                serde_json::to_vec(&sym_decl).expect("json").as_slice(),
            );
            let err = load_pack_folder(sym_dir.path()).unwrap_err();
            assert!(err.contains("symlink"), "{err}");

            // Symlink directory component pointing outside pack folder is also refused.
            let sym_parent = TempDir::new().expect("sym parent");
            std::os::unix::fs::symlink(outside.path(), sym_parent.path().join("body"))
                .expect("symlink dir");
            let sym_parent_decl = json!({
                "name": "escape-test",
                "version": "1.0.0",
                "body": { "form": "sandboxed", "entry": "body/secret.ts" },
                "verbs": [{ "name": "escape-test.run", "access": "read" }],
            });
            write_file(
                sym_parent.path(),
                "declaration.json",
                serde_json::to_vec(&sym_parent_decl)
                    .expect("json")
                    .as_slice(),
            );
            let err = load_pack_folder(sym_parent.path()).unwrap_err();
            assert!(err.contains("symlink"), "{err}");
        }
    }
}

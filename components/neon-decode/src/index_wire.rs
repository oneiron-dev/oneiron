// SPDX-License-Identifier: Apache-2.0
//! The exact index on the wire, v3.4: the device server's registry of every vault's staged files and
//! generations, and the operations `index.stage`, `index.attach`, `index.detach` and `index.list`.
//!
//! The rules come from the letters between Neon and the Engine design seat of 23 and 24 Dec 2026:
//! - a vault's index is a list of files `(scope, base, kind, bytes, sha256)`; scope and base are u64 written
//!   as 16 lowercase hex digits, `sha256` and `index_digest` as 64 (v3.2; answer 22, points 1 and 3); the
//!   kinds are segment (1), text (2) and tail (3), and there is no kind 4 (answer 26, v3.4);
//! - a file is known by its digest: an attach names a file the vault already holds with `"carry_fd": false`
//!   (answer 19 B), and `index.stage` maps files into no generation, up to 64 a frame (answer 22, point 4);
//! - the worker computes the attach's `index_digest` again from the list it was handed and refuses a
//!   mismatch (answer 20 G, answer 22 point 3); an attach with no files is valid (answer 23, point 2);
//! - the active generation only moves forward; `"activate": false` installs a generation for pinned
//!   sessions only; a retry answers the same handle; a promotion is an activation; an attach never demotes
//!   (answer 20 E, answer 21 b and c);
//! - a detach waits for the rounds already running, on a thread of its own so the socket stays live, and is
//!   answered after the last unmap; `index_busy` is for pinned sessions only; `"force": true` cancels the
//!   running rounds and ends the pins with `index_detached` (answer 21 a, v3.1);
//! - a round of a session that follows a vault with no active generation is refused `no_active_generation`
//!   before its first token (answer 20 F).
//!
//! Bytes read from an index live no longer than the round that read them (answer 19): the registry keeps
//! mappings, never bytes, and a mapping ends when the last generation or staged pool naming it lets go.

use crate::{
    device::Refusal,
    index::{supported_codecs, FileKind, Generation, GenerationEntry, IndexError, Mapping, OpenedFile, PageCache},
    transport::{self, MAX_FDS_PER_FRAME},
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, Weak,
    },
};

/// The operations of the exact index, as `hello.capabilities.index.ops` lists them.
pub const OPS: [&str; 4] = ["index.stage", "index.attach", "index.detach", "index.list"];

/// The bytes the canonical `index_digest` starts with: ASCII `oneiron.index.attach.v1` and one zero byte
/// (answer 22, point 3).
pub const ATTACH_DIGEST_DOMAIN: &[u8; 24] = b"oneiron.index.attach.v1\0";

/// The one `format` an attach names: ONIX0001 version 2 parts and ONIXTAIL version 1 tails.
pub const FORMAT: &str = "onix0001_v2";

pub fn is_index_op(op: &str) -> bool {
    OPS.contains(&op)
}

/// Whether a frame of `op` may carry up to [`MAX_FDS_PER_FRAME`] descriptors (wire v3.2). Every other
/// operation carries at most one.
pub fn carries_index_files(op: &str) -> bool {
    matches!(op, "index.stage" | "index.attach")
}

/// `hello.capabilities.index` and the same object in `observe --execution` (wire v3.4): the operations, the
/// descriptors one frame carries, and the `text_codec` values of the packed segments this build reads.
pub fn capability() -> Value {
    json!({
        "ops": OPS,
        "max_fds_per_frame": MAX_FDS_PER_FRAME,
        "packed_text_codecs": supported_codecs(),
    })
}

/// The worker's settings of the exact index: the `index` object of its configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexSettings {
    /// Capacity of each vault's opened-page cache, in pages of 16384 bytes.
    pub page_cache_pages: usize,
    /// The most bytes of index files the worker keeps mapped at once over every vault; `None` sets no budget.
    pub map_bytes_at_most: Option<u64>,
}

impl Default for IndexSettings {
    fn default() -> Self {
        Self { page_cache_pages: PageCache::DEFAULT_PAGES, map_bytes_at_most: None }
    }
}

impl IndexSettings {
    /// Reads `{"page_cache_pages": N, "map_bytes_at_most": N | null}`; both keys are optional and any other
    /// key is refused.
    pub fn from_config(value: &Value) -> crate::Result<Self> {
        let object = value.as_object().ok_or("index settings must be an object")?;
        let mut settings = Self::default();
        for (key, item) in object {
            match key.as_str() {
                "page_cache_pages" => {
                    settings.page_cache_pages = item
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|&n| n > 0)
                        .ok_or("index.page_cache_pages must be a positive integer")?;
                }
                "map_bytes_at_most" => {
                    settings.map_bytes_at_most = match item {
                        Value::Null => None,
                        _ => Some(item.as_u64().ok_or("index.map_bytes_at_most must be an unsigned integer or null")?),
                    };
                }
                _ => return Err(format!("unknown index setting {key}")),
            }
        }
        Ok(settings)
    }
}

/// `scope` or `base` as the wire writes it: 16 lowercase hex digits.
pub fn hex16_word(value: u64) -> String {
    format!("{value:016x}")
}

/// A u64 from 16 lowercase hex digits; a JSON number, uppercase, a prefix or another length is `None`.
pub fn parse_hex16(value: &Value) -> Option<u64> {
    let text = value.as_str()?;
    if !crate::hex(text, 16) {
        return None;
    }
    u64::from_str_radix(text, 16).ok()
}

/// 32 bytes from 64 lowercase hex digits.
pub fn parse_digest(text: &str) -> Option<[u8; 32]> {
    if !crate::hex(text, 64) {
        return None;
    }
    let mut digest = [0u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16).ok()?;
    }
    Some(digest)
}

pub fn digest_word(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The scopes a session is granted: a non-empty array of 16-hex scopes, each once (answer 19 C: "all" is
/// never the silent case; answer 22 point 1: a scope is a u64 on the wire as 16 lowercase hex digits).
pub fn parse_scopes(value: Option<&Value>) -> Result<Vec<u64>, Refusal> {
    let items = value
        .and_then(Value::as_array)
        .ok_or_else(|| invalid_request("scopes must be an array of 16-hex scopes"))?;
    if items.is_empty() {
        return Err(invalid_input("scopes is empty: a binding names the scopes it may read"));
    }
    let mut scopes = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let scope = parse_hex16(item)
            .ok_or_else(|| invalid_input(&format!("scopes[{index}] is not 16 lowercase hex digits")))?;
        if scopes.contains(&scope) {
            return Err(invalid_input(&format!("scopes[{index}] repeats a scope")));
        }
        scopes.push(scope);
    }
    Ok(scopes)
}

/// One file of an `index.stage` or `index.attach` list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub scope: u64,
    pub base: u64,
    pub kind: FileKind,
    pub bytes: u64,
    pub sha256: [u8; 32],
    /// The file's descriptor rides on this frame. Always true in `index.stage`.
    pub carry_fd: bool,
}

impl FileEntry {
    fn wire(&self) -> Value {
        json!({
            "scope": hex16_word(self.scope),
            "base": hex16_word(self.base),
            "kind": self.kind.wire_word(),
            "bytes": self.bytes,
            "sha256": digest_word(&self.sha256),
        })
    }
}

/// The canonical `index_digest` of a file list (answer 22, point 3): SHA-256 over
/// [`ATTACH_DIGEST_DOMAIN`], the count of files as u64 LE, then every file sorted by (scope, base, kind) as
/// `scope u64 LE || base u64 LE || kind u8 || bytes u64 LE || sha256 (32 bytes)`. The generation's number is
/// not inside: the same files are the same index.
pub fn index_digest(files: &[FileEntry]) -> [u8; 32] {
    let mut sorted: Vec<&FileEntry> = files.iter().collect();
    sorted.sort_by_key(|file| (file.scope, file.base, file.kind as u8));
    let mut hasher = Sha256::new();
    hasher.update(ATTACH_DIGEST_DOMAIN);
    hasher.update((files.len() as u64).to_le_bytes());
    for file in sorted {
        hasher.update(file.scope.to_le_bytes());
        hasher.update(file.base.to_le_bytes());
        hasher.update([file.kind as u8]);
        hasher.update(file.bytes.to_le_bytes());
        hasher.update(file.sha256);
    }
    hasher.finalize().into()
}

fn invalid_request(detail: &str) -> Refusal {
    Refusal::with_detail("invalid_request", detail)
}

fn invalid_input(detail: &str) -> Refusal {
    Refusal::with_detail("invalid_input", detail)
}

fn unknown_index(detail: &str) -> Refusal {
    Refusal::with_detail("unknown_index", detail)
}

/// The wire form of an index error about one file or one list.
fn index_refusal(error: IndexError, what: &str) -> Refusal {
    match error {
        IndexError::UnsupportedCodec(codec) => Refusal::with_detail(
            "unsupported_codec",
            &format!(
                "{what} is a packed segment of text codec {codec}; this worker reads {:?}",
                supported_codecs()
            ),
        ),
        other => invalid_input(&format!("{what}: {other}")),
    }
}

/// The body's keys, every one of them among `known`.
fn body_object<'a>(body: &'a Value, known: &[&str]) -> Result<&'a Map<String, Value>, Refusal> {
    let object = body.as_object().ok_or_else(|| invalid_request("the body must be an object"))?;
    if let Some(key) = object.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(invalid_request(&format!("unknown key {key}")));
    }
    Ok(object)
}

/// A vault's name on the wire: a non-empty string (`invalid_request` otherwise).
pub fn vault_name(value: Option<&Value>) -> Result<&str, Refusal> {
    value
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid_request("vault must be a non-empty string"))
}

fn flag(value: Option<&Value>, key: &str) -> Result<bool, Refusal> {
    match value {
        None => Ok(false),
        Some(item) => item.as_bool().ok_or_else(|| invalid_request(&format!("{key} must be true or false"))),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileList {
    Stage,
    Attach,
}

fn parse_files(value: Option<&Value>, list: FileList) -> Result<Vec<FileEntry>, Refusal> {
    let items = value.and_then(Value::as_array).ok_or_else(|| invalid_request("files must be an array"))?;
    let mut entries = Vec::with_capacity(items.len());
    let mut parts = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let object = item
            .as_object()
            .ok_or_else(|| invalid_request(&format!("files[{index}] is not an object")))?;
        if let Some(key) = object
            .keys()
            .find(|key| !matches!(key.as_str(), "scope" | "base" | "kind" | "bytes" | "sha256" | "carry_fd"))
        {
            return Err(invalid_request(&format!("files[{index}] has the unknown key {key}")));
        }
        let field = |key: &str| {
            object.get(key).ok_or_else(|| invalid_request(&format!("files[{index}] lacks {key}")))
        };
        let scope = parse_hex16(field("scope")?)
            .ok_or_else(|| invalid_input(&format!("files[{index}].scope is not 16 lowercase hex digits")))?;
        let base = parse_hex16(field("base")?)
            .ok_or_else(|| invalid_input(&format!("files[{index}].base is not 16 lowercase hex digits")))?;
        let kind = field("kind")?
            .as_str()
            .and_then(FileKind::from_wire)
            .ok_or_else(|| invalid_input(&format!("files[{index}].kind is not segment, text or tail")))?;
        let bytes = field("bytes")?
            .as_u64()
            .ok_or_else(|| invalid_input(&format!("files[{index}].bytes is not an unsigned integer")))?;
        if bytes == 0 {
            return Err(invalid_input(&format!("files[{index}] is a 0-byte file: there is nothing to map")));
        }
        let sha256 = field("sha256")?
            .as_str()
            .and_then(parse_digest)
            .ok_or_else(|| invalid_input(&format!("files[{index}].sha256 is not 64 lowercase hex digits")))?;
        let carry_fd = match (list, object.get("carry_fd")) {
            (FileList::Attach, Some(item)) => item
                .as_bool()
                .ok_or_else(|| invalid_request(&format!("files[{index}].carry_fd must be true or false")))?,
            (FileList::Attach, None) => return Err(invalid_request(&format!("files[{index}] lacks carry_fd"))),
            (FileList::Stage, None | Some(Value::Bool(true))) => true,
            (FileList::Stage, Some(_)) => {
                return Err(invalid_request(&format!(
                    "files[{index}].carry_fd: every file of index.stage carries its descriptor"
                )))
            }
        };
        if !parts.insert((scope, base, kind)) {
            return Err(invalid_input(&format!(
                "files[{index}] repeats the scope, base and kind of an earlier file"
            )));
        }
        entries.push(FileEntry { scope, base, kind, bytes, sha256, carry_fd });
    }
    Ok(entries)
}

/// The bytes of index files mapped now, over every vault, against the optional budget.
struct MapAccount {
    used: Mutex<u64>,
    at_most: Option<u64>,
}

impl MapAccount {
    fn used(&self) -> u64 {
        *self.used.lock().unwrap()
    }

    /// Charges `bytes` against the budget, or names what is in use when they do not fit.
    fn reserve(self: &Arc<Self>, bytes: u64) -> Result<MapCharge, Refusal> {
        let mut used = self.used.lock().unwrap();
        let total = used.checked_add(bytes);
        if let Some(at_most) = self.at_most {
            if total.is_none_or(|total| total > at_most) {
                return Err(Refusal::with_body(json!({
                    "code": "insufficient_memory",
                    "message": "insufficient_memory",
                    "asked": bytes,
                    "free": at_most.saturating_sub(*used),
                    "budget": at_most,
                    "used": *used,
                })));
            }
        }
        *used = total.ok_or_else(|| invalid_input("the files named do not fit a 64-bit count of bytes"))?;
        Ok(MapCharge { account: Arc::clone(self), bytes })
    }
}

/// Bytes charged to the map account until this value drops.
struct MapCharge {
    account: Arc<MapAccount>,
    bytes: u64,
}

impl MapCharge {
    /// Moves `bytes` of this charge into a charge of their own.
    fn split_off(&mut self, bytes: u64) -> MapCharge {
        debug_assert!(bytes <= self.bytes);
        self.bytes -= bytes;
        MapCharge { account: Arc::clone(&self.account), bytes }
    }
}

impl Drop for MapCharge {
    fn drop(&mut self) {
        let mut used = self.account.used.lock().unwrap();
        *used = used.saturating_sub(self.bytes);
    }
}

/// One index file the worker maps: checked, measured by SHA-256 over the mapped bytes, and opened by the
/// index's own open function for its kind.
struct HeldFile {
    /// Dropped first: when the last holder lets go, the file is unmapped (and its opened pages wiped by the
    /// reader) before the charge is given back.
    file: OpenedFile,
    /// The scope and base of the entry that brought the file (a segment's or a tail's header names them).
    scope: u64,
    base: u64,
    kind: FileKind,
    bytes: u64,
    sha256: [u8; 32],
    /// Tells, after a detach, whether the mapping really ended.
    mapping: Weak<Mapping>,
    _charge: MapCharge,
}

impl HeldFile {
    /// Whether `entry` may name this file: same kind, same length, and for a segment or a tail the scope and
    /// base its header names.
    fn admits(&self, entry: &FileEntry) -> Result<(), String> {
        if self.kind != entry.kind {
            return Err(format!("the vault holds this digest as a {} file", self.kind.wire_word()));
        }
        if self.bytes != entry.bytes {
            return Err(format!("the vault holds this digest with {} bytes", self.bytes));
        }
        check_header_names(&self.file, entry)
    }
}

/// A segment's or a tail's header names the scope and base of its entry (v3.2, point 1; v3.4 point 3).
fn check_header_names(file: &OpenedFile, entry: &FileEntry) -> Result<(), String> {
    let named = match (file.segment_header(), file.tail_header()) {
        (Some(header), _) => (header.scope, header.base),
        (None, Some(header)) => (header.scope, header.base),
        (None, None) => return Ok(()),
    };
    if named != (entry.scope, entry.base) {
        return Err(format!(
            "its header names scope {} and base {}, the entry {} and {}",
            hex16_word(named.0),
            hex16_word(named.1),
            hex16_word(entry.scope),
            hex16_word(entry.base)
        ));
    }
    Ok(())
}

/// Checks, maps, measures and opens one received file; the descriptor is closed right after its map.
fn receive_file(index: usize, entry: &FileEntry, fd: File, charge: MapCharge) -> Result<HeldFile, Refusal> {
    let what = format!("files[{index}]");
    transport::check_index_fd(&fd, entry.bytes).map_err(|why| invalid_input(&format!("{what}: {why}")))?;
    let len = usize::try_from(entry.bytes)
        .map_err(|_| invalid_input(&format!("{what} does not fit this target's address space")))?;
    let map = Mapping::map_file(&fd, len).map_err(|why| invalid_input(&format!("{what}: {why}")))?;
    drop(fd);
    let computed: [u8; 32] = Sha256::digest(map.bytes()).into();
    if computed != entry.sha256 {
        return Err(invalid_input(&format!(
            "{what}: the bytes received hash to {}, not to the sha256 named",
            digest_word(&computed)
        )));
    }
    let map = Arc::new(map);
    let mapping = Arc::downgrade(&map);
    let file = OpenedFile::open(entry.kind, map).map_err(|error| index_refusal(error, &what))?;
    check_header_names(&file, entry).map_err(|why| invalid_input(&format!("{what}: {why}")))?;
    Ok(HeldFile {
        file,
        scope: entry.scope,
        base: entry.base,
        kind: entry.kind,
        bytes: entry.bytes,
        sha256: entry.sha256,
        mapping,
        _charge: charge,
    })
}

/// Rounds in flight on one generation, and whether a detach has closed it to new rounds.
#[derive(Default)]
struct RoundTracker {
    state: Mutex<RoundState>,
    drained: Condvar,
    cancelled: AtomicBool,
}

#[derive(Default)]
struct RoundState {
    in_flight: usize,
    closed: bool,
}

impl RoundTracker {
    fn enter(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.closed {
            return false;
        }
        state.in_flight += 1;
        true
    }

    fn leave(&self) {
        let mut state = self.state.lock().unwrap();
        state.in_flight -= 1;
        if state.in_flight == 0 {
            self.drained.notify_all();
        }
    }

    fn count(&self) -> usize {
        self.state.lock().unwrap().in_flight
    }

    /// Lets no new round start; with `cancel`, marks the running ones cancelled. Returns how many run.
    fn close(&self, cancel: bool) -> usize {
        let mut state = self.state.lock().unwrap();
        state.closed = true;
        if cancel {
            self.cancelled.store(true, Ordering::Release);
        }
        state.in_flight
    }

    fn wait_drained(&self) {
        let mut state = self.state.lock().unwrap();
        while state.in_flight > 0 {
            state = self.drained.wait(state).unwrap();
        }
    }
}

/// A generation installed for a vault: its files, the reader's generation over them, its rounds and pins.
pub struct AttachedGeneration {
    /// Dropped first, so that the reader's structures let go of the files before the files themselves.
    generation: Arc<Generation>,
    files: Vec<(FileEntry, Arc<HeldFile>)>,
    handle: String,
    vault: String,
    number: u64,
    index_digest: [u8; 32],
    rounds: Arc<RoundTracker>,
    pins: Mutex<Vec<Weak<PinCell>>>,
}

impl AttachedGeneration {
    fn pinned_sessions(&self) -> usize {
        let mut pins = self.pins.lock().unwrap();
        pins.retain(|pin| pin.strong_count() > 0);
        pins.iter()
            .filter_map(Weak::upgrade)
            .filter(|pin| pin.generation.lock().unwrap().is_some())
            .count()
    }

    /// Ends every pin on this generation; each pinned session's next round is refused `index_detached`.
    fn release_pins(&self) -> usize {
        let pins = std::mem::take(&mut *self.pins.lock().unwrap());
        pins.iter()
            .filter_map(Weak::upgrade)
            .filter(|pin| pin.generation.lock().unwrap().take().is_some())
            .count()
    }

    fn mapped_bytes(&self) -> u64 {
        self.files.iter().map(|(entry, _)| entry.bytes).sum()
    }

    fn list_entry(&self, state: &VaultState, active: bool, detaching: bool) -> Value {
        let segments: Vec<Value> = self
            .files
            .iter()
            .map(|(entry, _)| {
                let mut item = entry.wire();
                item["refcount"] = json!(state.refcount(&entry.sha256));
                item
            })
            .collect();
        json!({
            "handle": self.handle,
            "vault": self.vault,
            "generation": self.number,
            "active": active,
            "detaching": detaching,
            "format": FORMAT,
            "index_digest": digest_word(&self.index_digest),
            "files_count": self.files.len(),
            "mapped_bytes": self.mapped_bytes(),
            "pinned_sessions": self.pinned_sessions(),
            "in_flight": self.rounds.count(),
            "segments": segments,
        })
    }
}

/// The slot of one pinned session: the generation it pins, until the session lets go or a forced detach
/// takes it away.
struct PinCell {
    generation: Mutex<Option<Arc<AttachedGeneration>>>,
}

/// A session's pin on one installed generation (`"generation": N` in its binding, answer 19 A). While it
/// lives, a detach of that generation without `force` is refused `index_busy`, and a replaced active
/// generation stays installed as superseded.
pub struct GenerationPin {
    cell: Arc<PinCell>,
    vault: String,
    number: u64,
}

impl GenerationPin {
    pub fn vault(&self) -> &str {
        &self.vault
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    fn detached(&self) -> Refusal {
        Refusal::with_body(json!({
            "code": "index_detached",
            "message": "index_detached",
            "vault": self.vault,
            "generation": self.number,
        }))
    }

    /// The largest stride among the pinned generation's segments of `scopes`, for the check of a session's
    /// `min_len_bytes` at its open and at a parameter's update (answer 29, N2).
    pub fn max_stride(&self, scopes: &[u64]) -> Result<u32, Refusal> {
        // Read under the cell's lock, never through a clone: a clone held past the lock would keep the files
        // mapped after a forced detach that found no round to wait for.
        let cell = self.cell.generation.lock().unwrap();
        Ok(cell.as_ref().ok_or_else(|| self.detached())?.generation.max_stride(scopes))
    }

    /// Starts a round on the pinned generation; `index_detached` once a forced detach has ended the pin. The
    /// round is entered under the cell's lock and the generation cloned only then, so a forced detach (which
    /// closes the rounds, then empties the cell under the same lock) either counts this round and waits for it,
    /// or meets no clone of it.
    pub fn enter_round(&self) -> Result<RoundRead, Refusal> {
        let cell = self.cell.generation.lock().unwrap();
        let generation = cell.as_ref().ok_or_else(|| self.detached())?;
        if !generation.rounds.enter() {
            return Err(self.detached());
        }
        let generation = Arc::clone(generation);
        drop(cell);
        Ok(RoundRead::entered(generation))
    }
}

/// One round's read of a generation: counted in flight from its start until it drops. A detach waits for
/// it; a forced detach marks it cancelled, and the round ends at its next token boundary.
pub struct RoundRead {
    generation: Option<Arc<AttachedGeneration>>,
    rounds: Arc<RoundTracker>,
}

impl RoundRead {
    fn entered(generation: Arc<AttachedGeneration>) -> Self {
        let rounds = Arc::clone(&generation.rounds);
        Self { generation: Some(generation), rounds }
    }

    fn attached(&self) -> &AttachedGeneration {
        self.generation.as_ref().expect("a round holds its generation until it drops")
    }

    /// The reader's generation; a `Reader` built on it must not outlive this round.
    pub fn generation(&self) -> &Arc<Generation> {
        &self.attached().generation
    }

    pub fn number(&self) -> u64 {
        self.attached().number
    }

    pub fn handle(&self) -> &str {
        &self.attached().handle
    }

    pub fn index_digest(&self) -> String {
        digest_word(&self.attached().index_digest)
    }

    /// Set by a forced detach of this generation.
    pub fn cancelled(&self) -> bool {
        self.rounds.cancelled.load(Ordering::Acquire)
    }

    /// The flag [`RoundRead::cancelled`] reads, for a cancel check that must not borrow the round.
    pub fn cancel_signal(&self) -> RoundCancel {
        RoundCancel(Arc::clone(&self.rounds))
    }

    /// The refusal of a round that a forced detach of its generation ended (answer 19 A, v3.1).
    pub fn detached(&self) -> Refusal {
        let generation = self.attached();
        Refusal::with_body(json!({
            "code": "index_detached",
            "message": "index_detached",
            "vault": generation.vault,
            "generation": generation.number,
        }))
    }

    /// The largest stride among the generation's segments of `scopes`: a session's `min_len_bytes` below it
    /// is refused, naming the key and the stride (answer 29, N2).
    pub fn max_stride(&self, scopes: &[u64]) -> u32 {
        self.generation().max_stride(scopes)
    }
}

/// Whether a forced detach has cancelled the rounds of one generation.
#[derive(Clone)]
pub struct RoundCancel(Arc<RoundTracker>);

impl RoundCancel {
    pub fn is_set(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }
}

impl Drop for RoundRead {
    fn drop(&mut self) {
        // Let go of the generation before the count drops, so the detach that waits for this round holds
        // the last reference and unmaps before it replies.
        self.generation = None;
        self.rounds.leave();
    }
}

/// A detach that removed generations and waits for their rounds: what a later detach of the same vault
/// waits for too (v3.1, the draining list as the erase barrier).
struct DrainBarrier {
    numbers: Vec<u64>,
    handles: Vec<String>,
    /// `index.list` entries of the removed generations, made when they were removed, with their rounds.
    listed: Vec<(Value, Arc<RoundTracker>)>,
    done: Mutex<bool>,
    finished: Condvar,
}

impl DrainBarrier {
    fn is_done(&self) -> bool {
        *self.done.lock().unwrap()
    }

    fn wait_done(&self) {
        let mut done = self.done.lock().unwrap();
        while !*done {
            done = self.finished.wait(done).unwrap();
        }
    }

    fn mark_done(&self) {
        *self.done.lock().unwrap() = true;
        self.finished.notify_all();
    }
}

/// What the worker holds for one vault.
struct VaultState {
    /// The vault's opened-page cache, shared by its generations.
    cache: Arc<PageCache>,
    /// Files mapped by `index.stage` that no generation names yet, by digest.
    staged: BTreeMap<[u8; 32], Arc<HeldFile>>,
    /// Installed generations, active or not, by number.
    generations: BTreeMap<u64, Arc<AttachedGeneration>>,
    active: Option<u64>,
    /// Detaches whose generations are still being unmapped.
    draining: Vec<Arc<DrainBarrier>>,
}

impl VaultState {
    fn new(page_cache_pages: usize) -> Self {
        Self {
            cache: PageCache::new(page_cache_pages),
            staged: BTreeMap::new(),
            generations: BTreeMap::new(),
            active: None,
            draining: Vec::new(),
        }
    }

    fn holds_nothing(&self) -> bool {
        self.staged.is_empty() && self.generations.is_empty() && self.draining.is_empty()
    }

    /// The file of this digest the vault maps: staged, or in an installed generation.
    fn held(&self, sha256: &[u8; 32]) -> Option<&Arc<HeldFile>> {
        self.staged.get(sha256).or_else(|| {
            self.generations
                .values()
                .flat_map(|generation| generation.files.iter())
                .find(|(entry, _)| entry.sha256 == *sha256)
                .map(|(_, file)| file)
        })
    }

    /// Installed generations that name this digest.
    fn refcount(&self, sha256: &[u8; 32]) -> usize {
        self.generations
            .values()
            .filter(|generation| generation.files.iter().any(|(entry, _)| entry.sha256 == *sha256))
            .count()
    }
}

/// What an activation did to the vault's previous active generation.
struct Replaced {
    handle: String,
    /// Taken out of the registry because no session pins it and no round reads it: unmapped before the reply.
    removed: Option<Arc<AttachedGeneration>>,
    sessions: usize,
    in_flight: usize,
}

/// Makes `number` the vault's active generation (a fresh activating attach or a promotion, answer 21 b).
fn activate_locked(state: &mut VaultState, number: u64) -> Option<Replaced> {
    let previous = state.active.replace(number)?;
    let generation = Arc::clone(&state.generations[&previous]);
    // Following rounds enter under the registry lock, which the caller holds, and a generation no session
    // pins has no other way in: the counts cannot rise before the removal below.
    let (sessions, in_flight) = (generation.pinned_sessions(), generation.rounds.count());
    let removed = (sessions == 0 && in_flight == 0).then(|| {
        generation.rounds.close(false);
        state.generations.remove(&previous).expect("the active generation is installed")
    });
    Some(Replaced { handle: generation.handle.clone(), removed, sessions, in_flight })
}

/// The reply fields of an activation, and the generation to unmap before the reply is written.
fn activation_fields(reply: &mut Value, replaced: Option<Replaced>) -> Option<Arc<AttachedGeneration>> {
    match replaced {
        None => {
            reply["replaced_handle"] = Value::Null;
            reply["previous_unmapped"] = Value::Null;
            reply["previous_sessions"] = Value::Null;
            reply["previous_in_flight"] = Value::Null;
            None
        }
        Some(replaced) => {
            reply["replaced_handle"] = json!(replaced.handle);
            reply["previous_unmapped"] = json!(replaced.removed.is_some());
            reply["previous_sessions"] = json!(replaced.sessions);
            reply["previous_in_flight"] = json!(replaced.in_flight);
            replaced.removed
        }
    }
}

/// How `index.detach` chose its generations.
enum Selector<'a> {
    Handle(&'a str),
    Vault(&'a str),
    Before(&'a str, u64),
}

impl Selector<'_> {
    /// Whether an earlier detach's barrier holds generations this detach must also see unmapped.
    fn covers(&self, barrier: &DrainBarrier) -> bool {
        match self {
            Selector::Handle(handle) => barrier.handles.iter().any(|held| held == handle),
            Selector::Vault(_) => true,
            Selector::Before(_, before) => barrier.numbers.iter().any(|number| number < before),
        }
    }
}

/// An accepted detach: generations removed and closed to new rounds, to be waited for and unmapped.
pub struct DetachDrain {
    registry: Arc<IndexRegistry>,
    vault: String,
    removed: Vec<Arc<AttachedGeneration>>,
    staged_cleared: Vec<Arc<HeldFile>>,
    earlier: Vec<Arc<DrainBarrier>>,
    barrier: Arc<DrainBarrier>,
    cancelled_calls: usize,
    dropped_pinned_sessions: usize,
}

impl DetachDrain {
    /// Whether [`DetachDrain::finish`] waits: a round still runs on a removed generation, or an earlier
    /// detach of the vault still unmaps.
    pub fn must_wait(&self) -> bool {
        self.removed.iter().any(|generation| generation.rounds.count() > 0)
            || self.earlier.iter().any(|barrier| !barrier.is_done())
    }

    /// Waits for the rounds and the earlier detaches, drops the last references (every munmap, and the wipe
    /// of the opened pages, completes here) and returns the reply.
    pub fn finish(self) -> Value {
        let DetachDrain {
            registry,
            vault,
            removed,
            staged_cleared,
            earlier,
            barrier,
            cancelled_calls,
            dropped_pinned_sessions,
        } = self;
        for generation in &removed {
            generation.rounds.wait_drained();
        }
        for earlier in &earlier {
            earlier.wait_done();
        }
        let mut watched: BTreeMap<[u8; 32], (u64, Weak<Mapping>)> = BTreeMap::new();
        for generation in &removed {
            for (entry, file) in &generation.files {
                watched.entry(entry.sha256).or_insert((file.bytes, file.mapping.clone()));
            }
        }
        for file in &staged_cleared {
            watched.entry(file.sha256).or_insert((file.bytes, file.mapping.clone()));
        }
        let unmapped_handles: Vec<String> = removed.iter().map(|generation| generation.handle.clone()).collect();
        drop(removed);
        drop(staged_cleared);
        let unmapped: Vec<(&[u8; 32], u64)> = watched
            .iter()
            .filter(|(_, (_, mapping))| mapping.strong_count() == 0)
            .map(|(sha256, (bytes, _))| (sha256, *bytes))
            .collect();
        {
            let mut vaults = registry.vaults.lock().unwrap();
            if let Some(state) = vaults.get_mut(&vault) {
                state.draining.retain(|held| !Arc::ptr_eq(held, &barrier));
                if state.holds_nothing() {
                    vaults.remove(&vault);
                }
            }
        }
        barrier.mark_done();
        json!({
            "detached": true,
            "unmapped_handles": unmapped_handles,
            "unmapped_segments": unmapped.iter().map(|(sha256, _)| digest_word(sha256)).collect::<Vec<_>>(),
            "unmapped_bytes": unmapped.iter().map(|(_, bytes)| bytes).sum::<u64>(),
            "cancelled_calls": cancelled_calls,
            "dropped_pinned_sessions": dropped_pinned_sessions,
        })
    }
}

/// The device server's index registry: every vault's staged pool and generations.
pub struct IndexRegistry {
    settings: IndexSettings,
    account: Arc<MapAccount>,
    vaults: Mutex<BTreeMap<String, VaultState>>,
}

impl IndexRegistry {
    pub fn new(settings: IndexSettings) -> Arc<Self> {
        let account = Arc::new(MapAccount { used: Mutex::new(0), at_most: settings.map_bytes_at_most });
        Arc::new(Self { settings, account, vaults: Mutex::new(BTreeMap::new()) })
    }

    pub fn settings(&self) -> &IndexSettings {
        &self.settings
    }

    /// Bytes of index files mapped now, over every vault.
    pub fn mapped_bytes(&self) -> u64 {
        self.account.used()
    }

    /// `index.stage`: 1 to 64 files, one descriptor each in `files` order, mapped into the vault's staged pool
    /// (wire v3.2). A digest the vault already holds is taken as it is and its descriptor closed. If one file
    /// is refused, nothing of the request stays mapped.
    pub fn stage(&self, body: &Value, fds: Vec<File>) -> Result<Value, Refusal> {
        let object = body_object(body, &["vault", "files"])?;
        let vault = vault_name(object.get("vault"))?;
        let entries = parse_files(object.get("files"), FileList::Stage)?;
        if entries.is_empty() || entries.len() > MAX_FDS_PER_FRAME {
            return Err(invalid_input(&format!(
                "index.stage names 1 to {MAX_FDS_PER_FRAME} files, not {}",
                entries.len()
            )));
        }
        if entries.len() != fds.len() {
            return Err(invalid_input(&format!(
                "files names {} files and the frame carries {} descriptors",
                entries.len(),
                fds.len()
            )));
        }
        let held = self.held_entries(vault, &entries)?;
        let mut charge = self.account.reserve(new_bytes(&entries, &held)?)?;
        let mut received: Vec<Arrival> = Vec::with_capacity(entries.len());
        for (index, ((entry, fd), held)) in entries.iter().zip(fds).zip(&held).enumerate() {
            if *held {
                transport::check_index_fd(&fd, entry.bytes)
                    .map_err(|why| invalid_input(&format!("files[{index}]: {why}")))?;
                received.push(Arrival::Held { _descriptor: fd });
            } else {
                received.push(Arrival::Mapped(receive_file(index, entry, fd, charge.split_off(entry.bytes))?));
            }
        }
        let mut unused: Vec<Arrival> = Vec::new();
        let mut vaults = self.vaults.lock().unwrap();
        // Every entry is checked before the vault changes, so a refused stage leaves the vault as it was (and
        // makes no vault): against the files the vault holds now (held before this request, or staged by
        // another frame while this one was mapping) and against the files this request maps.
        check_arrivals(vaults.get(vault), &entries, &received)?;
        let state = vaults
            .entry(vault.to_owned())
            .or_insert_with(|| VaultState::new(self.settings.page_cache_pages));
        let (mut staged, mut already_held, mut mapped_bytes) = (Vec::new(), Vec::new(), 0_u64);
        for (entry, arrival) in entries.iter().zip(received) {
            match arrival {
                Arrival::Mapped(file) if state.held(&entry.sha256).is_none() => {
                    mapped_bytes += file.bytes;
                    staged.push(digest_word(&entry.sha256));
                    state.staged.insert(entry.sha256, Arc::new(file));
                }
                arrival => {
                    already_held.push(digest_word(&entry.sha256));
                    unused.push(arrival);
                }
            }
        }
        let staged_total_bytes: u64 = state.staged.values().map(|file| file.bytes).sum();
        drop(vaults);
        drop(unused);
        Ok(json!({
            "vault": vault,
            "staged_segments": staged,
            "already_held_segments": already_held,
            "mapped_bytes": mapped_bytes,
            "staged_total_bytes": staged_total_bytes,
        }))
    }

    /// For each entry, whether the vault already holds its digest (checked against the entry).
    fn held_entries(&self, vault: &str, entries: &[FileEntry]) -> Result<Vec<bool>, Refusal> {
        let vaults = self.vaults.lock().unwrap();
        let state = vaults.get(vault);
        entries
            .iter()
            .enumerate()
            .map(|(index, entry)| match state.and_then(|state| state.held(&entry.sha256)) {
                Some(file) => file
                    .admits(entry)
                    .map(|()| true)
                    .map_err(|why| invalid_input(&format!("files[{index}]: {why}"))),
                None => Ok(false),
            })
            .collect()
    }

    /// `index.attach` (wire v3.4): installs generation `generation` of `vault` from the files named, the
    /// `"carry_fd": true` ones from this frame's descriptors in order, the others from what the vault holds.
    pub fn attach(&self, body: &Value, fds: Vec<File>) -> Result<Value, Refusal> {
        let object =
            body_object(body, &["vault", "generation", "activate", "format", "index_digest", "files"])?;
        let vault = vault_name(object.get("vault"))?;
        let number = object
            .get("generation")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid_request("generation must be an unsigned integer"))?;
        let activate = object
            .get("activate")
            .and_then(Value::as_bool)
            .ok_or_else(|| invalid_request("activate must be true or false; it has no default"))?;
        match object.get("format") {
            Some(Value::String(format)) if format == FORMAT => {}
            Some(Value::String(format)) => {
                return Err(invalid_input(&format!("format {format} is not {FORMAT}")));
            }
            _ => return Err(invalid_request("format must be a string")),
        }
        let declared = match object.get("index_digest") {
            Some(Value::String(text)) => parse_digest(text)
                .ok_or_else(|| invalid_input("index_digest is not 64 lowercase hex digits"))?,
            _ => return Err(invalid_request("index_digest must be a string")),
        };
        let entries = parse_files(object.get("files"), FileList::Attach)?;
        let carried = entries.iter().filter(|entry| entry.carry_fd).count();
        if carried != fds.len() {
            return Err(invalid_input(&format!(
                "files marks {carried} files carry_fd and the frame carries {} descriptors",
                fds.len()
            )));
        }
        let computed = index_digest(&entries);
        if computed != declared {
            return Err(Refusal::with_body(json!({
                "code": "index_digest_mismatch",
                "message": "index_digest_mismatch",
                "index_digest": digest_word(&declared),
                "computed": digest_word(&computed),
            })));
        }

        // Under the lock: a retry is answered whole; otherwise what must be mapped is found.
        let held = {
            let mut vaults = self.vaults.lock().unwrap();
            if let Some(state) = vaults.get_mut(vault) {
                if state.generations.contains_key(&number) {
                    let (reply, unmap) = retry_locked(state, vault, number, activate, &declared)?;
                    drop(vaults);
                    drop(unmap);
                    return Ok(reply);
                }
                refuse_stale(state, vault, number, activate)?;
            }
            let state = vaults.get(vault);
            entries
                .iter()
                .enumerate()
                .map(|(index, entry)| match state.and_then(|state| state.held(&entry.sha256)) {
                    Some(file) => file.admits(entry).map(|()| true).map_err(|why| {
                        if entry.carry_fd {
                            invalid_input(&format!("files[{index}]: {why}"))
                        } else {
                            unknown_segment(index, entry, &why)
                        }
                    }),
                    None if entry.carry_fd => Ok(false),
                    None => Err(unknown_segment(index, entry, "the vault holds no file of this digest")),
                })
                .collect::<Result<Vec<bool>, Refusal>>()?
        };

        // Outside the lock: the new files are checked, mapped, measured and opened.
        let mut charge = self.account.reserve(new_bytes(&entries, &held)?)?;
        let mut fds = fds.into_iter();
        let mut received: Vec<Option<Arrival>> = Vec::with_capacity(entries.len());
        for (index, (entry, held)) in entries.iter().zip(&held).enumerate() {
            if !entry.carry_fd {
                received.push(None);
                continue;
            }
            let fd = fds.next().expect("one descriptor for each carry_fd entry");
            if *held {
                transport::check_index_fd(&fd, entry.bytes)
                    .map_err(|why| invalid_input(&format!("files[{index}]: {why}")))?;
                received.push(Some(Arrival::Held { _descriptor: fd }));
            } else {
                received.push(Some(Arrival::Mapped(receive_file(index, entry, fd, charge.split_off(entry.bytes))?)));
            }
        }
        self.install(vault, number, activate, declared, entries, received)
    }

    /// The last step of a fresh attach, under the lock: the generation is built over the files and installed.
    fn install(
        &self,
        vault: &str,
        number: u64,
        activate: bool,
        declared: [u8; 32],
        entries: Vec<FileEntry>,
        received: Vec<Option<Arrival>>,
    ) -> Result<Value, Refusal> {
        // Declared before the lock, so that on a refusal the files drop (and unmap) after it is released.
        let mut files: Vec<(FileEntry, Arc<HeldFile>)> = Vec::with_capacity(entries.len());
        let mut fresh: Vec<bool> = Vec::with_capacity(entries.len());
        let mut vaults = self.vaults.lock().unwrap();
        let handle = new_handle(&vaults)?;
        let state = vaults
            .entry(vault.to_owned())
            .or_insert_with(|| VaultState::new(self.settings.page_cache_pages));
        let installed = self.install_locked(state, vault, number, activate, declared, handle, entries, received,
                                            &mut files, &mut fresh);
        // A refused attach of a new vault leaves no empty vault behind (a later vault detach is `unknown_index`).
        if installed.is_err() && state.holds_nothing() {
            vaults.remove(vault);
        }
        let (reply, unmap) = installed?;
        drop(vaults);
        // The replaced generation's last reference: its files that no other generation names are unmapped
        // here, before the reply (answer 18 point 4 a, v3.1 b).
        drop(unmap);
        Ok(reply)
    }

    /// [`IndexRegistry::install`] under the lock: the reply and the replaced generation to drop after it.
    #[allow(clippy::too_many_arguments)]
    fn install_locked(
        &self,
        state: &mut VaultState,
        vault: &str,
        number: u64,
        activate: bool,
        declared: [u8; 32],
        handle: String,
        entries: Vec<FileEntry>,
        received: Vec<Option<Arrival>>,
        files: &mut Vec<(FileEntry, Arc<HeldFile>)>,
        fresh: &mut Vec<bool>,
    ) -> Result<(Value, Option<Arc<AttachedGeneration>>), Refusal> {
        if state.generations.contains_key(&number) {
            // Installed by a concurrent attach while this one was mapping.
            return retry_locked(state, vault, number, activate, &declared);
        }
        refuse_stale(state, vault, number, activate)?;
        for (index, (entry, file)) in entries.into_iter().zip(received).enumerate() {
            // A file the host sent is refused as its bytes (`invalid_input`); one named by digest alone as a
            // file the vault does not hold (`unknown_segment`), as before the lock.
            let refused = |entry: &FileEntry, why: &str| {
                if entry.carry_fd {
                    invalid_input(&format!("files[{index}]: {why}"))
                } else {
                    unknown_segment(index, entry, why)
                }
            };
            let held = match (state.held(&entry.sha256), file) {
                (Some(existing), _) => {
                    existing.admits(&entry).map_err(|why| refused(&entry, &why))?;
                    fresh.push(false);
                    Arc::clone(existing)
                }
                (None, Some(Arrival::Mapped(file))) => {
                    fresh.push(true);
                    Arc::new(file)
                }
                (None, _) => {
                    return Err(refused(&entry, "the vault no longer holds a file of this digest (a detach removed \
                                                it while the request was checked); send the request again"));
                }
            };
            files.push((entry, held));
        }
        let generation = Generation::build(
            files
                .iter()
                .map(|(entry, held)| GenerationEntry { scope: entry.scope, base: entry.base, file: held.file.clone() })
                .collect(),
            Arc::clone(&state.cache),
        )
        .map_err(|error| index_refusal(error, "the generation"))?;
        for (entry, _) in files.iter() {
            state.staged.remove(&entry.sha256);
        }
        let (mut kept, mut mapped, mut newly_mapped_bytes) = (Vec::new(), Vec::new(), 0_u64);
        for ((entry, _), fresh) in files.iter().zip(fresh.iter()) {
            if *fresh {
                mapped.push(digest_word(&entry.sha256));
                newly_mapped_bytes += entry.bytes;
            } else {
                kept.push(digest_word(&entry.sha256));
            }
        }
        let attached = Arc::new(AttachedGeneration {
            generation: Arc::new(generation),
            files: std::mem::take(files),
            handle,
            vault: vault.to_owned(),
            number,
            index_digest: declared,
            rounds: Arc::default(),
            pins: Mutex::new(Vec::new()),
        });
        state.generations.insert(number, Arc::clone(&attached));
        let replaced = if activate { activate_locked(state, number) } else { None };
        let mut reply = json!({
            "handle": attached.handle,
            "vault": vault,
            "generation": number,
            "active": state.active == Some(number),
            "idempotent_retry": false,
            "format": FORMAT,
            "index_digest": digest_word(&declared),
            "files_count": attached.files.len(),
            "kept_segments": kept,
            "mapped_segments": mapped,
            "mapped_bytes": attached.mapped_bytes(),
            "newly_mapped_bytes": newly_mapped_bytes,
        });
        let unmap = activation_fields(&mut reply, replaced);
        Ok((reply, unmap))
    }

    /// `index.detach` (v3.1): removes the generations the selector names and closes them to new rounds.
    /// The returned drain waits for the rounds already running and unmaps; the reply is its result.
    pub fn detach(self: &Arc<Self>, body: &Value) -> Result<DetachDrain, Refusal> {
        let object = body_object(body, &["handle", "vault", "before_generation", "force", "clear_staged"])?;
        let force = flag(object.get("force"), "force")?;
        let clear_staged = flag(object.get("clear_staged"), "clear_staged")?;
        let selector = match (object.get("handle"), object.get("vault"), object.get("before_generation")) {
            (Some(handle), None, None) => Selector::Handle(
                handle
                    .as_str()
                    .filter(|handle| !handle.is_empty())
                    .ok_or_else(|| invalid_request("handle must be a non-empty string"))?,
            ),
            (None, Some(vault), None) => Selector::Vault(vault_name(Some(vault))?),
            (None, Some(vault), Some(before)) => Selector::Before(
                vault_name(Some(vault))?,
                before
                    .as_u64()
                    .ok_or_else(|| invalid_request("before_generation must be an unsigned integer"))?,
            ),
            _ => {
                return Err(invalid_request(
                    "index.detach names one of: handle; vault; vault with before_generation",
                ))
            }
        };
        let mut vaults = self.vaults.lock().unwrap();
        let vault = match &selector {
            Selector::Vault(vault) | Selector::Before(vault, _) => (*vault).to_owned(),
            Selector::Handle(handle) => vaults
                .iter()
                .find(|(_, state)| {
                    state.generations.values().any(|generation| generation.handle == *handle)
                        || state.draining.iter().any(|barrier| barrier.handles.iter().any(|held| held == handle))
                })
                .map(|(vault, _)| vault.clone())
                .ok_or_else(|| unknown_index(&format!("no generation has the handle {handle}")))?,
        };
        let state = vaults
            .get_mut(&vault)
            .filter(|state| !state.holds_nothing())
            .ok_or_else(|| unknown_index(&format!("the worker holds nothing of the vault {vault}")))?;
        let matched: Vec<u64> = state
            .generations
            .values()
            .filter(|generation| match &selector {
                Selector::Handle(handle) => generation.handle == *handle,
                Selector::Vault(_) => true,
                Selector::Before(_, before) => generation.number < *before,
            })
            .map(|generation| generation.number)
            .collect();
        if !force {
            for number in &matched {
                let generation = &state.generations[number];
                let pinned_sessions = generation.pinned_sessions();
                if pinned_sessions > 0 {
                    return Err(Refusal::with_body(json!({
                        "code": "index_busy",
                        "message": "index_busy",
                        "handle": generation.handle,
                        "vault": vault,
                        "generation": generation.number,
                        "pinned_sessions": pinned_sessions,
                        "in_flight": generation.rounds.count(),
                    })));
                }
            }
        }
        let (mut removed, mut listed) = (Vec::new(), Vec::new());
        let (mut cancelled_calls, mut dropped_pinned_sessions) = (0, 0);
        for number in &matched {
            let generation = Arc::clone(&state.generations[number]);
            listed.push((generation.list_entry(state, false, true), Arc::clone(&generation.rounds)));
            state.generations.remove(number);
            if state.active == Some(*number) {
                state.active = None;
            }
            let running = generation.rounds.close(force);
            if force {
                cancelled_calls += running;
                dropped_pinned_sessions += generation.release_pins();
            }
            removed.push(generation);
        }
        let staged_cleared: Vec<Arc<HeldFile>> = if matches!(selector, Selector::Vault(_)) || clear_staged {
            std::mem::take(&mut state.staged).into_values().collect()
        } else {
            Vec::new()
        };
        let earlier: Vec<Arc<DrainBarrier>> =
            state.draining.iter().filter(|barrier| selector.covers(barrier)).cloned().collect();
        let barrier = Arc::new(DrainBarrier {
            numbers: removed.iter().map(|generation| generation.number).collect(),
            handles: removed.iter().map(|generation| generation.handle.clone()).collect(),
            listed,
            done: Mutex::new(false),
            finished: Condvar::new(),
        });
        state.draining.push(Arc::clone(&barrier));
        drop(vaults);
        Ok(DetachDrain {
            registry: Arc::clone(self),
            vault,
            removed,
            staged_cleared,
            earlier,
            barrier,
            cancelled_calls,
            dropped_pinned_sessions,
        })
    }

    /// `index.list`: every generation the worker maps (active, superseded or installed for pins, and those a
    /// detach still unmaps) with its pins, rounds and files, and every staged file. `vault` narrows it.
    pub fn list(&self, body: &Value) -> Result<Value, Refusal> {
        let object = body_object(body, &["vault"])?;
        let only = match object.get("vault") {
            None => None,
            Some(vault) => Some(vault_name(Some(vault))?),
        };
        let vaults = self.vaults.lock().unwrap();
        let (mut generations, mut staged) = (Vec::new(), Vec::new());
        for (vault, state) in vaults.iter().filter(|(vault, _)| only.is_none_or(|only| only == vault.as_str())) {
            for generation in state.generations.values() {
                generations.push(generation.list_entry(state, state.active == Some(generation.number), false));
            }
            for barrier in &state.draining {
                for (entry, rounds) in &barrier.listed {
                    let mut entry = entry.clone();
                    entry["in_flight"] = json!(rounds.count());
                    generations.push(entry);
                }
            }
            for (sha256, file) in &state.staged {
                staged.push(json!({
                    "vault": vault,
                    "scope": hex16_word(file.scope),
                    "base": hex16_word(file.base),
                    "kind": file.kind.wire_word(),
                    "bytes": file.bytes,
                    "sha256": digest_word(sha256),
                }));
            }
        }
        Ok(json!({
            "generations": generations,
            "staged": staged,
            "mapped_bytes": self.account.used(),
            "map_bytes_at_most": self.settings.map_bytes_at_most,
            "page_cache_pages": self.settings.page_cache_pages,
        }))
    }

    /// A round of a session that follows `vault` (answer 19 A): it reads the vault's active generation,
    /// counted in flight until the returned value drops. A vault with no active generation is refused
    /// `no_active_generation` before the round's first token (answer 20 F).
    pub fn enter_round(&self, vault: &str) -> Result<RoundRead, Refusal> {
        let vaults = self.vaults.lock().unwrap();
        let generation = vaults
            .get(vault)
            .and_then(|state| state.active.map(|number| Arc::clone(&state.generations[&number])))
            .ok_or_else(|| {
                Refusal::with_body(json!({
                    "code": "no_active_generation",
                    "message": "no_active_generation",
                    "vault": vault,
                }))
            })?;
        if !generation.rounds.enter() {
            // Not reached: a detach takes a generation out of `active` before it closes it.
            return Err(Refusal::with_detail("index_detaching", "the active generation is being detached"));
        }
        Ok(RoundRead::entered(generation))
    }

    /// Pins generation `number` of `vault`, active or installed with `"activate": false`, for a session that
    /// names it (an evaluation or a recorded replay, answer 19 A); with `None`, the generation active now
    /// (`no_active_generation` when there is none).
    pub fn pin(&self, vault: &str, number: Option<u64>) -> Result<GenerationPin, Refusal> {
        let vaults = self.vaults.lock().unwrap();
        let state = vaults.get(vault);
        let Some(number) = number.or_else(|| state.and_then(|state| state.active)) else {
            return Err(Refusal::with_body(json!({
                "code": "no_active_generation",
                "message": "no_active_generation",
                "vault": vault,
            })));
        };
        let Some(generation) = state.and_then(|state| state.generations.get(&number)) else {
            let detaching = state.is_some_and(|state| {
                state.draining.iter().any(|barrier| barrier.numbers.contains(&number))
            });
            let code = if detaching { "index_detaching" } else { "unknown_index" };
            return Err(Refusal::with_body(json!({
                "code": code,
                "message": code,
                "vault": vault,
                "generation": number,
            })));
        };
        let cell = Arc::new(PinCell { generation: Mutex::new(Some(Arc::clone(generation))) });
        generation.pins.lock().unwrap().push(Arc::downgrade(&cell));
        Ok(GenerationPin { cell, vault: vault.to_owned(), number })
    }
}

/// One file of a request as it arrived: mapped by this request, or a descriptor checked and kept because the
/// vault held its digest when the request was checked (closed once the request is answered).
enum Arrival {
    Mapped(HeldFile),
    Held { _descriptor: File },
}

/// The check of a stage's entries under the vault lock, before any change: each entry agrees with the file the
/// vault holds now under its digest, or with the file an earlier entry of the request maps; an entry whose
/// digest was held at the pre-check and is gone now (a detach removed it meanwhile) is refused by name.
fn check_arrivals(state: Option<&VaultState>, entries: &[FileEntry], received: &[Arrival]) -> Result<(), Refusal> {
    let mut planned: BTreeMap<[u8; 32], &HeldFile> = BTreeMap::new();
    for (index, (entry, arrival)) in entries.iter().zip(received).enumerate() {
        let refused = |why: String| invalid_input(&format!("files[{index}]: {why}"));
        if let Some(existing) = state.and_then(|state| state.held(&entry.sha256)) {
            existing.admits(entry).map_err(refused)?;
        } else if let Some(first) = planned.get(&entry.sha256) {
            first.admits(entry).map_err(refused)?;
        } else {
            match arrival {
                Arrival::Mapped(file) => {
                    planned.insert(entry.sha256, file);
                }
                Arrival::Held { .. } => {
                    return Err(refused("the vault no longer holds this digest (a detach removed it while the \
                                        request was checked); send the request again".into()))
                }
            }
        }
    }
    Ok(())
}

/// The bytes of the entries a request maps afresh.
fn new_bytes(entries: &[FileEntry], held: &[bool]) -> Result<u64, Refusal> {
    entries
        .iter()
        .zip(held)
        .filter(|(entry, held)| entry.carry_fd && !**held)
        .try_fold(0_u64, |total, (entry, _)| total.checked_add(entry.bytes))
        .ok_or_else(|| invalid_input("the files named do not fit a 64-bit count of bytes"))
}

fn unknown_segment(index: usize, entry: &FileEntry, why: &str) -> Refusal {
    Refusal::with_detail(
        "unknown_segment",
        &format!("files[{index}] (sha256 {}, carry_fd false): {why}", digest_word(&entry.sha256)),
    )
}

/// `stale_generation`: an activating attach whose generation is below the active one (answer 20 E).
fn refuse_stale(state: &VaultState, vault: &str, number: u64, activate: bool) -> Result<(), Refusal> {
    match state.active {
        Some(active) if activate && number < active => Err(Refusal::with_body(json!({
            "code": "stale_generation",
            "message": "stale_generation",
            "vault": vault,
            "generation": number,
            "active_generation": active,
        }))),
        _ => Ok(()),
    }
}

/// An attach of a generation the vault has installed: the same files answer the same handle; with
/// `"activate": true` an inactive one above the active generation is promoted; nothing demotes.
fn retry_locked(
    state: &mut VaultState,
    vault: &str,
    number: u64,
    activate: bool,
    declared: &[u8; 32],
) -> Result<(Value, Option<Arc<AttachedGeneration>>), Refusal> {
    let installed = Arc::clone(&state.generations[&number]);
    if installed.index_digest != *declared {
        return Err(Refusal::with_body(json!({
            "code": "generation_conflict",
            "message": "generation_conflict",
            "vault": vault,
            "generation": number,
            "handle": installed.handle,
            "index_digest": digest_word(&installed.index_digest),
        })));
    }
    let replaced = if activate && state.active != Some(number) {
        refuse_stale(state, vault, number, activate)?;
        activate_locked(state, number)
    } else {
        None
    };
    let mut reply = json!({
        "handle": installed.handle,
        "vault": vault,
        "generation": number,
        "active": state.active == Some(number),
        "idempotent_retry": true,
        "format": FORMAT,
        "index_digest": digest_word(&installed.index_digest),
        "files_count": installed.files.len(),
        "kept_segments": installed.files.iter().map(|(entry, _)| digest_word(&entry.sha256)).collect::<Vec<_>>(),
        "mapped_segments": [],
        "mapped_bytes": installed.mapped_bytes(),
        "newly_mapped_bytes": 0,
    });
    let unmap = activation_fields(&mut reply, replaced);
    Ok((reply, unmap))
}

/// A handle no generation of any vault has: `ix-` and 12 lowercase hex digits.
fn new_handle(vaults: &BTreeMap<String, VaultState>) -> Result<String, Refusal> {
    loop {
        let handle = format!("ix-{}", &crate::nonce().map_err(|why| Refusal::with_detail("server_error", &why))?[..12]);
        let taken = vaults.values().any(|state| {
            state.generations.values().any(|generation| generation.handle == handle)
                || state.draining.iter().any(|barrier| barrier.handles.contains(&handle))
        });
        if !taken {
            return Ok(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(scope: u64, base: u64, kind: FileKind, bytes: u64, fill: u8) -> FileEntry {
        FileEntry { scope, base, kind, bytes, sha256: [fill; 32], carry_fd: true }
    }

    #[test]
    fn the_empty_attach_has_the_digest_of_answer_23() {
        assert_eq!(
            digest_word(&index_digest(&[])),
            "9bd27289287e1b1059379b31508821e4338cc7fdf7a0a05256783991f57735e7"
        );
        let mut input = ATTACH_DIGEST_DOMAIN.to_vec();
        input.extend_from_slice(&0_u64.to_le_bytes());
        assert_eq!(input.len(), 32);
        assert_eq!(index_digest(&[]), <[u8; 32]>::from(Sha256::digest(&input)));
    }

    #[test]
    fn the_digest_sorts_by_scope_base_and_kind_and_spells_each_file() {
        let files = [
            entry(0x14, 0, FileKind::Tail, 32831, 0x33),
            entry(0x0a, 0x4000, FileKind::Segment, 63168, 0x11),
            entry(0x0a, 0x4000, FileKind::Text, 32768, 0x22),
            entry(0x0a, 0, FileKind::Segment, 50560, 0x44),
        ];
        let mut input = ATTACH_DIGEST_DOMAIN.to_vec();
        input.extend_from_slice(&4_u64.to_le_bytes());
        for file in [&files[3], &files[1], &files[2], &files[0]] {
            input.extend_from_slice(&file.scope.to_le_bytes());
            input.extend_from_slice(&file.base.to_le_bytes());
            input.push(file.kind as u8);
            input.extend_from_slice(&file.bytes.to_le_bytes());
            input.extend_from_slice(&file.sha256);
        }
        assert_eq!(input.len(), 24 + 8 + 57 * 4);
        let digest = index_digest(&files);
        assert_eq!(digest, <[u8; 32]>::from(Sha256::digest(&input)));
        // The order of the list does not change the digest; the generation number is not an input.
        let mut reversed = files.to_vec();
        reversed.reverse();
        assert_eq!(index_digest(&reversed), digest);
        // Computed independently with Python's hashlib over the same 260 bytes.
        assert_eq!(digest_word(&digest), "6291d96dcd05941ffb0810427d1086acd6665acf94cd31db9f0e8d1e3072c8ed");
    }

    #[test]
    fn scope_base_and_digests_take_lowercase_hex_of_their_length_only() {
        assert_eq!(parse_hex16(&json!("000000000000000a")), Some(10));
        assert_eq!(parse_hex16(&json!("ffffffffffffffff")), Some(u64::MAX));
        for bad in [json!("000000000000000A"), json!("00000000000000a"), json!("0x0000000000000a"),
                    json!(10), json!("000000000000000a0"), json!(" 00000000000000a"), json!(null)] {
            assert_eq!(parse_hex16(&bad), None, "{bad}");
        }
        let digest = "9bd27289287e1b1059379b31508821e4338cc7fdf7a0a05256783991f57735e7";
        assert_eq!(digest_word(&parse_digest(digest).unwrap()), digest);
        assert!(parse_digest(&digest.to_uppercase()).is_none());
        assert!(parse_digest(&digest[1..]).is_none());
        assert!(parse_digest(&format!("sha256:{digest}")).is_none());
        assert_eq!(hex16_word(10), "000000000000000a");
    }

    fn wire_entry(kind: &str) -> Value {
        json!({"scope": "0000000000000007", "base": "0000000000000000", "kind": kind, "bytes": 16384,
               "sha256": "9bd27289287e1b1059379b31508821e4338cc7fdf7a0a05256783991f57735e7", "carry_fd": true})
    }

    fn code(refusal: Refusal) -> String {
        refusal.body["code"].as_str().unwrap().to_owned()
    }

    #[test]
    fn file_lists_refuse_kind_four_duplicates_zero_bytes_and_unknown_keys() {
        let parsed = parse_files(Some(&json!([wire_entry("segment"), wire_entry("text"), wire_entry("tail")])),
                                 FileList::Attach).unwrap();
        assert_eq!(parsed.iter().map(|e| e.kind as u8).collect::<Vec<_>>(), [1, 2, 3]);
        for kind in [json!("packed"), json!(4), json!("Segment"), json!("")] {
            let mut item = wire_entry("segment");
            item["kind"] = kind.clone();
            let refusal = parse_files(Some(&json!([item])), FileList::Attach).err().unwrap();
            assert_eq!(code(refusal), "invalid_input", "{kind}");
        }
        let duplicate = parse_files(Some(&json!([wire_entry("text"), wire_entry("text")])), FileList::Attach);
        assert_eq!(code(duplicate.err().unwrap()), "invalid_input");
        let mut empty = wire_entry("tail");
        empty["bytes"] = json!(0);
        assert_eq!(code(parse_files(Some(&json!([empty])), FileList::Attach).err().unwrap()), "invalid_input");
        let mut extra = wire_entry("tail");
        extra["role"] = json!("segment");
        assert_eq!(code(parse_files(Some(&json!([extra])), FileList::Attach).err().unwrap()), "invalid_request");
        let mut missing = wire_entry("tail");
        missing.as_object_mut().unwrap().remove("carry_fd");
        assert_eq!(code(parse_files(Some(&json!([missing.clone()])), FileList::Attach).err().unwrap()),
                   "invalid_request");
        // A staged file carries its descriptor: carry_fd may be left out or true, never false.
        assert!(parse_files(Some(&json!([missing])), FileList::Stage).unwrap()[0].carry_fd);
        let mut not_carried = wire_entry("tail");
        not_carried["carry_fd"] = json!(false);
        assert_eq!(code(parse_files(Some(&json!([not_carried])), FileList::Stage).err().unwrap()),
                   "invalid_request");
        let mut upper = wire_entry("tail");
        upper["scope"] = json!("000000000000000A");
        assert_eq!(code(parse_files(Some(&json!([upper])), FileList::Attach).err().unwrap()), "invalid_input");
        assert_eq!(code(parse_files(None, FileList::Attach).err().unwrap()), "invalid_request");
        assert!(parse_files(Some(&json!([])), FileList::Attach).unwrap().is_empty());
    }

    #[test]
    fn scopes_of_a_binding_are_a_non_empty_list_of_distinct_hex16() {
        assert_eq!(parse_scopes(Some(&json!(["000000000000000a", "0000000000000014"]))).unwrap(), [10, 20]);
        assert_eq!(code(parse_scopes(None).err().unwrap()), "invalid_request");
        assert_eq!(code(parse_scopes(Some(&json!("all"))).err().unwrap()), "invalid_request");
        assert_eq!(code(parse_scopes(Some(&json!([]))).err().unwrap()), "invalid_input");
        assert_eq!(code(parse_scopes(Some(&json!([10]))).err().unwrap()), "invalid_input");
        assert_eq!(code(parse_scopes(Some(&json!(["000000000000000a", "000000000000000a"]))).err().unwrap()),
                   "invalid_input");
    }

    #[test]
    fn index_settings_take_two_optional_keys() {
        assert_eq!(IndexSettings::from_config(&json!({})).unwrap(), IndexSettings::default());
        assert_eq!(IndexSettings::default().page_cache_pages, 4096);
        let set = IndexSettings::from_config(&json!({"page_cache_pages": 1024, "map_bytes_at_most": 1 << 30}))
            .unwrap();
        assert_eq!((set.page_cache_pages, set.map_bytes_at_most), (1024, Some(1 << 30)));
        assert_eq!(IndexSettings::from_config(&json!({"map_bytes_at_most": null})).unwrap().map_bytes_at_most, None);
        for bad in [json!({"page_cache_pages": 0}), json!({"page_cache_pages": -1}), json!({"cache": 1}),
                    json!({"map_bytes_at_most": "1"}), json!([])] {
            assert!(IndexSettings::from_config(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_capability_names_the_four_ops_sixty_four_descriptors_and_the_codecs_of_this_build() {
        let capability = capability();
        assert_eq!(capability["ops"], json!(["index.stage", "index.attach", "index.detach", "index.list"]));
        assert_eq!(capability["max_fds_per_frame"], 64);
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        assert_eq!(capability["packed_text_codecs"], json!([0, 1, 2]));
        #[cfg(not(all(feature = "index-zstd", target_os = "linux")))]
        assert_eq!(capability["packed_text_codecs"], json!([0, 1]));
        assert!(carries_index_files("index.stage") && carries_index_files("index.attach"));
        assert!(!carries_index_files("index.detach") && !carries_index_files("model.load"));
    }

    /// A private directory for the regions of a test (Darwin builds them as files there).
    struct RegionDir(std::path::PathBuf);

    impl RegionDir {
        fn new(tag: &str) -> Self {
            use std::os::unix::fs::DirBuilderExt;
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let unique = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("neon-index-wire-{}-{tag}-{unique}", std::process::id()));
            std::fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(path)
        }

        fn sealed(&self, bytes: &[u8]) -> File {
            transport::readonly_region(&self.0, bytes).unwrap()
        }
    }

    impl Drop for RegionDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Vector C of the layout page, the tail of one scope, moved to `scope` (a tail's header has no digest).
    fn tail_of(scope: u64) -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/onix/layout_20261224/vec_c_tail.onixtail");
        let mut bytes = std::fs::read(path).unwrap();
        bytes[16..24].copy_from_slice(&scope.to_le_bytes());
        bytes
    }

    fn sha(bytes: &[u8]) -> String {
        digest_word(&Sha256::digest(bytes).into())
    }

    fn tail_entry(scope: u64, bytes: &[u8], carry_fd: bool) -> Value {
        json!({"scope": hex16_word(scope), "base": "0000000000000000", "kind": "tail", "bytes": bytes.len(),
               "sha256": sha(bytes), "carry_fd": carry_fd})
    }

    fn digest_of(files: &[Value]) -> String {
        digest_word(&index_digest(&parse_files(Some(&json!(files)), FileList::Attach).unwrap()))
    }

    /// Attaches generation `number` of `vault` holding the tails of `scopes`, every file carried.
    fn attach_tails(registry: &IndexRegistry, dir: &RegionDir, vault: &str, number: u64, activate: bool,
                    scopes: &[u64]) -> Result<Value, Refusal> {
        let tails: Vec<Vec<u8>> = scopes.iter().map(|&scope| tail_of(scope)).collect();
        let files: Vec<Value> = scopes.iter().zip(&tails).map(|(&scope, bytes)| tail_entry(scope, bytes, true)).collect();
        let body = json!({"vault": vault, "generation": number, "activate": activate, "format": FORMAT,
                          "index_digest": digest_of(&files), "files": files});
        registry.attach(&body, tails.iter().map(|bytes| dir.sealed(bytes)).collect())
    }

    fn finish_on_a_thread(drain: DetachDrain) -> std::sync::mpsc::Receiver<Value> {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(drain.finish()).unwrap());
        receiver
    }

    fn still_waiting(receiver: &std::sync::mpsc::Receiver<Value>) -> bool {
        receiver.recv_timeout(std::time::Duration::from_millis(150)).is_err()
    }

    #[test]
    fn a_following_round_reads_the_active_generation_and_a_vault_without_one_is_refused() {
        let (registry, dir) = (IndexRegistry::new(IndexSettings::default()), RegionDir::new("follow"));
        assert_eq!(code(registry.enter_round("v").err().unwrap()), "no_active_generation");
        assert_eq!(code(registry.pin("v", None).err().unwrap()), "no_active_generation");
        attach_tails(&registry, &dir, "v", 3, false, &[7]).unwrap();
        // Installed for pins only: still no active generation.
        assert_eq!(code(registry.enter_round("v").err().unwrap()), "no_active_generation");
        attach_tails(&registry, &dir, "v", 4, true, &[7, 8]).unwrap();
        let round = registry.enter_round("v").unwrap();
        assert_eq!((round.number(), round.max_stride(&[7, 8]), round.cancelled()), (4, 1, false));
        assert_eq!(round.generation().scopes(), [7, 8]);
        let listed = registry.list(&json!({})).unwrap();
        let active = listed["generations"].as_array().unwrap().iter().find(|g| g["generation"] == 4).unwrap();
        assert_eq!((active["active"].clone(), active["in_flight"].clone()), (json!(true), json!(1)));
        drop(round);
        let drain = registry.detach(&json!({"vault": "v"})).unwrap();
        assert!(!drain.must_wait());
        let reply = drain.finish();
        assert_eq!(reply["unmapped_handles"].as_array().unwrap().len(), 2);
        assert_eq!(code(registry.enter_round("v").err().unwrap()), "no_active_generation");
        assert_eq!(registry.mapped_bytes(), 0);
    }

    #[test]
    fn a_detach_waits_for_the_running_round_starts_no_new_one_and_unmaps_before_it_answers() {
        let (registry, dir) = (IndexRegistry::new(IndexSettings::default()), RegionDir::new("drain"));
        attach_tails(&registry, &dir, "v", 1, true, &[7]).unwrap();
        let round = registry.enter_round("v").unwrap();
        let drain = registry.detach(&json!({"vault": "v"})).unwrap();
        assert!(drain.must_wait());
        // Accepted: no new round starts on the detached generation.
        assert_eq!(code(registry.enter_round("v").err().unwrap()), "no_active_generation");
        let listed = registry.list(&json!({"vault": "v"})).unwrap();
        assert_eq!(listed["generations"][0]["detaching"], true);
        assert_eq!(listed["generations"][0]["in_flight"], 1);
        let reply = finish_on_a_thread(drain);
        assert!(still_waiting(&reply));
        assert!(registry.mapped_bytes() > 0);
        drop(round);
        let reply = reply.recv().unwrap();
        assert_eq!(reply["detached"], true);
        assert_eq!(reply["cancelled_calls"], 0);
        assert_eq!(reply["unmapped_segments"], json!([sha(&tail_of(7))]));
        assert_eq!(reply["unmapped_bytes"], json!(tail_of(7).len()));
        assert_eq!(registry.mapped_bytes(), 0);
        assert_eq!(registry.list(&json!({})).unwrap()["generations"], json!([]));
    }

    #[test]
    fn a_pinned_generation_is_busy_without_force_and_force_ends_the_pin_by_name() {
        let (registry, dir) = (IndexRegistry::new(IndexSettings::default()), RegionDir::new("pin"));
        let attached = attach_tails(&registry, &dir, "v", 40, false, &[7]).unwrap();
        let handle = attached["handle"].as_str().unwrap().to_owned();
        assert_eq!(code(registry.pin("v", Some(41)).err().unwrap()), "unknown_index");
        let pin = registry.pin("v", Some(40)).unwrap();
        let busy = registry.detach(&json!({"handle": handle})).err().unwrap();
        assert_eq!(busy.body, json!({"code": "index_busy", "message": "index_busy", "handle": handle, "vault": "v",
                                     "generation": 40, "pinned_sessions": 1, "in_flight": 0}));
        let round = pin.enter_round().unwrap();
        assert_eq!((round.number(), pin.max_stride(&[7]).unwrap()), (40, 1));
        let drain = registry.detach(&json!({"handle": handle, "force": true})).unwrap();
        assert!(round.cancelled());
        assert!(drain.must_wait());
        assert_eq!(code(pin.enter_round().err().unwrap()), "index_detached");
        assert_eq!(code(pin.max_stride(&[7]).err().unwrap()), "index_detached");
        assert_eq!(code(registry.pin("v", Some(40)).err().unwrap()), "index_detaching");
        let reply = finish_on_a_thread(drain);
        assert!(still_waiting(&reply));
        drop(round);
        let reply = reply.recv().unwrap();
        assert_eq!((reply["cancelled_calls"].clone(), reply["dropped_pinned_sessions"].clone()), (json!(1), json!(1)));
        assert_eq!(reply["unmapped_handles"], json!([handle]));
        assert_eq!(code(pin.enter_round().err().unwrap()), "index_detached");
        assert_eq!(registry.mapped_bytes(), 0);
    }

    #[test]
    fn an_activation_unmaps_the_previous_generation_unless_a_round_or_a_pin_holds_it() {
        let (registry, dir) = (IndexRegistry::new(IndexSettings::default()), RegionDir::new("replace"));
        let first = attach_tails(&registry, &dir, "v", 1, true, &[7]).unwrap();
        let round = registry.enter_round("v").unwrap();
        let second = attach_tails(&registry, &dir, "v", 2, true, &[8]).unwrap();
        assert_eq!(second["replaced_handle"], first["handle"]);
        assert_eq!((second["previous_unmapped"].clone(), second["previous_in_flight"].clone(),
                    second["previous_sessions"].clone()), (json!(false), json!(1), json!(0)));
        drop(round);
        assert_eq!(registry.pin("v", None).unwrap().number(), 2);
        let pin = registry.pin("v", Some(2)).unwrap();
        let third = attach_tails(&registry, &dir, "v", 3, true, &[9]).unwrap();
        assert_eq!((third["previous_unmapped"].clone(), third["previous_sessions"].clone()), (json!(false), json!(1)));
        drop(pin);
        let fourth = attach_tails(&registry, &dir, "v", 4, true, &[7, 9]).unwrap();
        assert_eq!(fourth["replaced_handle"], third["handle"]);
        assert_eq!(fourth["previous_unmapped"], true);
        // Superseded generation 1 still maps tail 7 and generation 3 mapped tail 9: both are kept, one mapping
        // a digest.
        assert_eq!(fourth["kept_segments"], json!([sha(&tail_of(7)), sha(&tail_of(9))]));
        assert_eq!(fourth["newly_mapped_bytes"], 0);
        let listed = registry.list(&json!({})).unwrap();
        let numbers: Vec<(u64, bool)> = listed["generations"].as_array().unwrap().iter()
            .map(|g| (g["generation"].as_u64().unwrap(), g["active"].as_bool().unwrap())).collect();
        assert_eq!(numbers, [(1, false), (2, false), (4, true)]);
        let reply = registry.detach(&json!({"vault": "v", "before_generation": 4})).unwrap().finish();
        assert_eq!(reply["unmapped_handles"], json!([first["handle"], second["handle"]]));
        // Tail 7 of generation 1 is generation 4's too: it stays mapped.
        assert_eq!(reply["unmapped_segments"], json!([sha(&tail_of(8))]));
        assert_eq!(registry.mapped_bytes(), (tail_of(7).len() + tail_of(9).len()) as u64);
    }

    #[test]
    fn a_later_vault_detach_waits_for_an_earlier_one_that_still_drains() {
        let (registry, dir) = (IndexRegistry::new(IndexSettings::default()), RegionDir::new("barrier"));
        let first = attach_tails(&registry, &dir, "v", 1, true, &[7]).unwrap();
        let round = registry.enter_round("v").unwrap();
        let earlier = registry.detach(&json!({"handle": first["handle"]})).unwrap();
        assert!(earlier.must_wait());
        let later = registry.detach(&json!({"vault": "v"})).unwrap();
        assert!(later.must_wait());
        let later = finish_on_a_thread(later);
        let earlier = finish_on_a_thread(earlier);
        assert!(still_waiting(&later));
        drop(round);
        assert_eq!(earlier.recv().unwrap()["unmapped_handles"], json!([first["handle"]]));
        assert_eq!(later.recv().unwrap()["unmapped_handles"], json!([]));
        assert_eq!(code(registry.detach(&json!({"vault": "v"})).err().unwrap()), "unknown_index");
    }

    #[test]
    fn the_map_budget_refuses_by_name_and_is_given_back_at_the_unmap() {
        let settings = IndexSettings { page_cache_pages: 16, map_bytes_at_most: Some(40_000) };
        let (registry, dir) = (IndexRegistry::new(settings), RegionDir::new("budget"));
        let (seven, eight) = (tail_of(7), tail_of(8));
        let stage = |bytes: &[u8], scope: u64| {
            let mut entry = tail_entry(scope, bytes, true);
            entry.as_object_mut().unwrap().remove("carry_fd");
            registry.stage(&json!({"vault": "v", "files": [entry]}), vec![dir.sealed(bytes)])
        };
        let staged = stage(&seven, 7).unwrap();
        assert_eq!(staged["staged_segments"], json!([sha(&seven)]));
        assert_eq!(staged["staged_total_bytes"], json!(seven.len()));
        // The same digest again is taken as it is: nothing more is mapped.
        let again = stage(&seven, 7).unwrap();
        assert_eq!((again["already_held_segments"].clone(), again["mapped_bytes"].clone()), (json!([sha(&seven)]), json!(0)));
        let refused = stage(&eight, 8).err().unwrap();
        assert_eq!(refused.body, json!({"code": "insufficient_memory", "message": "insufficient_memory",
                                        "asked": eight.len(), "free": 40_000 - seven.len(), "budget": 40_000,
                                        "used": seven.len()}));
        assert_eq!(registry.mapped_bytes(), seven.len() as u64);
        let reply = registry.detach(&json!({"vault": "v"})).unwrap().finish();
        assert_eq!(reply["unmapped_segments"], json!([sha(&seven)]));
        assert_eq!(registry.mapped_bytes(), 0);
        stage(&eight, 8).unwrap();
    }
}

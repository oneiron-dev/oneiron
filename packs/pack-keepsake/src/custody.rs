//! Custody rules, direct-only identity checks, file verification, and exact-place lookup for
//! `pack-keepsake`.

mod copies;
mod decisions;

use crate::declaration::{declaration, kind_draft, kind_kept};
use crate::forms::{
    CopyTaken, FileMeta, ListReply, Made, PlaceArgs, ProposalArgs, ReadReply, Reply, ReplyState,
    Summary, SummaryState, WhichArgs,
};
use crate::{PARENTS_YES_REQUIRED, REQUEST_ID_PURPOSE, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::MODEL_NAME_BYTES;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    SettingsInForce, read_input,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Exact required filename for the kept GGUF v3 model artifact.
pub const MODEL_FILE_NAME: &str = "model.gguf";

/// Maximum accepted byte length of a keepsake display name.
pub const MAX_NAME_BYTES: usize = MODEL_NAME_BYTES;

/// Maximum number of named parents on one keepsake proposal.
pub const MAX_PARENTS: usize = 1024;

/// Row key for a pending draft in `keepsake.draft`.
pub fn draft_key(id: Id) -> RowKey {
    RowKey::by_id(kinds::DRAFT, id)
}

/// Row key for a kept record in `keepsake.kept`.
pub fn kept_key(id: Id) -> RowKey {
    RowKey::by_id(kinds::KEPT, id)
}

/// Exact-place lookup and verified blob read of a kept model for future talk work.
///
/// Looks up `RowKey::by_id(Name::new("keepsake.kept"), id)` through `core.memory().read_row`,
/// requires exact `cx.place` equality and complete non-gone parent lineage via
/// `core.memory().sources_seen`, reads the pinned blob via `core.read_blob`, and verifies exact
/// byte length, plain BLAKE3 digest, and little-endian GGUF v3 header.
pub fn read_kept_bytes(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    id: Id,
) -> Result<Vec<u8>, Refusal> {
    let key = kept_key(id);
    let (_row, record) = read_visible_kept(cx, view, core, id)
        .ok_or_else(|| unavailable("keepsake is unavailable at this place"))?;
    let expected_hash = BlobHash(record.file.hash);
    let bytes = core
        .read_blob(
            view,
            &key,
            &expected_hash,
            ByteRange {
                from: 0,
                len: record.file.size,
            },
        )
        .map_err(|_| unavailable("keepsake file bytes are unavailable"))?;
    validate_file_bytes(&record.file.name, expected_hash, record.file.size, &bytes)?;
    Ok(bytes)
}

/// Checks whether `bytes` starts with a valid little-endian GGUF v3 header (`b"GGUF"` + LE `3u32`).
pub fn is_valid_gguf_v3(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && &bytes[..4] == b"GGUF"
        && u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) == 3
}

/// Compiled body for the `keepsake` pack.
pub struct KeepsakeBody {
    declaration: Declaration,
}

impl KeepsakeBody {
    pub fn new() -> Self {
        Self {
            declaration: declaration(),
        }
    }
}

impl Default for KeepsakeBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for KeepsakeBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| invalid("unknown keepsake verb"))?;
        let frame = read_input(verb, &cx.place, input)?;
        if name == &verbs::LIST {
            list(cx, view, &frame.args, core)
        } else if name == &verbs::READ {
            read(cx, view, &frame.args, core)
        } else if name == &verbs::PROPOSE {
            propose(cx, view, &frame.args, core)
        } else if name == &verbs::YES || name == &verbs::NO {
            decisions::decide(cx, view, &frame.args, core, name == &verbs::YES)
        } else if name == &verbs::PARENT_COPY || name == &verbs::COPY {
            copies::release(cx, view, &frame.args, core, name == &verbs::PARENT_COPY)
        } else {
            Err(invalid("unknown keepsake verb"))
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Gate-proved decision recorded by one named parent (stores Gate act id, never a keepsake signature).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ParentDecision {
    pub parent: Id,
    pub act: Id,
    pub at: Moment,
    pub yes: bool,
    pub words: String,
}

/// Stored facts of the pinned model file (never inline weights).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredFile {
    pub name: String,
    #[serde(with = "core_pack_api::rows::form::bytes32")]
    pub hash: [u8; 32],
    pub size: u64,
}

impl StoredFile {
    fn to_meta(&self) -> FileMeta {
        FileMeta {
            name: self.name.clone(),
            hash: BlobHash(self.hash),
            size: self.size,
        }
    }
}

/// Stored row in `keepsake.draft` (local-only pending proposal).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DraftRow {
    pub id: Id,
    pub name: String,
    pub parents: Vec<Id>,
    pub place: Place,
    #[serde(with = "core_pack_api::rows::form::bytes32")]
    pub corpus_hash: [u8; 32],
    pub items: u64,
    pub keeper: Id,
    pub proposed_at: Moment,
    pub file: StoredFile,
    pub decisions: Vec<ParentDecision>,
    pub words: String,
}

impl DraftRow {
    fn is_well_formed(&self, expected_id: Id, expected_place: Place) -> bool {
        self.id == expected_id
            && self.place == expected_place
            && validate_name(&self.name).is_ok()
            && parents_are_canonical(&self.parents)
            && self.items > 0
            && self.file.name == MODEL_FILE_NAME
            && self.file.size > 0
            && decisions::valid_agreements(&self.parents, &self.decisions, &self.words)
            && self.decisions.len() < self.parents.len()
    }

    fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            name: self.name.clone(),
            parents: self.parents.clone(),
            place: self.place,
            date: self.proposed_at,
            made: Made {
                outside: self.keeper,
            },
            size: self.file.size,
            state: SummaryState::Proposed,
        }
    }

    fn to_read_reply(self) -> ReadReply {
        let summary = self.summary();
        let (decisions, agreed, words) = decisions::project(&self.parents, self.decisions);
        ReadReply {
            summary,
            corpus_hash: BlobHash(self.corpus_hash),
            items: self.items,
            keeper: self.keeper,
            proposed_at: self.proposed_at,
            kept_at: None,
            file: self.file.to_meta(),
            agreed,
            words,
            settings_at_keep: None,
            decisions,
            copies: Vec::new(),
        }
    }

    /// Promotes a pending draft into an immutable `KeptRow` only when every parent has agreed.
    fn promote(self, cx: &ActContext) -> Result<KeptRow, Refusal> {
        if self.decisions.len() != self.parents.len() {
            return Err(unavailable("keepsake consent set is incomplete"));
        }
        let kept = KeptRow {
            id: self.id,
            name: self.name,
            parents: self.parents,
            place: self.place,
            corpus_hash: self.corpus_hash,
            items: self.items,
            keeper: self.keeper,
            proposed_at: self.proposed_at,
            kept_at: cx.at,
            file: self.file,
            decisions: self.decisions,
            words: self.words,
            settings_at_keep: settings_at_keep(cx),
        };
        if !kept.is_well_formed(kept.id, kept.place) {
            return Err(unavailable("keepsake consent set is incomplete"));
        }
        Ok(kept)
    }
}

/// Stored row in `keepsake.kept` (travelling, write-once).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptRow {
    pub id: Id,
    pub name: String,
    pub parents: Vec<Id>,
    pub place: Place,
    #[serde(with = "core_pack_api::rows::form::bytes32")]
    pub corpus_hash: [u8; 32],
    pub items: u64,
    pub keeper: Id,
    pub proposed_at: Moment,
    pub kept_at: Moment,
    pub file: StoredFile,
    pub decisions: Vec<ParentDecision>,
    pub words: String,
    pub settings_at_keep: SettingsInForce,
}

impl KeptRow {
    fn is_well_formed(&self, expected_id: Id, expected_place: Place) -> bool {
        self.id == expected_id
            && self.place == expected_place
            && validate_name(&self.name).is_ok()
            && parents_are_canonical(&self.parents)
            && self.items > 0
            && self.file.name == MODEL_FILE_NAME
            && self.file.size > 0
            && decisions::valid_agreements(&self.parents, &self.decisions, &self.words)
            && (self.decisions.is_empty() || self.decisions.len() == self.parents.len())
    }

    fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            name: self.name.clone(),
            parents: self.parents.clone(),
            place: self.place,
            date: self.kept_at,
            made: Made {
                outside: self.keeper,
            },
            size: self.file.size,
            state: SummaryState::Kept,
        }
    }

    fn to_read_reply(
        mut self,
        view: &dyn View,
        core: &dyn CoreCalls,
        current: Option<(Id, CopyTaken)>,
    ) -> ReadReply {
        let summary = self.summary();
        decisions::join_parts(&mut self, view, core);
        let (decisions, agreed, words) = decisions::project(&self.parents, self.decisions);
        ReadReply {
            summary,
            corpus_hash: BlobHash(self.corpus_hash),
            items: self.items,
            keeper: self.keeper,
            proposed_at: self.proposed_at,
            kept_at: Some(self.kept_at),
            file: self.file.to_meta(),
            agreed,
            words,
            settings_at_keep: Some(self.settings_at_keep),
            decisions,
            copies: copies::history(view, self.id, self.place, current),
        }
    }
}

/// Proof-carrying authenticated direct person caller (never forwarded, nested, proxied, or non-person).
#[derive(Clone, Copy, Debug)]
struct DirectPerson {
    id: Id,
    writer: Writer,
}

fn direct_person(cx: &ActContext, core: &dyn CoreCalls) -> Result<DirectPerson, Refusal> {
    if core.called_by_a_body() {
        return Err(unavailable("keepsake verbs require a direct call"));
    }
    if cx.for_whom != cx.actor {
        return Err(unavailable(
            "keepsake verbs require acting directly for self",
        ));
    }
    let Some(id) = cx.actor.person_id() else {
        return Err(unavailable(
            "keepsake verbs require an authenticated person",
        ));
    };
    let Some(writer) = core.memory().writer() else {
        return Err(unavailable("keepsake verbs require a proved person writer"));
    };
    if writer.id != id || !matches!(writer.class, WriterClass::Human | WriterClass::Agent) {
        return Err(unavailable(
            "keepsake verbs require a human or agent person",
        ));
    }
    Ok(DirectPerson { id, writer })
}

/// Pure validated proposal terms ready for persistence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValidatedProposal {
    pub name: String,
    pub parents: Vec<Id>,
    pub corpus_hash: BlobHash,
    pub items: u64,
    pub file: StoredFile,
}

pub(crate) fn validate_proposal(args: &ProposalArgs) -> Result<ValidatedProposal, Refusal> {
    validate_name(&args.name)?;
    let parents = canonical_parents(&args.parents)?;
    if args.items == 0 {
        return Err(invalid("items must be greater than zero"));
    }
    validate_file_bytes(
        &args.file.name,
        args.file.hash,
        args.file.size,
        &args.file.bytes,
    )?;
    Ok(ValidatedProposal {
        name: args.name.clone(),
        parents,
        corpus_hash: args.corpus_hash,
        items: args.items,
        file: StoredFile {
            name: args.file.name.clone(),
            hash: args.file.hash.0,
            size: args.file.size,
        },
    })
}

pub(crate) fn validate_name(name: &str) -> Result<(), Refusal> {
    if name.trim().is_empty() || name.len() > MAX_NAME_BYTES || name.bytes().any(|b| b == 0) {
        return Err(invalid("keepsake name must be non-blank and within bounds"));
    }
    Ok(())
}

pub(crate) fn canonical_parents(parents: &[Id]) -> Result<Vec<Id>, Refusal> {
    if parents.is_empty() || parents.len() > MAX_PARENTS {
        return Err(invalid("parents must be non-empty and within bounds"));
    }
    let mut sorted = parents.to_vec();
    sorted.sort_by_key(|p| p.to_stored());
    if sorted.windows(2).any(|w| w[0] == w[1]) {
        return Err(invalid("parents must be distinct"));
    }
    Ok(sorted)
}

pub(crate) fn validate_file_bytes(
    file_name: &str,
    expected_hash: BlobHash,
    expected_size: u64,
    bytes: &[u8],
) -> Result<(), Refusal> {
    if file_name != MODEL_FILE_NAME {
        return Err(invalid("model file name must be model.gguf"));
    }
    if expected_size == 0 || bytes.is_empty() {
        return Err(invalid("model file must be non-empty"));
    }
    if bytes.len() as u64 != expected_size {
        return Err(invalid("model file size does not match bytes"));
    }
    if BlobHash::of(bytes) != expected_hash {
        return Err(invalid("model file digest does not match bytes"));
    }
    if !is_valid_gguf_v3(bytes) {
        return Err(invalid(
            "model file must start with a little-endian GGUF v3 header",
        ));
    }
    Ok(())
}

fn parents_are_canonical(parents: &[Id]) -> bool {
    !parents.is_empty()
        && parents.len() <= MAX_PARENTS
        && parents
            .windows(2)
            .all(|w| w[0].to_stored() < w[1].to_stored())
}

fn parents_yes_required(cx: &ActContext) -> bool {
    matches!(
        cx.settings.get(&PARENTS_YES_REQUIRED),
        Some(Value::Bool(true))
    )
}

// Copy policy is live at release, not a term of keeping the model.
fn settings_at_keep(cx: &ActContext) -> SettingsInForce {
    let mut settings = cx.settings.clone();
    settings.remove(&crate::NO_PARENT_COPY);
    settings
}

/// Derives an opaque `keepsake.request_id` from fresh act entropy plus all canonical frozen terms.
pub(crate) fn derive_request_id(
    random: &[u8; 32],
    proposal: &ValidatedProposal,
    place: &Place,
    proposer: Id,
    at: Moment,
) -> Id {
    let place_bytes = postcard::to_allocvec(place).expect("place encodes");
    let items_le = proposal.items.to_le_bytes();
    let proposer_stored = proposer.to_stored();
    let at_le = at.0.to_le_bytes();
    let size_le = proposal.file.size.to_le_bytes();
    let parent_count_le = (proposal.parents.len() as u64).to_le_bytes();
    let parent_stored: Vec<[u8; 33]> = proposal.parents.iter().map(Id::to_stored).collect();

    let mut parts: Vec<&[u8]> = Vec::with_capacity(11 + parent_stored.len());
    parts.push(random.as_slice());
    parts.push(proposal.name.as_bytes());
    parts.push(&place_bytes);
    parts.push(&proposal.corpus_hash.0);
    parts.push(&items_le);
    parts.push(&proposer_stored);
    parts.push(&at_le);
    parts.push(proposal.file.name.as_bytes());
    parts.push(&proposal.file.hash);
    parts.push(&size_le);
    parts.push(&parent_count_le);
    for stored in &parent_stored {
        parts.push(stored.as_slice());
    }
    Id::of(REQUEST_ID_PURPOSE, &parts)
}

fn verify_person_row(
    view: &dyn View,
    core: &dyn CoreCalls,
    person: Id,
    require_standing_in: bool,
) -> Result<(RowKey, Id), Refusal> {
    let key = RowKey::by_id(TABLE_ENTITY, person);
    let Some(row) = core.memory().read_row(view, &key) else {
        return Err(unavailable("named parent is unavailable"));
    };
    if row.kind != kinds::PERSON {
        return Err(unavailable("named parent is unavailable"));
    }
    let Some(body) = row.read::<EntityBody>() else {
        return Err(unavailable("named parent is unavailable"));
    };
    if body.kind != kinds::PERSON {
        return Err(unavailable("named parent is unavailable"));
    }
    let valid_kind = matches!(
        body.fields.get("kind").map(String::as_str),
        Some("human" | "agent")
    );
    if !valid_kind {
        return Err(unavailable("named parent is unavailable"));
    }
    if require_standing_in && body.fields.get("standing").map(String::as_str) != Some("in") {
        return Err(unavailable("named parent is unavailable"));
    }
    Ok((key, row.version()))
}

fn sources_complete(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    expected_parents: usize,
) -> bool {
    let Some(seen) = core.memory().sources_seen(view, key) else {
        return false;
    };
    seen.gone == 0 && seen.shown.checked_add(seen.withheld) == Some(expected_parents)
}

fn read_own_table_row(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Option<Row> {
    view.get(key).or_else(|| core.memory().read_row(view, key))
}

fn read_visible_draft(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    id: Id,
) -> Option<(Row, DraftRow)> {
    let key = draft_key(id);
    let row = read_own_table_row(view, core, &key)?;
    if row.kind != kinds::DRAFT || row.place != cx.place {
        return None;
    }
    let record: DraftRow = row.read_in_form().ok()?;
    if !record.is_well_formed(id, cx.place) {
        return None;
    }
    if !sources_complete(view, core, &key, record.parents.len()) {
        return None;
    }
    Some((row, record))
}

fn read_visible_kept(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    id: Id,
) -> Option<(Row, KeptRow)> {
    let key = kept_key(id);
    let row = read_own_table_row(view, core, &key)?;
    if row.kind != kinds::KEPT || row.place != cx.place {
        return None;
    }
    let record: KeptRow = row.read_in_form().ok()?;
    if !record.is_well_formed(id, cx.place) {
        return None;
    }
    if !sources_complete(view, core, &key, record.parents.len()) {
        return None;
    }
    Some((row, record))
}

fn list(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let _args: PlaceArgs = decode_strict(args_bytes)?;
    let _caller = direct_person(cx, core)?;

    let mut by_id: BTreeMap<Id, Summary> = BTreeMap::new();

    for (raw_key, row) in view.scan(&kinds::KEPT, b"") {
        if row.kind != kinds::KEPT || row.place != cx.place {
            continue;
        }
        let Some(id) = Id::from_stored(&raw_key) else {
            continue;
        };
        let key = RowKey::new(kinds::KEPT, raw_key);
        if key != kept_key(id) {
            continue;
        }
        let Ok(record) = row.read_in_form::<KeptRow>() else {
            continue;
        };
        if !record.is_well_formed(id, cx.place) {
            continue;
        }
        if !sources_complete(view, core, &key, record.parents.len()) {
            continue;
        }
        by_id.insert(id, record.summary());
    }

    for (raw_key, row) in view.scan(&kinds::DRAFT, b"") {
        if row.kind != kinds::DRAFT || row.place != cx.place {
            continue;
        }
        let Some(id) = Id::from_stored(&raw_key) else {
            continue;
        };
        let key = RowKey::new(kinds::DRAFT, raw_key);
        if key != draft_key(id) || by_id.contains_key(&id) {
            continue;
        }
        let Ok(record) = row.read_in_form::<DraftRow>() else {
            continue;
        };
        if !record.is_well_formed(id, cx.place) {
            continue;
        }
        if !sources_complete(view, core, &key, record.parents.len()) {
            continue;
        }
        by_id.insert(id, record.summary());
    }

    let reply = ListReply {
        items: by_id.into_values().collect(),
    };
    Ok(Answer {
        output: encode_postcard(&reply),
        ..Answer::default()
    })
}

fn read(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let args: WhichArgs = decode_strict(args_bytes)?;
    let _caller = direct_person(cx, core)?;

    if let Some((_, kept)) = read_visible_kept(cx, view, core, args.id) {
        return Ok(Answer {
            output: encode_postcard(&kept.to_read_reply(view, core, None)),
            ..Answer::default()
        });
    }
    if let Some((_, draft)) = read_visible_draft(cx, view, core, args.id) {
        return Ok(Answer {
            output: encode_postcard(&draft.to_read_reply()),
            ..Answer::default()
        });
    }
    Err(unavailable("keepsake is unavailable at this place"))
}

fn propose(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let args: ProposalArgs = decode_strict(args_bytes)?;
    let validated = validate_proposal(&args)?;
    let caller = direct_person(cx, core)?;

    let mut parent_keys = Vec::with_capacity(validated.parents.len());
    let mut parent_versions = Vec::with_capacity(validated.parents.len());
    for &parent in &validated.parents {
        let (key, version) = verify_person_row(view, core, parent, true)?;
        parent_keys.push(key.clone());
        parent_versions.push((key, version));
    }

    let random = core
        .act_random()
        .map_err(|_| unavailable("act entropy is unavailable"))?;
    let id = derive_request_id(&random, &validated, &cx.place, caller.id, cx.at);
    let d_key = draft_key(id);
    let k_key = kept_key(id);
    if read_own_table_row(view, core, &d_key).is_some()
        || read_own_table_row(view, core, &k_key).is_some()
    {
        return Err(unavailable("keepsake id already exists"));
    }

    let staged = core.stage_blob(&args.file.bytes)?;
    if staged != args.file.hash {
        return Err(invalid("staged model digest mismatch"));
    }

    let (kind, row, state) = if parents_yes_required(cx) {
        let draft = DraftRow {
            id,
            name: validated.name,
            parents: validated.parents,
            place: cx.place,
            corpus_hash: validated.corpus_hash.0,
            items: validated.items,
            keeper: caller.id,
            proposed_at: cx.at,
            file: validated.file,
            decisions: Vec::new(),
            words: String::new(),
        };
        let row = Draft::in_form(d_key.clone(), kinds::DRAFT, cx.place, &draft);
        (kind_draft(), row, ReplyState::Proposed)
    } else {
        let kept = KeptRow {
            id,
            name: validated.name,
            parents: validated.parents,
            place: cx.place,
            corpus_hash: validated.corpus_hash.0,
            items: validated.items,
            keeper: caller.id,
            proposed_at: cx.at,
            kept_at: cx.at,
            file: validated.file,
            decisions: Vec::new(),
            words: String::new(),
            settings_at_keep: settings_at_keep(cx),
        };
        let row = Draft::in_form(k_key.clone(), kinds::KEPT, cx.place, &kept);
        (kind_kept(), row, ReplyState::Kept)
    };
    let row = row.map_err(|_| invalid("failed to encode keepsake"))?;
    let blob_key = row.key.clone();
    let wcx = WriteContext {
        writer: caller.writer,
        at: cx.at,
    };
    let mut batch = core
        .memory()
        .put_table_row(view, &kind, &wcx, row, &parent_keys)
        .map_err(|_| unavailable("named parent is unavailable"))?
        .use_blob(blob_key, staged);
    ensure_expect(&mut batch, d_key, Expected::Absent);
    ensure_expect(&mut batch, k_key, Expected::Absent);
    for (p_key, p_ver) in parent_versions {
        ensure_expect(&mut batch, p_key, Expected::Version(p_ver));
    }

    Ok(Answer {
        output: encode_postcard(&Reply { id, state }),
        batch,
        ..Answer::default()
    })
}

fn ensure_expect(batch: &mut Batch, key: RowKey, expected: Expected) {
    if !batch
        .expects
        .iter()
        .any(|e| e.key == key && e.is == expected)
    {
        batch
            .expects
            .push(core_pack_api::rows::store::Expectation { key, is: expected });
    }
}

fn decode_strict<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(invalid("invalid keepsake form")),
    }
}

fn encode_postcard<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain keepsake wire form")
}

fn invalid(why: &str) -> Refusal {
    Refusal::new(words::INVALID, why)
}

fn unavailable(why: &str) -> Refusal {
    Refusal::new(words::UNAVAILABLE, why)
}

fn not_parent(why: &str) -> Refusal {
    Refusal::new(words::NOT_PARENT, why)
}

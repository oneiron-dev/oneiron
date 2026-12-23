//! Custody rules, direct-only identity checks, file verification, and exact-place lookup for
//! `pack-keepsake`.

mod copies;
mod decisions;
mod ladder;
mod talk;

use crate::declaration::{declaration, kind_draft, kind_kept};
use crate::forms::{
    self, CopyTaken, FileMeta, ListReply, Made, PlaceArgs, ProposalArgs, Reply, ReplyState,
    RunLink, Summary, SummaryState, WhichArgs,
};
use crate::from_run;
use crate::stated::{Stated, check_budget};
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
use std::ops::Deref;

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

/// Exact-place lookup and verified blob read of a kept model, for `keepsake.talk`.
///
/// The act must see the root at this exact place. Only a model kept with parent
/// sources depends on those sources still standing. An archived model keeps its file
/// and gives it to nobody until it is restored.
pub fn read_kept_bytes(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    id: Id,
) -> Result<Vec<u8>, Refusal> {
    let (_, root) = read_root(cx, view, core, id)
        .ok_or_else(|| unavailable("keepsake is unavailable at this place"))?;
    file_bytes(view, core, &kept_key(id), &root.file)
}

fn file_bytes(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    file: &StoredFile,
) -> Result<Vec<u8>, Refusal> {
    // Every route to a kept file opens it here, both copy verbs included, so the archive
    // bit is asked here, before the blob. The row of a pending draft is no root and passes.
    let root = view.get(key).and_then(|row| row.read_in_form().ok());
    if root.is_some_and(|root: KeptRow| root.is_archived()) {
        return Err(unavailable(
            "keepsake is archived: restore it to use its file",
        ));
    }
    let expected_hash = BlobHash(file.hash);
    let bytes = core
        .read_blob(
            view,
            key,
            &expected_hash,
            ByteRange {
                from: 0,
                len: file.size,
            },
        )
        .map_err(|_| unavailable("keepsake file bytes are unavailable"))?;
    validate_file_bytes(&file.name, expected_hash, file.size, &bytes)?;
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
        } else if name == &verbs::ARCHIVE || name == &verbs::RESTORE {
            ladder::set_archived(cx, view, &frame.args, core, name == &verbs::ARCHIVE)
        } else if name == &verbs::DELETE {
            ladder::delete(cx, view, &frame.args, core)
        } else if name == &verbs::TALK {
            talk::talk(cx, view, &frame.args, core)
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
    // Left out when none is given, so a draft stored before this field still reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stated: Option<Stated>,
    // Left out for an uploaded file, for the same reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_link: Option<RunLink>,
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
            name: Some(self.name.clone()),
            parents: self.parents.clone(),
            place: self.place,
            date: self.proposed_at,
            made: Some(Made {
                outside: self.keeper,
            }),
            size: self.file.size,
            state: SummaryState::Proposed,
            parent_count: self.parents.len() as u64,
        }
    }

    fn to_read_reply(self) -> ReadReply {
        let summary = self.summary();
        let (decisions, agreed, words) = decisions::project(&self.parents, self.decisions);
        ReadReply {
            summary,
            corpus_hash: BlobHash(self.corpus_hash),
            items: self.items,
            keeper: Some(self.keeper),
            proposed_at: self.proposed_at,
            kept_at: None,
            file: self.file.to_meta(),
            agreed,
            words,
            settings_at_keep: None,
            decisions,
            copies: Vec::new(),
            stated: self.stated,
            run_link: self.run_link,
        }
    }

    // Parent slots are one-based. Only a separate keeper needs another link.
    fn participants(&self) -> impl Iterator<Item = (u64, Id)> + '_ {
        let separate = !self.parents.contains(&self.keeper);
        self.parents
            .iter()
            .enumerate()
            .map(|(i, &person)| (i as u64 + 1, person))
            .chain(separate.then_some((0, self.keeper)))
    }
}

/// The travelling root holds only model terms, never the projected personal parts. Of them
/// only `archived` ever changes.
#[derive(Serialize, Deserialize)]
struct KeptRow {
    id: Id,
    place: Place,
    parent_count: u64,
    #[serde(with = "core_pack_api::rows::form::bytes32")]
    corpus_hash: [u8; 32],
    items: u64,
    proposed_at: Moment,
    kept_at: Moment,
    file: StoredFile,
    settings_at_keep: SettingsInForce,
    // Always written, `false` at keep. `None` is a root kept before the bit was: its bytes
    // name no such field, and only a value that leaves it out reads them back as canonical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archived: Option<bool>,
    // Left out for an uploaded file, which is also how a root kept before this field reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_link: Option<RunLink>,
}

impl KeptRow {
    fn is_archived(&self) -> bool {
        self.archived == Some(true)
    }

    fn parent_erase_takes_it(&self) -> Option<bool> {
        match self.settings_at_keep.get(&crate::PARENT_ERASE_TAKES_IT) {
            Some(Value::Bool(takes_it)) => Some(*takes_it),
            _ => None,
        }
    }
}

/// The public record without its last field, the archive bit: a draft has none, and the parts
/// joined to a kept model do not know their root's.
struct ReadReply {
    summary: Summary,
    corpus_hash: BlobHash,
    items: u64,
    keeper: Option<Id>,
    proposed_at: Moment,
    kept_at: Option<Moment>,
    file: FileMeta,
    agreed: Vec<Id>,
    words: String,
    settings_at_keep: Option<SettingsInForce>,
    decisions: Vec<forms::Decision>,
    copies: Vec<CopyTaken>,
    stated: Option<Stated>,
    run_link: Option<RunLink>,
}

impl ReadReply {
    fn with_archived(self, archived: bool) -> forms::ReadReply {
        forms::ReadReply {
            summary: self.summary,
            corpus_hash: self.corpus_hash,
            items: self.items,
            keeper: self.keeper,
            proposed_at: self.proposed_at,
            kept_at: self.kept_at,
            file: self.file,
            agreed: self.agreed,
            words: self.words,
            settings_at_keep: self.settings_at_keep,
            decisions: self.decisions,
            copies: self.copies,
            stated: self.stated,
            run_link: self.run_link,
            archived,
        }
    }
}

/// A kept model with its joined parts, which finishes the public record with the root's bit.
struct Kept(decisions::VisibleKept);

impl Deref for Kept {
    type Target = decisions::VisibleKept;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Kept {
    fn to_read_reply(
        self,
        view: &dyn View,
        core: &dyn CoreCalls,
        current: Option<(Id, CopyTaken)>,
    ) -> forms::ReadReply {
        let archived = self.root.is_archived();
        self.0
            .to_read_reply(view, core, current)
            .with_archived(archived)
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
    pub stated: Option<Stated>,
    pub run_link: Option<RunLink>,
}

/// The terms of an uploaded file, or of a run's once [`from_run::fill`] has put it there.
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
        stated: args.stated.clone(),
        run_link: None,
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
    let stated = postcard::to_allocvec(&proposal.stated).expect("stated training encodes");
    let run_link = postcard::to_allocvec(&proposal.run_link).expect("run link encodes");

    let mut parts: Vec<&[u8]> = Vec::with_capacity(13 + parent_stored.len());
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
    parts.push(&stated);
    parts.push(&run_link);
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
    expected_sources: usize,
) -> bool {
    let Some(seen) = core.memory().sources_seen(view, key) else {
        return false;
    };
    seen.gone == 0 && seen.shown.checked_add(seen.withheld) == Some(expected_sources)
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
    if !sources_complete(view, core, &key, record.participants().count()) {
        return None;
    }
    Some((row, record))
}

/// An archive or a restore gives the root a new time, and by that time alone the view would show
/// an earlier model to someone whose history of the place begins after the keep. Whoever is shown
/// the root by its time now must have been shown it by the time of its keep.
fn keep_is_in_history(cx: &ActContext, row: &Row, kept_at: Moment) -> bool {
    let shows = |at: Moment| {
        cx.scope
            .sights
            .iter()
            .any(|sight| row.place.is_inside(&sight.place) && sight.window.contains(at))
    };
    shows(kept_at) || !shows(row.stamp.when)
}

fn read_root(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    id: Id,
) -> Option<(Row, KeptRow)> {
    let key = kept_key(id);
    // AnyoneInThePlace applies the act's own place, time and band even without lineage.
    let row = view.get(&key)?;
    if row.kind != kinds::KEPT || row.place != cx.place {
        return None;
    }
    let record: KeptRow = row.read_in_form().ok()?;
    if record.id != id
        || record.place != cx.place
        || !(1..=MAX_PARENTS as u64).contains(&record.parent_count)
        || record.items == 0
        || record.file.name != MODEL_FILE_NAME
        || record.file.size < 8
        || !keep_is_in_history(cx, &row, record.kept_at)
    {
        return None;
    }
    if record.parent_erase_takes_it()?
        && !sources_complete(view, core, &key, record.parent_count as usize)
    {
        return None;
    }
    Some((row, record))
}

fn read_visible_kept(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    id: Id,
) -> Option<(Row, Kept)> {
    let (row, root) = read_root(cx, view, core, id)?;
    Some((row, Kept(decisions::join_links(root, view, core))))
}

fn list(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let PlaceArgs { archived } = decode_strict(args_bytes)?;
    let _caller = direct_person(cx, core)?;

    let mut by_id: BTreeMap<Id, Summary> = BTreeMap::new();

    for (raw_key, _) in view.scan(&kinds::KEPT, b"") {
        let Some(id) = Id::from_stored(&raw_key) else {
            continue;
        };
        if raw_key == kept_key(id).key
            && let Some((_, kept)) = read_visible_kept(cx, view, core, id)
            && kept.root.is_archived() == archived
        {
            by_id.insert(id, kept.summary());
        }
    }

    // Only a kept model can be archived.
    let drafts = if archived {
        Vec::new()
    } else {
        view.scan(&kinds::DRAFT, b"")
    };
    for (raw_key, _) in drafts {
        let Some(id) = Id::from_stored(&raw_key) else {
            continue;
        };
        if raw_key == draft_key(id).key
            && !by_id.contains_key(&id)
            && let Some((_, draft)) = read_visible_draft(cx, view, core, id)
        {
            by_id.insert(id, draft.summary());
        }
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
            output: encode_postcard(&draft.to_read_reply().with_archived(false)),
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
    let mut args: ProposalArgs = decode_strict(args_bytes)?;
    let run_link = match args.run {
        Some(run) => Some(from_run::fill(core, run, &mut args)?),
        None => None,
    };
    let validated = ValidatedProposal {
        run_link,
        ..validate_proposal(&args)?
    };
    check_budget(validated.stated.as_ref(), &cx.settings)?;
    let caller = direct_person(cx, core)?;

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
        stated: validated.stated,
        run_link: validated.run_link,
    };
    let wcx = WriteContext {
        writer: caller.writer,
        at: cx.at,
    };
    let (batch, state) = save(cx, view, core, &wcx, draft, Save::New(&args.file.bytes))?;
    Ok(Answer {
        output: encode_postcard(&Reply { id, state }),
        batch,
        ..Answer::default()
    })
}

enum Save<'a> {
    New(&'a [u8]),
    Yes(Id), // the draft version read by the voter
}

fn save(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    draft: DraftRow,
    action: Save<'_>,
) -> Result<(Batch, ReplyState), Refusal> {
    let d_key = draft_key(draft.id);
    let k_key = kept_key(draft.id);
    let (expected, keeping) = match action {
        Save::New(_) => (Expected::Absent, !parents_yes_required(cx)),
        Save::Yes(version) => {
            let complete = draft.decisions.len() == draft.parents.len();
            if !decisions::valid_agreements(&draft.parents, &draft.decisions, &draft.words) {
                return Err(unavailable("keepsake consent set is inconsistent"));
            }
            (Expected::Version(version), complete)
        }
    };

    // All participants must still be shown. After proposal only the voter, and
    // at promotion all parents, must still be in.
    let mut keys = Vec::new();
    let mut versions = Vec::new();
    for (slot, person) in draft.participants() {
        let require_in =
            matches!(action, Save::New(_)) || (slot != 0 && (keeping || person == wcx.writer.id));
        let (key, version) = verify_person_row(view, core, person, require_in)?;
        keys.push(key);
        versions.push(version);
    }

    // A partial agreement rewrites the draft without moving its blob use.
    let hash = BlobHash(draft.file.hash);
    let stage = |bytes: &[u8]| {
        if core.stage_blob(bytes)? != hash {
            return Err(invalid("staged model digest mismatch"));
        }
        Ok(())
    };
    match action {
        Save::New(bytes) => stage(bytes)?,
        Save::Yes(_) if keeping => stage(&file_bytes(view, core, &d_key, &draft.file)?)?,
        Save::Yes(_) => {}
    }

    let (mut batch, state) = if keeping {
        let parent_keys = &keys[..draft.parents.len()];
        let mut batch =
            keep(cx, view, core, wcx, &draft, parent_keys)?.use_blob(k_key.clone(), hash);
        if matches!(action, Save::Yes(_)) {
            let delete = core
                .memory()
                .delete_own_kind(view, wcx, &d_key)
                .map_err(|_| unavailable("pending keepsake draft is unavailable"))?;
            batch = batch.and(delete);
        }
        (batch, ReplyState::Kept)
    } else {
        if !draft.is_well_formed(draft.id, cx.place) {
            return Err(unavailable("pending keepsake draft state is inconsistent"));
        }
        let row = Draft::in_form(d_key.clone(), kinds::DRAFT, cx.place, &draft)
            .map_err(|_| invalid("failed to encode keepsake draft"))?;
        let mut batch = core
            .memory()
            .put_table_row(view, &kind_draft(), wcx, row, &keys)
            .map_err(|_| unavailable("named parent is unavailable"))?;
        if matches!(action, Save::New(_)) {
            batch = batch.use_blob(d_key.clone(), hash);
        }
        (batch, ReplyState::Proposed)
    };
    ensure_expect(&mut batch, d_key, expected);
    ensure_expect(&mut batch, k_key, Expected::Absent);
    for (key, version) in keys.into_iter().zip(versions) {
        ensure_expect(&mut batch, key, Expected::Version(version));
    }
    Ok((batch, state))
}

fn keep(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    draft: &DraftRow,
    parents: &[RowKey],
) -> Result<Batch, Refusal> {
    // What every delete and every talk asks live is no term of the keep.
    let mut settings_at_keep = cx.settings.clone();
    for live in [
        crate::NO_DELETE,
        crate::MAX_BRANCHES,
        crate::MAX_OUTPUT_TOKENS,
    ] {
        settings_at_keep.remove(&live);
    }
    let root = KeptRow {
        id: draft.id,
        place: draft.place,
        parent_count: draft.parents.len() as u64,
        corpus_hash: draft.corpus_hash,
        items: draft.items,
        proposed_at: draft.proposed_at,
        kept_at: cx.at,
        file: draft.file.clone(),
        settings_at_keep,
        archived: Some(false),
        run_link: draft.run_link,
    };
    let sources = match root.parent_erase_takes_it() {
        Some(true) => parents,
        Some(false) => &[],
        None => return Err(unavailable("keepsake erase policy is unavailable")),
    };
    let row = Draft::in_form(kept_key(root.id), kinds::KEPT, cx.place, &root)
        .map_err(|_| invalid("failed to encode kept keepsake"))?;
    let batch = core
        .memory()
        .put_table_row(view, &kind_kept(), wcx, row, sources)
        .map_err(|_| unavailable("named parent is unavailable"))?;
    decisions::add_links(view, core, wcx, draft, batch)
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

pub(crate) fn decode_strict<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(invalid("invalid keepsake form")),
    }
}

pub(crate) fn encode_postcard<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain keepsake wire form")
}

pub(crate) fn invalid(why: &str) -> Refusal {
    Refusal::new(words::INVALID, why)
}

pub(crate) fn unavailable(why: &str) -> Refusal {
    Refusal::new(words::UNAVAILABLE, why)
}

fn not_parent(why: &str) -> Refusal {
    Refusal::new(words::NOT_PARENT, why)
}

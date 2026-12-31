// PORTED FROM crates/oneiron/src/skill/doors.rs @ fc850abbb26 (the life of a version: save, fork, admit, reject, revert, archive, restore)
// PORTED FROM crates/oneiron/src/skill_hub/install_transition.rs @ fc850abbb26 (the state after the fit step)
// PORTED FROM crates/oneiron/src/skill/pack_load.rs @ fc850abbb26 (the load a run names by exact hash)
//! The writes: a version is born (save, fork), a run is shown it (load), and it moves in its life.
//!
//! One life for every birth. A changed byte is a new version beside the old one. What the caller or the file says
//! of the bytes decides nothing: the proved writer of the act and the fit step decide the state at birth.

use super::tree::{self, PinnedFiles};
use super::{
    Act, Meta, Version, encode, file_key, hex, in_use, load_key, no_such_skill, refuse, skill_key,
    state_key, surface_of, trial_output_key, version_at, versions_at,
};
use crate::fit_rule::{FitInput, FitKind, FitOutcome, ScanGovernance, ScanRisk, ScanVerdict, StaticScan, fit_package};
use crate::fork_identity::fork_instruction_text;
use crate::forms::{
    ExpectedPackage, Fetched, FilePart, FileRow, ForkArgs, FromTalkArgs, FromTalkSaved, LoadArgs,
    LoadSeen, Loaded, Moved, Needs, Origin, OutputRecorded, RecordOutputArgs, Role,
    SAVE_SOURCES_AT_MOST, SaveArgs, Saved, SkillState, StateRow, Taken, TrialOutputRow,
    VersionArgs,
};
use crate::life::{self, Move};
use crate::needs::{admit_widens_needs, permission_labels};
use crate::skill_file::{CallTarget, FileRole, read_skill_file};
use crate::{
    KIND_TRIAL_OUTPUT, fit_kinds, keys, kinds, receipt_words, talk_selection, verbs, words,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::pack::warnings::CODE_NOT_TESTED_YET as NOT_TESTED_YET;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    EntityBody, EntityId, NewEntity, NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY,
    WriteContext, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{
    ActContext, Answer, ContentHash, CoreCalls, Declaration, HookOutcome, HookPoint,
};

/// Ceilings of a package, in code: the old bounds of a hub's package, and a count that keeps a save bounded.
pub const FILES_CEILING: usize = 256;
pub const PATH_MAX_BYTES: usize = 1024;
pub const FILE_PART_MAX_BYTES: usize = 16 * 1024 * 1024;
pub const PACKAGE_MAX_BYTES: usize = 32 * 1024 * 1024;

fn worse_verdict(a: ScanVerdict, b: ScanVerdict) -> ScanVerdict {
    let rank = |verdict: ScanVerdict| match verdict {
        ScanVerdict::Clean => 0,
        ScanVerdict::Unknown => 1,
        ScanVerdict::Suspicious => 2,
        ScanVerdict::Malicious => 3,
    };
    if rank(a) >= rank(b) { a } else { b }
}

fn worse_governance(a: ScanGovernance, b: ScanGovernance) -> ScanGovernance {
    let rank = |governance: ScanGovernance| match governance {
        ScanGovernance::Recommended => 0,
        ScanGovernance::Discouraged => 1,
        ScanGovernance::Prohibited => 2,
    };
    if rank(a) >= rank(b) { a } else { b }
}

/// Scans `SKILL.md` and every file beside it with `core.first_secret_pattern` (failing closed on any
/// error from the detector) and combines the result with any standing hub scan so a clean or absent
/// hub scan never bypasses secret detection.
pub(crate) fn scan_born(
    core: &dyn CoreCalls,
    text: &str,
    files: &[FilePart],
    standing: Option<StaticScan>,
) -> StaticScan {
    let secret_hit = std::iter::once(text.as_bytes())
        .chain(files.iter().map(|part| part.bytes.as_slice()))
        .any(|bytes| !matches!(core.first_secret_pattern(bytes), Ok(None)));
    let local = if secret_hit {
        StaticScan {
            verdict: ScanVerdict::Suspicious,
            risk: ScanRisk::High,
            governance: ScanGovernance::Discouraged,
        }
    } else {
        StaticScan {
            verdict: ScanVerdict::Unknown,
            risk: ScanRisk::None,
            governance: ScanGovernance::Recommended,
        }
    };
    match standing {
        Some(prior) => StaticScan {
            verdict: worse_verdict(local.verdict, prior.verdict),
            risk: local.risk.max(prior.risk),
            governance: worse_governance(local.governance, prior.governance),
        },
        None => local,
    }
}

fn taken_state(state: SkillState) -> Name {
    match state {
        SkillState::Candidate => receipt_words::CANDIDATE,
        SkillState::InUse => receipt_words::ADMITTED,
        SkillState::Replaced => Name::new("skills.replaced"),
        SkillState::Archived => receipt_words::ARCHIVED,
        SkillState::Rejected => receipt_words::REJECTED,
        SkillState::Stale => receipt_words::STALE,
    }
}

fn done<T: serde::Serialize>(output: &T, batch: Batch, word: Name) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() }.ending_in(word))
}

/// A row of one of the pack's own tables, in its stored form by name.
fn row<T: serde::Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind.clone(), place, value).or_else(|_| refuse(words::INPUT_UNREADABLE, format!("a row of {kind} does not encode")))
}

/// One row beside its version (where it stands, a file), joined to the act's batch so far: the row names the
/// version's Entity as its source, so it is read by the readers of that Entity and no one else, and an erase of
/// the version takes it. At a birth the Entity's own put is in `batch` already.
fn beside<T: serde::Serialize>(act: &Act, batch: Batch, version: Id, key: RowKey, kind: Name, place: Place, value: &T) -> Result<Batch, Refusal> {
    beside_from(act, batch, &[skill_key(version)], key, kind, place, value)
}

/// [`beside`] with the sources named: the row is read by the readers of all of them, and an erase of any takes it.
fn beside_from<T: serde::Serialize>(act: &Act, batch: Batch, sources: &[RowKey], key: RowKey, kind: Name, place: Place, value: &T) -> Result<Batch, Refusal> {
    let put = act.memory().put_table_row_in_batch(act.view, act.kind(&kind), &act.writer(), row(key, kind.clone(), place, value)?, sources, &batch)?;
    Ok(batch.and(put))
}

/// A plain relative path inside a skill's folder: no empty, `.` or `..` segment, no backslash, no control
/// character, and no `.git` segment in any case (the old folder reader: repository metadata cannot enter a skill
/// folder).
fn plain_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= PATH_MAX_BYTES
        && path != "SKILL.md"
        && !path.chars().any(|c| c.is_control() || c == '\\')
        && path.split('/').all(|segment| !segment.is_empty() && segment != "." && segment != ".." && !segment.eq_ignore_ascii_case(".git"))
}

fn check_files(files: &[FilePart]) -> Result<(), Refusal> {
    if files.len() > FILES_CEILING {
        return refuse(words::PAST_CEILING, format!("a skill has at most {FILES_CEILING} files beside SKILL.md"));
    }
    let mut total = 0usize;
    let mut paths = std::collections::BTreeSet::new();
    for file in files {
        if !plain_path(&file.path) {
            return refuse(words::FILE_UNREADABLE, format!("a file's path is a plain relative path of at most {PATH_MAX_BYTES} bytes"));
        }
        if !paths.insert(file.path.as_str()) {
            return refuse(words::FILE_UNREADABLE, "a file's path is named twice");
        }
        total = total.saturating_add(file.bytes.len());
        if file.bytes.len() > FILE_PART_MAX_BYTES || total > PACKAGE_MAX_BYTES {
            return refuse(words::PAST_CEILING, format!("a file of a skill has at most {FILE_PART_MAX_BYTES} bytes and a skill {PACKAGE_MAX_BYTES} in all"));
        }
    }
    Ok(())
}

/// The content hash of a version, 64 hex digits. A skill of one file: the hash of its `SKILL.md`, which is the
/// hash the core pins a declared file by. With files beside it: the hash of every file's path and hash, in path
/// order, `SKILL.md` among them.
pub fn content_hash(text: &str, files: &[FilePart]) -> String {
    if files.is_empty() {
        return hex(&ContentHash::of(text.as_bytes()).0);
    }
    let mut tree: Vec<(&str, [u8; 32])> = files.iter().map(|file| (file.path.as_str(), ContentHash::of(&file.bytes).0)).collect();
    tree.push(("SKILL.md", ContentHash::of(text.as_bytes()).0));
    tree.sort_unstable();
    hex(&ContentHash::of(&encode(&tree)).0)
}

/// What a birth is made of, whoever asked.
struct Birth {
    text: String,
    files: Vec<FilePart>,
    written_from: Vec<RowKey>,
    /// The tier mark this birth brings: a person's `protected: true` at a save, or the tier of a fork's parents.
    mark: Option<bool>,
    origin: Origin,
    force_candidate: bool,
    parent: Option<Id>,
    also: Option<Id>,
    standing_scan: Option<StaticScan>,
    advisory_ids: Vec<String>,
    expected: Option<ExpectedPackage>,
}

fn check_sources(sources: &[RowKey]) -> Result<(), Refusal> {
    if sources.len() > SAVE_SOURCES_AT_MOST {
        return refuse(
            words::PAST_CEILING,
            format!("a skill names at most {SAVE_SOURCES_AT_MOST} source rows"),
        );
    }
    if sources.iter().any(|source| source.key.is_empty()) {
        return refuse(words::INPUT_UNREADABLE, "a source row needs a nonempty key");
    }
    Ok(())
}

/// `skills.save`.
pub(crate) fn save(act: &Act, mut args: SaveArgs) -> Result<Answer, Refusal> {
    check_sources(&args.written_from)?;
    // Memory checks that the writer is shown each named source when it puts the Entity.
    args.written_from.sort_unstable();
    args.written_from.dedup();

    // What the caller says of the bytes is data: the origin is a pack's only when the act is proved that pack's own
    // and that pack's body is the one that called.
    let origin = match args.shipped_by {
        Some(pack) if act.cx.is_own_act_of(&pack) && act.core.calling_pack().as_ref() == Some(&pack) => Origin::Shipped { pack },
        _ => Origin::Written,
    };
    // A name's tier is a person's mark: `protected` from any other proved writer marks nothing.
    let (saved, batch, word) = birth(
        act,
        Birth {
            force_candidate: false,
            text: args.file,
            files: args.files,
            written_from: args.written_from,
            mark: (args.protected && act.by_a_person()).then_some(true),
            origin,
            parent: None,
            also: None,
            standing_scan: None,
            advisory_ids: Vec::new(),
            expected: None,
        },
    )?;
    done(&saved, batch, word)
}

/// Read through the same scoped view for extraction and for neighbour selection. Even a supplied
/// file must cite only rows shown to the caller.
fn message_text(act: &Act, key: &RowKey) -> Result<String, Refusal> {
    let Some(row) = act.visible_row(key) else {
        return refuse(
            words::INPUT_UNREADABLE,
            "a selected message is not shown here",
        );
    };
    if let Some(record) = row.read::<RecordBody>() {
        if !record.text.is_empty() {
            return Ok(record.text);
        }
        let fields: Vec<_> = record
            .fields
            .into_values()
            .filter(|s| !s.is_empty())
            .collect();
        return Ok(fields.join("\n"));
    }
    if let Some(mut entity) = row.read::<EntityBody>() {
        if key.table == TABLE_ENTITY
            && let Some(id) = Id::from_stored(&key.key)
            && let Some(text) = act.memory().read_document(act.view, EntityId(id))
        {
            entity.label.push('\n');
            entity.label.push_str(&text);
        }
        return Ok(entity.label);
    }
    Ok(String::from_utf8(row.body).unwrap_or_default())
}

fn neighbours(act: &Act, said: &[&str], hint: Option<&str>) -> Vec<Id> {
    let versions = act.versions_visible();
    let candidates = versions
        .iter()
        .filter(|v| {
            !matches!(
                v.state.state,
                SkillState::Replaced | SkillState::Archived | SkillState::Rejected
            )
        })
        .map(|v| talk_selection::NeighbourCandidate {
            key: v.id,
            name: &v.name,
            description: &v.meta.description,
            replaced: false,
        });
    talk_selection::nearest_skills(
        said,
        hint,
        candidates,
        talk_selection::SCAN_LIMIT_DEFAULT,
        talk_selection::NEIGHBOURS_DEFAULT,
    )
}

/// Keep the talk in the body. Quote its one-line summary as a JSON scalar so punctuation in
/// conversation can never introduce a frontmatter field.
fn talk_file(
    name: Option<&str>,
    hint: Option<&str>,
    said: &[&str],
    cited: &[RowKey],
) -> Result<String, Refusal> {
    let name = name.unwrap_or_default().trim();
    let breaks_line = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    if name.is_empty() || name.chars().any(breaks_line) {
        return refuse(
            words::FILE_UNREADABLE,
            "a skill extracted from talk needs a one-line name",
        );
    }
    let hint = hint.map(str::trim);
    let summary = hint.or_else(|| {
        said.iter()
            .flat_map(|s| s.lines())
            .map(str::trim)
            .find(|line| !line.is_empty())
    });
    let mut summary = summary.unwrap_or_default().replace(breaks_line, " ");
    summary.truncate(summary.floor_char_boundary(crate::skill_file::DESCRIPTION_MAX_BYTES));
    let description = if summary.trim().is_empty() {
        "Extracted from conversation."
    } else {
        summary.trim()
    };
    let mut body = String::from("# From conversation\n");
    for text in hint.into_iter().chain(said.iter().copied()) {
        body.push('\n');
        body.push_str(text);
        body.push('\n');
    }
    let seed_hash = hex(&ContentHash::of(&encode(&(&body, cited))).0);
    let version = talk_selection::talk_version(&seed_hash);
    let name = serde_json::to_string(name).expect("a string encodes");
    let description = serde_json::to_string(description).expect("a string encodes");
    Ok(format!(
        "---\nname: {name}\ndescription: {description}\nversion: {version}\n---\n{body}"
    ))
}

/// `skills.from_talk`: the selection is evidence for a candidate, not an admission decision.
pub(crate) fn from_talk(act: &Act, args: FromTalkArgs) -> Result<Answer, Refusal> {
    check_sources(&args.messages)?;
    let hint = args.hint.as_deref();
    talk_selection::check_selection(&args.messages, hint, talk_selection::HINT_MAX_BYTES_DEFAULT)
        .map_err(|fault| {
            use talk_selection::SelectionFault::*;
            let why = match fault {
                NoMessage => "select at least one message",
                MessageTwice => "a message was selected twice",
                HintBlankOrLong => "the extraction hint is blank or too long",
            };
            Refusal::new(words::INPUT_UNREADABLE, why)
        })?;
    let said = args
        .messages
        .iter()
        .map(|key| message_text(act, key))
        .collect::<Result<Vec<_>, _>>()?;
    let snippets: Vec<_> = said.iter().map(String::as_str).collect();
    let neighbours = neighbours(act, &snippets, hint);
    let cited = talk_selection::cited_sources(&args.messages);
    let text = match args.file {
        Some(file) => file,
        None => talk_file(args.name.as_deref(), hint, &snippets, &cited)?,
    };
    let (saved, batch, word) = birth(
        act,
        Birth {
            text,
            files: args.files,
            written_from: cited.clone(),
            mark: None,
            origin: Origin::FromTalk,
            force_candidate: true,
            parent: None,
            also: None,
            standing_scan: None,
            advisory_ids: Vec::new(),
            expected: None,
        },
    )?;
    done(
        &FromTalkSaved {
            saved,
            cited,
            neighbours,
        },
        batch,
        word,
    )
}

/// `skills.fork`: the parent's pinned files, or the ones handed in for them, under a name and a version of the
/// fork's own. The identity is changed in `SKILL.md` before the tree is hashed, and the parent's stored needs are
/// declared again in it.
pub(crate) fn fork(act: &Act, args: ForkArgs) -> Result<Answer, Refusal> {
    let parent = act.version_visible(args.parent).ok_or_else(no_such_skill)?;
    let second = match args.also {
        Some(second_id) if second_id == args.parent => {
            return refuse(
                words::INPUT_UNREADABLE,
                "a fork cannot name the same parent twice",
            );
        }
        // version_visible checks stored_visible and folds later marks on the second name too.
        Some(second_id) => Some(act.version_visible(second_id).ok_or_else(no_such_skill)?),
        None => None,
    };
    if args.name == parent.name {
        return refuse(words::FORK_KEEPS_NAME, "a fork takes a name of its own; the parent keeps its name");
    }
    let (text, files) = match (args.file, args.files) {
        (Some(text), Some(files)) => (text, files),
        (None, Some(files)) => (tree::text(act, &parent)?, files),
        (changed, None) => {
            let (kept, files) = PinnedFiles::read(act, &parent)?.into_parts();
            (changed.unwrap_or(kept), files)
        }
    };
    let text = fork_instruction_text(&text, &args.name, &args.version, &parent.surface())
        .or_else(|_| refuse(words::FILE_UNREADABLE, "the frontmatter of the fork's SKILL.md does not read"))?;
    // The fork keeps the tier of its parents' names: a fork of any protected parent is protected.
    let mark = if parent.tier == Some(true)
        || second.as_ref().is_some_and(|one| one.tier == Some(true))
    {
        Some(true)
    } else {
        parent.tier
    };
    let (saved, batch, word) = birth(
        act,
        Birth {
            force_candidate: false,
            text,
            files,
            written_from: Vec::new(),
            mark,
            origin: Origin::Written,
            parent: Some(parent.id),
            also: args.also,
            standing_scan: None,
            advisory_ids: Vec::new(),
            expected: None,
        },
    )?;
    done(&saved, batch, word)
}

fn fetched_origin(hub_ref: String) -> Origin {
    if let Some(shipped) = hub_ref.strip_prefix("shipped:")
        && let Some((pack, member)) = shipped.split_once('/')
        && !matches!(member, "" | "." | "..")
        && !member.contains(['/', '\\', ':'])
        && !member.contains(char::is_control)
        && let Ok(pack) = Name::parse(pack)
    {
        Origin::Shipped { pack }
    } else {
        Origin::FromHub { hub_ref }
    }
}

/// The entry filling `hubs.taker` / `hubs.taker.take`: checks kind, UTF-8, expected index metadata drift,
/// runs secret scanning combined with any standing hub scan, threads advisories into `fit_package`, and
/// returns `Taken { version, state }`.
pub(crate) fn take_fetched(act: &Act, args: Fetched) -> Result<Answer, Refusal> {
    if args.kind != kinds::SKILL {
        return refuse(
            words::INPUT_UNREADABLE,
            format!("the taker of skills takes {}, not {}", kinds::SKILL, args.kind),
        );
    }
    let text = String::from_utf8(args.bytes)
        .or_else(|_| refuse(words::FILE_UNREADABLE, "fetched SKILL.md is not valid UTF-8"))?;
    let files: Vec<FilePart> = args
        .files
        .into_iter()
        .map(|file| FilePart {
            path: file.path,
            bytes: file.content,
        })
        .collect();
    let origin = fetched_origin(args.hub_ref);
    let (saved, batch, word) = birth(
        act,
        Birth {
            force_candidate: matches!(origin, Origin::Shipped { .. }),
            text,
            files,
            written_from: Vec::new(),
            mark: None,
            origin,
            parent: None,
            also: None,
            standing_scan: args.scan,
            advisory_ids: args.advisory_ids,
            expected: args.expected,
        },
    )?;
    done(
        &Taken {
            version: saved.skill,
            state: taken_state(saved.state),
        },
        batch,
        word,
    )
}

fn birth(act: &Act, born: Birth) -> Result<(Saved, Batch, Name), Refusal> {
    let cx = act.cx;
    let file = read_skill_file(&born.text).map_err(|fault| Refusal::new(words::FILE_UNREADABLE, fault.0))?;
    check_files(&born.files)?;
    if let Some(CallTarget::Reference(path)) = file.call.as_ref().map(|call| &call.reference)
        && !born.files.iter().any(|part| {
            &part.path == path && std::str::from_utf8(&part.bytes).is_ok()
        })
    {
        return refuse(
            words::FILE_UNREADABLE,
            "call reference must name a UTF-8 file in the exact skill tree",
        );
    }
    let hash = content_hash(&born.text, &born.files);
    let version = file.version.clone().unwrap_or_else(|| hash[..16].to_owned());
    if let Some(expected) = &born.expected
        && (expected.name != file.name
            || expected.description != file.description
            || expected.version.as_deref().is_some_and(|v| v != version))
    {
        return refuse(
            words::FILE_UNREADABLE,
            "package identity or index metadata drift",
        );
    }
    let versions = versions_at(act.view, &cx.place);
    let here: Vec<&Version> = versions.iter().filter(|version| version.name == file.name && version.row.place == cx.place).collect();
    // An exact duplicate writes nothing.
    if let Some(same) = here.iter().find(|version| version.meta.hash == hash) {
        // A shipped take cannot claim an existing local or already admitted version.
        if born.force_candidate
            && matches!(born.origin, Origin::Shipped { .. })
            && (same.meta.origin != born.origin || same.state.state != SkillState::Candidate)
        {
            return refuse(
                words::VERSION_KEPT,
                "these bytes already belong to a version other than this pack's candidate",
            );
        }
        let saved = Saved {
            skill: same.id,
            hash,
            state: same.state.state,
            wrote: false,
            hits: same.state.hits,
            inherited_intent: false,
        };
        return Ok((saved, Batch::new(), receipt_words::DUPLICATE));
    }
    let head = in_use(&versions, &file.name, &cx.place);
    // The same name and version label with other bytes is refused, whatever state the version of that label is in
    // (the design's install rule; the old supersede door refused it against the version in use).
    if here.iter().any(|held| held.meta.version == version) {
        return Err(version_kept());
    }
    let by_a_person = act.by_a_person();

    // The fit step reads the bytes and decides the state. A person at the door states the needs of what they save
    // themselves; for every other caller, a save another pack's body hands in inside a person's act among them, a
    // need the version in use does not name is one the caller does not hold.
    let surface = file.needs.clone();
    let held: Vec<String> = head.map(|version| permission_labels(&version.surface())).unwrap_or_default();
    let holds = |label: &str| by_a_person || held.iter().any(|held| held == label);
    let paths: Vec<String> = born.files.iter().map(|part| part.path.clone()).collect();
    let hold_code = act.flag(&keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS);
    let kind = match act.name(&keys::FIT_KIND) {
        Some(kind) if kind == fit_kinds::RULE_FIT => FitKind::RuleFit,
        Some(kind) if kind == fit_kinds::UNREAD => FitKind::Unread,
        _ => FitKind::OwnerAsked,
    };
    let bound = act.bound(&keys::FIT_ANALYSIS_BYTES);
    let scan = scan_born(act.core, &born.text, &born.files, born.standing_scan);
    let scan_hit = scan.verdict == ScanVerdict::Malicious
        || scan.risk >= ScanRisk::High
        || scan.governance == ScanGovernance::Prohibited;
    let fit = fit_package(&FitInput {
        kind,
        file_paths: &paths,
        surface: &surface,
        scan: &scan,
        caller_holds: &holds,
        advisory_ids: &born.advisory_ids,
        advisory_ask: act.flag(&keys::FIT_ADVISORY_ASK),
        analysis_bytes: bound,
        hold_code,
    });
    // The owner's S44: code a person saves comes into use at once with a warning, unless the hold is on.
    let code = file.role == FileRole::Callable || paths.iter().any(|path| path.starts_with("scripts/"));
    let ready = !scan_hit && fit.outcome == FitOutcome::Ready && !(code && hold_code);
    // A name's tier is a person's mark: a save may set it, and no save clears it.
    let protected = here.iter().filter_map(|version| version.tier).chain(born.mark).max();
    // Another pack's body inside a person's act brings into use what nothing hit, when it carries no code and the
    // name is not protected (the admit's own rule for no person). A pack's own shipped file waits for a person too:
    // no call lets a body check its bytes against the file its pack's declaration pins (SKILLS-SHIPPED-PIN).
    let shipped = matches!(born.origin, Origin::Shipped { .. });
    let a_body_may = act.in_a_persons_act() && !shipped && !code && (protected != Some(true) || act.flag(&keys::PROTECTED_AGENT_ADMIT));
    let state = life::born(!born.force_candidate && (by_a_person || a_body_may), ready);
    let hits = u32::from(!ready);
    // The reason kept with the decision, in the old order: a rule hit, then code that waits, then the fit's own.
    let analysis = if scan_hit && fit.outcome == FitOutcome::Ready {
        let hit = format!(
            "a scan rule hit ({:?} verdict, {:?} risk, {:?} governance); it does not install",
            scan.verdict, scan.risk, scan.governance
        );
        hit.chars().take(bound).collect()
    } else if fit.outcome == FitOutcome::Ready && !ready {
        let held = format!("it carries code; code stays a candidate while {} is on", keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS);
        held.chars().take(bound).collect()
    } else if code && state == SkillState::InUse {
        let warned = format!("{}: in use before its tests passed, {} is off; {}", NOT_TESTED_YET, keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, fit.analysis);
        warned.chars().take(bound).collect()
    } else {
        fit.analysis
    };

    let list = |set: &std::collections::BTreeSet<String>| set.iter().cloned().collect();
    // Only a save continues the local head. A fork has its own parent; neither hub
    // nor shipped bytes acquire a local skill's intent just by sharing its name.
    let previous = head.filter(|_| {
        born.parent.is_none()
            && !matches!(born.origin, Origin::FromHub { .. } | Origin::Shipped { .. })
    });
    let inherited = previous.and_then(|v| v.meta.intent.as_ref());
    let inherited_intent = file.intent.is_none() && inherited.is_some();
    let meta = Meta {
        version,
        intent: file.intent.or_else(|| inherited.cloned()),
        goal_key: file.goal_key,
        goal_revision: file.goal_revision,
        continues: previous.map(|v| v.id),
        description: file.description.clone(),
        hash: hash.clone(),
        parent: born.parent.map(|parent| hex(&parent.to_stored())),
        also: born.also.map(|id| hex(&id.to_stored())),
        role: match file.role {
            FileRole::Knowledge => Role::Knowledge,
            FileRole::Workflow => Role::Workflow,
            FileRole::Callable => Role::Callable,
        },
        needs: Needs { bins: list(&surface.bins), env: list(&surface.env), mcp: list(&surface.mcp), allowed_tools: list(&surface.allowed_tools) },
        origin: born.origin,
        protected,
        call: file.call.map(|call| {
            (call.reference, call.arguments.to_string(), call.returns.to_string())
        }),
        fit: analysis,
    };
    let writer = act.writer();
    let source = source_of(&writer);
    let meta_name = file.name.clone();
    let new = NewEntity {
        // One version per act: the id is made from the act that saved it, never from the text or its hash.
        origin: [b"skill/".as_slice(), &cx.act.to_stored()].concat(),
        place: cx.place,
        label: file.name,
        fields: [(super::FIELD.to_owned(), super::field_of(&meta))].into(),
        level: level::PRIVATE,
        document: Some(born.text),
        source,
        written_from: born.written_from,
    };
    let (EntityId(id), mut batch) = act.memory().put_entity(act.view, act.kind(&kinds::SKILL), &writer, new)?;
    let mut standing = StateRow {
        state,
        since: cx.at,
        by: cx.actor.id,
        earlier: None,
        before: None,
        hits,
        gone_seen: 0,
        replaced_by: None,
    };
    if state == SkillState::InUse {
        if let Some(head) = head {
            standing.earlier = Some(head.id);
            batch = moved(act, batch, head, Move::Replace, None, None)?;
        }
        batch = rivals_step_back(act, batch, &versions, &meta_name, &cx.place, &head.map(|head| head.id).into_iter().collect::<Vec<_>>())?;
    }
    batch = beside(act, batch, id, state_key(id), kinds::STATE, cx.place, &standing)?;
    // In path order: a file's number is its place among the version's files, the same from the same rows.
    let mut parts: Vec<&FilePart> = born.files.iter().collect();
    parts.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    for (number, part) in parts.into_iter().enumerate() {
        let blob = act.core.stage_blob(&part.bytes)?;
        let key = file_key(id, number as u32);
        let file_row = FileRow { path: part.path.clone(), len: part.bytes.len() as u64, hash: hex(&blob.0) };
        batch = beside(act, batch, id, key.clone(), kinds::FILE, cx.place, &file_row)?.use_blob(key, blob);
    }
    let word = match (state, hits) {
        (SkillState::InUse, _) if code => receipt_words::CODE_NOT_TESTED_YET,
        (SkillState::InUse, _) => receipt_words::ADMITTED,
        (_, 0) => receipt_words::CANDIDATE,
        _ => receipt_words::CANDIDATE_ON_HIT,
    };
    let saved = Saved {
        skill: id,
        hash,
        state,
        wrote: true,
        hits,
        inherited_intent,
    };
    Ok((saved, batch, word))
}

/// The source label Memory judges for the proved writer's class.
fn source_of(writer: &WriteContext) -> Source {
    match writer.writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::Imported,
    }
}

/// A name and a version label stand for one set of bytes: changed bytes carry a version label of their own.
fn version_kept() -> Refusal {
    Refusal::new(words::VERSION_KEPT, "a changed skill carries a new version: a version of this name has the same version label and other bytes")
}

/// `batch` with the move of `version` by `by` in the life, written only while its state row is the one read.
fn moved(
    act: &Act,
    batch: Batch,
    version: &Version,
    by: Move,
    earlier: Option<Id>,
    replaced_by: Option<String>,
) -> Result<Batch, Refusal> {
    let Some(state) = life::next(version.state.state, by) else {
        return refuse(words::NOT_IN_LIFE, format!("a version that is {:?} is not moved by {by:?}", version.state.state));
    };
    let keeps_before = matches!(by, Move::Archive | Move::Reject | Move::MarkStale).then_some(version.state.state);
    let standing = StateRow {
        state,
        since: act.cx.at,
        by: act.cx.actor.id,
        earlier: earlier.or(version.state.earlier.filter(|_| by != Move::Admit)),
        before: keeps_before,
        hits: version.state.hits,
        gone_seen: version.state.gone_seen,
        replaced_by,
    };
    let key = state_key(version.id);
    beside(act, batch.expect(key.clone(), Expected::Version(version.state_row.version())), version.id, key, kinds::STATE, version.state_row.place, &standing)
}

/// The other versions of a name that their own rows hold in use, beside the one that now comes into use and the
/// one it replaces: each steps back to a candidate in the same batch, so the rows hold one version in use again.
fn rivals_step_back(act: &Act, mut batch: Batch, versions: &[Version], name: &str, place: &Place, but: &[Id]) -> Result<Batch, Refusal> {
    for rival in versions.iter().filter(|rival| rival.stored == SkillState::InUse && rival.name == name && &rival.row.place == place && !but.contains(&rival.id)) {
        let standing = StateRow {
            state: SkillState::Candidate,
            since: act.cx.at,
            by: act.cx.actor.id,
            earlier: rival.state.earlier,
            before: None,
            hits: rival.state.hits,
            gone_seen: rival.state.gone_seen,
            replaced_by: None,
        };
        let key = state_key(rival.id);
        batch = beside(act, batch.expect(key.clone(), Expected::Version(rival.state_row.version())), rival.id, key, kinds::STATE, rival.state_row.place, &standing)?;
    }
    Ok(batch)
}

/// How many of the sources this version was made from are gone (a skill made from talk whose message was deleted).
fn gone(act: &Act, version: &Version) -> u32 {
    act.memory().sources_seen(act.view, &skill_key(version.id)).map_or(0, |seen| u32::try_from(seen.gone).unwrap_or(u32::MAX))
}

/// Whether this version is stale by its sources: more are gone than a person accepted when restoring it.
fn source_gone(act: &Act, version: &Version) -> bool {
    life::stale_by_sources(gone(act, version), version.state.gone_seen)
}

/// `skills.admit`, `reject`, `revert`, `archive`, `restore` and `mark_stale`.
pub(crate) fn life_move(act: &Act, verb: &Name, args: VersionArgs) -> Result<Answer, Refusal> {
    let replaced_by = if let Some(name) = args.replaced_by {
        if verb != &verbs::ARCHIVE {
            return refuse(words::INPUT_UNREADABLE, "only archive takes replaced_by");
        }
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return refuse(words::INPUT_UNREADABLE, "expected a nonblank replacement skill name");
        }
        Some(name.to_owned())
    } else {
        None
    };
    let version = act.version(args.skill).ok_or_else(no_such_skill)?;
    let versions = act.versions();
    let head = in_use(&versions, &version.name, &version.row.place).filter(|head| head.id != version.id);
    let answer = |state: SkillState, other: Option<Id>| Moved { skill: version.id, state, other };
    if verb == &verbs::ADMIT {
        let by_a_person = act.by_a_person();
        // Not by the writer of the candidate: an agent does not bring its own text into use.
        if !by_a_person && (act.cx.actor.id == version.row.stamp.who || act.cx.for_whom.id == version.row.stamp.who) {
            return refuse(words::WRITER_ADMITS, "the writer of a candidate does not admit it: a person does, or another holder of skills.admit");
        }
        // The tier is the name's, read over every version of it at the place: a candidate born before a person
        // marked the name is protected too.
        if !by_a_person && version.tier == Some(true) && !act.flag(&keys::PROTECTED_AGENT_ADMIT) {
            return refuse(words::PROTECTED, format!("a protected skill is admitted by a person; the Setting {} would let an agent admit it", keys::PROTECTED_AGENT_ADMIT));
        }
        if head.is_some_and(|head| head.meta.version == version.meta.version) {
            return Err(version_kept());
        }
        let mut batch = moved(
            act, Batch::new(), &version, Move::Admit, head.map(|head| head.id), None,
        )?;
        if let Some(head) = head {
            batch = moved(act, batch, head, Move::Replace, None, None)?;
        }
        let but: Vec<Id> = head.map(|head| head.id).into_iter().chain([version.id]).collect();
        batch = rivals_step_back(act, batch, &versions, &version.name, &version.row.place, &but)?;
        done(&answer(SkillState::InUse, head.map(|head| head.id)), batch, receipt_words::ADMITTED)
    } else if verb == &verbs::REVERT {
        // The earlier version is in use again and the later one is a candidate. Only a version in use is reverted.
        if life::next(version.state.state, Move::Revert).is_none() {
            return refuse(words::NOT_IN_LIFE, format!("a version that is {:?} is not reverted", version.state.state));
        }
        let earlier = version.state.earlier.and_then(|earlier| versions.iter().find(|other| other.id == earlier));
        let Some(earlier) = earlier.filter(|earlier| earlier.state.state == SkillState::Replaced) else {
            return refuse(words::NOTHING_EARLIER, "this version replaced no version that can come back");
        };
        let batch = moved(act, Batch::new(), &version, Move::Revert, None, None)?;
        let batch = moved(act, batch, earlier, Move::ComeBack, None, None)?;
        done(&answer(SkillState::Candidate, Some(earlier.id)), batch, receipt_words::REVERTED)
    } else if verb == &verbs::REJECT {
        let batch = moved(act, Batch::new(), &version, Move::Reject, None, None)?;
        done(&answer(SkillState::Rejected, None), batch, receipt_words::REJECTED)
    } else if verb == &verbs::ARCHIVE {
        // The undo of a save: a version in use that replaced another gives the name back to that one.
        let earlier = (version.state.state == SkillState::InUse).then_some(version.state.earlier).flatten();
        let earlier = earlier.and_then(|earlier| versions.iter().find(|other| other.id == earlier && other.state.state == SkillState::Replaced));
        let mut batch = moved(act, Batch::new(), &version, Move::Archive, None, replaced_by)?;
        if let Some(earlier) = earlier {
            batch = moved(act, batch, earlier, Move::ComeBack, None, None)?;
        }
        done(&answer(SkillState::Archived, earlier.map(|earlier| earlier.id)), batch, receipt_words::ARCHIVED)
    } else if verb == &verbs::MARK_STALE {
        // What the caller says is no proof: a version is stale only when a source of it is really gone.
        if !source_gone(act, &version) {
            return refuse(words::NOT_IN_LIFE, "no source of this version is gone: it is not stale");
        }
        let batch = moved(act, Batch::new(), &version, Move::MarkStale, None, None)?;
        done(&answer(SkillState::Stale, None), batch, receipt_words::STALE)
    } else {
        let Some(state) = life::restored(version.state.state, version.state.before, head.is_some()) else {
            return refuse(words::NOT_IN_LIFE, format!("a version that is {:?} is not restored", version.state.state));
        };
        // A stale version comes back by a PERSON's restore, also while its source is gone (the old lifecycle's
        // reversal `Stale -> Active`, the owner's): the row then keeps how many gone sources that person accepted,
        // and one more lost source makes it stale again. Any other caller restores it only once none is gone.
        let stale = version.state.state == SkillState::Stale;
        let gone_now = gone(act, &version);
        if stale && !life::restores_stale(act.by_a_person(), life::stale_by_sources(gone_now, version.state.gone_seen)) {
            return refuse(words::SOURCE_GONE, "a source this version was made from is still gone: a person restores it");
        }
        let gone_seen = if stale { gone_now.max(version.state.gone_seen) } else { version.state.gone_seen };
        let standing = StateRow {
            state,
            since: act.cx.at,
            by: act.cx.actor.id,
            earlier: None,
            before: None,
            hits: version.state.hits,
            gone_seen,
            replaced_by: None,
        };
        let key = state_key(version.id);
        let batch = beside(act, Batch::new().expect(key.clone(), Expected::Version(version.state_row.version())), version.id, key, kinds::STATE, version.state_row.place, &standing)?;
        done(&answer(state, None), batch, receipt_words::RESTORED)
    }
}

fn check_measures(measures: &[crate::experiment_forms::RunMeasure]) -> Result<(), Refusal> {
    if measures.len() > 64 {
        return refuse(words::PAST_CEILING, "one trial has at most 64 measures");
    }
    let mut axes = std::collections::BTreeSet::new();
    for measure in measures {
        let axis = &measure.axis;
        if axis.is_empty() || axis.len() > 128 || axis.chars().any(char::is_control) {
            return refuse(
                words::INPUT_UNREADABLE,
                "an axis is 1 to 128 bytes without controls",
            );
        }
        if !axes.insert(axis) {
            return refuse(words::INPUT_UNREADABLE, "a trial names an axis twice");
        }
    }
    Ok(())
}

/// `skills.record_output`: the first answer stands, including across competing commits.
pub(crate) fn record_output(act: &Act, args: RecordOutputArgs) -> Result<Answer, Refusal> {
    let version = act.version_visible(args.skill).ok_or_else(no_such_skill)?;
    let Some(case) = act.visible_row(&args.case) else {
        return refuse(words::INPUT_UNREADABLE, "the trial case is not shown here");
    };
    if act.visible_row(&args.output).is_none() {
        return refuse(
            words::INPUT_UNREADABLE,
            "the trial output is not shown here",
        );
    }
    check_measures(&args.measures)?;
    let occurrence = crate::training_forms::occurrence(&args.case, case.version());
    let key = trial_output_key(version.id, args.campaign, occurrence);
    if act.visible_row(&key).is_some() {
        return refuse(
            words::ALREADY_MEASURED,
            "this campaign already holds the first trial",
        );
    }
    let trial = TrialOutputRow {
        campaign: args.campaign,
        skill: version.id,
        hash: version.meta.hash,
        occurrence,
        output: args.output,
        measures: args.measures,
    };
    let sources = [
        skill_key(version.id),
        args.case.clone(),
        trial.output.clone(),
    ];
    let batch = beside_from(
        act,
        Batch::new().expect(key.clone(), Expected::Absent),
        &sources,
        key,
        KIND_TRIAL_OUTPUT,
        act.cx.place,
        &trial,
    )?;
    let recorded = OutputRecorded {
        campaign: trial.campaign,
        skill: trial.skill,
        hash: trial.hash,
        case: args.case,
        output: trial.output,
    };
    done(&recorded, batch, receipt_words::OUTPUT_RECORDED)
}

fn load_record_key(origin: &[u8]) -> RowKey {
    record_key(RecordId::of(&[kinds::LOAD.as_str().as_bytes(), origin]))
}

fn load_refusal(refusal: Refusal) -> Refusal {
    match refusal.word.as_str() {
        "memory.row_erased" => Refusal::new(
            words::LOAD_ERASED,
            "this run's load of this version was erased: the erase closed its key for good; \
             load it in a new run",
        ),
        _ => refusal,
    }
}

/// `skills.load`: the run is shown exactly the hash it names. A version in use loads; one replaced since loads
/// for the run that loaded it while it was in use; a stale one does not load.
pub(crate) fn load(act: &Act, args: LoadArgs) -> Result<Answer, Refusal> {
    let version = act.version_visible(args.skill).ok_or_else(no_such_skill)?;
    if version.meta.hash != args.hash {
        return refuse(words::HASH_MOVED, "the hash named is not the hash of this version");
    }
    let key = load_key(version.id, args.run);
    let before_row = act
        .view
        .get(&key)
        .filter(|row| super::visible_at(&row.place, &act.cx.place));
    let row_place = before_row.as_ref().map_or(act.cx.place, |row| row.place);
    let before = before_row.and_then(|row| row.read_in_form::<LoadSeen>().ok());
    if version.state.state == SkillState::Stale || source_gone(act, &version) {
        return refuse(words::SOURCE_GONE, "a source this version was made from is gone: it is stale and does not load");
    }
    if !life::loads(version.state.state, before.is_some()) {
        return refuse(words::NOT_IN_USE, format!("a version that is {:?} does not load", version.state.state));
    }
    let loaded = Loaded { run: args.run, skill: version.id, hash: args.hash.clone(), whole: args.whole || before.as_ref().is_some_and(|load| load.whole) };
    let narrower = before.is_some() && !row_place.is_inside(&act.cx.place);
    let batch = match before {
        Some(load) if load.whole == loaded.whole => Batch::new(),
        before => {
            let seen = LoadSeen { run: args.run, skill: version.id, hash: args.hash, whole: loaded.whole, at: before.as_ref().map_or(act.cx.at, |load| load.at) };
            let mut origin = [
                b"load/".as_slice(),
                &version.id.to_stored(),
                &args.run.to_stored(),
                if before.is_some() {
                    b"/whole".as_slice()
                } else {
                    b""
                },
            ]
            .concat();
            if narrower {
                // This call cannot update the wider lookup row. Give each narrower place
                // its own whole record, but also recognize an existing canonical upgrade.
                let canonical_key = load_record_key(&origin);
                let place_bytes =
                    postcard::to_allocvec(&act.cx.place).expect("plain place encodes");
                origin.push(b'/');
                origin.extend_from_slice(&place_bytes);
                let scoped_key = load_record_key(&origin);
                if act.view.get(&scoped_key).is_some() || act.view.get(&canonical_key).is_some() {
                    return done(&loaded, Batch::new(), receipt_words::LOADED);
                }
            }
            // The Record's one field is hex of JSON so no word of it meets a search.
            let writer = act.writer();
            let field = hex(&serde_json::to_vec(&seen).expect("plain data"));
            let record = NewRecord {
                place: act.cx.place,
                text: String::new(),
                fields: [(super::FIELD_LOAD.to_owned(), field)].into(),
                source: source_of(&writer),
                level: level::PRIVATE,
                written_from: vec![skill_key(version.id)],
                origin,
                occurred: None,
            };
            let put = act
                .memory()
                .put_record(act.view, act.kind(&kinds::LOAD), &writer, record);
            if narrower {
                let (_, batch) = put.map_err(load_refusal)?;
                return done(&loaded, batch, receipt_words::LOADED);
            }
            let (record, batch) = put?;
            // The lookup row is written from the version and each Record that updated it,
            // so erasing any of them closes the key for this run and version.
            let mut from = before.as_ref().and_then(|_| act.memory().sources_of(act.view, &key)).map(|seen| seen.shown).unwrap_or_default();
            for source in [skill_key(version.id), record_key(record)] {
                if !from.contains(&source) {
                    from.push(source);
                }
            }
            beside_from(act, batch, &from, key, kinds::LOAD_ROW, row_place, &seen)
                .map_err(load_refusal)?
        }
    };
    done(&loaded, batch, receipt_words::LOADED)
}

/// The hook before `skills.admit` by an agent or the system: a candidate that names more needs than the version
/// in use asks a person, while `skills.admit.ask_on_more_needs` is on.
pub(crate) fn ask_on_more_needs(decl: &Declaration, cx: &ActContext, view: &dyn View, point: &HookPoint) -> HookOutcome {
    // Not handed in (tests alone): the default, off. A value that is no switch reads as on.
    let on = cx.settings.get(&keys::ASK_ON_MORE_NEEDS);
    let on = on.is_some_and(|value| value.as_bool().unwrap_or(true));
    // The point carries the call's whole input frame. An input that does not read is the verb's to refuse.
    let Some(admit) = decl.verbs.iter().find(|verb| verb.name == verbs::ADMIT) else { return HookOutcome::Continue };
    let Ok(frame) = core_pack_api::read_input(admit, &cx.place, &point.args) else { return HookOutcome::Continue };
    let Ok(args) = postcard::from_bytes::<VersionArgs>(&frame.args) else { return HookOutcome::Continue };
    let Some(candidate) = version_at(view, &cx.place, args.skill).filter(|_| on) else { return HookOutcome::Continue };
    let versions = versions_at(view, &cx.place);
    let head = in_use(&versions, &candidate.name, &candidate.row.place).map(|head| surface_of(&head.meta.needs));
    if admit_widens_needs(&candidate.surface(), head.as_ref()) {
        HookOutcome::Ask { question: "skills.admit.ask_on_more_needs: this candidate names more needs than the version in use".to_owned() }
    } else {
        HookOutcome::Continue
    }
}

#[cfg(test)]
proptest::proptest! {
    #[test]
    fn extracted_words_cannot_add_fields_or_break_utf8_at_the_description_limit(
        prefix in "(?s).{0,100}",
        padding in 1320..1380usize,
    ) {
        let text = format!("{prefix}{}\nrole: callable", "雀".repeat(padding));
        let cited = [RowKey::new(TABLE_ENTITY, vec![1])];
        let file = talk_file(Some("one: #1"), None, &[&text], &cited).unwrap();
        let parsed = read_skill_file(&file).unwrap();
        proptest::prop_assert_eq!(parsed.name, "one: #1");
        proptest::prop_assert_eq!(parsed.role, FileRole::Knowledge);
        proptest::prop_assert!(file.contains(&text));
    }
}

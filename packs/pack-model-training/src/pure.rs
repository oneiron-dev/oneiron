//! The pure parts: values in, values out. Each rule names the old file it was ported from (paths in the old
//! repository); the cases a numbered fix comment guarded are properties in `src/tests.rs`.

use crate::forms::{CheckpointPin, FilePin, Measure, RunState, Score, Seat};
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use std::collections::{BTreeMap, BTreeSet};

/// The purposes of the ids this pack makes (declared once in `words.purposes`).
pub const PURPOSE_SIDE: Purpose = Purpose::new("train.side");
pub const PURPOSE_CHECKPOINT: Purpose = Purpose::new("train.checkpoint");
pub const PURPOSE_SPEC: Purpose = Purpose::new("train.spec");
pub const PURPOSE_RUN: Purpose = Purpose::new("train.run");

/// The most rows one cut takes, and the most bytes of one line: ceilings that keep the process alive (rule 5 of
/// the core's page for every pack), set high; no policy.
pub const CUT_ROWS_MAX: usize = 1_000_000;
pub const LINE_BYTES_MAX: usize = 1 << 20;
/// The most files a checkpoint may pin, the same kind of ceiling.
pub const CHECKPOINT_FILES_MAX: usize = 4_096;

/// Why a row was left out of a cut.
pub const LEFT_DUPLICATE: Name = Name::new("train.left.duplicate");
pub const LEFT_NOT_SHOWN: Name = Name::new("train.left.not_shown");
/// A row left out of a cut because it, or the root of its source family, is sealed.
pub const LEFT_SEALED: Name = Name::new("train.left.sealed");
/// A row left out of a cut because its source family cannot be placed: a source the view does not give, or a
/// chain of sources longer than [`FAMILY_DEPTH_MAX`].
pub const LEFT_UNPLACED: Name = Name::new("train.left.unplaced");
/// A row with more than one parent somewhere in its lineage is left out until the cut accounts for every parent: its
/// words could otherwise enter on one parent's family while another parent's family is off or on the other side.
/// A row that is not a record of Memory's (an entity, a claim, an edge, a row of a plain table): the old export took
/// one kind of row, and a body the pack does not know as words is never copied raw.
pub const LEFT_KIND_NOT_TAKEN: Name = Name::new("train.left.kind_not_taken");
pub const LEFT_MANY_PARENTS: Name = Name::new("train.left.many_parents");
/// The id of a source family in `train.sources.others`: the hex of this purpose's id of the family root's key.
pub const PURPOSE_SOURCE: Purpose = Purpose::new("train.source");
/// The most steps a cut walks up a row's sources to find its family's root (rule 5: a ceiling, not a policy).
pub const FAMILY_DEPTH_MAX: usize = 64;

/// The stable id of a source family, as `train.sources.others` names it: made from the family root's key.
pub fn source_id(root: &core_pack_api::rows::store::RowKey) -> String {
    Id::of(PURPOSE_SOURCE, &[&postcard::to_allocvec(root).expect("a key encodes")]).to_hex()
}

/// One row offered to a cut: the group it splits with (its source), its content as one line, and the name of the
/// source's entry in `train.sources.others` when the row holds another person (`None`: the caller's own row, which
/// has no switch, `CHOICE[own-data]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutRow {
    pub group: Vec<u8>,
    pub line: Vec<u8>,
    pub others: Option<String>,
}

/// One side of a cut: its lines (sorted by content hash, one per line), how many rows, and the groups (sources)
/// its kept rows came from, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    pub bytes: Vec<u8>,
    pub rows: u32,
    pub groups: Vec<Vec<u8>>,
}

/// A cut: the two sides, the exact-hash overlaps between them, what was left out and why, and the entries of
/// `train.sources.others` that let rows in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cut {
    pub training: Side,
    pub held_out: Side,
    pub exact_overlaps: u64,
    pub left_out: BTreeMap<Name, u64>,
    pub others_joined: Vec<String>,
}

/// The side of a group: held out when its id's first two bytes, read as a number below 1000, fall under the share.
/// Made from the group alone, so the same rows give the same split in any order (ported from old
/// `crates/oneiron/src/training_pack/export.rs`: the family decides the side, never the order of arrival).
pub fn held_out(group: &[u8], held_out_permille: u16) -> bool {
    let id = Id::of(PURPOSE_SIDE, &[group]).to_stored();
    let n = u16::from_be_bytes([id[1], id[2]]) % 1000;
    n < held_out_permille
}

/// The most bytes one cut collects over both parts, each line counted in its escaped form with its line end. The
/// old export named no number; this is the core's default bound on one staging of large bytes
/// (`gate.large_bytes_one_max_bytes`, 64 MiB), so a cut that fits is never refused later by the core alone.
pub const SET_BYTES_MAX: u64 = 64 << 20;

/// The bytes a cut has collected so far, counted as the parts will hold them; checked at each line, before any part
/// is built.
#[derive(Default)]
pub struct Collected(u64);

impl Collected {
    /// Counts one line; refused by the ceiling's name once the parts would pass it.
    pub fn add(&mut self, content: &[u8]) -> Result<(), (Name, String)> {
        let escaped = content.iter().map(|b| if matches!(b, b'\\' | b'\n' | b'\r') { 2 } else { 1 }).sum::<u64>() + 1;
        self.0 = self.0.saturating_add(escaped);
        if self.0 > SET_BYTES_MAX {
            return Err((words::TOO_LARGE, format!("a cut collects at most SET_BYTES_MAX = {SET_BYTES_MAX} bytes, escaped, over both parts")));
        }
        Ok(())
    }
}

/// One line of a part: the row's content with `\` and the line end escaped, so one row is one line.
pub fn line_of(content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len());
    for &b in content {
        match b {
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            _ => out.push(b),
        }
    }
    out
}

/// Cuts a set (ported from old `training_pack/export.rs` `split_bytes` and `detector_corpus.rs`): the split groups
/// rows by source so near-duplicates stay on one side; a row whose content hash already stands on its side is left
/// out as a duplicate; content hashes on both sides are counted as exact overlaps; a row of another person enters
/// only while its source's entry in `train.sources.others` is on (old FIX 10194: the owner's tick before the split,
/// and the spec pins what was left out). Both sides must hold a row (old: "a training pack needs training and
/// held-out rows in separate source families").
pub fn cut(rows: &[CutRow], held_out_permille: u16, others_on: &BTreeSet<String>) -> Result<Cut, (Name, String)> {
    if rows.len() > CUT_ROWS_MAX {
        return Err((words::TOO_LARGE, format!("a cut takes at most {CUT_ROWS_MAX} rows")));
    }
    let mut cut = Cut::default();
    let mut joined = BTreeSet::new();
    // By side: content hash -> (the smallest group that holds it, its line). Of two rows with one content on one
    // side the row of the smaller group is kept, whatever the order they came in.
    let mut sides: [BTreeMap<[u8; 32], (&[u8], Vec<u8>)>; 2] = Default::default();
    for row in rows {
        if row.line.len() > LINE_BYTES_MAX {
            return Err((words::TOO_LARGE, format!("one row's content is at most {LINE_BYTES_MAX} bytes")));
        }
        if let Some(source) = &row.others {
            if !others_on.contains(source) {
                *cut.left_out.entry(words::SOURCE_OFF).or_default() += 1;
                continue;
            }
            joined.insert(source.clone());
        }
        let side = &mut sides[held_out(&row.group, held_out_permille) as usize];
        let hash = BlobHash::of(&row.line).0;
        match side.get_mut(&hash) {
            Some(kept) => {
                *cut.left_out.entry(LEFT_DUPLICATE).or_default() += 1;
                if row.group.as_slice() < kept.0 {
                    kept.0 = &row.group;
                }
            }
            None => {
                side.insert(hash, (&row.group, line_of(&row.line)));
            }
        }
    }
    cut.exact_overlaps = sides[0].keys().filter(|hash| sides[1].contains_key(*hash)).count() as u64;
    let part = |lines: &BTreeMap<[u8; 32], (&[u8], Vec<u8>)>| Side {
        bytes: lines.values().flat_map(|(_, line)| line.iter().copied().chain([b'\n'])).collect(),
        rows: lines.len() as u32,
        groups: lines.values().map(|(group, _)| group.to_vec()).collect::<BTreeSet<_>>().into_iter().collect(),
    };
    cut.training = part(&sides[0]);
    cut.held_out = part(&sides[1]);
    cut.others_joined = joined.into_iter().collect();
    if cut.training.rows == 0 || cut.held_out.rows == 0 {
        return Err((words::SET_EMPTY, "a set needs training and held-out rows in separate sources".into()));
    }
    Ok(cut)
}

/// A checkpoint file's name (ported from old `training_pack/custody.rs` `file_name`): relative, plain segments, no
/// control character, no back slash.
pub fn file_name_plain(name: &str) -> bool {
    !(name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
        || name.split('/').any(|part| matches!(part, "" | "." | "..")))
}

/// A load file admitted by its kind (old `custody.rs` `file_name`): a plain relative name; a weight shard is
/// safetensors.
pub fn kind_admits(kind: crate::forms::FileKind, name: &str) -> Result<(), String> {
    if !file_name_plain(name) || !pin_shaped(name, FILE_NAME_BYTES_MAX) || (kind == crate::forms::FileKind::Weights && !is_weights(name)) {
        return Err(format!("a checkpoint file is named by a plain relative path of at most {FILE_NAME_BYTES_MAX} letters, digits and `._-/`; a weight shard is safetensors"));
    }
    Ok(())
}

/// The files a recipe writes (a run's outputs): load files admitted by their kinds, each named once, at least one
/// weight shard, at most `OUTPUTS_MAX` (gpu-jobs' `gpu.workload.outputs_max`, default 32).
pub fn writes_well_formed(writes: &[(crate::forms::FileKind, String)]) -> Result<(), String> {
    let names: BTreeSet<&String> = writes.iter().map(|(_, name)| name).collect();
    if writes.is_empty() || writes.len() > OUTPUTS_MAX || names.len() != writes.len() || !writes.iter().any(|(kind, _)| *kind == crate::forms::FileKind::Weights) {
        return Err(format!("a recipe writes between 1 and {OUTPUTS_MAX} files, each named once, at least one weight shard"));
    }
    writes.iter().try_for_each(|(kind, name)| kind_admits(*kind, name))
}

/// The most outputs one workload names at gpu-jobs (its `gpu.workload.outputs_max`, default 32).
pub const OUTPUTS_MAX: usize = 32;

/// The longest file name a checkpoint pins, and the longest base pin.
pub const FILE_NAME_BYTES_MAX: usize = 255;
pub const MODEL_PIN_BYTES_MAX: usize = 200;

/// A pin of a fixed shape (the run's row is in a table no erase reaches, so it holds no caller's free text, the
/// lead's group B, line 9): 1 to `max` ASCII letters, digits and `._-/@`.
pub fn pin_shaped(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/@".contains(&b))
}

/// A seat's role or question and a recipe are names of the core's shape (segments of a-z, 0-9, `_`, `-` joined by
/// `.`, at most 96 bytes): ids, never a caller's words.
pub fn name_shaped(text: &str) -> bool {
    Name::parse(text).is_ok()
}

/// A weight shard (old: `CheckpointFileKind::Weights` must be `.safetensors`).
pub fn is_weights(name: &str) -> bool {
    name.ends_with(".safetensors")
}

/// A checkpoint as declared (ported from old `custody.rs` `keep_checkpoint` and `PinnedCheckpoint::verify`): every
/// file plain and named once, at least one weight shard.
pub fn checkpoint_well_formed(pin: &CheckpointPin) -> Result<(), String> {
    if pin.files.is_empty() || pin.files.len() > CHECKPOINT_FILES_MAX {
        return Err(format!("a checkpoint pins between 1 and {CHECKPOINT_FILES_MAX} files"));
    }
    let mut names = BTreeSet::new();
    for file in &pin.files {
        // The refusal never repeats the caller's text: a refusal is kept in the receipt.
        if !file_name_plain(&file.name) || !pin_shaped(&file.name, FILE_NAME_BYTES_MAX) {
            return Err(format!("a checkpoint file is named by a plain relative path of at most {FILE_NAME_BYTES_MAX} letters, digits and `._-/`"));
        }
        if !names.insert(&file.name) {
            return Err("a checkpoint names each file once".into());
        }
    }
    if !pin.files.iter().any(|file| is_weights(&file.name)) {
        return Err("a checkpoint needs at least one safetensors weight shard".into());
    }
    Ok(())
}

/// A base model names its source as `<repository>@<revision>` with an immutable revision (ported from old
/// `training_pack/custody.rs` `SourcePin::validate`): a blank part, or a moving name, is refused.
pub fn source_immutable(model: &str) -> Result<(), String> {
    match model.rsplit_once('@') {
        Some((repository, revision)) if pin_shaped(model, MODEL_PIN_BYTES_MAX) && pin_shaped(repository, MODEL_PIN_BYTES_MAX) && pin_shaped(revision, MODEL_PIN_BYTES_MAX) && !matches!(revision, "main" | "master" | "latest" | "HEAD") => Ok(()),
        Some(_) if !pin_shaped(model, MODEL_PIN_BYTES_MAX) => Err(format!("a base is a pin of at most {MODEL_PIN_BYTES_MAX} letters, digits and `._-/@`")),
        _ => Err("a base names a repository and an immutable revision (`<repository>@<revision>`)".into()),
    }
}

/// The digest of a checkpoint: its model and every file's name, length and hash, sorted by name (old
/// `PinnedCheckpoint::content_hash` pinned the complete load set the same way).
pub fn checkpoint_digest(pin: &CheckpointPin) -> Id {
    let mut files: Vec<&FilePin> = pin.files.iter().collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let encoded: Vec<Vec<u8>> = files.iter().map(|f| postcard::to_allocvec(f).expect("a file pin encodes")).collect();
    let mut parts: Vec<&[u8]> = vec![pin.model.as_bytes()];
    parts.extend(encoded.iter().map(Vec::as_slice));
    Id::of(PURPOSE_CHECKPOINT, &parts)
}

/// One returned file checked against its pin (old `custody.rs` `read_pin`: "content hash or length mismatch").
pub fn file_matches(pin: &FilePin, bytes: &[u8]) -> bool {
    bytes.len() as u64 == pin.bytes && BlobHash::of(bytes) == pin.hash
}

/// One probe as read from a checkpoint or its export: the hash of its tokens, its raw logits, its argmax.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeRead {
    pub id: String,
    pub tokens: [u8; 32],
    pub logits: Vec<f64>,
    pub argmax: u64,
}

/// How many probes of the export reproduce the checkpoint's (ported from old
/// `crates/oneiron-server/src/ai_host/training_pack/parity.rs` `candle_parity`): the same tokens, every logit within
/// the tolerance of a finite reference, the same argmax. The export must cover the probes EXACTLY (old
/// `connector.rs` lines 126 to 173): a probe it did not read, one it read twice, or one the reference does not hold
/// matches nothing at all; so does a tolerance that is not finite or below zero. Both sets are indexed by id once.
pub fn probes_matched(reference: &[ProbeRead], export: &[ProbeRead], tolerance: f64) -> u32 {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return 0;
    }
    let mut by_id = BTreeMap::new();
    if export.iter().any(|read| by_id.insert(read.id.as_str(), read).is_some()) {
        return 0;
    }
    let ids: BTreeSet<&str> = reference.iter().map(|probe| probe.id.as_str()).collect();
    if ids.len() != reference.len() || !by_id.keys().copied().eq(ids.iter().copied()) {
        return 0;
    }
    reference
        .iter()
        .filter(|probe| {
            by_id.get(probe.id.as_str()).is_some_and(|read| {
                read.tokens == probe.tokens
                    && read.logits.len() == probe.logits.len()
                    && probe.logits.iter().zip(&read.logits).all(|(r, a)| r.is_finite() && (a - r).abs() <= tolerance)
                    && read.argmax == probe.argmax
            })
        })
        .count() as u32
}

/// The trainer's probe report holds (old `training_pack/connector.rs` lines 145 to 165): at least one probe, each
/// named once, every logit difference finite and not below zero, and no probe whose argmax flipped between the
/// checkpoint and its export.
/// The pack's probe plan as a start names it: a harness pinned at an immutable revision, each probe once by a name.
pub fn probe_plan_well_formed(plan: &crate::forms::ProbePlan) -> Result<(), String> {
    source_immutable(&plan.harness)?;
    let ids: BTreeSet<&str> = plan.cases.iter().map(|c| c.id.as_str()).collect();
    if plan.cases.is_empty() || ids.len() != plan.cases.len() || !ids.iter().all(|id| name_shaped(id)) {
        return Err("a probe plan names at least one probe, each once, by a name".into());
    }
    Ok(())
}

/// The report covers exactly the pinned probes (old `check_export`'s `probe_coverage_matches`): none left out, none
/// the pack did not pin, none twice.
pub fn probe_report_covers(plan: &crate::forms::ProbePlan, probes: &[crate::forms::ProbeOutcome]) -> bool {
    let pinned: BTreeSet<&str> = plan.cases.iter().map(|c| c.id.as_str()).collect();
    probes.len() == pinned.len() && probes.iter().map(|p| p.probe.as_str()).collect::<BTreeSet<_>>() == pinned
}

pub fn probe_report_holds(probes: &[crate::forms::ProbeOutcome]) -> bool {
    let mut names = BTreeSet::new();
    !probes.is_empty()
        && probes.iter().all(|p| names.insert(p.probe.as_str()) && p.max_logit_difference.is_finite() && p.max_logit_difference >= 0.0 && p.training_argmax == p.export_argmax)
}

/// Every measure named and finite (intent #8773: a number that is not finite has no form and is refused).
pub fn measures_finite(measures: &[Measure]) -> bool {
    measures.iter().all(|m| !m.name.trim().is_empty() && m.value.is_finite())
}

/// A score counts only for the exact checkpoint and held-out part, with cases equal to the held-out rows and
/// finite measures (ported from old `training_pack/promotion.rs` `validate_eval`).
pub fn score_counts(score: &Score, checkpoint: Id, held_out: BlobHash, held_out_rows: u32) -> Result<(), Name> {
    if score.checkpoint != checkpoint
        || score.held_out != held_out
        || score.cases != u64::from(held_out_rows)
        || score.cases == 0
        || score.result.is_empty()
        || score.harness.trim().is_empty()
    {
        return Err(words::NOT_THIS_RESULT);
    }
    if !measures_finite(&score.result) || !measures_finite(&score.replaced) {
        return Err(words::NOT_FINITE);
    }
    Ok(())
}

/// A paired trial of a question's head against the answerer it would replace (ported from old
/// `training_pack/question_trials.rs` `QuestionTrialMeasure`): every number that can be unknown is an `Option`.
#[derive(Clone, Debug, PartialEq)]
pub struct Trial {
    pub cases: u64,
    pub unknown_cases: u64,
    pub quality_low: Option<f64>,
    pub noise: Option<f64>,
    pub head_cost: f64,
    pub incumbent_cost: Option<f64>,
    pub head_latency_ms: f64,
    pub incumbent_latency_ms: f64,
}

/// The head wins: quality not worse within the noise, cost and time strictly lower, on a complete set of finite
/// numbers with no unknown case (old `QuestionTrialMeasure::wins`, kept rule for rule).
pub fn trial_wins(t: &Trial) -> bool {
    let (Some(low), Some(noise), Some(incumbent_cost)) = (t.quality_low, t.noise, t.incumbent_cost) else {
        return false;
    };
    [low, noise, incumbent_cost, t.head_cost, t.head_latency_ms, t.incumbent_latency_ms].iter().all(|v| v.is_finite())
        && t.cases > 0
        && t.unknown_cases == 0
        && noise >= 0.0
        && low >= -noise
        && t.head_cost < incumbent_cost
        && t.head_latency_ms < t.incumbent_latency_ms
}

/// A result may be bound (TRAIN-I5): a scored run with no overlap; against a score that did not pass only by the
/// Owner's explicit choice. Overlap, a custody failure and every other state refuse whatever the choice.
pub fn may_bind(state: &RunState, exact_overlaps: u64, against_the_score: bool) -> Result<(), Name> {
    if exact_overlaps > 0 {
        return Err(words::OVERLAP);
    }
    match state {
        RunState::Scored { better: true } => Ok(()),
        RunState::Scored { better: false } if against_the_score => Ok(()),
        RunState::Scored { better: false } => Err(words::NOT_BETTER),
        RunState::Overlap => Err(words::OVERLAP),
        _ => Err(words::WRONG_STATE),
    }
}

/// The state a run in "binding" settles to at the next read (`CHOICE[bind-two-commits]`): "bound" when the seat's
/// key names this result, else "scored" (the nested set did not land, or another bind stands).
pub fn settle_binding(seat_names_result: bool, passed: bool) -> RunState {
    if seat_names_result { RunState::Bound } else { RunState::Scored { better: passed } }
}

/// What `train.unbind` puts back: the value the bind replaced, only while the seat still names this result; after
/// someone changed the seat, nothing is set back.
pub fn unbind_value(seat_now: &[String], offer: &str, replaced: &[String]) -> Option<Vec<String>> {
    (seat_now.len() == 1 && seat_now[0] == offer).then(|| replaced.to_vec())
}

/// The offer name a bound result is served under, by the checkpoint's digest. // NAMES[local-inference]
pub fn offer_of(checkpoint: Id) -> String {
    format!("train/{}", checkpoint.to_hex())
}

/// The most measures a result is shown with for binding (old `task_verb/training_swap_ask/question.rs`,
/// `QUESTION_METRICS`); the rest are counted.
pub const SHOWN_MEASURES: usize = 8;

/// What a result is shown with for binding: the checkpoint's digest, at most eight measures sorted by name, and how
/// many more there are.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownForBinding {
    pub checkpoint: Id,
    pub measures: Vec<Measure>,
    pub more: u32,
}

/// Which result may be shown for binding (TRAIN-I5; old `training_pack/mod.rs` `can_propose_swap` and the old ask
/// of `training_swap_ask.rs`): a role's seat, no exact overlap, the custody passed, a score that passed with the
/// harness the run names. A question's head is not shown here: its paired trial decides (`trial_wins`).
pub fn shown_for_binding(seat: &Seat, exact_overlaps: u64, custody_passed: bool, score: &Score, harness: &str) -> Option<ShownForBinding> {
    let shown = matches!(seat, Seat::Role { .. }) && exact_overlaps == 0 && custody_passed && score.passed && score.harness == harness;
    shown.then(|| {
        let mut measures = score.result.clone();
        measures.sort_by(|a, b| a.name.cmp(&b.name));
        let more = measures.len().saturating_sub(SHOWN_MEASURES) as u32;
        measures.truncate(SHOWN_MEASURES);
        ShownForBinding { checkpoint: score.checkpoint, measures, more }
    })
}

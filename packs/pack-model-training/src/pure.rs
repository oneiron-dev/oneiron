//! The pure parts: values in, values out. Each rule names the old file it was ported from (paths in the old
//! repository); the cases a numbered fix comment guarded are properties in `src/tests.rs`.

use crate::formats::is_weights;
use crate::forms::{
    CheckpointPin, EvaluationPinned, FilePin, Judging, Measure, Named, RunState, Score, Seat,
};
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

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
/// The most measures, the most probes and the longest timeline of a service's report that a run's row holds, the same
/// kind of ceiling.
pub const TOLD_MAX: usize = 4_096;

/// Why a row was left out of a cut.
pub const LEFT_DUPLICATE: Name = Name::new("train.left.duplicate");
pub const LEFT_NOT_SHOWN: Name = Name::new("train.left.not_shown");
/// A row left out of a cut because it, or a row anywhere in its lineage, is sealed.
pub const LEFT_SEALED: Name = Name::new("train.left.sealed");
/// A row left out of a cut because its source family cannot be placed: a source the view does not give (it may be
/// sealed), or a chain of sources longer than [`FAMILY_DEPTH_MAX`].
pub const LEFT_UNPLACED: Name = Name::new("train.left.unplaced");
/// A row that holds no words (a conversation, a session), one whose form this build does not read, and a part of a
/// set: a body the pack does not know as words is never copied raw.
pub const LEFT_KIND_NOT_TAKEN: Name = Name::new("train.left.kind_not_taken");
/// The id of a source family: the hex of this purpose's id of the family root's key.
pub const PURPOSE_SOURCE: Purpose = Purpose::new("train.source");
/// The most steps a cut walks up a row's sources to find its family's roots (rule 5: a ceiling, not a policy).
pub const FAMILY_DEPTH_MAX: usize = 64;

/// The stable id of a source family, as `RunRow::others_joined` names it: made from the family root's key.
pub fn source_id(root: &core_pack_api::rows::store::RowKey) -> String {
    family_id(&postcard::to_allocvec(root).expect("a key encodes"))
}

/// [`source_id`] of the family a row of a cut splits with: its group is the encoded key of the family's root.
pub fn family_id(group: &[u8]) -> String {
    Id::of(PURPOSE_SOURCE, &[group]).to_hex()
}

/// One row offered to a cut: the group it splits with (the encoded key of its family's root), its content as one
/// line, and the sources by which its family holds words that are not the caller's own (`None`: it holds none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutRow {
    pub group: Vec<u8>,
    pub line: Vec<u8>,
    pub others: Option<Rc<BTreeSet<String>>>,
}

/// One side of a cut: its lines, how many, and the groups (sources) they came from, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    pub bytes: Vec<u8>,
    pub rows: u32,
    pub groups: Vec<Vec<u8>>,
}

/// A cut: the two sides, the exact-hash overlaps between them, what was left out and why, and the sources by which
/// words that are not the caller's own were joined.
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
    /// Counts one line of plain words, escaped; refused by the ceiling's name once the parts would pass it.
    pub fn add(&mut self, content: &[u8]) -> Result<(), (Name, String)> {
        let escaped = |b: &u8| if matches!(b, b'\\' | b'\n' | b'\r') { 2 } else { 1 };
        self.add_laid(content.iter().map(escaped).sum())
    }

    /// Counts one line that its part holds as it is, with its line end.
    pub fn add_laid(&mut self, bytes: u64) -> Result<(), (Name, String)> {
        self.0 = self.0.saturating_add(bytes).saturating_add(1);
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

/// Cuts a set (ported from old `training_pack/export.rs` `split_bytes` and `detector_corpus.rs`) as a call that names
/// no choice of layout gets it: the split groups rows by source so near-duplicates stay on one side; a row whose
/// content hash already stands on its side is left out as a duplicate; content hashes on both sides are counted as
/// exact overlaps; another writer's row enters as the caller's own does, and its source is named in the cut. Both
/// sides must hold a row (old: "a training pack needs training and held-out rows in separate source families").
/// `held_out_at`: the rows held out by their place in `rows`, whatever their source; empty: the split by source.
pub fn cut(
    rows: &[CutRow],
    held_out_permille: u16,
    held_out_at: &BTreeSet<usize>,
) -> Result<Cut, (Name, String)> {
    use crate::set_layout::{Layout, Split, lay};
    let split = if held_out_at.is_empty() {
        Split::BySource(held_out_permille)
    } else {
        Split::At(held_out_at.clone())
    };
    let layout = Layout {
        content: Default::default(),
        order: Default::default(),
        repeats: Default::default(),
        split,
    };
    lay(rows, &layout).map(|laid| laid.cut)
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

/// The longest file name a checkpoint pins, and the longest base pin.
pub const FILE_NAME_BYTES_MAX: usize = 255;
pub const MODEL_PIN_BYTES_MAX: usize = 200;

/// A pin of a fixed shape (the run's row is in a table no erase reaches, so it holds no caller's free text, the
/// lead's group B, line 9): 1 to `max` ASCII letters, digits and `._-/@`.
pub fn pin_shaped(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/@".contains(&b))
}

/// A text the compute told, as a run's row may hold it: itself when it has the shape of a pin, else its hash in hex.
pub fn as_pinned(told: &str) -> String {
    if pin_shaped(told, FILE_NAME_BYTES_MAX) {
        return told.into();
    }
    BlobHash::of(told.as_bytes()).to_hex()
}

/// A seat's role or question and a recipe are names of the core's shape (segments of a-z, 0-9, `_`, `-` joined by
/// `.`, at most 96 bytes): ids, never a caller's words.
pub fn name_shaped(text: &str) -> bool {
    Name::parse(text).is_ok()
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
        return Err("a checkpoint needs at least one weight shard, safetensors or GGUF".into());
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

/// The spec of a run that pinned a plan: the fingerprint of the training part and of the plan, whole. No part of the
/// plan changes and leaves the spec as it was.
pub fn spec_of_plan(training: &BlobHash, plan: &crate::forms::PinnedPlan) -> Id {
    let plan = postcard::to_allocvec(plan).expect("a plan encodes");
    Id::of(PURPOSE_SPEC, &[&training.0, &plan])
}

/// The spec of a run that pinned a plan and, beside it, what it names on the machine's own disk: the fingerprint of the
/// training part, of the plan and of that, whole. A plan that names nothing there has the spec [`spec_of_plan`] gives.
pub fn spec_of_pinned(
    training: &BlobHash,
    plan: &crate::forms::PinnedPlan,
    on_disk: Option<&crate::forms::OnDisk>,
) -> Id {
    let Some(on_disk) = on_disk else {
        return spec_of_plan(training, plan);
    };
    let plan = postcard::to_allocvec(plan).expect("a plan encodes");
    let on_disk = postcard::to_allocvec(on_disk).expect("what a plan names on the disk encodes");
    Id::of(PURPOSE_SPEC, &[&training.0, &plan, &on_disk])
}

/// The spec of a run that pinned a plan, what it names on the machine's own disk, and its build steps: the fingerprint
/// of the training part, of the plan, of what it names there (or that it names nothing) and of every step as it was
/// pinned, its key and whether it was served (with the result and the pins of its outputs) or is built. A run with no
/// build step has the spec [`spec_of_pinned`] gives.
pub fn spec_of_built(
    training: &BlobHash,
    plan: &crate::forms::PinnedPlan,
    on_disk: Option<&crate::forms::OnDisk>,
    build: &[crate::forms::PinnedStep],
) -> Id {
    if build.is_empty() {
        return spec_of_pinned(training, plan, on_disk);
    }
    let plan = postcard::to_allocvec(plan).expect("a plan encodes");
    let on_disk = postcard::to_allocvec(&on_disk).expect("what a plan names on the disk encodes");
    let build = postcard::to_allocvec(build).expect("a run's build steps encode");
    Id::of(PURPOSE_SPEC, &[&training.0, &plan, &on_disk, &build])
}

/// What a run's evaluation is made of: the run, and all its unit is shown and runs.
pub const PURPOSE_EVALUATION: Purpose = Purpose::new("train.evaluation");

/// The most bytes of one record a program hands back: it is read whole, and kept beside the run.
pub const RECORD_BYTES_MAX: u64 = 1 << 20;
/// The longest name and the longest unit word of a number in a record.
pub const RECORD_NAME_BYTES_MAX: usize = 64;
pub const RECORD_UNIT_BYTES_MAX: usize = 32;

/// The spec of a run whose start names how it is judged: that of its plan and its build steps (its seed is a word of
/// its command by then), and how it is judged, the checkpoint it goes on from among it. Of any other run, that of its
/// plan and its build steps.
pub fn spec_of_judged(
    training: &BlobHash,
    plan: &crate::forms::PinnedPlan,
    on_disk: Option<&crate::forms::OnDisk>,
    build: &[crate::forms::PinnedStep],
    judging: Option<&Judging>,
) -> Id {
    let spec = spec_of_built(training, plan, on_disk, build);
    let Some(judging) = judging else {
        return spec;
    };
    let judging = postcard::to_allocvec(judging).expect("how a run is judged encodes");
    Id::of(PURPOSE_SPEC, &[&spec.to_stored(), &judging])
}

/// The spec of a run's evaluation: the run, and what its unit is shown and runs.
pub fn spec_of_evaluation(run: Id, pinned: &EvaluationPinned) -> Id {
    let pinned = postcard::to_allocvec(pinned).expect("an evaluation's pin encodes");
    Id::of(PURPOSE_EVALUATION, &[&run.to_stored(), &pinned])
}

/// A record as a program hands it back: a JSON list of `{"name": .., "number": .., "unit": ..}`, every name once and
/// every number finite, names and unit words each one plain word, and at most `names_max` names (`None`, the Setting
/// not set: free, as many as fit in [`RECORD_BYTES_MAX`]). `None`: the bytes are no such record. No name means anything
/// here.
pub fn record_of(bytes: &[u8], names_max: Option<usize>) -> Option<Vec<Named>> {
    if bytes.len() as u64 > RECORD_BYTES_MAX {
        return None;
    }
    let record: Vec<Named> = serde_json::from_slice(bytes).ok()?;
    let mut names = BTreeSet::new();
    let fits = |named: &Named| {
        pin_shaped(&named.name, RECORD_NAME_BYTES_MAX)
            && pin_shaped(&named.unit, RECORD_UNIT_BYTES_MAX)
            && named.number.is_finite()
    };
    let whole = names_max.is_none_or(|most| record.len() <= most)
        && record
            .iter()
            .all(|named| fits(named) && names.insert(named.name.clone()));
    whole.then_some(record)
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
/// caller's explicit choice. Overlap, a custody failure and every other state refuse whatever the choice.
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
pub fn unbind_value<T: Clone>(seat_now: &[String], offer: &str, replaced: &T) -> Option<T> {
    (seat_now.len() == 1 && seat_now[0] == offer).then(|| replaced.clone())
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

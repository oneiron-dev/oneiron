// PORTED FROM crates/oneiron/src/critic/validation.rs, crates/oneiron/src/critic/findings.rs, crates/oneiron/src/critic/review/questions.rs, crates/oneiron/src/critic/review/outcomes.rs @ fc850abbb26
//! The pack's pure rules, values in and values out. PORT of the old `critic/validation.rs` (a
//! finding's shape and bounds), `critic/findings.rs` (the join of doubles and its confidence), the
//! triage of `critic.rs` (`triage_critiques_with_exploration`, `soft_verdict`) and the anchor rule of
//! `critic/review/outcomes.rs` with `critic/reliability.rs` (agreement among critics is no anchor).

use crate::forms::{
    Anchor, CriticAsked, FindingArgs, FindingBody, Flaw, FlawPlace, JoinedFinding, ReviewArgs, Scores, Scoring, Severity, Verdict, WeightSource,
    WeightUsed,
};
use crate::{keys, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

/// The purpose a flaw's identity is made for (one place instead of many: a1).
pub const FLAW_PURPOSE: Purpose = Purpose::new("critic.flaw.id");
/// The purpose of a critic's spawn key, from the review and the critic (CRIT-I5).
pub const RUN_PURPOSE: Purpose = Purpose::new("critic.run.id");

/// The confidence at or above which a joined finding (and a triage) resolves with no person: the old
/// code's literal `0.9`, per mille.
// CHOICE[CRIT-threshold]: the old triage passed the literal 0.9; the brief makes no key of it, so it stays the rule's constant.
pub const AUTO_RESOLVE_PER_MILLE: u16 = 900;

/// The bounds in force for one act, read from its Settings (each a key with the old number as its default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub ref_bytes: usize,
    pub id_bytes: usize,
    pub flaw_kind_bytes: usize,
    pub lens_bytes: usize,
    pub edit_bytes: usize,
}

fn unreadable(why: impl Into<String>) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, why)
}

/// Old `validate_text`: not empty, at most `max` bytes. The refusal names the key that bounds it.
pub fn check_text(text: &str, max: usize, field: &str, key: &Name) -> Result<(), Refusal> {
    if text.is_empty() {
        return Err(unreadable(format!("{field} must not be empty")));
    }
    if text.len() > max {
        return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("{field} exceeds {max} bytes (the key {key})")));
    }
    Ok(())
}

/// Old `validate_identifier`: a text that starts with a lowercase ASCII letter and holds only
/// lowercase ASCII letters, digits and underscores.
pub fn check_token(text: &str, max: usize, field: &str, key: &Name) -> Result<(), Refusal> {
    check_text(text, max, field, key)?;
    let mut bytes = text.bytes();
    if !bytes.next().is_some_and(|first| first.is_ascii_lowercase()) {
        return Err(unreadable(format!("{field} must start with an ASCII lowercase letter")));
    }
    if !bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_') {
        return Err(unreadable(format!("{field} must contain only ASCII lowercase letters, digits, or underscores")));
    }
    Ok(())
}

/// Old `validate_flaw`: its kind a token, a byte range not empty. Whether the range is inside the
/// work needs the work's text: [`flaw_fits`].
pub fn check_flaw(flaw: &Flaw, bounds: &Bounds) -> Result<(), Refusal> {
    check_token(&flaw.kind, bounds.flaw_kind_bytes, "flaw kind", &keys::FLAW_KIND_BYTES_MAX)?;
    if let FlawPlace::BodyBytes { start, end } = flaw.place
        && start >= end
    {
        return Err(unreadable("a flaw's byte range is empty"));
    }
    Ok(())
}

/// Old `flaw_fits_review_state`: the whole work always fits; a byte range fits only inside the
/// work's text and on character boundaries. With no text to count in, a range names no place.
pub fn flaw_fits(flaw: &Flaw, text: Option<&str>) -> bool {
    match flaw.place {
        FlawPlace::WholeTarget => true,
        FlawPlace::BodyBytes { start, end } => {
            let (Some(text), Ok(start), Ok(end)) = (text, usize::try_from(start), usize::try_from(end)) else {
                return false;
            };
            start < end && end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end)
        }
    }
}

/// The shape of a review's input (old `review_artifact`'s checks): at least one critic, each lens a
/// token and asked once, the prompt's reference in bounds.
pub fn check_review(args: &ReviewArgs, bounds: &Bounds) -> Result<(), Refusal> {
    if args.critics.is_empty() {
        return Err(unreadable("a review asks at least one critic"));
    }
    check_text(&args.prompt, bounds.id_bytes, "prompt artifact id", &keys::ID_BYTES_MAX)?;
    let mut lenses = BTreeSet::new();
    for critic in &args.critics {
        check_token(&critic.lens, bounds.lens_bytes, "lens id", &keys::LENS_BYTES_MAX)?;
        if !lenses.insert(critic.lens.as_str()) {
            return Err(unreadable("review lens requires a unique critic"));
        }
    }
    Ok(())
}

/// The shape of a finding (old `validate_critique_artifact` and the typed questions of
/// `review/questions.rs`): the hard check is answered exactly when the lens has one; every evidence
/// reference is kept and checked, and their count refuses nothing (FIX 9939); the edit in bounds; the flaw's shape.
pub fn check_finding(args: &FindingArgs, lens: &CriticAsked, bounds: &Bounds) -> Result<(), Refusal> {
    if args.hard_check_passed.is_some() != lens.hard_check {
        return Err(unreadable("the lens's hard check is answered exactly when the lens has one"));
    }
    for evidence in &args.evidence {
        check_text(evidence, bounds.ref_bytes, "evidence_ref", &keys::REF_BYTES_MAX)?;
    }
    if let Some(edit) = &args.suggested_edit {
        check_text(edit, bounds.edit_bytes, "suggested_edit", &keys::EDIT_BYTES_MAX)?;
    }
    if let Some(flaw) = &args.flaw {
        check_flaw(flaw, bounds)?;
    }
    Ok(())
}

/// A flaw's identity in the reviewed row: the core's fingerprint of the row, the kind and the place.
pub fn flaw_id(subject: &RowKey, flaw: &Flaw) -> Id {
    let place = match flaw.place {
        FlawPlace::WholeTarget => Vec::new(),
        FlawPlace::BodyBytes { start, end } => [start.to_be_bytes(), end.to_be_bytes()].concat(),
    };
    Id::of(FLAW_PURPOSE, &[subject.table.as_str().as_bytes(), &subject.key, flaw.kind.as_bytes(), &place])
}

/// A critic's spawn key (`SpawnArgs::id`): from the review and the critic (CRIT-I5), so the same review asked
/// again sends the same key and `dispatch.spawn` answers the child that exists. It is not the child's id: the
/// review keeps the child the spawn answered.
pub fn spawn_key(review: &Id, critic: &CriticAsked) -> Id {
    Id::of(RUN_PURPOSE, &[&review.to_stored(), &critic.definition.to_stored(), critic.lens.as_bytes()])
}

/// How cautious a verdict is: discard, then revise, then accept.
fn caution(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::Accept => 0,
        Verdict::Revise => 1,
        Verdict::Discard => 2,
    }
}

/// Old `CritiqueSeverity::score_multiplier`, in quarters.
fn severity_quarters(severity: Severity) -> u64 {
    match severity {
        Severity::Info => 1,
        Severity::Low => 2,
        Severity::Medium => 4,
        Severity::High => 6,
        Severity::Blocking => 8,
    }
}

/// What `outcome-attribution` knows of one critic: the Beta form's two parameters, per mille, and how
/// many outcomes it counted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reliability {
    pub alpha: f64,
    pub beta: f64,
    pub runs: u64,
}

impl Reliability {
    fn mean(&self) -> f64 {
        self.alpha / (self.alpha + self.beta)
    }
}

/// The weight of each critic in a triage (old `triage_weight` and the default of a critic with no
/// row): with a row, its mean plus the exploration bonus; with none, 0.5 plus the bonus of an
/// unseen critic. With no row for any critic every critic weighs the same (CRIT-I3).
pub fn weights(critics: &[(Id, Option<Reliability>)], explore_per_mille: i64) -> Vec<WeightUsed> {
    let exploration = explore_per_mille.max(0) as f64 / 1000.0;
    let total: u64 = critics.iter().filter_map(|(_, row)| row.map(|r| r.runs)).fold(0, u64::saturating_add);
    critics
        .iter()
        .map(|(definition, row)| {
            let weight = match row {
                Some(r) => {
                    let (a, b) = (r.alpha, r.beta);
                    let spread = (a * b / ((a + b) * (a + b) * (a + b + 1.0))).sqrt();
                    r.mean() + exploration * spread * (2.0 * (total.max(1) as f64).ln()).max(0.0).sqrt()
                }
                None => 0.5 + exploration * (2.0 * (total as f64 + 1.0).ln()).sqrt(),
            };
            let source = if row.is_some() { WeightSource::Attribution } else { WeightSource::Equal };
            WeightUsed { definition: *definition, weight: per_mille(weight), source }
        })
        .collect()
}

fn per_mille(value: f64) -> u16 {
    (value * 1000.0).round().clamp(0.0, f64::from(u16::MAX)) as u16
}

/// One finding as the triage reads it: its id, the critic's definition and its body.
pub struct Read<'a> {
    pub id: Id,
    pub definition: Id,
    pub hard_check: bool,
    pub body: &'a FindingBody,
}

/// A finding's opinion, for votes: its verdict, evidence (sorted, each once) and edit (its words
/// joined by one space, lowercased). A critic's repeated opinion counts once.
fn opinion(body: &FindingBody) -> (Verdict, Vec<String>, String) {
    let evidence: BTreeSet<String> = body.evidence.iter().cloned().collect();
    let edit = body.suggested_edit.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    (body.verdict, evidence.into_iter().collect(), edit)
}

/// The key a finding joins on: its flaw's identity, or its own id when it names no flaw.
fn join_key(subject: &RowKey, read: &Read<'_>) -> Id {
    read.body.flaw.as_ref().map_or(read.id, |flaw| flaw_id(subject, flaw))
}

/// Old `merge_findings`: findings that name one flaw at one place are one; out of scope ones are
/// left out. The most cautious verdict wins and a mix is a conflict; the confidence is the Beta mean
/// of the critics that give the verdict (each critic and lens once; a critic with no row counts
/// (1, 1)); severities take the highest; evidence is the union (counted: no word is copied); the edit is the
/// first, by finding id, of a finding that gives the verdict (named by that finding's id). Ranked by severity, then confidence, highest first, then key.
pub fn join(subject: &RowKey, findings: &[Read<'_>], rows: &BTreeMap<Id, Reliability>) -> Vec<JoinedFinding> {
    let mut groups: BTreeMap<Id, Vec<&Read<'_>>> = BTreeMap::new();
    for read in findings.iter().filter(|read| !read.body.out_of_scope) {
        groups.entry(join_key(subject, read)).or_default().push(read);
    }
    let mut joined = Vec::new();
    for (key, mut group) in groups {
        group.sort_by_key(|read| read.id);
        let verdict = group.iter().map(|read| read.body.verdict).max_by_key(|verdict| caution(*verdict)).unwrap_or(Verdict::Accept);
        let conflict = group.iter().any(|read| read.body.verdict != verdict);
        let supporting: Vec<&&Read<'_>> = group.iter().filter(|read| read.body.verdict == verdict).collect();
        let mut seen = BTreeSet::new();
        let (mut alpha, mut beta) = (0.0, 0.0);
        for read in &supporting {
            if !seen.insert((read.definition, read.body.lens.as_str())) {
                continue;
            }
            let (a, b) = rows.get(&read.definition).map_or((1.0, 1.0), |row| (row.alpha, row.beta));
            alpha += a;
            beta += b;
        }
        let confidence = per_mille(alpha / (alpha + beta));
        joined.push(JoinedFinding {
            key,
            findings: group.iter().map(|read| read.id).collect(),
            verdict,
            severity: group.iter().map(|read| read.body.severity).max().unwrap_or(Severity::Info),
            confidence,
            evidence: group.iter().flat_map(|read| read.body.evidence.iter()).collect::<BTreeSet<_>>().len() as u32,
            edit_of: supporting.iter().find(|read| read.body.suggested_edit.is_some()).map(|read| read.id),
            auto_resolved: !conflict && confidence >= AUTO_RESOLVE_PER_MILLE,
            conflict,
        });
    }
    joined.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| b.confidence.cmp(&a.confidence)).then_with(|| a.key.cmp(&b.key)));
    joined
}

/// What a triage says, before it is written.
pub struct Triage {
    pub verdict: Verdict,
    pub scores: Scores,
    pub acted_on: Vec<Id>,
    pub hard_vetoes: Vec<Id>,
    pub out_of_scope: Vec<Id>,
    pub joined: Vec<JoinedFinding>,
    pub auto_resolved: bool,
}

/// Old `soft_verdict`: discard when its score is above zero and not below the others; then revise
/// when above zero and not below accept; else accept.
pub fn soft_verdict(scores: &Scores) -> Verdict {
    if scores.discard > 0 && scores.discard >= scores.revise && scores.discard >= scores.accept {
        Verdict::Discard
    } else if scores.revise > 0 && scores.revise >= scores.accept {
        Verdict::Revise
    } else {
        Verdict::Accept
    }
}

/// Old `triage_critiques_with_exploration`: an out of scope finding is listed and counts nothing; a
/// finding of a lens with a hard check that did not pass vetoes the work (discard); every other
/// opinion counts once per critic and lens, accept at its critic's weight, revise and discard at the
/// weight times the severity's multiplier. The triage resolves with no person only when no joined
/// finding is in conflict and the verdict's confidence reaches the threshold.
pub fn triage(subject: &RowKey, findings: &[Read<'_>], rows: &BTreeMap<Id, Reliability>, weights: &[WeightUsed]) -> Triage {
    let weight_of = |definition: &Id| weights.iter().find(|w| &w.definition == definition).map_or(500, |w| u64::from(w.weight));
    let mut scores = Scores::default();
    let (mut acted_on, mut hard_vetoes, mut out_of_scope) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut votes = BTreeSet::new();
    for read in findings {
        if read.body.out_of_scope {
            out_of_scope.insert(read.id);
            continue;
        }
        if read.hard_check && read.body.hard_check_passed != Some(true) {
            hard_vetoes.insert(read.id);
            acted_on.insert(read.id);
            continue;
        }
        if !votes.insert((read.definition, read.body.lens.clone(), opinion(read.body))) {
            continue;
        }
        let weight = weight_of(&read.definition);
        let scaled = weight * severity_quarters(read.body.severity) / 4;
        match read.body.verdict {
            Verdict::Accept => scores.accept += weight,
            Verdict::Revise => {
                scores.revise += scaled;
                acted_on.insert(read.id);
            }
            Verdict::Discard => {
                scores.discard += scaled;
                acted_on.insert(read.id);
            }
        }
    }
    let verdict = if hard_vetoes.is_empty() { soft_verdict(&scores) } else { Verdict::Discard };
    let joined = join(subject, findings, rows);
    let auto_resolved = !joined.iter().any(|finding| finding.conflict) && verdict_confidence(findings, rows, verdict) >= AUTO_RESOLVE_PER_MILLE;
    Triage {
        verdict,
        scores,
        acted_on: acted_on.into_iter().collect(),
        hard_vetoes: hard_vetoes.into_iter().collect(),
        out_of_scope: out_of_scope.into_iter().collect(),
        joined,
        auto_resolved,
    }
}

/// Old `verdict_confidence`: over the opinions in scope (each critic, lens and opinion once), the
/// share of the critics' mean reliability (0.5 with no row) that gives `verdict`.
fn verdict_confidence(findings: &[Read<'_>], rows: &BTreeMap<Id, Reliability>, verdict: Verdict) -> u16 {
    let mut seen = BTreeSet::new();
    let (mut agreeing, mut total) = (0.0, 0.0);
    for read in findings.iter().filter(|read| !read.body.out_of_scope) {
        if !seen.insert((read.definition, read.body.lens.as_str(), opinion(read.body))) {
            continue;
        }
        let confidence = rows.get(&read.definition).map_or(0.5, Reliability::mean);
        total += 1.0;
        if read.body.verdict == verdict {
            agreeing += confidence;
        }
    }
    if total == 0.0 { 0 } else { per_mille(agreeing / total) }
}

/// The anchor rule (CRIT-I2, old `ReliabilityOutcomeSource::anchor`): an outcome stands on an Owner's
/// verdict, a held-out run, an audit, an outcome in the world or a task's result; agreement among
/// critics is none, and it has no variant. With no anchor the outcome is refused while the key is on.
/// What an outcome with this anchor weighs (old `critic/review/team_outcome.rs` lines 122 to 126: only an Owner's
/// verdict or a held-out run scores). A held-out run or an audit named by a caller is a row whose kind no pack
/// publishes yet: stated, it scores none.
pub fn scoring_of(anchor: Option<&Anchor>) -> Scoring {
    match anchor {
        Some(Anchor::OwnerVerdict { .. }) => Scoring::Scores,
        Some(Anchor::HeldOutRun { .. } | Anchor::Audit { .. }) => Scoring::StatedScoresNone,
        _ => Scoring::ScoresNone,
    }
}

/// A triage is made of every finding written for its review: a caller shown fewer than the review's count is
/// refused, with the two numbers and no word of a finding.
pub fn check_whole(shown: usize, written: u32) -> Result<(), Refusal> {
    if (shown as u64) < u64::from(written) {
        return Err(Refusal::new(words::TRIAGE_NOT_WHOLE, format!("the caller is shown {shown} of the {written} findings written for this review")));
    }
    Ok(())
}

pub fn check_anchor(anchor: Option<&Anchor>, needs_anchor: bool, bounds: &Bounds) -> Result<(), Refusal> {
    match anchor {
        // CHOICE[CRIT-anchor]: the design's "refuses without an anchor" is the default of `critic.outcome.needs_anchor`.
        None if needs_anchor => Err(Refusal::new(
            words::NO_ANCHOR,
            format!("an outcome needs an anchor (an Owner's verdict, a held-out run, an audit or an outcome in the world) while the key {} is on", keys::OUTCOME_NEEDS_ANCHOR),
        )),
        Some(Anchor::World { reference }) => check_text(reference, bounds.ref_bytes, "world reference", &keys::REF_BYTES_MAX),
        _ => Ok(()),
    }
}

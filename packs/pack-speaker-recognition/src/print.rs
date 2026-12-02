// PORTED FROM crates/oneiron/src/voice_identity/vault.rs (enrolment and pruning), voice_identity/storage_admission.rs (sample admission), voice_identity/enrollment_law.rs, voice_identity/recognition.rs, voice_identity/lifetime.rs and voice_identity/types.rs @ fc850abbb26
//! A print and its rules: the stored form, its key, the id of a space, what an enrolment admits, the law it waits
//! for, and when a print's keeping time has run out. Values in, a verdict or a row out.

use crate::forms::{Calibration, EmbeddingSpace, EnrollArgs, Jurisdiction, Purpose, SampleOrigin, WrittenRelease};
use crate::kinds;
use crate::matching::{self, Candidate, VectorError};
use core_pack_api::base::fingerprint::{Id, Purpose as IdPurpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The purpose of a space's fingerprint (`d.words.purposes`).
pub const SPACE_PURPOSE: IdPurpose = IdPurpose::new("speaker.space");
/// The purpose of an enrolment's fingerprint: what a written release names.
pub const ENROLMENT_PURPOSE: IdPurpose = IdPurpose::new("speaker.enrolment");

/// The id of one enrolment before it is made: the subject, the purpose, the space and every sample's id and source
/// hash in sample-id order. A host computes it to have a release written for exactly this enrolment.
pub fn enrolment_id(subject: &Id, args: &EnrollArgs) -> Id {
    let mut ordered: Vec<(&str, &str)> = args.samples.iter().map(|s| (s.sample_id.as_str(), s.source_sha256.as_str())).collect();
    ordered.sort_unstable();
    let (subject, space) = (subject.to_stored(), space_id(&args.space).to_stored());
    let purpose: &[u8] = match args.purpose {
        Purpose::MeetingAttribution => b"meeting_attribution",
        Purpose::LiveInterlocutor => b"live_interlocutor",
    };
    let mut parts: Vec<&[u8]> = vec![&subject, purpose, &space];
    parts.extend(ordered.iter().flat_map(|(id, hash)| [id.as_bytes(), hash.as_bytes()]));
    Id::of(ENROLMENT_PURPOSE, &parts)
}

/// The id of a space: the fingerprint of every field, each framed, so that a change of any field is another space.
pub fn space_id(space: &EmbeddingSpace) -> Id {
    let family: &[u8] = match space.family {
        crate::forms::EmbeddingFamily::EcapaTdnn => b"ecapa_tdnn",
        crate::forms::EmbeddingFamily::CamPlusPlus => b"cam_plus_plus",
    };
    let rate = u64::from(space.sample_rate).to_be_bytes();
    let dimension = u64::from(space.dimension).to_be_bytes();
    Id::of(SPACE_PURPOSE, &[family, space.model_id.as_bytes(), space.model_revision.as_bytes(), space.preprocessing.as_bytes(), &rate, &dimension])
}

/// A space holds together: its texts are not empty, its rate and dimension are positive.
pub fn space_holds(space: &EmbeddingSpace) -> Result<(), VectorError> {
    if space.model_id.trim().is_empty() || space.model_revision.trim().is_empty() || space.preprocessing.trim().is_empty() {
        return Err(VectorError::Invalid("a space needs its model id, revision and preprocessing"));
    }
    if space.sample_rate == 0 || space.dimension == 0 || space.dimension > matching::MAX_DIMENSION {
        return Err(VectorError::Invalid("a space's sample rate must be positive and its dimension 1 to 8,192"));
    }
    let longest = [&space.model_id, &space.model_revision, &space.preprocessing].iter().map(|t| t.len()).max().unwrap_or(0);
    if longest > matching::MAX_SESSION_KEY_BYTES {
        return Err(VectorError::Invalid("a space's texts are at most 128 bytes"));
    }
    Ok(())
}

/// One sample as the print keeps it: its vector and provenance, never audio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptSample {
    pub sample_id: String,
    pub source: String,
    pub source_sha256: String,
    pub language: String,
    pub origin: SampleOrigin,
    pub duration_ms: u64,
    pub vector: Vec<f32>,
}

/// The stored form of a `speaker.print` row (written by name with `Draft::in_form`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrintRow {
    pub subject: Id,
    pub contact: Option<Id>,
    /// The purpose it was enrolled for, alone (old fix 10217).
    pub purpose: Purpose,
    pub space: EmbeddingSpace,
    pub centroid: Vec<f32>,
    /// In sample-id order.
    pub samples: Vec<KeptSample>,
    pub calibration: Calibration,
    /// The id of the act that enrolled this print: another for every enrolment, so a result or a roster segment
    /// of a print that was forgotten never passes for the print enrolled after it (old fixes 10217, 10219).
    pub generation: Id,
    pub first_enrolled: Moment,
    pub enrolled: Moment,
    /// The relationship the print is kept for, and the moment `speaker.relationship.end` ended it.
    pub relationship: Option<Id>,
    pub relationship_ends: Option<Moment>,
    pub jurisdiction: Jurisdiction,
    pub written_release: Option<WrittenRelease>,
    /// A third party's print stored with no release that holds, where no rule row of the place said whether one is
    /// asked: the Owner is owed the question (old `enrollment_law.rs`, a law that is not resolved).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_owed: bool,
}

/// The key of a subject's print: the subject's stored id, then `/print`. One print per subject: a new enrolment
/// replaces it whole, whatever its space.
pub fn print_key(subject: &Id) -> RowKey {
    let mut key = subject.to_stored().to_vec();
    key.extend_from_slice(b"/print");
    RowKey::new(kinds::PRINT, key)
}

/// A release that counts for this enrolment: it names this subject and this enrolment, a document and a signing
/// moment (the old code kept a release only when it was linked to the event of the enrolment's own yes).
pub fn release_holds(release: &WrittenRelease, subject: &Id, enrolment: &Id) -> bool {
    release.subject == *subject && release.enrolment == *enrolment && !release.document_ref.trim().is_empty() && release.signed_at.0 > 0
}

/// What the place's rule row (`speaker.enroll.release_asked`; `None`: no row) makes of an enrolment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// The owner's own voice, a release that holds, or a rule row that says none is asked: stored, nothing owed.
    NotOwed,
    /// A third party's voice with no release that holds and no rule row: stored, and the print says a release is
    /// owed (old `enrollment_law.rs` stored the print and owed the Owner a question while the law was unresolved).
    StoredAndOwed,
    /// The same where the rule row asks one. CHOICE[SPKR-6]: the enrolment waits (`speaker.release_owed`, nothing
    /// stored) until the release is shown. Nothing the caller says of the law lifts it.
    Waits,
}

/// The rule of a release. The release is the caller's statement of a document: no document is read.
pub fn release(rule: Option<bool>, release_holds: bool, third_party: bool) -> Release {
    match rule {
        _ if !third_party || release_holds => Release::NotOwed,
        Some(false) => Release::NotOwed,
        None => Release::StoredAndOwed,
        Some(true) => Release::Waits,
    }
}

/// The print an enrolment makes: samples checked in sample-id order (distinct, non-empty ids and languages, a
/// positive duration, the origin a print of its kind admits, every vector of the space's dimension), the weighted
/// centre, the calibration. Its generation is `act`, the id of the enrolling act. `previous` is the subject's
/// print it replaces.
pub fn enrol(args: &EnrollArgs, subject: Id, at: Moment, act: Id, min_languages: i64, previous: Option<&PrintRow>) -> Result<PrintRow, VectorError> {
    space_holds(&args.space)?;
    if args.samples.is_empty() || args.samples.len() > matching::MAX_SAMPLES {
        return Err(VectorError::Invalid("an enrolment takes 1 to 1,024 samples"));
    }
    let reference = args.written_release.as_ref().map_or(0, |r| r.document_ref.len());
    let law = match &args.jurisdiction {
        Jurisdiction::Resolved { jurisdiction, .. } => jurisdiction.len(),
        Jurisdiction::Unresolved => 0,
    };
    if reference.max(law) > matching::MAX_REFERENCE_BYTES {
        return Err(VectorError::Invalid("a release's document reference and a jurisdiction's name are at most 1,024 bytes (MAX_REFERENCE_BYTES)"));
    }
    let dimension = args.space.dimension as usize;
    let mut ordered: Vec<&crate::forms::Sample> = args.samples.iter().collect();
    ordered.sort_by(|l, r| l.sample_id.cmp(&r.sample_id));
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for sample in &ordered {
        if sample.sample_id.trim().is_empty() || sample.language.trim().is_empty() || sample.sample_id.len().max(sample.language.len()) > matching::MAX_SESSION_KEY_BYTES {
            return Err(VectorError::Invalid("a sample needs its id and its language, each at most 128 bytes"));
        }
        if sample.source.trim().is_empty() || sample.source.len() > matching::MAX_SESSION_KEY_BYTES {
            return Err(VectorError::Invalid("a sample names its source in at most 128 bytes"));
        }
        if sample.source_sha256.len() != 64 || !sample.source_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(VectorError::Invalid("a sample's source_sha256 is 64 hex characters"));
        }
        if sample.duration_ms == 0 {
            return Err(VectorError::Invalid("a sample's duration must be positive"));
        }
        if !seen.insert(sample.sample_id.as_str()) {
            return Err(VectorError::Invalid("sample ids must be distinct"));
        }
        origin_admitted(&sample.origin, args.contact.is_some(), &sample.source)?;
        matching::validate_vector(&sample.vector, dimension)?;
    }
    let weighted: Vec<(&[f32], u64)> = ordered.iter().map(|s| (s.vector.as_slice(), s.duration_ms)).collect();
    let centroid = matching::centroid(&weighted, dimension)?;
    let calibration = matching::calibration_for(ordered.iter().map(|s| s.language.as_str()), min_languages);
    let enrolment = enrolment_id(&subject, args);
    Ok(PrintRow {
        subject,
        contact: args.contact,
        purpose: args.purpose,
        space: args.space.clone(),
        centroid,
        samples: ordered
            .iter()
            .map(|s| KeptSample { sample_id: s.sample_id.clone(), source: s.source.clone(), source_sha256: s.source_sha256.clone(), language: s.language.clone(), origin: s.origin.clone(), duration_ms: s.duration_ms, vector: s.vector.clone() })
            .collect(),
        calibration,
        generation: act,
        first_enrolled: previous.map_or(at, |p| p.first_enrolled),
        enrolled: at,
        relationship: args.relationship,
        relationship_ends: previous.filter(|p| args.relationship.is_some() && p.relationship == args.relationship).and_then(|p| p.relationship_ends),
        jurisdiction: args.jurisdiction.clone(),
        written_release: args.written_release.clone().filter(|r| release_holds(r, &subject, &enrolment)),
        release_owed: false,
    })
}

/// Which provenance a sample must carry (old `storage_admission.rs`): a contact's voice comes only from an agreed
/// diarized segment, whose `source` is its recording; a person's own voice comes only from their own solo session
/// with exactly one speaker.
pub fn origin_admitted(origin: &SampleOrigin, contact: bool, source: &str) -> Result<(), VectorError> {
    let (SampleOrigin::OwnSoloSession { session: first, .. } | SampleOrigin::AgreedDiarizedSegment { recording: first, .. }) = origin;
    let second = if let SampleOrigin::AgreedDiarizedSegment { segment_id, .. } = origin { segment_id.len() } else { 0 };
    if first.len().max(second) > matching::MAX_SESSION_KEY_BYTES {
        return Err(VectorError::Invalid("a sample's session, recording and segment id are at most 128 bytes (MAX_SESSION_KEY_BYTES)"));
    }
    match origin {
        SampleOrigin::OwnSoloSession { session, speaker_count } => {
            if contact {
                return Err(VectorError::Invalid("a contact's samples come from an agreed diarized segment"));
            }
            if session.trim().is_empty() || *speaker_count != 1 {
                return Err(VectorError::Invalid("an own sample needs a named session with one speaker"));
            }
        }
        SampleOrigin::AgreedDiarizedSegment { recording, segment_id } => {
            if !contact {
                return Err(VectorError::Invalid("a person's own samples come from their own solo session"));
            }
            if recording.trim().is_empty() || segment_id.trim().is_empty() {
                return Err(VectorError::Invalid("a diarized sample names its recording and its segment"));
            }
            if source != recording {
                return Err(VectorError::Invalid("a diarized sample's source must name its recording"));
            }
        }
    }
    Ok(())
}

/// The moment a print must be gone: the end of its relationship plus `keep_after_end`; none when either is absent.
pub fn delete_after(print: &PrintRow, keep_after_end: Option<i64>) -> Option<Moment> {
    let ends = print.relationship_ends?;
    let keep = u64::try_from(keep_after_end?).unwrap_or(0);
    Some(Moment(ends.0.saturating_add(keep)))
}

/// A print past its keeping time recognizes no one, and the expiry job deletes it.
pub fn expired(print: &PrintRow, keep_after_end: Option<i64>, now: Moment) -> bool {
    delete_after(print, keep_after_end).is_some_and(|due| now.0 >= due.0)
}

/// The print as a candidate of a match in `space` for `purpose`, or none: another space, another purpose, or its
/// keeping time ran out. A print that may not take part is no candidate, never a low score.
pub fn candidate(print: &PrintRow, space: &Id, purpose: Purpose, keep_after_end: Option<i64>, now: Moment) -> Option<Candidate> {
    if space_id(&print.space) != *space || print.purpose != purpose || expired(print, keep_after_end, now) {
        return None;
    }
    Some(Candidate {
        subject: print.subject,
        contact: print.contact,
        space: *space,
        centroid: matching::l2_normalize(&print.centroid, print.space.dimension as usize).ok()?,
        calibration: print.calibration,
        generation: print.generation,
    })
}

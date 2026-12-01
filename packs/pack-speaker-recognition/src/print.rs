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
    pub generation: u64,
    pub first_enrolled: Moment,
    pub enrolled: Moment,
    pub relationship_ends: Option<Moment>,
    pub jurisdiction: Jurisdiction,
    pub written_release: Option<WrittenRelease>,
}

/// The key of a subject's print: the subject's stored id, then `/print`. One print per subject: a new enrolment
/// replaces it whole, whatever its space.
pub fn print_key(subject: &Id) -> RowKey {
    let mut key = subject.to_stored().to_vec();
    key.extend_from_slice(b"/print");
    RowKey::new(kinds::TABLE_PRINT, key)
}

/// Whether the law as the host resolved it asks a written release this enrolment does not show: a third party's
/// voice, under a law that is unresolved or asks one, with no release that holds (a document and a signing moment).
/// The owner's own voice is recorded only. CHOICE[SPKR-6]: such an enrolment waits; it is refused until the release
/// is shown, where the old code stored the print and asked afterwards (`print_ask`, dropped).
pub fn release_owed(jurisdiction: &Jurisdiction, release: Option<&WrittenRelease>, third_party: bool) -> bool {
    let shown = release.is_some_and(|r| !r.document_ref.trim().is_empty() && r.signed_at.0 > 0);
    let not_needed = matches!(jurisdiction, Jurisdiction::Resolved { written_release_required: false, .. });
    third_party && !shown && !not_needed
}

/// The print an enrolment makes: samples checked in sample-id order (distinct, non-empty ids and languages, a
/// positive duration, the origin a print of its kind admits, every vector of the space's dimension), the weighted
/// centre, the calibration, the next generation. `previous` is the subject's print it replaces.
pub fn enrol(args: &EnrollArgs, subject: Id, at: Moment, min_languages: i64, previous: Option<&PrintRow>) -> Result<PrintRow, VectorError> {
    space_holds(&args.space)?;
    if args.samples.is_empty() || args.samples.len() > matching::MAX_SAMPLES {
        return Err(VectorError::Invalid("an enrolment takes 1 to 1,024 samples"));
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
        origin_admitted(&sample.origin, args.contact.is_some())?;
        matching::validate_vector(&sample.vector, dimension)?;
    }
    let weighted: Vec<(&[f32], u64)> = ordered.iter().map(|s| (s.vector.as_slice(), s.duration_ms)).collect();
    let centroid = matching::centroid(&weighted, dimension)?;
    let calibration = matching::calibration_for(ordered.iter().map(|s| s.language.as_str()), min_languages);
    let generation = previous.map_or(Ok(1), |p| p.generation.checked_add(1).ok_or(VectorError::Invalid("a print's generation is exhausted")))?;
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
        generation,
        first_enrolled: previous.map_or(at, |p| p.first_enrolled),
        enrolled: at,
        relationship_ends: args.relationship_ends.or(previous.and_then(|p| p.relationship_ends)),
        jurisdiction: args.jurisdiction.clone(),
        written_release: args.written_release.clone(),
    })
}

/// Which provenance a sample must carry: a contact's voice comes only from an agreed diarized segment; a person's
/// own solo session has exactly one speaker.
pub fn origin_admitted(origin: &SampleOrigin, contact: bool) -> Result<(), VectorError> {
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
            if recording.trim().is_empty() || segment_id.trim().is_empty() {
                return Err(VectorError::Invalid("a diarized sample names its recording and its segment"));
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

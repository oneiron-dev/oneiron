// PORTED FROM crates/oneiron/src/calendar/transcript.rs:28-114 @ fc850abbb26
//! A dropped transcript: one line a turn, `[<ms>] <speaker>: <words>`, the time and the speaker each optional. It
//! becomes one session with turns, or a note when no line parses into a turn.

use serde::{Deserialize, Serialize};

use super::{IngestError, IngestResult, IngestSource, NormalizedIngestBatch, NormalizedIngestRecord};

pub const FILE_DROP_TRANSCRIPT_SOURCE_ID: &str = "file-drop-transcript";

pub struct FileDropTranscriptSource;

impl IngestSource for FileDropTranscriptSource {
    fn normalize(&self, input: &str) -> IngestResult<NormalizedIngestBatch> {
        let records = input
            .lines()
            .enumerate()
            .filter_map(|(i, line)| {
                let line = line.trim();
                if line.is_empty() {
                    return None;
                }
                let (occurred_at, line) = parse_time_prefix(line);
                let (speaker, text) =
                    line.split_once(':').map_or((None, line), |(a, b)| (Some(a.trim().to_owned()), b.trim()));
                if text.is_empty() {
                    return None;
                }
                Some(NormalizedIngestRecord {
                    source_record_id: (i + 1).to_string(),
                    thread_id: None,
                    speaker,
                    occurred_at,
                    text: text.to_owned(),
                })
            })
            .collect();
        Ok(NormalizedIngestBatch {
            source_id: FILE_DROP_TRANSCRIPT_SOURCE_ID,
            records,
            claims: Vec::new(),
            entities: Vec::new(),
            note_fallback: None,
        })
    }
}

fn parse_time_prefix(line: &str) -> (Option<u64>, &str) {
    let Some(rest) = line.strip_prefix('[') else {
        return (None, line);
    };
    let Some((stamp, rest)) = rest.split_once(']') else {
        return (None, line);
    };
    match stamp.trim().parse::<u64>() {
        Ok(ts) => (Some(ts), rest.trim()),
        Err(_) => (None, line),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedTranscriptTurn {
    pub ordinal: u32,
    pub speaker_label: Option<String>,
    pub claimed_start_ms: Option<u64>,
    pub claimed_end_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedTranscript {
    pub claimed_started_ms: Option<u64>,
    pub claimed_ended_ms: Option<u64>,
    pub turns: Vec<ParsedTranscriptTurn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptParse {
    Turns(ParsedTranscript),
    NoteFallback { text: String },
}

/// A dropped transcript as turns, or as one note when no line holds a turn.
///
/// # Errors
///
/// [`IngestError::EmptyText`] for a transcript with nothing but blank space.
pub fn parse_file_drop_transcript(input: &str) -> IngestResult<TranscriptParse> {
    if input.trim().is_empty() {
        return Err(IngestError::EmptyText { source_id: FILE_DROP_TRANSCRIPT_SOURCE_ID, line: 1 });
    }
    let normalized = FileDropTranscriptSource.normalize(input)?;
    let turns: Vec<ParsedTranscriptTurn> = normalized
        .records
        .into_iter()
        .enumerate()
        .map(|(i, rec)| ParsedTranscriptTurn {
            ordinal: u32::try_from(i).unwrap_or(u32::MAX),
            speaker_label: rec.speaker,
            claimed_start_ms: rec.occurred_at,
            claimed_end_ms: rec.occurred_at,
            text: rec.text,
        })
        .collect();
    if turns.is_empty() {
        return Ok(TranscriptParse::NoteFallback { text: input.trim().to_owned() });
    }
    let started = turns.iter().filter_map(|t| t.claimed_start_ms).min();
    let ended = turns.iter().filter_map(|t| t.claimed_end_ms).max();
    Ok(TranscriptParse::Turns(ParsedTranscript { claimed_started_ms: started, claimed_ended_ms: ended, turns }))
}

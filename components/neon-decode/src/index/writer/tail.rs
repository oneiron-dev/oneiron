// SPDX-License-Identifier: Apache-2.0
//! ONIXTAIL version 1 (answer 26, section 4): the newest turns of one scope, plain. A 64-byte header, the
//! dense turn table at byte 64, 0x00 up to `A64(64 + 16 * n_turns)`, then the record stream (each turn's
//! bytes and one 0xFF); the file ends where the stream ends. One content gives one byte string.

use super::super::api::IndexError;
use super::super::format::{TailHeader, MAX_SPAN, PAGE_SIZE, SENTINEL, TAIL_HEADER_BYTES};

/// The tail of `scope` at `base` (the end of the scope's sealed parts) holding `turns` as `(turn_id, bytes)`,
/// turn ids strictly increasing.
pub fn write_tail(scope: u64, base: u64, turns: &[(u64, &[u8])]) -> Result<Vec<u8>, IndexError> {
    let (Some(first), Some(last)) = (turns.first(), turns.last()) else {
        return Err(IndexError::Invalid("a tail holds at least one turn".into()));
    };
    if base % PAGE_SIZE as u64 != 0 {
        return Err(IndexError::Invalid(format!("tail base {base} is not a multiple of 16384")));
    }
    let mut stream_bytes = 0u64;
    for (j, &(turn_id, bytes)) in turns.iter().enumerate() {
        if j > 0 && turn_id <= turns[j - 1].0 {
            return Err(IndexError::Invalid(format!("tail turn id {turn_id} does not exceed {}", turns[j - 1].0)));
        }
        if bytes.contains(&SENTINEL) {
            return Err(IndexError::Invalid(format!("tail turn {turn_id} holds the byte 0xFF")));
        }
        stream_bytes += bytes.len() as u64 + 1;
    }
    if stream_bytes > u64::from(MAX_SPAN) {
        return Err(IndexError::Invalid(format!("tail stream of {stream_bytes} bytes exceeds {MAX_SPAN}")));
    }
    let header = TailHeader {
        scope,
        base,
        n_turns: turns.len() as u32,
        stream_bytes: stream_bytes as u32,
        min_turn_id: first.0,
        max_turn_id: last.0,
    };
    let stream_at = header.stream_offset() as usize;
    let mut file = vec![0u8; header.file_bytes() as usize];
    file[..TAIL_HEADER_BYTES].copy_from_slice(&header.encode());
    let mut rel = 0usize;
    for (j, &(turn_id, bytes)) in turns.iter().enumerate() {
        let entry = TAIL_HEADER_BYTES + 16 * j;
        file[entry..entry + 4].copy_from_slice(&(rel as u32).to_le_bytes());
        file[entry + 4..entry + 8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        file[entry + 8..entry + 16].copy_from_slice(&turn_id.to_le_bytes());
        let at = stream_at + rel;
        file[at..at + bytes.len()].copy_from_slice(bytes);
        file[at + bytes.len()] = SENTINEL;
        rel += bytes.len() + 1;
    }
    Ok(file)
}

//! The data of a run, by row 3's pins: files named by a list of pins, each held against its length and its SHA-256,
//! taken as bytes or as token ids, cut into windows as row 3's `data.py` cuts them. The order of the windows
//! follows from the seed and the pass alone; it is this recipe's own order (row 3's is its library's), and a proof
//! that needs the oracle's very batches hands them in as a file of window starts.

use std::path::Path;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::run::Fault;
use crate::settings::Tokenizer;

/// The SHA-256 of some bytes, as 64 hex digits.
pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The name and the bytes of every file a list of pins names, in the list's order, each held against its pin.
pub fn read_files(pins: &Path, folder: &Path) -> Result<Vec<(String, Vec<u8>)>, Fault> {
    let list: Value = serde_json::from_slice(
        &std::fs::read(pins).map_err(|why| format!("{}: {why}", pins.display()))?,
    )
    .map_err(|why| format!("{}: {why}", pins.display()))?;
    let list = list
        .as_array()
        .ok_or_else(|| format!("{}: not a JSON list", pins.display()))?;
    let mut files = Vec::new();
    for pin in list {
        let name = pin["name"]
            .as_str()
            .filter(|name| !name.starts_with('/') && !name.split('/').any(|step| step == ".."))
            .ok_or_else(|| {
                format!(
                    "{}: every pin needs a `name` under the data folder",
                    pins.display()
                )
            })?;
        let path = folder.join(name);
        let data = std::fs::read(&path).map_err(|why| format!("{}: {why}", path.display()))?;
        if pin["bytes"].as_u64() != Some(data.len() as u64)
            || pin["sha256"].as_str() != Some(&sha256_hex(&data))
        {
            return Err(format!(
                "{}: not the bytes that its pin in {} names",
                path.display(),
                pins.display()
            )
            .into());
        }
        files.push((name.to_owned(), data));
    }
    if files.is_empty() {
        return Err(format!("{}: names no file", pins.display()).into());
    }
    Ok(files)
}

/// The tokens of each file, and the size of the vocabulary. Bytes are tokens as they are; token ids are whole
/// numbers of `bits` bits, the low byte first, each under the vocabulary's size.
pub fn tokens_of(
    tokenizer: Tokenizer,
    files: &[(String, Vec<u8>)],
) -> Result<(Vec<Vec<u32>>, usize), Fault> {
    let mut parts = Vec::new();
    for (name, data) in files {
        match tokenizer {
            Tokenizer::Bytes => parts.push(data.iter().map(|byte| u32::from(*byte)).collect()),
            Tokenizer::Ids { size, bits } => {
                let wide = bits as usize / 8;
                if data.len() % wide != 0 {
                    return Err(format!(
                        "{name}: {} bytes are not a whole number of {bits}-bit token ids",
                        data.len()
                    )
                    .into());
                }
                let mut ids = Vec::with_capacity(data.len() / wide);
                for (index, id) in data.chunks_exact(wide).enumerate() {
                    let id = id
                        .iter()
                        .rev()
                        .fold(0u32, |id, byte| id << 8 | u32::from(*byte));
                    if id as usize >= size {
                        return Err(format!(
                            "{name}: the token id {id} at index {index} (byte {}) is not under the vocabulary's size \
                             {size}",
                            index * wide
                        )
                        .into());
                    }
                    ids.push(id);
                }
                parts.push(ids);
            }
        }
    }
    let size = match tokenizer {
        Tokenizer::Bytes => 256,
        Tokenizer::Ids { size, .. } => size,
    };
    Ok((parts, size))
}

/// How often the training part holds each token: the unigram baseline of row 3's `evaluate.py`.
pub fn counts(parts: &[Vec<u32>], size: usize) -> Vec<u64> {
    let mut counts = vec![0u64; size];
    for token in parts.iter().flatten() {
        counts[*token as usize] += 1;
    }
    counts
}

/// All files' tokens end to end, and the start of every window: `context` tokens whose next token is in the same
/// file. The windows of a file lie side by side.
pub fn windows(parts: &[Vec<u32>], context: usize) -> (Vec<u32>, Vec<u32>) {
    let (mut tokens, mut starts) = (Vec::new(), Vec::new());
    for part in parts {
        let offset = tokens.len();
        starts.extend(
            (0..part.len().saturating_sub(context))
                .step_by(context)
                .map(|start| (offset + start) as u32),
        );
        tokens.extend_from_slice(part);
    }
    (tokens, starts)
}

/// The order of `count` windows in pass `pass` over the data. It follows from the seed and the pass alone.
pub fn order(seed: u64, pass: usize, count: usize) -> Vec<usize> {
    let digest = Sha256::digest(format!("{seed} {pass}"));
    let mut state = u64::from_le_bytes(digest[..8].try_into().expect("eight bytes of a digest"));
    // SplitMix64: the next 64 bits of the stream.
    let mut next = || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    };
    let mut order: Vec<usize> = (0..count).collect();
    for last in (1..count).rev() {
        order.swap(last, (next() % (last as u64 + 1)) as usize);
    }
    order
}

/// The window starts of the batches of the steps `first..last`, one batch after the other. A pass ends with its
/// last full batch; the next pass has its own order.
pub fn batches(
    starts: &[u32],
    batch: usize,
    seed: u64,
    first: usize,
    last: usize,
) -> Result<Vec<u32>, Fault> {
    let full = starts.len() / batch;
    if full == 0 {
        return Err(format!(
            "the training part holds {} windows, fewer than one batch of {batch}",
            starts.len()
        )
        .into());
    }
    let mut chosen = Vec::with_capacity((last - first) * batch);
    let mut ordered: Option<(usize, Vec<usize>)> = None;
    for step in first..last {
        let (pass, index) = (step / full, step % full);
        if ordered.as_ref().is_none_or(|(of, _)| *of != pass) {
            ordered = Some((pass, order(seed, pass, starts.len())));
        }
        let (_, order) = ordered.as_ref().expect("the pass's order");
        chosen.extend(
            order[index * batch..(index + 1) * batch]
                .iter()
                .map(|window| starts[*window]),
        );
    }
    Ok(chosen)
}

/// The window starts a file hands in: unsigned 32-bit numbers, the low byte first, `batch` a step. Each must be the
/// start of a window that lies in the tokens with its next token.
pub fn given_batches(
    data: &[u8],
    batch: usize,
    context: usize,
    tokens: usize,
) -> Result<Vec<u32>, Fault> {
    if data.is_empty() || data.len() % (4 * batch) != 0 {
        return Err(format!(
            "{} bytes are not whole batches of {batch} window starts",
            data.len()
        )
        .into());
    }
    let starts: Vec<u32> = data
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().expect("four bytes")))
        .collect();
    if let Some(beyond) = starts
        .iter()
        .find(|start| **start as usize + context >= tokens)
    {
        return Err(format!("the window start {beyond} reaches beyond the {tokens} tokens").into());
    }
    Ok(starts)
}

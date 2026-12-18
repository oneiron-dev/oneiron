//! Exact differences of pinned files. Each target's spans are consecutive, in target order.
//! A span consumes either its literal bytes or a base range and a count of three-byte edits:
//! increasing little-endian u16 positions followed by replacement bytes. Only the latter need
//! scratch space. Unedited ranges and literals can coalesce without increasing that bound.
//!
//! The manifest's content signature is SHA-256 of the compact JSON with an empty signature.
//! The target pins bind the result of applying the payload. This checks integrity, not origin:
//! there is no trusted signing key in this API. Authenticate the manifest separately for transport.

use crate::forms::PinnedFile;
use crate::hub_revision::is_plain_segment;
use core_pack_api::base::hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::{self, ErrorKind, Result, Write};

type Files<'a> = &'a [(&'a str, &'a [u8])];

const FORMAT: &str = "weights-difference/1";
const TOOL: &str = "local/1";
const ARITHMETIC: &str = "replace-u16le/1";
const BLOCK: usize = 4096;
// Bound the search for moved blocks, not direct comparisons or whole-file copies.
const INDEX_BLOCKS: usize = 65_536;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    from: String,
    to: String,
    format: String,
    tool: String,
    arithmetic: String,
    base: Vec<PinnedFile>,
    target: Vec<PinnedFile>,
    spans: Vec<Span>,
    signature: String,
}

impl Manifest {
    fn signed_bytes(&mut self) -> Result<Vec<u8>> {
        self.signature.clear();
        self.signature = sha256(&serde_json::to_vec(self)?)?;
        Ok(serde_json::to_vec(self)?)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    path: String,
    offset: u64,
    len: u64,
    source: Source,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
enum Source {
    Literal,
    Base { file: usize, at: usize, edits: u16 },
}

impl Source {
    fn continues(self, prev: Source, len: u64) -> bool {
        match (prev, self) {
            (Self::Literal, Self::Literal) => true,
            (
                Self::Base { file, at, edits: 0 },
                Self::Base {
                    file: next,
                    at: pos,
                    edits: 0,
                },
            ) => file == next && at as u64 + len == pos as u64,
            _ => false,
        }
    }
}

fn check(valid: bool, message: &'static str) -> Result<()> {
    if !valid {
        return Err(io::Error::new(ErrorKind::InvalidData, message));
    }
    Ok(())
}

fn check_paths<'a>(paths: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for path in paths {
        check(path.split('/').all(is_plain_segment), "invalid file path")?;
        check(seen.insert(path), "duplicate file path")?;
    }
    Ok(())
}

fn pins(files: Files<'_>) -> Result<Vec<PinnedFile>> {
    check_paths(files.iter().map(|&(path, _)| path))?;
    files
        .iter()
        .map(|&(path, bytes)| {
            Ok(PinnedFile {
                path: path.into(),
                bytes: bytes.len() as u64,
                sha256: sha256(bytes)?,
            })
        })
        .collect()
}

// Index by content, not a short hash alone. HashMap verifies equality on a hit. Direct
// comparisons still work past the index limit and prefer contiguous copies over equal blocks.
struct Index<'a> {
    base: Files<'a>,
    whole: HashMap<&'a str, usize>,
    moved: HashMap<&'a [u8], (usize, usize)>,
}

impl<'a> Index<'a> {
    fn new(base: Files<'a>, pins: &'a [PinnedFile]) -> Self {
        let whole = pins
            .iter()
            .enumerate()
            .map(|(i, pin)| (pin.sha256.as_str(), i))
            .collect();
        let moved = base
            .iter()
            .enumerate()
            .flat_map(|(file, &(_, bytes))| {
                bytes
                    .chunks(BLOCK)
                    .enumerate()
                    .map(move |(i, chunk)| (chunk, (file, i * BLOCK)))
            })
            .take(INDEX_BLOCKS)
            .collect();
        Self { base, whole, moved }
    }

    fn preferred(&self, target: &PinnedFile) -> Option<usize> {
        self.whole.get(target.sha256.as_str()).copied().or_else(|| {
            self.base
                .binary_search_by_key(&target.path.as_str(), |&(path, _)| path)
                .ok()
        })
    }

    fn block<'b>(
        &self,
        preferred: Option<usize>,
        offset: usize,
        bytes: &'b [u8],
        edits: &'b mut Vec<u8>,
    ) -> (Source, &'b [u8]) {
        let old = preferred.and_then(|file| {
            let data = self.base[file].1.get(offset..offset + bytes.len())?;
            Some((file, data))
        });
        if let Some((file, data)) = old
            && data == bytes
        {
            return (
                Source::Base {
                    file,
                    at: offset,
                    edits: 0,
                },
                &[],
            );
        }
        if let Some(&(file, at)) = self.moved.get(bytes) {
            return (Source::Base { file, at, edits: 0 }, &[]);
        }
        if let Some((file, data)) = old
            && sparse(data, bytes, edits)
        {
            let count = (edits.len() / 3) as u16;
            return (
                Source::Base {
                    file,
                    at: offset,
                    edits: count,
                },
                edits,
            );
        }
        (Source::Literal, bytes)
    }
}

fn sparse(old: &[u8], new: &[u8], edits: &mut Vec<u8>) -> bool {
    edits.clear();
    for (i, (&before, &after)) in old.iter().zip(new).enumerate() {
        if before == after {
            continue;
        }
        if edits.len() + 3 >= new.len() {
            return false;
        }
        edits.extend_from_slice(&(i as u16).to_le_bytes());
        edits.push(after);
    }
    true
}

struct Stream<'a, W> {
    writer: &'a mut W,
    written: i128,
    spans: Vec<Span>,
    edits: Vec<u8>,
}

impl<W: Write> Stream<'_, W> {
    fn file(&mut self, index: &Index, pin: &PinnedFile, data: &[u8]) -> Result<()> {
        let preferred = index.preferred(pin);
        // An appended tail shouldn't turn the last shared partial block into a literal.
        let split = preferred.map_or(0, |i| index.base[i].1.len().min(data.len()));
        let mut offset = 0;
        for part in [&data[..split], &data[split..]] {
            for block in part.chunks(BLOCK) {
                let (source, bytes) = index.block(preferred, offset, block, &mut self.edits);
                self.writer.write_all(bytes)?;
                self.written += bytes.len() as i128;
                self.record(&pin.path, offset as u64, block.len() as u64, source);
                offset += block.len();
            }
        }
        Ok(())
    }

    fn record(&mut self, path: &str, offset: u64, len: u64, source: Source) {
        if let Some(prev) = self.spans.last_mut()
            && prev.path == path
            && source.continues(prev.source, prev.len)
        {
            prev.len += len;
            return;
        }
        self.spans.push(Span {
            path: path.into(),
            offset,
            len,
            source,
        });
    }
}

/// Write just the payload. Gain counts both streams, even when storing the target is cheaper.
pub fn make(
    from: &str,
    base: &[(&str, &[u8])],
    to: &str,
    target: &[(&str, &[u8])],
    payload: &mut impl Write,
) -> Result<(Vec<u8>, i128)> {
    let mut base = base.to_vec();
    base.sort_unstable_by_key(|&(path, _)| path);
    let base_pins = pins(&base)?;
    let target_pins = pins(target)?;
    let index = Index::new(&base, &base_pins);
    let mut stream = Stream {
        writer: payload,
        written: 0,
        spans: Vec::new(),
        edits: Vec::new(),
    };
    for (pin, &(_, bytes)) in target_pins.iter().zip(target) {
        stream.file(&index, pin, bytes)?;
    }
    let total: i128 = target_pins.iter().map(|p| i128::from(p.bytes)).sum();
    let manifest = Manifest {
        from: from.into(),
        to: to.into(),
        format: FORMAT.into(),
        tool: TOOL.into(),
        arithmetic: ARITHMETIC.into(),
        base: base_pins,
        target: target_pins,
        spans: stream.spans,
        signature: String::new(),
    }
    .signed_bytes()?;
    let gain = total - manifest.len() as i128 - stream.written;
    Ok((manifest, gain))
}

#[derive(Clone)]
struct Decoder<'a> {
    base: Files<'a>,
    spans: std::slice::Iter<'a, Span>,
    payload: &'a [u8],
}

impl Decoder<'_> {
    fn file(&mut self, pin: &PinnedFile, mut visit: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        if pin.bytes == 0 {
            return visit(&[]);
        }
        let mut scratch = [0; BLOCK];
        let mut offset = 0;
        while offset < pin.bytes {
            let span = self.spans.next().ok_or(ErrorKind::UnexpectedEof)?;
            check(
                span.path == pin.path && span.offset == offset,
                "nonconsecutive span",
            )?;
            check(
                span.len > 0 && span.len <= pin.bytes - offset,
                "invalid span length",
            )?;
            for chunk in self.read(span, &mut scratch)?.chunks(BLOCK) {
                visit(chunk)?;
            }
            offset += span.len;
        }
        Ok(())
    }

    fn read<'b>(&'b mut self, span: &Span, scratch: &'b mut [u8; BLOCK]) -> Result<&'b [u8]> {
        let len = usize::try_from(span.len).map_err(|_| ErrorKind::InvalidData)?;
        let Source::Base { file, at, edits } = span.source else {
            return self
                .payload
                .split_off(..len)
                .ok_or(ErrorKind::UnexpectedEof.into());
        };
        let old = self
            .base
            .get(file)
            .and_then(|(_, data)| data.get(at..)?.get(..len))
            .ok_or(ErrorKind::InvalidData)?;
        if edits == 0 {
            return Ok(old);
        }
        let size = usize::from(edits) * 3;
        check(len <= BLOCK && size < len, "invalid patch length")?;
        let patch = self
            .payload
            .split_off(..size)
            .ok_or(ErrorKind::UnexpectedEof)?;
        let block = &mut scratch[..len];
        block.copy_from_slice(old);
        apply(block, patch)?;
        Ok(block)
    }

    fn verify(mut self, target: &[PinnedFile]) -> Result<()> {
        for pin in target {
            let mut hash = Sha256::new();
            self.file(pin, |chunk| hash.update(chunk))?;
            check(hash.finish() == pin.sha256, "target digest mismatch")?;
        }
        check(
            self.spans.len() == 0 && self.payload.is_empty(),
            "unused spans or payload",
        )
    }
}

fn apply(block: &mut [u8], patch: &[u8]) -> Result<()> {
    let mut next = 0;
    for &[lo, hi, byte] in patch.as_chunks::<3>().0 {
        let pos = usize::from(u16::from_le_bytes([lo, hi]));
        check(pos >= next && pos < block.len(), "invalid edit position")?;
        check(block[pos] != byte, "unchanged byte in patch")?;
        block[pos] = byte;
        next = pos + 1;
    }
    Ok(())
}

/// Verify the entire immutable input first. Replay the same decoder to emit, so even a bad
/// digest in the last file leaks no prefix of the first and no file-sized buffer is needed.
pub fn rebuild(
    from: &str,
    base: &[(&str, &[u8])],
    to: &str,
    manifest: &[u8],
    payload: &[u8],
    emit: &mut impl FnMut(&str, &[u8]) -> std::result::Result<(), ()>,
) -> Result<()> {
    let mut plan: Manifest = serde_json::from_slice(manifest)?;
    check(plan.from == from && plan.to == to, "revision mismatch")?;
    check(
        plan.format == FORMAT && plan.tool == TOOL && plan.arithmetic == ARITHMETIC,
        "unsupported codec",
    )?;
    check(
        plan.signed_bytes()? == manifest,
        "invalid manifest signature or encoding",
    )?;
    let mut base = base.to_vec();
    base.sort_unstable_by_key(|&(path, _)| path);
    check(pins(&base)? == plan.base, "base mismatch")?;
    check_paths(plan.target.iter().map(|pin| pin.path.as_str()))?;
    let mut decoder = Decoder {
        base: &base,
        spans: plan.spans.iter(),
        payload,
    };
    decoder.clone().verify(&plan.target)?;
    for pin in &plan.target {
        decoder.file(pin, |chunk| {
            emit(&pin.path, chunk).map_err(|()| io::Error::other("output declined"))
        })?;
    }
    Ok(())
}

// PinnedFile requires SHA-256, not the core's BLAKE3 file hash. FIPS 180-4 sections
// 5 and 6.2, with one partial block between calls and a checked 64-bit bit length.
fn sha256(bytes: &[u8]) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(bytes)?;
    Ok(hash.finish())
}

struct Sha256 {
    state: [u32; 8],
    tail: [u8; 64],
    bytes: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            tail: [0; 64],
            bytes: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) -> Result<()> {
        check(
            data.len() as u64 <= u64::MAX / 8 - self.bytes,
            "file too long for SHA-256",
        )?;
        let used = self.bytes as usize % 64;
        self.bytes += data.len() as u64;
        if used != 0 {
            let take = (64 - used).min(data.len());
            self.tail[used..used + take].copy_from_slice(&data[..take]);
            if used + take < 64 {
                return Ok(());
            }
            compress(&mut self.state, &self.tail);
            data = &data[take..];
        }
        let (blocks, rest) = data.as_chunks::<64>();
        for block in blocks {
            compress(&mut self.state, block);
        }
        self.tail[..rest.len()].copy_from_slice(rest);
        Ok(())
    }

    fn finish(mut self) -> String {
        let used = self.bytes as usize % 64;
        self.tail[used] = 0x80;
        self.tail[used + 1..].fill(0);
        if used >= 56 {
            compress(&mut self.state, &self.tail);
            self.tail.fill(0);
        }
        self.tail[56..].copy_from_slice(&(self.bytes * 8).to_be_bytes());
        compress(&mut self.state, &self.tail);
        hex::encode(self.state.map(u32::to_be_bytes).as_flattened())
    }
}

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut words = [0u32; 64];
    for (word, &bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(bytes);
    }
    for i in 16..64 {
        let x = words[i - 15];
        let y = words[i - 2];
        let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        words[i] = words[i - 16]
            .wrapping_add(s0)
            .wrapping_add(words[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for (k, word) in K.into_iter().zip(words) {
        let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let choice = (e & f) ^ (!e & g);
        let t1 = h
            .wrapping_add(sum1)
            .wrapping_add(choice)
            .wrapping_add(k)
            .wrapping_add(word);
        let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let t2 = sum0.wrapping_add(majority);
        [a, b, c, d, e, f, g, h] = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
    }
    for (word, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *word = word.wrapping_add(value);
    }
}

#[test]
fn malformed_extents_fail_even_with_a_matching_manifest_digest() {
    let base: Files = &[("file", b"original")];
    let target: Files = &[("empty", b""), ("file", b"originaltail")];
    let mut payload = Vec::new();
    let (bytes, _) = make("a", base, "b", target, &mut payload).unwrap();
    let mut plan: Manifest = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(plan.spans[1].offset, 8);
    for (offset, len) in [(7, 4), (9, 4), (8, 0), (8, 5), (8, u64::MAX)] {
        plan.spans[1].offset = offset;
        plan.spans[1].len = len;
        let invalid = plan.signed_bytes().unwrap();
        let result = rebuild("a", base, "b", &invalid, &payload, &mut |_, _| {
            panic!("not even the first empty file should have been emitted")
        });
        assert!(result.is_err());
    }
}

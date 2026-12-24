// SPDX-License-Identifier: Apache-2.0
//! Form A (a part as one file: Section 9 of ONIX0001, flag bit 5) and its derivation to form B (answer 26,
//! section 3 B).
//!
//! Section 9 follows the v2.1 sections: a 16-byte sub-header `(codec_id, page_size, payload_bytes)`,
//! `packed_page_tab[n_pages]` of `(packed_off u64, packed_len u32, page_flags u32)`, 0x00 up to a multiple of
//! 64, the payload (the stored bytes of every live page in ascending `k`), 0x00 up to a multiple of 64. A page
//! that does not shrink below 16384 bytes is stored raw (`PACKED_PAGE_RAW`); a hole has 0 payload bytes. The
//! digest adds items 14a (sub-header), 14b (`packed_page_tab`) and 14c (payload) to items 1 to 13.

use super::super::api::IndexError;
use super::super::format::{
    u32_at, u64_at, SegmentHeader, CODEC_LZ4, CODEC_PLAIN, CODEC_ZSTD, PACKED_PAGE_RAW, PACKED_SUBHEADER_BYTES,
    PAGE_HOLE, PAGE_SIZE, SEG_PACKED_TEXT, SENTINEL,
};
use super::super::lz4_compress;
use super::super::xxh64::xxh64;
use super::verify::{check_section_padding, verify_dense_pair, DensePairSummary};
use super::v21_digest;

/// What a packed part holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PackedPartSummary {
    pub text_codec: u32,
    pub n_pages: u32,
    pub live_pages: u32,
    /// Live pages stored as their 16384 raw bytes under a compressing codec (`PACKED_PAGE_RAW`).
    pub raw_pages: u32,
    /// Pages below `n_pages` that are holes.
    pub hole_pages: u32,
    pub payload_bytes: u64,
    pub file_bytes: u64,
}

/// One packed part (form A).
pub struct PackedPart {
    pub file: Vec<u8>,
    pub summary: PackedPartSummary,
}

#[cfg(all(feature = "index-zstd", target_os = "linux"))]
type PageCompressor = Option<super::zstd_compress::ZstdCompressor>;
#[cfg(not(all(feature = "index-zstd", target_os = "linux")))]
type PageCompressor = Option<()>;

/// Whether this build writes and opens `text_codec` (2 only with the feature `index-zstd`).
fn codec_built_in(text_codec: u32) -> bool {
    text_codec == CODEC_PLAIN || text_codec == CODEC_LZ4 || (text_codec == CODEC_ZSTD && cfg!(all(feature = "index-zstd", target_os = "linux")))
}

/// Stores one live page with `text_codec` into `payload`; returns `(packed_len, page_flags)`.
fn store_page(text_codec: u32, page: &[u8], payload: &mut Vec<u8>, scratch: &mut Vec<u8>,
              compressor: &mut PageCompressor) -> Result<(u32, u32), IndexError> {
    match text_codec {
        CODEC_PLAIN => {}
        CODEC_LZ4 => lz4_compress::compress_block(page, scratch),
        CODEC_ZSTD => {
            #[cfg(all(feature = "index-zstd", target_os = "linux"))]
            {
                if compressor.is_none() {
                    *compressor = Some(super::zstd_compress::ZstdCompressor::new()?);
                }
                if let Some(compressor) = compressor.as_mut() {
                    compressor.compress(page, super::ZSTD_LEVEL, scratch)?;
                }
            }
            #[cfg(not(all(feature = "index-zstd", target_os = "linux")))]
            {
                let _ = compressor;
                return Err(IndexError::UnsupportedCodec(CODEC_ZSTD));
            }
        }
        other => return Err(IndexError::UnsupportedCodec(other)),
    }
    if text_codec != CODEC_PLAIN && scratch.len() < PAGE_SIZE {
        payload.extend_from_slice(scratch);
        return Ok((scratch.len() as u32, 0));
    }
    payload.extend_from_slice(page);
    let flags = if text_codec == CODEC_PLAIN { 0 } else { PACKED_PAGE_RAW };
    Ok((PAGE_SIZE as u32, flags))
}

/// Packs the dense segment `image` (whose header is `dense`) and the range's `text` into form A.
pub(super) fn pack(dense: &SegmentHeader, image: &[u8], text: &[u8], text_codec: u32)
    -> Result<PackedPart, IndexError> {
    if !codec_built_in(text_codec) {
        return Err(IndexError::UnsupportedCodec(text_codec));
    }
    let layout = dense.layout();
    let n_pages = dense.n_pages;
    let mut entries = Vec::with_capacity(n_pages as usize);
    let mut payload = Vec::with_capacity(n_pages as usize * PAGE_SIZE / 2);
    let mut scratch = Vec::with_capacity(lz4_compress::compress_bound(PAGE_SIZE));
    let mut compressor: PageCompressor = None;
    let mut summary = PackedPartSummary { text_codec, n_pages, ..PackedPartSummary::default() };
    for k in 0..n_pages as usize {
        if u64_at(image, layout.page_tab as usize + 16 * k) == PAGE_HOLE {
            entries.push((0u64, 0u32, 0u32));
            summary.hole_pages += 1;
            continue;
        }
        let at = payload.len() as u64;
        let page = &text[k * PAGE_SIZE..(k + 1) * PAGE_SIZE];
        let (len, flags) = store_page(text_codec, page, &mut payload, &mut scratch, &mut compressor)?;
        entries.push((at, len, flags));
        summary.live_pages += 1;
        summary.raw_pages += u32::from(flags & PACKED_PAGE_RAW != 0);
    }
    scratch.fill(0);

    let header = SegmentHeader { flags: dense.flags | SEG_PACKED_TEXT, text_codec, ..dense.clone() };
    let payload_bytes = payload.len() as u64;
    let file_bytes = layout.packed_file_bytes(n_pages, payload_bytes)
        .ok_or_else(|| IndexError::Invalid("packed part size overflows".into()))?;
    let mut file = Vec::with_capacity(file_bytes as usize);
    file.extend_from_slice(image);
    file[12..16].copy_from_slice(&header.flags.to_le_bytes());
    file[76..80].copy_from_slice(&text_codec.to_le_bytes());
    file.extend_from_slice(&text_codec.to_le_bytes());
    file.extend_from_slice(&(PAGE_SIZE as u32).to_le_bytes());
    file.extend_from_slice(&payload_bytes.to_le_bytes());
    for &(off, len, flags) in &entries {
        file.extend_from_slice(&off.to_le_bytes());
        file.extend_from_slice(&len.to_le_bytes());
        file.extend_from_slice(&flags.to_le_bytes());
    }
    file.resize(layout.packed_payload(n_pages) as usize, 0);
    file.extend_from_slice(&payload);
    file.resize(file_bytes as usize, 0);
    drop(payload);

    let tables = layout.v21_file_bytes as usize..layout.packed_page_tab() as usize + 16 * n_pages as usize;
    let payload_at = layout.packed_payload(n_pages) as usize;
    let mut digest = v21_digest(&file, &header, &layout);
    digest.update(&file[tables]);
    digest.update(&file[payload_at..payload_at + payload_bytes as usize]);
    let digest = digest.finish();
    file[112..120].copy_from_slice(&digest.to_le_bytes());
    summary.payload_bytes = payload_bytes;
    summary.file_bytes = file_bytes;
    Ok(PackedPart { file, summary })
}

/// Opens one stored page into `out` (16384 bytes).
fn open_stored_page(text_codec: u32, stored: &[u8], out: &mut [u8]) -> Result<(), IndexError> {
    let opened = match text_codec {
        CODEC_LZ4 => super::super::lz4::decompress_block_exact(stored, out),
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        CODEC_ZSTD => super::super::zstd::decompress_frame_exact(stored, out),
        other => return Err(IndexError::UnsupportedCodec(other)),
    };
    opened.map_err(|why| IndexError::Corrupt(why.to_string()))

}

/// Checks every rule of Section 9 and opens every page: returns the header, the summary and the dense text.
fn open_part(file: &[u8]) -> Result<(SegmentHeader, PackedPartSummary, Vec<u8>), IndexError> {
    let invalid = |why: String| Err(IndexError::Invalid(why));
    let header = SegmentHeader::parse(file).map_err(IndexError::Invalid)?;
    if !header.is_packed() {
        return invalid("the segment has no packed text (bit 5 clear)".into());
    }
    if !codec_built_in(header.text_codec) {
        return Err(IndexError::UnsupportedCodec(header.text_codec));
    }
    let layout = header.layout();
    let n_pages = header.n_pages as usize;
    let sub = layout.v21_file_bytes as usize;
    if file.len() < sub + PACKED_SUBHEADER_BYTES as usize + 16 * n_pages {
        return invalid(format!("packed part of {} bytes is shorter than its tables", file.len()));
    }
    let (codec_id, page_size, payload_bytes) = (u32_at(file, sub), u32_at(file, sub + 4), u64_at(file, sub + 8));
    if codec_id != header.text_codec || page_size as usize != PAGE_SIZE {
        return invalid(format!("sub-header codec {codec_id} page size {page_size}, header codec {}", header.text_codec));
    }
    if layout.packed_file_bytes(header.n_pages, payload_bytes) != Some(file.len() as u64) {
        return invalid(format!("packed part of {} bytes with a payload of {payload_bytes}", file.len()));
    }
    check_section_padding(file, &header, &layout)?;
    let tables_end = layout.packed_page_tab() as usize + 16 * n_pages;
    let payload_at = layout.packed_payload(header.n_pages) as usize;
    let payload_end = payload_at + payload_bytes as usize;
    if file[tables_end..payload_at].iter().chain(&file[payload_end..]).any(|&b| b != 0) {
        return invalid("Section 9 padding is not 0x00".into());
    }
    let mut digest = v21_digest(file, &header, &layout);
    digest.update(&file[sub..tables_end]);
    digest.update(&file[payload_at..payload_end]);
    let digest = digest.finish();
    if digest != header.digest {
        return invalid(format!("digest {digest:#018x}, the header holds {:#018x}", header.digest));
    }

    let payload = &file[payload_at..payload_end];
    let mut summary = PackedPartSummary {
        text_codec: header.text_codec,
        n_pages: header.n_pages,
        payload_bytes,
        file_bytes: file.len() as u64,
        ..PackedPartSummary::default()
    };
    let mut text = vec![SENTINEL; n_pages * PAGE_SIZE];
    for (k, page) in text.chunks_exact_mut(PAGE_SIZE).enumerate() {
        let entry = layout.packed_page_tab() as usize + 16 * k;
        let (off, len, flags) = (u64_at(file, entry), u32_at(file, entry + 8), u32_at(file, entry + 12));
        let at = layout.page_tab as usize + 16 * k;
        let (page_id, hash) = (u64_at(file, at), u64_at(file, at + 8));
        if len == 0 {
            // The hole contract: all five fields hold.
            if off != 0 || flags != 0 || page_id != PAGE_HOLE || hash != 0 {
                return invalid(format!("hole {k}: off {off} flags {flags:#x} id {page_id:#x} hash {hash:#x}"));
            }
            summary.hole_pages += 1;
            continue;
        }
        if flags & !PACKED_PAGE_RAW != 0 || len as usize > PAGE_SIZE || off + u64::from(len) > payload_bytes {
            return invalid(format!("page {k}: off {off} len {len} flags {flags:#x}"));
        }
        // A live page k of a standalone part has page id k (answer 27).
        if page_id != k as u64 {
            return invalid(format!("live page {k} has page id {page_id:#x}"));
        }
        let stored = &payload[off as usize..off as usize + len as usize];
        let raw = flags & PACKED_PAGE_RAW != 0 || header.text_codec == CODEC_PLAIN;
        if raw {
            if len as usize != PAGE_SIZE {
                return invalid(format!("raw page {k} of {len} bytes"));
            }
            page.copy_from_slice(stored);
            summary.raw_pages += u32::from(header.text_codec != CODEC_PLAIN);
        } else {
            open_stored_page(header.text_codec, stored, page)?;
        }
        if xxh64(page) != hash {
            return Err(IndexError::Corrupt(format!("page {k} does not hash to page_tab[{k}]")));
        }
        if page.iter().all(|&b| b == SENTINEL) {
            return invalid(format!("live page {k} is all 0xFF (it must be a hole)"));
        }
        summary.live_pages += 1;
    }
    Ok((header, summary, text))
}

/// Form A to form B and what the part holds.
fn derive(packed: &[u8]) -> Result<(Vec<u8>, Vec<u8>, PackedPartSummary), IndexError> {
    let (header, summary, text) = open_part(packed)?;
    let layout = header.layout();
    let dense = SegmentHeader { flags: header.flags & !SEG_PACKED_TEXT, text_codec: CODEC_PLAIN, ..header };
    let mut segment = packed[..layout.v21_file_bytes as usize].to_vec();
    segment[12..16].copy_from_slice(&dense.flags.to_le_bytes());
    segment[76..80].copy_from_slice(&0u32.to_le_bytes());
    let digest = v21_digest(&segment, &dense, &layout).finish();
    segment[112..120].copy_from_slice(&digest.to_le_bytes());
    Ok((segment, text, summary))
}

/// Form A to form B (answer 26, section 3 B): sections 1 to 8 as they are, Section 9 and its padding removed,
/// bit 5 cleared, `text_codec` 0, the digest over items 1 to 13; and `n_pages * 16384` bytes of text, every page
/// opened, a hole as 0xFF. Every rule of Section 9 is checked first.
pub fn derive_dense_pair(packed: &[u8]) -> Result<(Vec<u8>, Vec<u8>), IndexError> {
    derive(packed).map(|(segment, text, _)| (segment, text))
}

/// Every check of Section 9, then the deep check of the derived dense pair (sections 3 to 7).
pub fn check_packed_part(packed: &[u8]) -> Result<(PackedPartSummary, DensePairSummary), IndexError> {
    let (segment, text, summary) = derive(packed)?;
    Ok((summary, verify_dense_pair(&segment, &text)?))
}

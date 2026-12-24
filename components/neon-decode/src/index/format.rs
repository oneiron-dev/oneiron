// SPDX-License-Identifier: Apache-2.0
//! Byte layout of ONIX0001 version 2 (v2.1, and Section 9: packed text) and of ONIXTAIL version 1: the
//! constants, the two headers and the section offsets. All integers are little-endian.
//!
//! A header is checked here against itself only. What a whole file must satisfy (tables, digest, padding,
//! holes) is the reader's work.

pub const PAGE_SIZE: usize = 16384;
/// `page_tab[k].page_id` of a page of 16384 bytes 0xFF that is stored nowhere.
pub const PAGE_HOLE: u64 = u64::MAX;
/// The largest span of a segment and the largest record stream of a tail: 64 MiB.
pub const MAX_SPAN: u32 = 0x0400_0000;
/// The byte after every turn. No turn and no cue holds it.
pub const SENTINEL: u8 = 0xFF;

pub const SEGMENT_MAGIC: [u8; 8] = *b"ONIX0001";
pub const SEGMENT_VERSION: u32 = 2;
pub const SEGMENT_HEADER_BYTES: usize = 128;

pub const SEG_FENCE: u32 = 0x01;
pub const SEG_BLKMAX: u32 = 0x02;
pub const SEG_HEAD4: u32 = 0x04;
pub const SEG_HEAD8: u32 = 0x08;
pub const SEG_TAG8: u32 = 0x10;
/// Section 9: the text pages lie packed inside the segment file (form A).
pub const SEG_PACKED_TEXT: u32 = 0x20;
pub const SEG_KNOWN_FLAGS: u32 = 0x3F;

pub const RULE_WORD_CJK: u32 = 1;
pub const RULE_STRIDE_K: u32 = 2;
pub const RULE_HYBRID: u32 = 3;

pub const CODEC_PLAIN: u32 = 0;
pub const CODEC_LZ4: u32 = 1;
pub const CODEC_ZSTD: u32 = 2;

/// `packed_page_tab[k].page_flags` bit 0: the page is stored as its 16384 raw bytes whatever the codec.
pub const PACKED_PAGE_RAW: u32 = 0x1;
pub const PACKED_SUBHEADER_BYTES: u64 = 16;

pub const TAIL_MAGIC: [u8; 8] = *b"ONIXTAIL";
pub const TAIL_VERSION: u32 = 1;
pub const TAIL_HEADER_BYTES: usize = 64;

/// `A64(x)`: `x` rounded up to a multiple of 64.
pub const fn a64(x: u64) -> u64 {
    (x + 63) & !63
}

pub fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

pub fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([
        bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3],
        bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7],
    ])
}

/// `tag8` of a key (layout page 4.7): its first 8 bytes as a little-endian u64, a missing byte as 0x00,
/// times 0x9E3779B97F4A7C15 (wrapping), top byte.
pub fn tag8(key: &[u8]) -> u8 {
    let mut first = [0u8; 8];
    let n = key.len().min(8);
    first[..n].copy_from_slice(&key[..n]);
    (u64::from_le_bytes(first).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8
}

/// The 128-byte header of an ONIX0001 version 2 segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentHeader {
    pub flags: u32,
    pub scope: u64,
    pub generation: u64,
    pub base: u64,
    pub span: u32,
    pub n_pages: u32,
    pub n_turns: u32,
    pub n_anchors: u32,
    pub anchor_rule: u32,
    pub stride: u32,
    pub key_depth: u32,
    pub block: u32,
    pub n_blocks: u32,
    /// Bytes 76..79. 0 unless `flags` has `SEG_PACKED_TEXT`.
    pub text_codec: u32,
    pub min_turn_id: u64,
    pub max_turn_id: u64,
    pub text_bytes: u64,
    pub file_id: u64,
    pub digest: u64,
}

/// Where the sections of a segment lie. An absent section has `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentLayout {
    pub page_tab: u64,
    pub turn_tab: u64,
    pub anchors: u64,
    pub blkmax: Option<u64>,
    pub fence: Option<u64>,
    pub head4: Option<u64>,
    pub head8: Option<u64>,
    pub tag8: Option<u64>,
    /// File length of the v2.1 sections; with `SEG_PACKED_TEXT` the sub-header of Section 9 starts here.
    pub v21_file_bytes: u64,
}

impl SegmentLayout {
    /// Offset of `packed_page_tab` (Section 9), meaningful with `SEG_PACKED_TEXT`.
    pub fn packed_page_tab(&self) -> u64 {
        self.v21_file_bytes + PACKED_SUBHEADER_BYTES
    }

    /// Offset of the packed payload (Section 9), meaningful with `SEG_PACKED_TEXT`.
    pub fn packed_payload(&self, n_pages: u32) -> u64 {
        a64(self.v21_file_bytes + PACKED_SUBHEADER_BYTES + 16 * u64::from(n_pages))
    }

    /// Length of a packed segment file whose Section 9 names `payload_bytes`.
    pub fn packed_file_bytes(&self, n_pages: u32, payload_bytes: u64) -> Option<u64> {
        let tables = a64(PACKED_SUBHEADER_BYTES + 16 * u64::from(n_pages));
        let section = tables.checked_add(payload_bytes)?.checked_add(63)? & !63;
        self.v21_file_bytes.checked_add(section)
    }
}

impl SegmentHeader {
    /// Reads the header and checks every field that can be checked without the rest of the file.
    pub fn parse(file: &[u8]) -> Result<Self, String> {
        if file.len() < SEGMENT_HEADER_BYTES {
            return Err(format!("segment of {} bytes is shorter than its header", file.len()));
        }
        if file[..8] != SEGMENT_MAGIC {
            return Err("segment magic is not ONIX0001".into());
        }
        if u32_at(file, 8) != SEGMENT_VERSION {
            return Err(format!("segment version {} is not 2", u32_at(file, 8)));
        }
        let header = Self {
            flags: u32_at(file, 12),
            scope: u64_at(file, 16),
            generation: u64_at(file, 24),
            base: u64_at(file, 32),
            span: u32_at(file, 40),
            n_pages: u32_at(file, 44),
            n_turns: u32_at(file, 48),
            n_anchors: u32_at(file, 52),
            anchor_rule: u32_at(file, 56),
            stride: u32_at(file, 60),
            key_depth: u32_at(file, 64),
            block: u32_at(file, 68),
            n_blocks: u32_at(file, 72),
            text_codec: u32_at(file, 76),
            min_turn_id: u64_at(file, 80),
            max_turn_id: u64_at(file, 88),
            text_bytes: u64_at(file, 96),
            file_id: u64_at(file, 104),
            digest: u64_at(file, 112),
        };
        if u64_at(file, 120) != 0 {
            return Err("segment reserved1 is not 0".into());
        }
        header.check()?;
        Ok(header)
    }

    fn check(&self) -> Result<(), String> {
        let h = self;
        if h.flags & !SEG_KNOWN_FLAGS != 0 {
            return Err(format!("segment flags {:#x} hold unknown bits", h.flags));
        }
        if !(RULE_WORD_CJK..=RULE_HYBRID).contains(&h.anchor_rule) {
            return Err(format!("segment anchor_rule {}", h.anchor_rule));
        }
        if !(1..=16).contains(&h.stride) {
            return Err(format!("segment stride {}", h.stride));
        }
        if !(12..=255).contains(&h.key_depth) {
            return Err(format!("segment key_depth {}", h.key_depth));
        }
        if !(4..=256).contains(&h.block) || !h.block.is_power_of_two() {
            return Err(format!("segment block {}", h.block));
        }
        let page = PAGE_SIZE as u32;
        if h.span < page || h.span > MAX_SPAN || h.span % page != 0 {
            return Err(format!("segment span {}", h.span));
        }
        if h.base % PAGE_SIZE as u64 != 0 || h.base.checked_add(u64::from(h.span)).is_none() {
            return Err(format!("segment base {}", h.base));
        }
        if h.n_pages > h.span / page {
            return Err(format!("segment n_pages {} exceeds its span", h.n_pages));
        }
        if h.n_anchors > h.span || h.n_turns > h.span {
            return Err("segment n_anchors or n_turns exceeds its span".into());
        }
        if h.n_blocks != h.n_anchors.div_ceil(h.block) {
            return Err(format!("segment n_blocks {} is not ceil(n_anchors / block)", h.n_blocks));
        }
        if h.flags & SEG_PACKED_TEXT == 0 {
            if h.text_codec != 0 {
                return Err(format!("segment text_codec {} without packed text", h.text_codec));
            }
        } else if h.text_codec > CODEC_ZSTD {
            return Err(format!("segment text_codec {} is not a codec", h.text_codec));
        }
        if h.n_turns == 0 && (h.min_turn_id != 0 || h.max_turn_id != 0 || h.text_bytes != 0) {
            return Err("segment without turns names turn ids or text bytes".into());
        }
        if h.min_turn_id > h.max_turn_id {
            return Err("segment min_turn_id exceeds max_turn_id".into());
        }
        Ok(())
    }

    pub fn is_packed(&self) -> bool {
        self.flags & SEG_PACKED_TEXT != 0
    }

    /// The header's 128 bytes. `digest` is written as it stands in `self`.
    pub fn encode(&self) -> [u8; SEGMENT_HEADER_BYTES] {
        let mut out = [0u8; SEGMENT_HEADER_BYTES];
        out[..8].copy_from_slice(&SEGMENT_MAGIC);
        out[8..12].copy_from_slice(&SEGMENT_VERSION.to_le_bytes());
        out[12..16].copy_from_slice(&self.flags.to_le_bytes());
        out[16..24].copy_from_slice(&self.scope.to_le_bytes());
        out[24..32].copy_from_slice(&self.generation.to_le_bytes());
        out[32..40].copy_from_slice(&self.base.to_le_bytes());
        out[40..44].copy_from_slice(&self.span.to_le_bytes());
        out[44..48].copy_from_slice(&self.n_pages.to_le_bytes());
        out[48..52].copy_from_slice(&self.n_turns.to_le_bytes());
        out[52..56].copy_from_slice(&self.n_anchors.to_le_bytes());
        out[56..60].copy_from_slice(&self.anchor_rule.to_le_bytes());
        out[60..64].copy_from_slice(&self.stride.to_le_bytes());
        out[64..68].copy_from_slice(&self.key_depth.to_le_bytes());
        out[68..72].copy_from_slice(&self.block.to_le_bytes());
        out[72..76].copy_from_slice(&self.n_blocks.to_le_bytes());
        out[76..80].copy_from_slice(&self.text_codec.to_le_bytes());
        out[80..88].copy_from_slice(&self.min_turn_id.to_le_bytes());
        out[88..96].copy_from_slice(&self.max_turn_id.to_le_bytes());
        out[96..104].copy_from_slice(&self.text_bytes.to_le_bytes());
        out[104..112].copy_from_slice(&self.file_id.to_le_bytes());
        out[112..120].copy_from_slice(&self.digest.to_le_bytes());
        out
    }

    /// The offsets of the v2.1 sections (layout page section 4).
    pub fn layout(&self) -> SegmentLayout {
        let (pages, turns) = (u64::from(self.n_pages), u64::from(self.n_turns));
        let (anchors, blocks) = (u64::from(self.n_anchors), u64::from(self.n_blocks));
        let page_tab = SEGMENT_HEADER_BYTES as u64;
        let turn_tab = a64(page_tab + 16 * pages);
        let anchors_at = a64(turn_tab + 16 * turns);
        let mut end = a64(anchors_at + 4 * anchors);
        let mut section = |present: bool, bytes: u64| {
            if !present {
                return None;
            }
            let at = end;
            end = a64(end + bytes);
            Some(at)
        };
        let blkmax = section(self.flags & SEG_BLKMAX != 0, 4 * blocks);
        let fence = section(self.flags & SEG_FENCE != 0, 12 * blocks);
        let head4 = section(self.flags & SEG_HEAD4 != 0, 4 * anchors);
        let head8 = section(self.flags & SEG_HEAD8 != 0, 8 * anchors);
        let tag8 = section(self.flags & SEG_TAG8 != 0, anchors);
        SegmentLayout { page_tab, turn_tab, anchors: anchors_at, blkmax, fence, head4, head8, tag8, v21_file_bytes: end }
    }
}

/// The 64-byte header of an ONIXTAIL version 1 file: the newest turns of one scope, plain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailHeader {
    pub scope: u64,
    pub base: u64,
    pub n_turns: u32,
    pub stream_bytes: u32,
    pub min_turn_id: u64,
    pub max_turn_id: u64,
}

impl TailHeader {
    pub fn parse(file: &[u8]) -> Result<Self, String> {
        if file.len() < TAIL_HEADER_BYTES {
            return Err(format!("tail of {} bytes is shorter than its header", file.len()));
        }
        if file[..8] != TAIL_MAGIC {
            return Err("tail magic is not ONIXTAIL".into());
        }
        if u32_at(file, 8) != TAIL_VERSION {
            return Err(format!("tail version {} is not 1", u32_at(file, 8)));
        }
        if u32_at(file, 12) != 0 {
            return Err("tail flags are not 0".into());
        }
        if u64_at(file, 56) != 0 {
            return Err("tail reserved is not 0".into());
        }
        let header = Self {
            scope: u64_at(file, 16),
            base: u64_at(file, 24),
            n_turns: u32_at(file, 32),
            stream_bytes: u32_at(file, 36),
            min_turn_id: u64_at(file, 40),
            max_turn_id: u64_at(file, 48),
        };
        if header.base % PAGE_SIZE as u64 != 0 {
            return Err(format!("tail base {} is not a multiple of 16384", header.base));
        }
        if header.n_turns == 0 {
            return Err("tail holds no turn".into());
        }
        if header.stream_bytes > MAX_SPAN || header.n_turns > header.stream_bytes {
            return Err(format!("tail stream_bytes {} with {} turns", header.stream_bytes, header.n_turns));
        }
        if header.min_turn_id > header.max_turn_id {
            return Err("tail min_turn_id exceeds max_turn_id".into());
        }
        Ok(header)
    }

    pub fn encode(&self) -> [u8; TAIL_HEADER_BYTES] {
        let mut out = [0u8; TAIL_HEADER_BYTES];
        out[..8].copy_from_slice(&TAIL_MAGIC);
        out[8..12].copy_from_slice(&TAIL_VERSION.to_le_bytes());
        out[16..24].copy_from_slice(&self.scope.to_le_bytes());
        out[24..32].copy_from_slice(&self.base.to_le_bytes());
        out[32..36].copy_from_slice(&self.n_turns.to_le_bytes());
        out[36..40].copy_from_slice(&self.stream_bytes.to_le_bytes());
        out[40..48].copy_from_slice(&self.min_turn_id.to_le_bytes());
        out[48..56].copy_from_slice(&self.max_turn_id.to_le_bytes());
        out
    }

    /// Offset of the record stream: `A64(64 + 16 * n_turns)`.
    pub fn stream_offset(&self) -> u64 {
        a64(TAIL_HEADER_BYTES as u64 + 16 * u64::from(self.n_turns))
    }

    /// The exact file length: the file ends where the stream ends (no trailing padding).
    pub fn file_bytes(&self) -> u64 {
        self.stream_offset() + u64::from(self.stream_bytes)
    }
}

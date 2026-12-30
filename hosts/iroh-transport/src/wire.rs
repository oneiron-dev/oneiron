//! The framing on the replica protocol's streams. Every unidirectional stream begins with its lane's byte.
//!
//! - Interactive (one long-lived stream a direction a connection, in order): blocks of `codec (1 byte) | stored
//!   length (u32 BE) | plain length (u32 BE) | stored bytes`; the plain bytes are frames of `length (u32 BE) |
//!   bytes`. A block of at least [`COMPRESS_FROM`] plain bytes is stored compressed with zstd (OF-604). The codec
//!   byte's [`MORE`] bit says that the next block belongs to the same batch: the frames of one send are split into
//!   blocks of at most [`BLOCK_BUDGET`] plain bytes (a larger frame has a block of its own) and handed on together.
//! - Bulk (one stream a frame): `length (u64 BE) | bytes`, stored as they are (artifacts and media are mostly
//!   compressed already). A stream ends with its frame.

/// The byte that begins an interactive stream.
pub(crate) const LANE_INTERACTIVE: u8 = 1;
/// The byte that begins a bulk stream.
pub(crate) const LANE_BULK: u8 = 2;
const CODEC_PLAIN: u8 = 0;
const CODEC_ZSTD: u8 = 1;
/// The bit of the codec byte that says the batch goes on in the next block.
pub(crate) const MORE: u8 = 0x80;
/// The plain bytes one block holds at most, unless one frame alone is larger.
pub(crate) const BLOCK_BUDGET: usize = 8 << 20;
/// The smallest block that is compressed.
pub(crate) const COMPRESS_FROM: usize = 256;
const ZSTD_LEVEL: i32 = 3;
pub(crate) const BLOCK_HEADER: usize = 9;

/// The frames of one send in parts of at most `budget` plain bytes each (a frame larger than that alone in its part).
pub(crate) fn split_batch(frames: &[Vec<u8>], budget: usize) -> Vec<&[Vec<u8>]> {
    let mut parts = Vec::new();
    let (mut start, mut size) = (0, 0);
    for (index, frame) in frames.iter().enumerate() {
        let cost = frame.len() + 4;
        if index > start && size + cost > budget {
            parts.push(&frames[start..index]);
            (start, size) = (index, 0);
        }
        size += cost;
    }
    parts.push(&frames[start..]);
    parts
}

/// One block of interactive frames, ready for the stream, and its plain length; `more`: the batch goes on in the next.
pub(crate) fn encode_block(frames: &[Vec<u8>], more: bool) -> (Vec<u8>, usize) {
    let mut plain = Vec::with_capacity(frames.iter().map(|f| f.len() + 4).sum());
    for frame in frames {
        plain.extend_from_slice(
            &u32::try_from(frame.len())
                .expect("a frame is under 4 GiB")
                .to_be_bytes(),
        );
        plain.extend_from_slice(frame);
    }
    let plain_len = plain.len();
    let (codec, stored) = if plain_len >= COMPRESS_FROM {
        match zstd::bulk::compress(&plain, ZSTD_LEVEL) {
            Ok(packed) if packed.len() < plain_len => (CODEC_ZSTD, packed),
            _ => (CODEC_PLAIN, plain),
        }
    } else {
        (CODEC_PLAIN, plain)
    };
    let mut block = Vec::with_capacity(BLOCK_HEADER + stored.len());
    block.push(if more { codec | MORE } else { codec });
    block.extend_from_slice(
        &u32::try_from(stored.len())
            .expect("a block is under 4 GiB")
            .to_be_bytes(),
    );
    block.extend_from_slice(
        &u32::try_from(plain_len)
            .expect("a block is under 4 GiB")
            .to_be_bytes(),
    );
    block.extend_from_slice(&stored);
    (block, plain_len)
}

/// A block's header: its codec, whether the batch goes on, its stored and plain lengths; `None` when a length is over
/// `largest` or the codec is unknown.
pub(crate) fn read_header(
    header: &[u8; BLOCK_HEADER],
    largest: usize,
) -> Option<(u8, bool, usize, usize)> {
    let (codec, more) = (header[0] & !MORE, header[0] & MORE != 0);
    let stored = u32::from_be_bytes(header[1..5].try_into().ok()?) as usize;
    let plain = u32::from_be_bytes(header[5..9].try_into().ok()?) as usize;
    if stored > largest || plain > largest || !(codec == CODEC_PLAIN || codec == CODEC_ZSTD) {
        return None;
    }
    if codec == CODEC_PLAIN && stored != plain {
        return None;
    }
    Some((codec, more, stored, plain))
}

/// The frames of one block's stored bytes; `None` when they do not decode to exactly `plain` bytes of whole frames.
pub(crate) fn decode_block(codec: u8, stored: Vec<u8>, plain: usize) -> Option<Vec<Vec<u8>>> {
    let bytes = if codec == CODEC_ZSTD {
        zstd::bulk::decompress(&stored, plain).ok()?
    } else {
        stored
    };
    if bytes.len() != plain {
        return None;
    }
    let mut frames = Vec::new();
    let mut rest = &bytes[..];
    while !rest.is_empty() {
        let (len, after) = rest.split_at_checked(4)?;
        let len = u32::from_be_bytes(len.try_into().ok()?) as usize;
        let (frame, after) = after.split_at_checked(len)?;
        frames.push(frame.to_vec());
        rest = after;
    }
    Some(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_of_frames_reads_back_whole_and_a_large_one_is_stored_compressed() {
        let frames = vec![b"note".to_vec(), Vec::new(), vec![7u8; 4000]];
        let (block, plain) = encode_block(&frames, false);
        let header: [u8; BLOCK_HEADER] = block[..BLOCK_HEADER].try_into().unwrap();
        let (codec, more, stored, plain_read) = read_header(&header, 1 << 20).unwrap();
        assert_eq!(codec, CODEC_ZSTD);
        assert!(!more);
        assert_eq!(plain_read, plain);
        assert!(
            stored < plain,
            "zstd stored {stored} of {plain} plain bytes"
        );
        assert_eq!(
            decode_block(codec, block[BLOCK_HEADER..].to_vec(), plain).unwrap(),
            frames
        );
    }

    #[test]
    fn a_small_block_is_plain_and_a_broken_one_is_refused() {
        let (block, plain) = encode_block(&[b"room".to_vec()], true);
        assert_eq!(block[0], CODEC_PLAIN | MORE);
        let header: [u8; BLOCK_HEADER] = block[..BLOCK_HEADER].try_into().unwrap();
        assert_eq!(
            read_header(&header, 1 << 20).map(|(c, more, _, _)| (c, more)),
            Some((CODEC_PLAIN, true))
        );
        let header: [u8; BLOCK_HEADER] = block[..BLOCK_HEADER].try_into().unwrap();
        assert!(
            read_header(&header, 3).is_none(),
            "a block over the bound is refused"
        );
        let mut cut = block[BLOCK_HEADER..].to_vec();
        cut.pop();
        assert!(decode_block(CODEC_PLAIN, cut, plain).is_none());
    }

    #[test]
    fn a_batch_is_split_at_the_budget_at_frame_boundaries_and_a_large_frame_stands_alone() {
        let frames = vec![vec![1u8; 10], vec![2u8; 10], vec![3u8; 100], vec![4u8; 5]];
        let parts = split_batch(&frames, 30);
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![2, 1, 1]
        );
        assert_eq!(parts.concat(), frames, "every frame, in order");
        assert_eq!(split_batch(&[], 30).len(), 1);
    }
}

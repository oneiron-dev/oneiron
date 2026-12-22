//! A hello advertises what its sender decodes, so the peer may wrap an envelope in a codec that
//! ours offered. What this client sends is always the bare MessagePack envelope.

use super::{Frame, invalid};
use rmpv::ValueRef;
use std::collections::BTreeMap;
use std::io::{self, Read};
use zstd::stream::read::Decoder;

/// The plain bytes of a compressed envelope, refused once they pass the limit.
type Decompress = fn(&[u8], usize) -> io::Result<Vec<u8>>;

/// Each codec this client reads. The hello takes its names from here, so none is ever offered
/// without the bounded decoder that reads it.
const DECODERS: [(&str, Decompress); 1] = [("zstd", decompress)];

pub fn decoders() -> Vec<String> {
    DECODERS.iter().map(|&(name, _)| name.to_owned()).collect()
}

/// One envelope, bare or in a wrapper. `negotiated` is what the reading end offered in its hello,
/// and `limit` holds for the message as it came and for the envelope a wrapper holds.
pub fn decode(bytes: &[u8], negotiated: &[String], limit: usize) -> io::Result<Frame> {
    if bytes.len() > limit {
        return Err(invalid("frame exceeds the decoded limit"));
    }
    let Some((codec, payload)) = wrapper(bytes)? else {
        return Frame::decode(bytes);
    };
    if !negotiated.iter().any(|name| name == codec) {
        return Err(invalid("codec not negotiated"));
    }
    let Some((_, decompress)) = DECODERS.iter().find(|(name, _)| *name == codec) else {
        return Err(invalid("unknown codec"));
    };
    // The inner bytes are a bare envelope or nothing: a wrapper in a wrapper is never opened.
    Frame::decode(&decompress(payload, limit)?)
}

/// The codec and the compressed envelope of a wrapper, the only map of two fields. Any other map
/// is left to `Frame::decode`, which knows no codec field.
fn wrapper(bytes: &[u8]) -> io::Result<Option<(&str, &[u8])>> {
    let ValueRef::Map(entries) = unpack(bytes)? else {
        return Err(invalid("expected a frame map"));
    };
    let Ok([(first, one), (second, other)]) = <[_; 2]>::try_from(entries) else {
        return Ok(None);
    };
    let (codec, payload) = match (text(first)?, text(second)?) {
        ("codec", "payload") => (one, other),
        ("payload", "codec") => (other, one),
        _ => return Err(invalid("expected a codec and its payload")),
    };
    let ValueRef::Binary(payload) = payload else {
        return Err(invalid("expected binary payload"));
    };
    Ok(Some((text(codec)?, payload)))
}

/// The most window a frame may have the decoder hold, as a power of two: 8 MiB, what RFC 8878
/// (3.1.1.1.2) recommends that decoders support and encoders stay within.
const WINDOW_LOG_MAX: u32 = 23;

/// The bytes of exactly one zstd frame, at most `limit` of them. They are counted as they come
/// out, so nothing rests on the size a frame names or leaves out.
fn decompress(frame: &[u8], limit: usize) -> io::Result<Vec<u8>> {
    let mut decoder = Decoder::with_buffer(frame)?.single_frame();
    decoder.window_log_max(WINDOW_LOG_MAX)?;
    let mut plain = Vec::new();
    // One byte over the limit is enough to refuse: what follows it is never decoded.
    (&mut decoder)
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut plain)
        // zstd calls a frame cut short UnexpectedEof, which Wire would take for a lost peer.
        .map_err(|_| invalid("invalid zstd frame"))?;
    if plain.len() > limit {
        return Err(invalid("zstd frame exceeds the decoded limit"));
    }
    if !decoder.finish().is_empty() {
        return Err(invalid("trailing data after the zstd frame"));
    }
    Ok(plain)
}

fn pack(value: ValueRef<'_>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    rmpv::encode::write_value_ref(&mut bytes, &value).map_err(io::Error::other)?;
    Ok(bytes)
}

fn unpack(mut bytes: &[u8]) -> io::Result<ValueRef<'_>> {
    // Both a frame and the decoder list are flat. rmpv counts the container,
    // its contents and the steps down to the bytes of a string.
    let value = rmpv::decode::read_value_ref_with_max_depth(&mut bytes, 5)
        .map_err(|_| invalid("invalid MessagePack"))?;
    if !bytes.is_empty() {
        return Err(invalid("trailing MessagePack data"));
    }
    Ok(value)
}

fn text(value: ValueRef<'_>) -> io::Result<&str> {
    if let ValueRef::String(s) = value {
        return s.into_str().ok_or_else(|| invalid("invalid UTF-8"));
    }
    Err(invalid("expected a string"))
}

impl Frame {
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut fields = vec![
            ("type".into(), self.kind.as_str().into()),
            ("id".into(), self.id.into()),
            ("seq".into(), self.seq.into()),
            ("payload".into(), ValueRef::Binary(&self.payload)),
        ];
        if let Some(last) = self.last {
            fields.push(("last".into(), ValueRef::Boolean(last)));
        }
        pack(ValueRef::Map(fields))
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let ValueRef::Map(entries) = unpack(bytes)? else {
            return Err(invalid("expected a frame map"));
        };
        if !matches!(entries.len(), 4 | 5) {
            return Err(invalid("wrong number of frame fields"));
        }
        let mut fields = BTreeMap::new();
        for (key, value) in entries {
            if fields.insert(text(key)?, value).is_some() {
                return Err(invalid("duplicate frame field"));
            }
        }
        let mut take = |name: &str| {
            fields
                .remove(name)
                .ok_or_else(|| invalid("missing frame field"))
        };
        let kind = text(take("type")?)?.to_owned();
        let id = take("id")?.as_u64().ok_or_else(|| invalid("invalid id"))?;
        let seq = take("seq")?
            .as_u64()
            .ok_or_else(|| invalid("invalid seq"))?;
        let ValueRef::Binary(payload) = take("payload")? else {
            return Err(invalid("expected binary payload"));
        };
        let last = fields
            .remove("last")
            .map(bool::try_from)
            .transpose()
            .map_err(|_| invalid("invalid last"))?;
        if !fields.is_empty() {
            return Err(invalid("unknown frame field"));
        }
        Ok(Self {
            kind,
            id,
            seq,
            last,
            payload: payload.to_vec(),
        })
    }
}

pub(super) fn hello() -> io::Result<Frame> {
    let names = decoders();
    let list = names.iter().map(|s| s.as_str().into()).collect();
    Ok(Frame::whole("hello", 0, pack(ValueRef::Array(list))?))
}

pub(super) fn peer_hello(frame: Frame) -> io::Result<Vec<String>> {
    if frame.kind != "hello" || frame.id != 0 || frame.seq != 0 || frame.last.is_some() {
        return Err(invalid("expected a peer hello"));
    }
    let ValueRef::Array(list) = unpack(&frame.payload)? else {
        return Err(invalid("expected a decoder list"));
    };
    list.into_iter()
        .map(|name| text(name).map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Write};
    use zstd::stream::write::Encoder;
    use zstd::zstd_safe::get_frame_content_size;

    /// One checksummed frame of `plain`, which names its size or leaves it out.
    fn compress(plain: &[u8], named: bool, window_log: u32) -> Vec<u8> {
        let mut encoder = Encoder::new(Vec::new(), 3).unwrap();
        encoder.include_checksum(true).unwrap();
        encoder.window_log(window_log).unwrap();
        encoder
            .set_pledged_src_size(named.then_some(plain.len() as u64))
            .unwrap();
        encoder.write_all(plain).unwrap();
        let frame = encoder.finish().unwrap();
        assert_eq!(get_frame_content_size(&frame).unwrap().is_some(), named);
        frame
    }

    /// Several of zstd's 128 KiB blocks.
    fn long() -> Vec<u8> {
        (0..400_000u32).map(|i| (i / 7) as u8).collect()
    }

    fn refused(result: io::Result<Vec<u8>>, reason: &str) {
        let error = result.unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(error.to_string(), reason);
    }

    #[test]
    fn the_limit_holds_whether_or_not_a_frame_names_its_size() {
        let plain = long();
        for named in [true, false] {
            let frame = compress(&plain, named, 20);
            for limit in [plain.len(), plain.len() + 1, usize::MAX] {
                assert_eq!(decompress(&frame, limit).unwrap(), plain);
            }
            for limit in [0, 1, plain.len() - 1] {
                refused(
                    decompress(&frame, limit),
                    "zstd frame exceeds the decoded limit",
                );
            }
        }
        assert!(decompress(&compress(b"", true, 20), 0).unwrap().is_empty());
    }

    #[test]
    fn decoding_stops_at_the_limit_not_at_the_end_of_the_frame() {
        let plain = long();
        let mut cut = compress(&plain, false, 20);
        cut.pop();
        // The fault at the end is met only by a limit that lets the decoder get there.
        refused(decompress(&cut, plain.len()), "invalid zstd frame");
        refused(
            decompress(&cut, 1000),
            "zstd frame exceeds the decoded limit",
        );
    }

    #[test]
    fn a_window_over_8_mib_is_refused_however_little_the_frame_holds() {
        let within = compress(b"tiny", false, WINDOW_LOG_MAX);
        assert_eq!(decompress(&within, 4).unwrap(), b"tiny");
        let over = compress(b"tiny", false, WINDOW_LOG_MAX + 1);
        refused(decompress(&over, 4), "invalid zstd frame");
    }

    #[test]
    fn anything_but_one_whole_frame_is_invalid_data() {
        let frame = compress(b"inner bytes", true, 20);
        assert_eq!(decompress(&frame, 64).unwrap(), b"inner bytes");
        for end in 0..frame.len() {
            refused(decompress(&frame[..end], 64), "invalid zstd frame");
        }
        let mut damaged = frame.clone();
        *damaged.last_mut().unwrap() ^= 1;
        refused(decompress(&damaged, 64), "invalid zstd frame");
        refused(decompress(b"no frame at all", 64), "invalid zstd frame");

        let skippable = [0x50, 0x2a, 0x4d, 0x18, 1, 0, 0, 0, 0xff];
        for two in [
            [&frame[..], &[0]].concat(),
            [&frame[..], &frame].concat(),
            [&frame[..], &skippable].concat(),
            [&skippable[..], &frame].concat(),
        ] {
            refused(decompress(&two, 64), "trailing data after the zstd frame");
        }
        // A skippable frame alone holds nothing, and nothing is no envelope.
        assert!(Frame::decode(&decompress(&skippable, 64).unwrap()).is_err());
    }
}

//! Envelopes to MessagePack: plain, or inside a zstd wrapper the peer reads when that is smaller.

use super::{Frame, Wire};
use rmpv::ValueRef;
use std::io;

/// The codec this end writes, by the name a peer's hello gives its decoder.
const CODEC: &str = "zstd";

/// zstd's level.
const LEVEL: i32 = 3;

/// One envelope ready to be written, made by `prepare`.
pub(super) struct Prepared {
    /// The envelope's `type`, which a wrapper hides. Read by the tests alone so far.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) kind: String,
    /// The size of the whole plain envelope, wrapped or not. Read by the tests alone so far.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) raw: usize,
    /// The body of the WebSocket message: the plain envelope, or the wrapper around it.
    pub(super) bytes: Vec<u8>,
}

impl Prepared {
    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl<S> Wire<S> {
    /// One map of `type`, `id`, `seq` and `payload`, with `last` only when the frame has one. It
    /// goes inside the codec's wrapper only when this connection's own peer advertised the decoder,
    /// the whole map takes at least the connection's threshold and the whole wrapper takes less.
    /// A codec that fails shrinks nothing: the map goes plain.
    pub(super) fn prepare(&self, frame: &Frame) -> io::Result<Prepared> {
        self.prepare_parts(&frame.kind, frame.id, frame.seq, frame.last, &frame.payload)
    }

    /// Borrowing variant of [`Self::prepare`], avoiding an intermediate `Frame` copy of `kind`
    /// and `payload` for every chunk of a reply or subscription push.
    pub(super) fn prepare_parts(
        &self,
        kind: &str,
        id: u64,
        seq: u64,
        last: Option<bool>,
        payload: &[u8],
    ) -> io::Result<Prepared> {
        let mut fields = Vec::with_capacity(if last.is_some() { 5 } else { 4 });
        fields.push(("type".into(), kind.into()));
        fields.push(("id".into(), id.into()));
        fields.push(("seq".into(), seq.into()));
        fields.push(("payload".into(), ValueRef::Binary(payload)));
        if let Some(last) = last {
            fields.push(("last".into(), ValueRef::Boolean(last)));
        }
        let plain = pack_with_capacity(fields, payload.len().saturating_add(64))?;
        let agreed = self.peer.iter().any(|name| name == CODEC);
        let eligible = agreed && plain.len() >= self.limits.threshold;
        let wrapped = eligible.then(|| wrap(&plain).ok()).flatten();
        let smaller = wrapped.filter(|wrapped| wrapped.len() < plain.len());
        Ok(Prepared {
            kind: kind.to_owned(),
            raw: plain.len(),
            bytes: smaller.unwrap_or(plain),
        })
    }
}

/// One map of `codec` and a binary `payload`, which is the whole plain envelope compressed.
fn wrap(plain: &[u8]) -> io::Result<Vec<u8>> {
    let compressed = zstd::bulk::compress(plain, LEVEL)?;
    let cap = compressed.len().saturating_add(32);
    pack_with_capacity(
        vec![
            ("codec".into(), CODEC.into()),
            ("payload".into(), ValueRef::Binary(&compressed)),
        ],
        cap,
    )
}

fn pack_with_capacity(
    fields: Vec<(ValueRef<'_>, ValueRef<'_>)>,
    capacity: usize,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(capacity);
    rmpv::encode::write_value_ref(&mut bytes, &ValueRef::Map(fields)).map_err(io::Error::other)?;
    Ok(bytes)
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{Limits, decoders};
    use super::*;
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use rmpv::Value;
    use std::io::{Read, Write};
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    use tungstenite::protocol::Role;
    use tungstenite::{Message, WebSocket};

    /// The catalogue's threshold.
    const THRESHOLD: usize = 16 * 1024;

    /// Bytes that look drawn at random and are the same in every run.
    fn noise() -> impl Iterator<Item = u8> {
        std::iter::successors(Some(1u64), |state| {
            let next = state.wrapping_mul(6_364_136_223_846_793_005);
            Some(next.wrapping_add(1_442_695_040_888_963_407))
        })
        .map(|state| (state >> 56) as u8)
    }

    fn envelope(payload: Vec<u8>) -> Frame {
        Frame {
            kind: "rpc.response".into(),
            id: 7,
            seq: 0,
            last: Some(true),
            payload,
        }
    }

    /// An envelope whose payload is `random` bytes no codec shrinks and then `run` equal ones.
    fn mixed(random: usize, run: usize) -> Frame {
        let run = std::iter::repeat_n(b'x', run);
        envelope(noise().take(random).chain(run).collect())
    }

    /// A compressible envelope that takes exactly 16 KiB complete: words in no order, which zstd
    /// writes differently at each level.
    fn at_threshold() -> Frame {
        let words = [
            "held ", "done ", "refused ", "the ", "room ", "keeps ", "a ", "line\n",
        ];
        let text = noise().flat_map(|byte| words[usize::from(byte % 8)].bytes());
        let mut frame = envelope(text.take(THRESHOLD).collect());
        let fields = plain(&frame).len() - THRESHOLD;
        frame.payload.truncate(THRESHOLD - fields);
        assert_eq!(plain(&frame).len(), THRESHOLD);
        frame
    }

    /// The plain envelope as the door client writes it, not the encoder under test.
    fn plain(frame: &Frame) -> Vec<u8> {
        let frame = ClientFrame {
            kind: frame.kind.clone(),
            id: frame.id,
            seq: frame.seq,
            last: frame.last,
            payload: frame.payload.clone(),
        };
        frame.encode().unwrap()
    }

    /// The server's end of a connection of its own, whose peer advertised `peer`.
    fn wire<S: Read + Write>(stream: S, threshold: usize, peer: &[&str]) -> Wire<S> {
        let limits = Limits {
            decoded: Some(4 << 20),
            threshold,
            chunk: NonZeroUsize::MIN,
        };
        let peer = peer.iter().map(|name| name.to_string()).collect();
        let socket = WebSocket::from_raw_socket(stream, Role::Server, None);
        Wire::new(socket, limits, peer)
    }

    /// The body of the binary message that a peer which advertised `peer` reads when `frame` is
    /// sent to it, over a connection of its own: one real socket pair.
    fn sent(frame: &Frame, threshold: usize, peer: &[&str]) -> Vec<u8> {
        let (client, server) = UnixStream::pair().unwrap();
        let timeout = Some(Duration::from_secs(10));
        client.set_read_timeout(timeout).unwrap();
        server.set_write_timeout(timeout).unwrap();
        wire(server, threshold, peer).send(frame).unwrap();
        let message = WebSocket::from_raw_socket(client, Role::Client, None).read();
        let Ok(Message::Binary(bytes)) = message else {
            panic!("expected a binary WebSocket message, got {message:?}");
        };
        bytes.to_vec()
    }

    /// The compressed bytes when `message` is one map of exactly `codec`, naming zstd, and a binary
    /// `payload`, read with rmpv alone. `None`: another map, so no codec wraps it.
    fn wrapped(message: &[u8]) -> Option<Vec<u8>> {
        let mut rest = message;
        let Value::Map(entries) = rmpv::decode::read_value(&mut rest).unwrap() else {
            panic!("expected one MessagePack map");
        };
        assert!(rest.is_empty());
        let [(codec, name), (payload, Value::Binary(bytes))] = &entries[..] else {
            return None;
        };
        assert_eq!(codec.as_str(), Some("codec"));
        assert_eq!(name.as_str(), Some("zstd"));
        assert_eq!(payload.as_str(), Some("payload"));
        Some(bytes.clone())
    }

    /// What a wrapper around `original` takes, counted by hand from the MessagePack format: the
    /// map's byte, `codec`, `zstd`, `payload`, the binary's header and zstd's own level 3 bytes.
    fn whole(original: &[u8]) -> usize {
        let compressed = zstd::bulk::compress(original, 3).unwrap().len();
        let header = if compressed < 256 { 2 } else { 3 };
        1 + 6 + 5 + 8 + header + compressed
    }

    #[test]
    fn ws_server_zstd_only_if_smaller_and_agreed_public() {
        let frame = at_threshold();
        let original = plain(&frame);
        let message = sent(&frame, THRESHOLD, &["zstd"]);
        assert!(message.len() < original.len());
        let compressed = wrapped(&message).expect("a codec wrapper");
        assert_eq!(zstd::decode_all(&compressed[..]).unwrap(), original);
        for level in 1..=5 {
            let at_level = zstd::bulk::compress(&original, level).unwrap();
            assert_eq!(at_level == compressed, level == 3, "level {level}");
        }
        // The peer decodes it, and this end advertises the same codec for what it reads itself.
        assert_eq!(decoders(), ["zstd"]);
    }

    #[test]
    fn an_envelope_goes_plain_when_any_one_condition_is_missing() {
        let frame = at_threshold();
        let original = plain(&frame);
        // A capable connection first: what its peer reads says nothing of the next one's.
        assert!(wrapped(&sent(&frame, THRESHOLD, &["zstd"])).is_some());
        for peer in [&[][..], &["gzip"], &["ZSTD"], &["zstd-19"]] {
            assert_eq!(sent(&frame, THRESHOLD, peer), original, "{peer:?}");
        }
        assert_eq!(sent(&frame, THRESHOLD + 1, &["zstd"]), original);
        let random = mixed(THRESHOLD, 0);
        assert_eq!(sent(&random, THRESHOLD, &["zstd"]), plain(&random));
    }

    #[test]
    fn the_kind_and_the_plain_size_stay_beside_the_bytes_that_are_sent() {
        let frame = at_threshold();
        for (peer, wraps) in [(&["zstd"][..], true), (&[], false)] {
            let stream = io::Cursor::new(Vec::new());
            let packet = wire(stream, THRESHOLD, peer).prepare(&frame).unwrap();
            assert_eq!(packet.kind, "rpc.response");
            assert_eq!(packet.raw, THRESHOLD);
            assert_eq!(packet.bytes.len() < packet.raw, wraps);
            assert_eq!(packet.bytes, sent(&frame, THRESHOLD, peer));
        }
    }

    #[test]
    fn the_whole_wrapper_is_weighed_and_a_tie_goes_plain() {
        let (mut ties, mut lost_to_the_wrapper) = (0, 0);
        for run in 0..128 {
            let frame = mixed(1024, run);
            let original = plain(&frame);
            let compressed = zstd::bulk::compress(&original, 3).unwrap();
            let message = sent(&frame, 0, &["zstd"]);
            if whole(&original) < original.len() {
                assert_eq!(message.len(), whole(&original));
                assert_eq!(wrapped(&message), Some(compressed));
            } else {
                assert_eq!(message, original);
                ties += usize::from(whole(&original) == original.len());
                lost_to_the_wrapper += usize::from(compressed.len() < original.len());
            }
        }
        assert!(ties > 0 && lost_to_the_wrapper > ties);
    }

    proptest! {
        // The peer gets the exact plain envelope, bare or out of a wrapper, and a wrapper if and
        // only if this peer reads zstd, the envelope is at the threshold and the wrapper is smaller.
        #[test]
        fn a_codec_wraps_exactly_the_agreed_large_and_shrinking_envelopes(
            random in 0usize..1500,
            run in 0usize..1500,
            threshold in 0usize..3000,
            peer in proptest::sample::subsequence(vec!["gzip", "zstd", "zstd-19"], 0..=3),
        ) {
            let frame = mixed(random, run);
            let original = plain(&frame);
            let message = sent(&frame, threshold, &peer);
            let eligible = peer.contains(&"zstd") && original.len() >= threshold;
            match wrapped(&message) {
                Some(compressed) => {
                    prop_assert!(eligible && message.len() < original.len());
                    prop_assert_eq!(zstd::decode_all(&compressed[..]).unwrap(), original);
                }
                None => {
                    prop_assert!(!eligible || whole(&original) >= original.len());
                    prop_assert_eq!(message, original);
                }
            }
        }
    }
}

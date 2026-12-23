// SPDX-License-Identifier: Apache-2.0
//! Host-owned snapshot_v1. The host supplies the pinned identity, actual
//! expected IDs and outer SHA-256 separately from the untrusted byte stream.
//! Only one layout per pin is legal. Generate that canonical JSON from the pins
//! and compare byte for byte instead of accepting a larger JSON grammar.
use crate::{
    cow_pool::Hybrid,
    digest::{hex, sha256, Anchor},
    identity::Digest,
    CacheIdentity, CacheMode, Checkpoint, Pool, Result, Session,
};
pub const ENCODING: &str = "snapshot_v1";
pub const MAGIC: [u8; 4] = *b"OIRS";
pub const SCHEMA: u32 = 1;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub bytes: Vec<u8>,
    pub sha256: Digest,
}

fn header(id: &CacheIdentity, page: usize, n: usize, hash: Digest) -> Vec<u8> {
    let kv = n * id.cache_mode.kv_bytes();
    let (dtype, cols) = match id.cache_mode {
        CacheMode::Fp16 => ("uint32", 2),
        CacheMode::Q8_0 => ("int8", 4),
    };
    let compat = id.compatibility(page);
    let digest = hex(&hash);
    let tokens = n * 8;
    let token_offset = Hybrid::BYTES + kv;
    let pages = n.div_ceil(page);
    let last = 1 + (n - 1) % page;
    let text = format!(
        concat!(
            r#"{{"checkpoint":{{"digest":"{digest}","frontier_tokens":{n},"head":null,"parent":null}},"compatibility":{compat},"#,
            r#""kv":{{"last_page_tokens":{last},"pages":{pages}}},"state":{{"position":{n}}},"tensors":["#,
            r#"{{"dtype":"uint32","length":20,"name":"conv","offset":0,"shape":[5]}},"#,
            r#"{{"dtype":"uint32","length":16,"name":"gdn","offset":20,"shape":[4]}},"#,
            r#"{{"dtype":"{dtype}","length":{kv},"name":"kv","offset":36,"shape":[{n},{cols}]}},"#,
            r#"{{"dtype":"int64","length":{tokens},"name":"tokens","offset":{token_offset},"shape":[{n}]}}],"token_count":{n}}}"#
        ),
        digest = digest,
        n = n,
        compat = compat,
        last = last,
        pages = pages,
        dtype = dtype,
        kv = kv,
        cols = cols,
        tokens = tokens,
        token_offset = token_offset
    );
    let mut h = MAGIC.to_vec();
    h.extend(SCHEMA.to_le_bytes());
    h.extend((text.len() as u64).to_le_bytes());
    h.extend(text.bytes());
    h
}
impl Checkpoint {
    pub fn export(&self) -> Result<Snapshot> {
        if self.is_empty() {
            return Err("empty checkpoint");
        }
        let mut bytes = header(
            self.identity(),
            self.page_size(),
            self.len(),
            self.frontier(),
        );
        bytes.reserve(Hybrid::BYTES + self.len() * (8 + self.identity().cache_mode.kv_bytes()));
        let s = self.state();
        for x in s.conv.into_iter().chain([s.phase]).chain(s.gdn) {
            bytes.extend(x.to_le_bytes());
        }
        self.pages(|_, kv| bytes.extend_from_slice(kv));
        self.pages(|ids, _| {
            for &t in ids {
                bytes.extend(i64::from(t).to_le_bytes());
            }
        });
        Ok(Snapshot {
            sha256: sha256(&bytes),
            bytes,
        })
    }
}
impl Pool {
    /// Builds a detached new room, never changes an existing publication.
    pub fn import(
        &self,
        id: &CacheIdentity,
        expected: &[u32],
        bytes: &[u8],
        checksum: Digest,
    ) -> Result<Session> {
        id.validate()?;
        let n = expected.len();
        let width = id.cache_mode.kv_bytes();
        let payload = n
            .checked_mul(width + 8)
            .and_then(|l| l.checked_add(Hybrid::BYTES))
            .ok_or("length overflow")?;
        if n == 0 || bytes.len() < payload {
            return Err("snapshot length");
        }
        let (raw, data) = bytes.split_at(bytes.len() - payload);
        let mut anchor = Anchor::default();
        for &t in expected {
            anchor.push(t);
        }
        if raw != header(id, self.page_size(), n, anchor.digest()) {
            return Err("incompatible OIRS header");
        }
        if sha256(bytes) != checksum {
            return Err("SHA-256");
        }
        let mut words = data[..Hybrid::BYTES]
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let mut word = || words.next().unwrap();
        let state = Hybrid {
            conv: std::array::from_fn(|_| word()),
            phase: word(),
            gdn: std::array::from_fn(|_| word()),
        };
        let (kv, tokens) = data[Hybrid::BYTES..].split_at(n * width);
        let mut ids = Vec::with_capacity(n);
        for (&want, t) in expected.iter().zip(tokens.chunks_exact(8)) {
            let got = i64::from_le_bytes(t.try_into().unwrap());
            if i64::from(want) != got {
                return Err("snapshot frontier");
            }
            ids.push(got as u32);
        }
        self.load(id, &ids, kv, state)
    }
}

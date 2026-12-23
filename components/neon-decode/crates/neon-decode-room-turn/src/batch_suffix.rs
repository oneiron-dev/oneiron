// SPDX-License-Identifier: Apache-2.0
//! Ragged, causal small-judge reference pass. One read-only prefix traversal,
//! no page allocations, no K-fold history materialization or branch loop.
use crate::{cow_pool::Hybrid, Checkpoint, Result, Session};

#[derive(Debug, PartialEq, Eq)]
pub struct Decisions {
    pub ids: Vec<u32>,
    /// Raw f32 bits, not tolerance-based equality (even signed zero matters).
    pub score_bits: Vec<u32>,
}
#[derive(Debug)]
pub struct Batch {
    pub outputs: Vec<Decisions>,
    pub prefix_pages_read: usize,
}

fn prefix(cp: &Checkpoint) -> (u32, usize) {
    let mut h = 0u32;
    let mut read = 0;
    cp.pages(|_, kv| {
        read += 1;
        for word in kv.chunks_exact(4) {
            h = h.rotate_left(9) ^ u32::from_le_bytes(word.try_into().unwrap());
        }
    });
    (h, read)
}
impl Decisions {
    fn new() -> Self {
        Self {
            ids: Vec::new(),
            score_bits: Vec::new(),
        }
    }
    fn emit(&mut self, shared: u32, s: Hybrid) {
        let x = shared ^ s.gdn[0] ^ s.gdn[3].rotate_left(5) ^ s.conv[s.phase as usize];
        let margin = (x as i32) as f32 / 2147483648.0;
        self.ids.push(u32::from(margin > 0.));
        self.score_bits.push(margin.to_bits());
    }
}
fn check(ids: &[u32]) -> Result<()> {
    if (1..=64).contains(&ids.len()) {
        Ok(())
    } else {
        Err("suffix length")
    }
}
pub fn batch_suffix(cp: &Checkpoint, suffixes: &[Vec<u32>]) -> Result<Batch> {
    let k = suffixes.len();
    if !(1..=32).contains(&k) {
        return Err("batch size");
    }
    for s in suffixes {
        check(s)?;
    }
    let (shared, prefix_pages_read) = prefix(cp);
    let mut states = vec![cp.state(); k];
    let mut outputs: Vec<_> = (0..k).map(|_| Decisions::new()).collect();
    for pos in 0..suffixes.iter().map(Vec::len).max().unwrap() {
        for (lane, suffix) in suffixes.iter().enumerate() {
            if let Some(&id) = suffix.get(pos) {
                states[lane].step(id, cp.len() + pos);
                outputs[lane].emit(shared, states[lane]);
            }
        }
    }
    Ok(Batch {
        outputs,
        prefix_pages_read,
    })
}
/// Oracle pays for one independent paged fork and prefix read per suffix.
pub fn serial(session: &Session, cp: &Checkpoint, suffix: &[u32]) -> Result<Decisions> {
    check(suffix)?;
    let mut branch = session.fork(cp)?;
    let (shared, _) = prefix(branch.checkpoint());
    let mut out = Decisions::new();
    for &t in suffix {
        branch.prefill(&[t])?;
        out.emit(shared, branch.state());
    }
    branch.discard();
    Ok(out)
}

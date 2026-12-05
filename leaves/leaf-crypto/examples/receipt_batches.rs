//! The owner's 10x question on receipts (a proposal, measured; nothing here is a default): instead of Ed25519 +
//! ML-DSA-87 on every receipt, each receipt is signed Ed25519 alone and carries its inclusion path under a Merkle root
//! of its commit batch, and the root is signed Ed25519 + ML-DSA-87 once per batch. A plain loop, printed: the median of
//! 50 runs of each step. It is a measurement and no test: it proves nothing and nothing counts it.
//!
//! `cargo run -p leaf-crypto --release --example receipt_batches`
//!
//! Per receipt, at batch sizes 1, 8 and 64: the time to sign (its leaf hash, its Ed25519 signature, and its share of
//! the tree, of the ML-DSA-87 key the core makes from the kept seed and of the root's dual signature), the time to
//! verify one receipt alone (its Ed25519 signature, its path, the root's dual signature) and one receipt when the
//! whole batch is verified (the root's verify shared), and the bytes stored per receipt (its Ed25519 record as the
//! core stores it, its path, its index, the root it names, and its share of the root's signature record). The row
//! "every receipt dual" is today's rule of receipts, measured the same way.

use std::time::{Duration, Instant};

use getrandom::SysRng;
use leaf_crypto::{SigPurpose, SignatureRecord, SigningKey, SuiteId, VerifyPolicy, VerifyingKey, sign};
use sha2::{Digest, Sha256};

const RUNS: usize = 50;
/// The core's signer id and key ids: one stored id of 33 bytes.
const ID: [u8; 33] = [7; 33];
/// A receipt's head as stored: about this many bytes (ids, verb, place, moments, the acts it names).
const HEAD: usize = 320;
/// The index of a receipt in its batch, as stored.
const INDEX: usize = 4;

fn median(mut step: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            step();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[RUNS / 2]
}

fn micros(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

/// A leaf of the tree: SHA-256 of 0x00 and the head (RFC 9162's domain bytes, so a leaf is never a node).
fn leaf(head: &[u8]) -> [u8; 32] {
    Sha256::new().chain_update([0]).chain_update(head).finalize().into()
}

fn node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    Sha256::new().chain_update([1]).chain_update(left).chain_update(right).finalize().into()
}

/// The root of `leaves` and the inclusion path of each, bottom up (a level of odd length carries its last up).
fn tree(leaves: &[[u8; 32]]) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
    let mut paths = vec![Vec::new(); leaves.len()];
    let mut level: Vec<([u8; 32], Vec<usize>)> = leaves.iter().enumerate().map(|(at, hash)| (*hash, vec![at])).collect();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        for pair in level.chunks(2) {
            match pair {
                [(left, under_left), (right, under_right)] => {
                    under_left.iter().for_each(|at| paths[*at].push(*right));
                    under_right.iter().for_each(|at| paths[*at].push(*left));
                    next.push((node(left, right), [under_left.clone(), under_right.clone()].concat()));
                }
                [carried] => next.push(carried.clone()),
                _ => unreachable!(),
            }
        }
        level = next;
    }
    (level[0].0, paths)
}

/// Walks a path up from a leaf to the root it names; `index` and `size` say on which side each sibling stands.
fn walks_to(mut hash: [u8; 32], mut index: usize, mut size: usize, path: &[[u8; 32]], root: &[u8; 32]) -> bool {
    let mut siblings = path.iter();
    while size > 1 {
        if index % 2 == 1 {
            hash = node(siblings.next().expect("a sibling"), &hash);
        } else if index + 1 < size {
            hash = node(&hash, siblings.next().expect("a sibling"));
        }
        (index, size) = (index / 2, size.div_ceil(2));
    }
    siblings.next().is_none() && hash == *root
}

struct Keys {
    suite: SuiteId,
    signing: Vec<SigningKey>,
    pins: Vec<(SuiteId, Vec<u8>)>,
}

impl Keys {
    fn new(suite: SuiteId, signing: Vec<SigningKey>) -> Keys {
        let pins = signing.iter().map(|key| (key.suite(), key.verifying_key().to_bytes())).collect();
        Keys { suite, signing, pins }
    }
    fn sign(&self, subject: &[u8; 32]) -> Vec<u8> {
        let ids: Vec<(&[u8], &SigningKey)> = self.signing.iter().map(|key| (&ID[..], key)).collect();
        sign(self.suite, SigPurpose::Receipt, 1, &ID, subject, &ids, &mut SysRng).expect("sign").to_bytes()
    }
    /// As the core verifies: the pinned keys read, the record parsed, every part checked.
    fn verify(&self, subject: &[u8; 32], stored: &[u8]) {
        let read: Vec<VerifyingKey> = self.pins.iter().map(|(suite, bytes)| VerifyingKey::from_bytes(*suite, bytes).expect("pin")).collect();
        let with: Vec<(&[u8], &VerifyingKey)> = read.iter().map(|key| (&ID[..], key)).collect();
        let policy = VerifyPolicy { suite: self.suite, purpose: SigPurpose::Receipt, signer: &ID, min_epoch: 1 };
        SignatureRecord::parse(stored).expect("parse").verify(subject, &policy, &with).expect("verify");
    }
}

fn main() {
    let ed = || SigningKey::generate_ed25519(&mut SysRng).expect("ed25519");
    let classical = Keys::new(SuiteId::SIG_ED25519_V1, vec![ed()]);
    let dual = Keys::new(SuiteId::SIG_DUAL_ED25519_MLDSA87_V1, vec![ed(), SigningKey::mldsa87_from_seed(&[5; 32])]);
    let heads: Vec<Vec<u8>> = (0..64u8).map(|at| vec![at; HEAD]).collect();

    // The steps, each measured alone; a batch's cost is put together from them below.
    let made = median(|| drop(std::hint::black_box(SigningKey::mldsa87_from_seed(&[5; 32]))));
    let subject = leaf(&heads[0]);
    let ed_record = classical.sign(&subject);
    let dual_record = dual.sign(&subject);
    let ed_sign = median(|| drop(std::hint::black_box(classical.sign(&subject))));
    let ed_verify = median(|| classical.verify(&subject, &ed_record));
    let dual_sign = median(|| drop(std::hint::black_box(dual.sign(&subject))));
    let dual_verify = median(|| dual.verify(&subject, &dual_record));
    let hash_leaf = median(|| {
        std::hint::black_box(leaf(&heads[0]));
    });

    println!("Median of {RUNS} runs each, release build, one thread. A head of {HEAD} bytes; stored records as the core stores them (its format byte, the record, 33-byte ids).\n");
    println!("{:<22} {:>12} {:>18} {:>18} {:>14}", "receipts", "sign us", "verify alone us", "verify in batch us", "stored B");
    let every_sign = micros(made + dual_sign);
    let every_bytes = 1 + dual_record.len();
    println!("{:<22} {:>12.0} {:>18.0} {:>18.0} {:>14}", "every receipt dual", every_sign, micros(dual_verify), micros(dual_verify), every_bytes);
    for size in [1usize, 8, 64] {
        let leaves: Vec<[u8; 32]> = heads[..size].iter().map(|head| leaf(head)).collect();
        let build = median(|| drop(std::hint::black_box(tree(&leaves))));
        let (root, paths) = tree(&leaves);
        assert!(paths.iter().enumerate().all(|(at, path)| walks_to(leaves[at], at, size, path, &root)), "every path walks to the root");
        let last = size - 1;
        let walk = median(|| assert!(walks_to(leaves[last], last, size, &paths[last], &root)));
        let root_record = dual.sign(&root);
        let per = |whole: Duration| micros(whole) / size as f64;
        // Each receipt: its leaf and its Ed25519 signature; its share of the tree, the key made and the root's signature.
        let sign_us = micros(hash_leaf + ed_sign) + per(build + made + dual_sign);
        let alone_us = micros(hash_leaf + ed_verify + walk + dual_verify);
        let in_batch_us = micros(hash_leaf + ed_verify + walk) + per(dual_verify);
        let path_bytes = paths[last].len() * 32;
        let bytes = (1 + ed_record.len()) as f64 + (path_bytes + INDEX + 32) as f64 + (1 + root_record.len()) as f64 / size as f64;
        println!("{:<22} {:>12.0} {:>18.0} {:>18.0} {:>14.0}", format!("batch of {size}"), sign_us, alone_us, in_batch_us, bytes);
    }
    println!("\nPer step: ML-DSA-87 key from its seed {:.0} us; Ed25519 sign {:.0} us, verify {:.0} us; dual sign {:.0} us, verify {:.0} us; a leaf hash {:.2} us. Records: Ed25519 {} B, dual {} B (stored with the format byte).",
        micros(made), micros(ed_sign), micros(ed_verify), micros(dual_sign), micros(dual_verify), micros(hash_leaf), 1 + ed_record.len(), 1 + dual_record.len());
}

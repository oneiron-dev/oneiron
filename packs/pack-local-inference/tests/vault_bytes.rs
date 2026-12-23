//! The continuation forms are the routing pack's own bytes.

use core_pack_api::rows::store::BlobHash;
use pack_local_inference::vault_bytes::{ContinuationReply, decode_request, encode_answer};
use pack_model_routing::{continuation as routing, port};

const FILE: &[u8] = b"GGUF\x03\0\0\0\x01\xfe";

#[test]
fn both_packs_read_and_write_the_same_bytes_of_a_continuation() {
    let asked = routing::ContinuationRequest {
        hash: BlobHash::of(FILE),
        size: FILE.len() as u64,
        bytes: FILE.to_vec(),
        text: " \"月\"\n".into(),
        temperature: 1.25,
        top_k: 13,
        top_p: 0.625,
        max_output_tokens: 19,
        seed: 7,
        n: 2,
    };
    let bytes = postcard::to_allocvec(&asked).unwrap();
    let local = decode_request(&port::CONTINUE, &bytes).unwrap();
    assert_eq!(postcard::to_allocvec(&local).unwrap(), bytes);
    let branch = |seed, finish| routing::Branch { seed, text: "a".into(), finish };
    let branches = vec![branch(7, routing::BranchFinish::Stop), branch(8, routing::BranchFinish::Length)];
    let wire = postcard::to_allocvec(&routing::ContinuationReply { hash: asked.hash, branches }).unwrap();
    let reply: ContinuationReply = postcard::from_bytes(&wire).unwrap();
    assert_eq!(encode_answer(&local, &reply).unwrap(), wire);
    // A file that is not the one named, and an answer whose draws are in another order, are refused.
    let other = routing::ContinuationRequest { hash: BlobHash::of(b"another"), ..asked };
    assert!(decode_request(&port::CONTINUE, &postcard::to_allocvec(&other).unwrap()).is_err());
    let mut turned = reply;
    turned.branches.reverse();
    assert!(encode_answer(&local, &turned).is_err());
}

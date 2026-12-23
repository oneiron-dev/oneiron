// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{room_replay::*, CacheIdentity, CacheMode, DraftKind, Result};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--child") {
        return process_probe(
            match args.get(1).map(String::as_str) {
                Some("fp16") => CacheMode::Fp16,
                Some("q8_0") => CacheMode::Q8_0,
                _ => return Err("mode"),
            },
            true,
        );
    }
    if args
        .iter()
        .any(|x| !matches!(x.as_str(), "--all-kinds" | "--trace" | "--pairs"))
    {
        return Err("usage: neon-decode-room-turn [--all-kinds] [--trace] [--pairs]");
    }
    println!(
        "{}",
        CacheIdentity::fixture(CacheMode::Fp16, DraftKind::NgramCopy).hello(16)?
    );
    println!("Synthetic CPU conformance only; weighted kinds, if selected, share a table-echo test proposer, not model weights.");
    for depth in DEPTHS {
        probes(depth)?;
        if args.iter().any(|s| s == "--pairs") {
            fresh_pairs(depth, args.iter().any(|s| s == "--trace"))?;
        }
        for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
            snapshot_probe(depth, mode)?;
        }
        replay(
            depth,
            args.iter().any(|s| s == "--all-kinds"),
            args.iter().any(|s| s == "--trace"),
        )?;
    }
    for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
        process_probe(mode, false)?;
    }
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
#![forbid(unsafe_code)]
use neon_decode_room_turn::{
    room_replay::{probes, replay, snapshot_probe, DEPTHS},
    CacheMode, Result,
};

pub(super) fn replay_50_against_no_cache_at_three_depths() -> Result<()> {
    for depth in DEPTHS {
        probes(depth)?;
        for mode in [CacheMode::Fp16, CacheMode::Q8_0] {
            snapshot_probe(depth, mode)?;
        }
        let r = replay(depth, false, false)?;
        assert_eq!(r.turns, 50);
        assert_eq!(r.compared_tokens, 50 * 80 * 2);
        assert_eq!(r.resumes, 12);
        assert_eq!(r.fresh, [0, 0]);
        assert!(r.board[0] * 100 > 95 * r.board[1]);
        assert!(r.edit[0] * 100 > 80 * r.edit[1]);
        assert_eq!(r.fresh_ratios.len(), 25);
        // Timing is evidence, not a flaky correctness assertion on an unpinned CPU.
    }
    Ok(())
}

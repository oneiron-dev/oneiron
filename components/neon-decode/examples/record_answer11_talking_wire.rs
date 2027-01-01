// SPDX-License-Identifier: Apache-2.0
//! Real local AF_UNIX + SCM_RIGHTS wire recorder for Engine Design Seat Answer 11
//! (device-worker talking path: no-budget hello/stats, unloaded handle refusal,
//! two co-resident handles, streamed text_json + chat_json generate, and mid-stream
//! cancel -> cancel_ack + released/cancelled).
//!
//! Usage:
//!   record_answer11_talking_wire [NEON_DECODE_BIN] [OUT_DIR]

#[path = "../tests/support/fixture.rs"]
#[allow(dead_code)]
mod fixture;

#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

mod recording;
mod talking;

fn main() {
    let titles = [
        "(3d-1) hello on device start with no gpu_budget_bytes given",
        "(3d-2) stats on device start with no gpu_budget_bytes given",
        "(3c) generate naming an unloaded handle -> refused unknown_model",
        "(3b-setup) load two co-resident handles (keepsake-moon + qwen35-tiny) + model.list + stats",
        "(3a+3b-1) generate naming handle keepsake-moon (text_json, streamed, while both loaded)",
        "(3a+3b-2) generate naming handle qwen35-tiny (chat_json, streamed, while both loaded)",
        "(3a-cancel) generate naming handle qwen35-tiny (chat_json, streamed, mid-stream cancel -> cancel_ack + released/cancelled)",
        "(teardown) model.unload both handles + post-unload model.list",
    ];
    talking::record(&titles, None);
}

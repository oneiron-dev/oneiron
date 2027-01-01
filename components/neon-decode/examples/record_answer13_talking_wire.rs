// SPDX-License-Identifier: Apache-2.0
//! Real local AF_UNIX + SCM_RIGHTS wire recorder for Engine Design Seat Answer 13
//! (updated Section i talking path: every `final` carries `message` for both
//! `text_json` and `chat_json`, plus live-wire proof of 3-byte UTF-8 holding
//! across byte-level tokens without U+FFFD and `stream: false` parity).
//!
//! Usage:
//!   record_answer13_talking_wire [NEON_DECODE_BIN] [OUT_DIR]

#[path = "../tests/support/fixture.rs"]
#[allow(dead_code)]
mod fixture;

#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

mod recording;
#[path = "talking/split_fixture.rs"]
mod split_fixture;
mod talking;

fn main() {
    let target =
        [tiny::byte_id(0xE6), tiny::byte_id(0x9C), tiny::byte_id(0x88), tiny::byte_id(b'\n'), tiny::EOS_ID];
    let bytes = split_fixture::build(&target);
    let titles = [
        "(i-1) hello on device start with no gpu_budget_bytes given",
        "(i-2) stats on device start with no gpu_budget_bytes given",
        "(i-3) generate naming an unloaded handle -> refused unknown_model",
        "(i-4) load two co-resident handles (keepsake-moon + qwen35-tiny) + model.list + stats",
        "(i-5) generate keepsake-moon (text_json, streamed) -> final carries message",
        "(i-6) generate qwen35-tiny (chat_json, streamed) -> final NOW carries message matching decoded token_ids",
        "(i-7) generate qwen35-tiny (chat_json, streamed, mid-stream cancel -> cancel_ack + released/cancelled)",
        "(i-8) model.unload both handles + post-unload model.list",
        "(a13-utf8-1) load qwen35-utf8-split (chat_json, cpu, deterministic 3-byte UTF-8 sequence [0xE6,0x9C,0x88,0x0A,EOS])",
        "(a13-utf8-2) generate qwen35-utf8-split (chat_json, stream:true) -> 5 tokens, 2 frames ('月','\\n'), 0 U+FFFD, final.message='月\\n'",
        "(a13-utf8-3) generate qwen35-utf8-split (chat_json, stream:false) -> 0 token frames, identical final.message='月\\n'",
        "(a13-utf8-4) model.unload qwen35-utf8-split",
    ];
    talking::record(&titles, Some(talking::Split { bytes, target }));
}

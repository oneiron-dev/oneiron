//! The pack `voice`: the live spoken exchange. This first run holds its pure
//! modules, ported from the old voice cascade; `PORTED.md` says from where.

pub mod call_wording;
pub mod early_recall;
pub mod extraction_answer;
pub mod floor;
pub mod heard;
pub mod listen_words;
pub mod live_words;
pub mod pcm;
pub mod playout;
pub mod render_buffer;
pub mod reply_marks;
pub mod speakable;
pub mod speech_answer;
pub mod stop_plan;

//! The views the board ships, each a definition written as data: `presets/turn.json`, what an agent
//! sees before a turn, and `presets/start.json`, what a start asks and how much it may carry. They are
//! files of the pack, so code reads them as it reads any other file, and `board.layout.set` makes a
//! reader's own view from one. Every default of the board's shape stands there and nowhere else.

use crate::kinds;
use core_pack_api::base::register::Name;
use core_pack_api::definition::{Block, Cut, Definition};
use std::sync::LazyLock;

pub const TURN_PATH: &str = "presets/turn.json";
pub const START_PATH: &str = "presets/start.json";
pub const TURN: &[u8] = include_bytes!("../presets/turn.json");
pub const START: &[u8] = include_bytes!("../presets/start.json");

static TURN_VIEW: LazyLock<Definition> = LazyLock::new(|| read(kinds::TURN_VIEW, TURN));
static START_VIEW: LazyLock<Definition> = LazyLock::new(|| read(kinds::START_VIEW, START));

fn read(kind: Name, file: &[u8]) -> Definition {
    let blocks: Vec<Block> = serde_json::from_slice(file).expect("a preset of this build reads");
    let cut = Cut::of_parts(&kind, &[file]);
    Definition::of_blocks(kind, cut, blocks)
}

/// The view shipped as `kind`: of a turn, or of a start.
pub fn shipped(kind: &Name) -> &'static Definition {
    if kind == &kinds::START_VIEW {
        &START_VIEW
    } else {
        &TURN_VIEW
    }
}

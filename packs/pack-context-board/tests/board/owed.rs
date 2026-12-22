//! What every pack owes, proved on the board's rows that need no render: pins and the layout's row.

use pack_context_board::forms::{PinArgs};

const REASON: &str = "watch the heirloom tomato seeds";

fn pin(row: &core_pack_api::rows::store::RowKey) -> PinArgs {
    PinArgs { row: row.clone(), reason: REASON.to_string() }
}

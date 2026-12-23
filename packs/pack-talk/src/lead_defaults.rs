//! The lead kit's public budgets and paces. Enrolment is a separate Setting.
//!
//! No budget is set. One the map does not name is no limit: a lead writes as many report lines and
//! messages as it has. The Owner sets one by its name, an Int in its group's Map:
//!
//! - `memory`: `index_bytes`, `link_bytes`, `page_bytes`.
//! - `desk`: `report_lines_per_day`.
//! - `bus`: `title_chars`, `task_chars`, `message_chars`, `cancel_chars`, `max_parts`,
//!   `writes_per_min`, `tasks_per_day`, `messages_per_day`, `pending_per_receiver`,
//!   `outbox_files_per_turn`, `company_outbox_files_per_turn`, `company_outside_messages`.
//! - `helpers`: `request_id_chars`, `pool_slots`, `fable_kib`.
//! - `phone`: `short_reply_chars`, `outbox_items`, `outbox_mib`, `photo_mib`.
//!
//! What stands below is no budget. It says when the kit looks again, marks or tells, how tall one
//! panel of a picture is, and how many minutes a helper's order asks for when it names none (one
//! that names more is given them). It refuses and cuts nothing. It stays here because its readers
//! take it from this map alone and hold no number of their own (`mcp.poll_ms`: without it a program
//! run gets no task handle).

use core_pack_api::decls::setting::Value;

fn group(name: &str, paces: &[(&str, i64)]) -> (String, Value) {
    let fields = paces
        .iter()
        .map(|&(key, pace)| (key.into(), Value::Int(pace)))
        .collect();
    (name.into(), Value::Map(fields))
}

pub(super) fn default_value() -> Value {
    Value::Map(
        [
            group(
                "desk",
                &[
                    ("refresh_min", 2),
                    ("blocks_wakes", 2),
                    ("blocks_min", 60),
                    ("stale_hours", 24),
                    ("stack_delay_min", 60),
                    ("gap_min", 30),
                    ("research_refresh_hours", 4),
                ],
            ),
            group(
                "helpers",
                &[
                    ("intake_min", 2),
                    ("default_min", 120),
                    ("ageing_min", 30),
                    ("fable_settle_min", 1),
                ],
            ),
            group("phone", &[("working_min", 2), ("panel_px", 1_800)]),
            // Optional members `http_header_bytes`, `http_body_bytes`, and `http_io_ms` start
            // unset (absent from this map: no cap / no time limit) and are enforced per request
            // when set by the Owner.
            group("mcp", &[("poll_ms", 5_000)]),
        ]
        .into(),
    )
}

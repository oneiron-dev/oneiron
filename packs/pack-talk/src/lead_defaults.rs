//! The lead kit's public budgets. Enrolment is a separate Setting.

use core_pack_api::decls::setting::Value;

fn group(name: &str, limits: &[(&str, i64)]) -> (String, Value) {
    let fields = limits
        .iter()
        .map(|&(key, limit)| (key.into(), Value::Int(limit)))
        .collect();
    (name.into(), Value::Map(fields))
}

pub(super) fn default_value() -> Value {
    Value::Map(
        [
            group(
                "memory",
                &[
                    ("index_bytes", 8_000),
                    ("link_bytes", 200),
                    ("page_bytes", 4_000),
                ],
            ),
            group(
                "desk",
                &[
                    ("report_lines_per_day", 40),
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
                "bus",
                &[
                    ("title_chars", 200),
                    ("task_chars", 4_000),
                    ("message_chars", 1_500),
                    ("cancel_chars", 1_500),
                    ("max_parts", 12),
                    ("writes_per_min", 30),
                    ("tasks_per_day", 40),
                    ("messages_per_day", 200),
                    ("pending_per_receiver", 20),
                    ("outbox_files_per_turn", 6),
                    ("company_outbox_files_per_turn", 4),
                    ("company_outside_messages", 2),
                ],
            ),
            group(
                "helpers",
                &[
                    ("intake_min", 2),
                    ("request_id_chars", 80),
                    ("default_min", 120),
                    ("pool_slots", 6),
                    ("ageing_min", 30),
                    ("fable_kib", 400),
                    ("fable_settle_min", 1),
                ],
            ),
            group(
                "phone",
                &[
                    ("working_min", 2),
                    ("short_reply_chars", 1_500),
                    ("outbox_items", 6),
                    ("outbox_mib", 45),
                    ("photo_mib", 10),
                    ("panel_px", 1_800),
                ],
            ),
            // Optional members `http_header_bytes`, `http_body_bytes`, and `http_io_ms` start
            // unset (absent from this map: no cap / no time limit) and are enforced per request
            // when set by the Owner.
            group("mcp", &[("poll_ms", 5_000)]),
        ]
        .into(),
    )
}

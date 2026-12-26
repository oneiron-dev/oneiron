# host-door-client: notes

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

A guard marked ignored is out of the everyday run for its price alone and is still a guard: run it by name with `--include-ignored`.

- **read/write beyond grant**: A done answer is a reached, committed call only when it carries a non-null receipt. Guard: `answers::tests::a_done_reply_with_a_null_receipt_is_not_reached`. Break: in `src/answers.rs`, `raw_output`, `("2.0", true, Some(result), None) if !result.receipt.is_null() => result,` becomes `("2.0", true, Some(result), None) if true => result,`.
- **read/write beyond grant**: A door reply holding both a result and an error is invalid data, never a completed call. Guard: `connection::tests::a_reply_with_both_result_and_error_is_no_completed_call`. Break: in `src/connection.rs`, `parse_reply`, `(Some(_), None) => {}` becomes `(Some(_), None) => {} (Some(_), Some(_)) => {}`.
- **read/write beyond grant**: A challenge line with a duplicate field is refused before any proof is signed or upgrade attempted. Guard: `tests/ws_hold.rs::a_challenge_with_a_duplicate_field_gets_no_proof_or_upgrade`. Break: in `src/ws.rs`, `upgrade`, `let challenge: core_people::Challenge = serde_json::from_slice(&line).map_err(|_| invalid("invalid challenge"))?;` becomes `let challenge: core_people::Challenge = serde_json::from_value( serde_json::from_slice::<serde_json::Value>(&line) .map_err(|_| invalid("invalid challenge"))?, ) .map_err(|_| invalid("invalid challenge"))?;`.
- **read/write beyond grant**: A held answer is accepted only when the reply carries a held payload. Guard: `ws::rpc::tests::a_held_answer_with_no_held_payload_is_invalid`. Break: in `src/ws/rpc.rs`, `output`, `"held" if self.held.is_some() => Ok(None),` becomes `"held" => Ok(None),`.
- **sole-copy data lost**: When a WS reply is lost, the not-reached answer carries the call's own name for a same-name retry. Guard: `tests/ws_hold.rs::a_lost_ws_answer_keeps_its_call_name`. Break: in `src/ws.rs`, `raw_call`, `call: call_name.to_owned(),` becomes `call: String::new(),`.
- **owner locked out**: Making a key in a folder that already names one is refused and the existing key stands. Guard: `keys::tests::making_a_key_where_one_is_named_keeps_the_existing_key`. Break: in `src/keys.rs`, `make`, `if folder.join(OWN_KEY_FILE).exists() {` becomes `if false && folder.join(OWN_KEY_FILE).exists() {`.
- **sole-copy data lost**: When a request had left and its path then goes silent, the error says not confirmed, never not sent, so nobody sends the write twice. Guard: `connection::tests::a_write_whose_answer_goes_silent_is_told_not_confirmed`. Break: in `src/connection.rs`, `return Err(path_silent(door, !fresh));` becomes `return Err(path_silent(door, false));`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[door-1]** `hosts/door-client/src/connection.rs:544`: verbs whose form this host has no line for fall back to raw form handling.

# pack-feedback: notes

Built-in, configurable, grant-based local vault feedback and global anonymous Oneiron feedback with native Check-In approval.

## Rows

- `feedback.item`: indexed entity in `TABLE_ENTITY` (`Shape::Entity { document: Some(DocumentForm::Text) }`, `indexed.words = true`, `indexed.vector = true`, `both_stand`, `erased_with = [memory.lineage, memory.archive_mark]`). Stores `title` in `EntityBody.label`, `body` in the text document, and `category`, JSON-encoded `tags`, optional `context`, and optional `origin` in `EntityBody.fields`.
- `feedback.global_sent`: plain table (`Shape::Table`, `ReaderRule::AnyoneInThePlace`, `both_stand`) keyed by `RowKey::by_id(kinds::GLOBAL_SENT, cx.act)`, recording the journaled global audit entry (`item`, `host`, `category`, `request_number`, `sent_at`, plus place-local display fields for `feedback.list` / `feedback.read`).

## Write-answer privacy

No write verb returns user-authored words (`title`, `body`, `context`, `tags`) in its retained write answer: `feedback.local` returns `LocalFiled { item, created_at }` and `feedback.global` returns `GlobalSent { item, queued, request_number }`.

## Security invariants & zero-leak anonymous claim

- `feedback.global` declares shut risky act power `feedback.power.global` (`ActPowerDecl::shut(verbs::GLOBAL, Loss::SecretLeaving)`), shipped in no role preset, over standard journaled `Reach::EffectOutside` (`feedback.endpoint.send`).
- Outbound JSON claims are built solely from the strictly-typed `CheckedGlobal` / `AnonymousGlobalPayload` containing ONLY `{ schema, category, title, body, tags }` and optional `client_version`, with `RequestFrame.login = None` and pack headers restricted to `content-type: application/json` and `accept: application/json` (no `Authorization` or `Cookie`).
- `feedback.global_enabled` (`false` -> `feedback.global_disabled`) and `feedback.global_host` (invalid -> `feedback.invalid_host`) are validated before any port call.
- `feedback.list` and `feedback.read` enforce caller `view` and `row.place.is_inside(&cx.place)`.

## Five-Loss Guard List (break-to-prove)

Run `python3 -I tools/check_guards.py --repeats 3 pack-feedback` from the workspace root. Each named test must pass on the unchanged code and fail on all three runs with its break applied.

- **secret leaves**: `feedback.global` stays behind the shut risky act power `feedback.power.global` so ungranted callers park in native Check-In before any send. Guard: `tests/feedback/main.rs::global_feedback_checkin_deny_approve_once_approve_always_grant_and_zero_leak`. Break: in `src/declaration.rs`, `declaration`, `d.act_powers = vec![ActPowerDecl::shut(verbs::GLOBAL, Loss::SecretLeaving)];` becomes `d.act_powers = Vec::new();`.
- **secret leaves**: `feedback.global` never ships in any role preset. Guard: `tests::declaration_shape_act_power_settings_and_presets`. Break: in `src/declaration.rs`, `role_presets`, `let local_powers = vec![verbs::LOCAL, verbs::LIST, verbs::READ];` becomes `let local_powers = vec![verbs::LOCAL, verbs::GLOBAL, verbs::LIST, verbs::READ];`.
- **secret leaves**: When `feedback.global_enabled` is `false`, `feedback.global` refuses `feedback.global_disabled` before any network call even for holders of standing `feedback.power.global`. Guard: `tests/feedback/main.rs::global_host_kill_switch_and_non_owner_setting_guard`. Break: in `src/body.rs`, `global`, `if !enabled {` becomes `if false && !enabled {`.
- **secret leaves**: Malformed `feedback.global_host` values are refused with `feedback.invalid_host` before any network call. Guard: `tests/feedback/main.rs::global_host_kill_switch_and_non_owner_setting_guard`. Break: in `src/check.rs`, `resolve_global_host`, `Some(Value::Text(raw)) => validate_bare_host(raw.trim()),` becomes `Some(Value::Text(raw)) => Ok(raw.trim().to_owned()),`.
- **read/write beyond grant**: `feedback.read` refuses items outside the caller's place with `feedback.not_found`. Guard: `tests/feedback/main.rs::resident_local_feedback_list_read_idempotency_and_place_isolation`. Break: in `src/body.rs`, `place_visible`, `place.is_inside(&self.cx.place)` becomes `true`.

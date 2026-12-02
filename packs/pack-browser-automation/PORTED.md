# What the first run ported, for the spine builder

The spine is built since (the declaration, the forms and the body: `NOTES.md`). This page stays as the record of
the eight pure modules. Of them the body calls `effect_class`, `page_origin`, `secret_fields`, `typed_secret`, `row`
and one rule of `outline` (`is_control`); `observation`, `progress` and the rest of `outline` wait for the batch of
steps and for the driver's crate ("Where these run" below).

The pure rules of the pack's brief, section 3, ported ahead of the declaration and the body. Old paths are relative
to the old repository at commit fc850abbb26; `B/` stands for `crates/oneiron-browser/src/`. Every module takes values
and gives values: no clock, no random number, no thread, no file, no socket, no state kept by the process. Every
size, depth or count a page or a caller chooses has a ceiling in code, refused by name; no other cap was added. The
forms carry the old file's serde attributes (JSON field names, `skip_serializing_if`); they derive no JSON schema.

The brief marks `secret_fields`, `row`, `outline` and `observation` COPY. Each needed more than its imports (a ceiling
refused by name, an ordered map, a signature), so by the common rules each is a PORT and its first line says so; each
keeps every rule of its old file, and the changes are listed below and at the head of the module.

Numbers, on the builders' machine: 1,781 lines of Rust (551 more in tests, 32 tests) for 1,574 old lines; the added
lines are the ceilings and their refusals and the docs of the changes. `cargo check -p pack-browser-automation` after
a one-line edit: 0.62 to 0.67 s; `cargo test -p pack-browser-automation --lib` after one: 1.9 to 2.4 s. Outside
crates: `url` (2.5.9) and `serde_json` (1.0.154), both already in the workspace's lock, as the old crate used them.

## The modules

- `effect_class` | PORT of `B/session.rs:132-158` (the phrases), `:318-341` (`effect_class`, `receipt_class`),
  `B/session/press.rs:138-166` (the payment page, FIX 8009), `B/programs.rs:109-128` (the classes) | public:
  `effect_class(name: &str) -> Result<Option<&'static str>, ControlTextTooLong>`;
  `effect_class_on(name: &str, address: Option<&str>) -> Result<Option<&'static str>, ControlTextTooLong>`;
  `is_payment_page(address: &str) -> Result<bool, AddressTooLong>`;
  `receipt_class(class: Option<&'static str>, target_name: Option<&str>) -> Option<&'static str>`;
  `is_person_only_class(class: &str) -> bool`; the constants `EFFECT_SEND`, `EFFECT_PAY`, `EFFECT_ACCOUNT`,
  `EFFECT_PUBLISH`, `EFFECT_DESTRUCTIVE`, `EFFECT_CLASSES`, `EFFECT_UNKNOWN`, `CONTROL_NAME_BYTES_CEILING` (64 KiB) |
  not kept: none of the rule. The two payment word lists became one place (the brief's "replace"): the page words
  are listed once, beside the name phrases. The classes keep their old values (`browser.pay`, ...): the spine maps
  each to its press verb (`browser.press.pay`, ...) and its check-in class. `None` is "no class" (`browser.act` may
  click it); `EFFECT_UNKNOWN` is "cannot class" (a point on no row, a blank name), which asks on a signed-in origin
  under `browser.signed_in.unlisted_effect` (CHOICE[signed-in-asks]). `is_person_only_class` is the old rule; by
  ruling (a) the Gate holds it through the presets, so the spine may not need it.
- `page_origin` | PORT of `B/session/trail.rs:73-79` | public: `origin_of(address: &str) -> Result<Option<String>,
  AddressTooLong>`; `parse_address(address: &str) -> Result<Option<url::Url>, AddressTooLong>`;
  `ADDRESS_BYTES_CEILING` (2 MiB, the longest address a browser engine takes) | the one parse of an address in the
  crate: the payment page rule reads through it. Not kept: none.
- `secret_fields` | PORT (marked COPY) of `B/secret_fields.rs` (1-466) | public: `classify(facts: &FieldFacts<'_>) ->
  Result<Option<SecretKind>, SecretReadTooLarge>`; `prose_codes(text: &str) -> Result<Vec<&str>,
  SecretReadTooLarge>`; `masked(text: &str) -> bool`; `has_phrase(name: &str, phrase: &[&str]) -> bool`;
  `secret_display_policy(kind: SecretKind, value: &str, handle: Option<&str>) -> String`;
  `secret_echo_policy(text: &str, echoes: &[(&str, &str)]) -> Result<Option<String>, SecretReadTooLarge>`;
  `secret_compare_policy(kind: Option<SecretKind>, held: &str, shown: &str) -> bool`; `page_predicate() -> String`;
  the forms `SecretKind`, `RowSecret`, `SecretNote`, `FieldFacts`; `SECRET_MARK`, `TEXT_ROLES`; the ceilings
  `SECRET_TEXT_BYTES_CEILING` (4 MiB), `SECRET_ECHOES_CEILING` (4096), `SECRET_ECHO_WORK_CEILING` (2^32 byte
  comparisons) | not kept: the `prose_codes` duplicate check on the list (quadratic in the count of codes) is a set
  beside it, same answer and order; the echo scan tests the token's edge before it compares a secret, same answer.
  FIX 8028 and FIX 8337 are named tests.
- `row` | PORT (marked COPY) of `B/row.rs` (1-124) | public: the forms `Row`, `RowFieldGap`, `RowGapField`, `RowGapReason`;
  `href_recipient(href: &str) -> Option<String>` (FIX 12395); `HREF_RECIPIENT_BYTES` (512, the old bound) | not kept:
  `href_recipient` takes the href rather than the row (the caller has `row.href`).
  Added by the first mend run, not in the old file: `Row::quote` with the form `RowQuote` (the price a control that
  pays asks for), `Row::item_id` and `Row::item_from` (the id and the sender of the item a row shows).
- `outline` | PORT (marked COPY) of `B/outline.rs` (1-459) | public: `lines(nodes: &[serde_json::Value], masks: &Masks) ->
  Result<Vec<Line>, OutlineRefused>`; `text_nodes(text: &str) -> Result<Vec<Value>, OutlineRefused>`;
  `has_rows(nodes: &[Value]) -> bool`; `row_key(scopes: &[String], role: &str, name: &str) -> String`;
  `locator_of(key: &str, twin: u32) -> String`; `field<'v>(node: &'v Value, name: &str) -> Option<&'v str>`;
  `protected(node: &Value) -> bool`; `is_control(role: &str) -> bool`; `is_read(role: &str) -> bool`;
  `clip(text: &str) -> String`; the forms `Line`, `Masks`, `Masked`; `CONTROLS`, `SCOPES`; the ceilings
  `OUTLINE_NODES_CEILING` (2^20 nodes), `OUTLINE_SCOPE_DEPTH_CEILING` (256 named scopes),
  `OUTLINE_TEXT_BYTES_CEILING` (16 MiB) | not kept: hashed maps became ordered ones (no random seed); the twins of a
  key are counted by the key's hash; the locator's hash is `core_pack_api::base::fingerprint::file_hash`, the same
  plain BLAKE3 the old file called, so a locator is the same string as before. A row's key holds every named scope
  above it, so a deep tree made the walk quadratic: past 256 named scopes the read is refused. FIX 6851, 7717, 8028,
  10330 are named tests.
- `observation` | PORT (marked COPY) of `B/observation.rs` (1-187) | public: `is_live_handle(target: &str) -> bool`;
  `match_target(target: &str, rows: &[Row], scope: &str, known: Option<&HandleInfo>) -> Option<(usize,
  Option<Rebound>)>`; `rows_named(targets: &[String], rows: &[Row], scope: &str, known: impl Fn(&str) ->
  Option<HandleInfo>) -> Result<(Vec<Row>, Vec<Rebound>), TooManyTargets>`; `splice_of(base: &[Row], now: &[Row]) ->
  (RowSplice, Vec<Row>)`; the forms `ObservationBase`, `RowSplice`, `Rebound`, `StepRebound`, `HandleInfo`;
  `TARGETS_CEILING` (4096) | not kept: `rows_named` finds its targets through an index of the rows built once (the
  old file scanned every row for every target); a test proves it answers as `match_target` does for each target.
  Its FIX 8028 is the form `HandleInfo::secret` alone (no rule here); `row`'s FIX 6851 and 8028 are forms too, proved
  through `outline`'s named tests.
- `progress` | PORT of `B/progress.rs:1-195` | public: `NoProgressMonitor::new(no_progress_steps: u32) -> Self`;
  `NoProgressMonitor::before(&mut self, counts: bool, look: impl FnOnce() -> PageLook)`;
  `NoProgressMonitor::after(&mut self, counts: bool, look: impl FnOnce() -> PageLook) -> Option<PageRead>`;
  `BatchStepKind::counts_for_progress(self) -> bool`; `is_complete_read(whole: bool, cut: bool, no_tree: bool) ->
  bool`; the forms `PageRead`, `PageLook`; `NO_PROGRESS_STEPS_DEFAULT` (3), `NO_PROGRESS_CODE` | the step count is
  the parameter `no_progress_steps`: the spine reads `browser.no_progress.steps` (0 reports after every counted
  step, as the old comparison `>=` reads it). The monitor calls `look` exactly where the old one read the driver
  (before a counted step unless the read after the last one stands; after every counted step); the spine's `look`
  gives the step's own answer when it is whole and complete (FIX 8509), else a hidden read. FIX 8508, 8509, 10430
  are named tests. Not kept: `BatchStep` (the batch's form) became `BatchStepKind`, as the monitor reads only that.
- `typed_secret` | PORT of `B/session/trail.rs:81-116` | public: `typed_secret_kind(row: &Row, text: &str) ->
  Result<Option<SecretKind>, SecretReadTooLarge>`; `value_secret_kind(value: &str) -> Result<Option<SecretKind>,
  SecretReadTooLarge>` | not kept: none.

## Where these run (the lead's question, LEAD.md L1)
Under CHOICE[two-crates] the CDP tree is read and a picture masked in the driver's process, and `tools/check_order.py`
lets a leaf name `core-base` only: `leaves/browser-driver` cannot call `outline`, `secret_fields` (with
`page_predicate`, the recorder's script), `observation` or `row` here. They name only `serde`, `serde_json`, `url` and
the plain hash, which `core-base` gives a leaf as `core_base::fingerprint::file_hash`; each can move to the leaf as it
is. One place either way.

## Left for the spine (every PORT or COPY row of section 3 not taken, with the reason)
- `B/session.rs` but the lines above, `B/session/press.rs` but the lines above, `B/programs.rs` but the lines above:
  the session, the press read from the vault's grants (`SendPolicy`, `PressMode`, `press_for`: replaced by the Gate's
  mode of the verb's class, #8908), the batch and routine forms (`BatchStep`, `DecideStep`, `RoutineAsk`; the
  routine choice goes to `typed-judgments`; `ROUTINE_LOOKS` is not carried, section 9).
- `B/session/lifecycle.rs`, `B/session/held.rs`, `B/session/guest.rs`, `B/session/request.rs`, `B/answer.rs`,
  `B/press_answer.rs`, `crates/oneiron/src/inbox/takeover_ask.rs`: the seat, the held act and the takeover start and
  talk to a guest or hold the session's state. The held act's rule (an armed press runs only the same act, input, row,
  document, tab, page and guest: `B/session/held.rs:148-160`) is replaced by Check-in's ask and its settlement (G173).
- `B/session/trail.rs` but lines 73-116, `B/stop.rs`, `B/receipt_evidence.rs`, and `B/progress.rs:196-233`
  (`no_progress`, `handed_up`): the trail is the session's history (rows of `browser.step` now), the stop's causes map
  the session's `BrowserError` and build the batch's output, the picture's sink is the host's staged bytes: forms and
  writes of the spine.
- `B/session/switch.rs`, `B/session/storage.rs`, `B/switch.rs`: the switch of engines moves the address, cookies and
  stores inside the driver's process and to no row or answer (BROWSER-I1). Its pure rules (`adapt`, `cookie_id`,
  `switch_request_policy`, `switch_cookie_policy`, `merge`, `store_loss`, the snapshot bounds) belong where the driver
  can call them, which this crate is not (check_order rule 5): the leaf's.
- `B/contract.rs` (the driver's trait: the calls of the organ's port), `B/verbs.rs` (the verbs' input and output
  forms), `B/fact.rs` (the facts an act proved: forms), `B/engine.rs` (the guest's command and the CDP message bound,
  FIX 6815: the organ host's start): names and forms of the declaration and the port, the spine's to write.
- The page driver (`B/driver/`, `B/driver.rs`, `B/cdp/`, `B/cdp.rs`, `B/capture.rs`, `B/retention.rs`,
  `B/request.rs`) and the desktop driver (`B/desktop/`, `B/desktop.rs`, `B/mcp.rs`): COPY rows into the driver's leaf
  crate (CHOICE[two-crates]), all of them sockets, waits and processes.

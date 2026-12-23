# pack-tool-connectors: the pure modules, ported ahead of the spine

Old paths are relative to the old repository at commit fc850abbb26. `K/` is `crates/oneiron/src/connector_key/`, `H/` is
`crates/oneiron-server/src/connector_call_host/`, `T/` is `crates/oneiron-server/src/connector_translate/`, `P/` is
`crates/oneiron/src/skill_hub/pack_catalog/`, `R/` is `crates/oneiron-records/src/connector_key/`. Every function takes
plain values and gives plain values; a refusal is a `String` that names what was refused (and the bound, when a bound
refused). No module reads a clock, a file or a socket: a moment is an argument (`now_unix_secs`, `qualified_at`).

## The bounds: one value, `bounds::ParseBounds`

Every parser takes `&ParseBounds`. The spine fills it from the Setting `tools.parse.bounds` (its nine entries are
`document_bytes`, `schema_bytes`, `manifest_bytes`, `reply_bytes`, `schema_depth`, `ref_depth`, `nodes`,
`typescript_bytes`, `typescript_depth`) and `screen_text_bytes` of `tools.mcp.bounds`. The old code held each size and
count to a number; here `Default` holds none of them (`usize::MAX`) and the Owner may set any, while the nesting depths
keep the old numbers: `schema_depth` 128, `ref_depth` 8, `typescript_depth` 32. The old code had more bounds than the
keys name; they are fields too, marked "not a key entry yet", with the old numbers: `document_depth` 24 (OpenAPI refs
and nesting), `signature_nesting` 20 (Discovery), `resource_depth` 16 (Discovery), `pattern_bytes` 1 MiB (a reserved
place's regex), `ref_expansion_factor` 64 and `min_expansion` 8192 (what references may build out of what was written:
the resolver's projection, the merged schema and both translators), `merge_depth` 24, `variants` 64, `name_bytes` 256,
`metadata_bytes` 64 KiB.

## One line per module

- `http_operation` (COPY of `K/http_operation.rs` 1-112): `HttpMethod`, `HttpOperation` (serde, `deny_unknown_fields`),
  `HttpOperation::check_reserved_value(&self, name: &str, value: &str, pattern_bytes: usize) -> Result<(), String>`,
  `compile_reserved_pattern(pattern: &str, pattern_bytes: usize) -> Result<regex::Regex, String>`. Not kept: the
  `schemars` derive (no schema generator here). The size limit is a parameter.
- `typescript` (COPY of `K/typescript.rs` 1-303; cases from `crates/oneiron/tests/connector_typed_signatures.rs`
  45-175): `input_typescript(schema: &Value, bounds: &ParseBounds) -> String`, `output_typescript(..) -> String`,
  `renders_within_bound(schema: &Value, bounds: &ParseBounds) -> bool`. Not kept: properties render in key order,
  not the document's (see "Document order" below); the old expected strings are reordered to match.
- `translate` (PORT of `T/mod.rs` 1-304, `T/openapi.rs` 1-912, `T/discovery.rs` 1-982):
  `translate(document: &[u8], endpoint: &str, bounds: &ParseBounds) -> Result<Translation, String>`; `Translation
  { revision, tools: Vec<TranslatedTool>, skipped }`; `TranslatedTool { name, description, input_schema,
  output_schema, read_only, destructive, idempotent, http: HttpOperation }`; `BODY_ARGUMENT`. Kept: the format read
  from the document, every origin, server-variable, path-template, dot-segment, header, security-scheme, reference
  and duplicate-name refusal, the reserved-place pattern rule (fix #7981 P1-1), the input's `format`/`pattern`
  removal, the Discovery depth fitting. Added: a node ceiling on OpenAPI's reference inlining, which had none (a few
  references used many times built a schema far past the document's size): the Owner's `nodes`, or while he has set
  none what the document may grow to (`ParseBounds::expansion`); Discovery's `parameterOrder` is one pass with a set
  (the old code scanned the list per name). Not kept: document order (below).
- `tool_schema` (PORT of `P/tool_schema.rs` 1-522): `ResolvedToolSchema::parse(raw: &Value, bounds: &ParseBounds)
  -> Result<ResolvedToolSchema, String>`, `.canonical() -> &Value`, `.text() -> Result<Vec<SchemaText>, String>`;
  `SchemaText { role: TextRole, location, text }`. Kept whole, with the `jsonschema` syntax check (crate 0.33 without
  default features, as the old manifest had it). Its depth and expansion bounds are parameters.
- `screening` (PORT of `P/screening.rs` 233-370, the listed-tool screen and its rules): `screen_listing(tools:
  &[ListedTool], phrases: &ScreenPhrases, bounds: &ParseBounds, secret_shaped: &dyn Fn(&str) -> bool) ->
  Result<Vec<ToolScreen>, String>`, `screen_tool(..) -> ToolScreen` (= `Result<ResolvedToolSchema, String>`),
  `ScreenPhrases { hidden_instructions, parameter_injection, known_bad_patterns }` with `.check()` (old lines 23-37).
  Changed by the brief (#8859): a finding trips its tool, not the listing; a duplicate name still refuses the
  listing. Not kept here: the secret-shape scan, which is the core's (`core-secret`'s scan, a crate a pack cannot
  name): the caller hands it in as `secret_shaped`; it is called first, on the NFKC text, as before.
- `merged_schema` (PORT of `R/manifest_drift.rs` 32-447 and `R/slate.rs` 121-191): `resolve_schema(node: &Value,
  root: &Value, bounds: &ParseBounds) -> Result<Value, String>`, `merge_all_of(&[Value]) -> Result<Value, String>`,
  `is_resolved_schema(&Value) -> bool`, `defaults(&Value) -> Vec<(String, Value)>`, `UNRESOLVED`. Changed: the enum
  intersection checks membership in a set (the old code scanned per option: quadratic in the options).
- `declaration_drift` (PORT of `K/manifest_drift.rs` 1-436 and `R/slate.rs` 43-120): `ToolDeclaration`, `DriftKind`,
  `ResolvedDeclaration::resolve(tools: Vec<ToolDeclaration>, bounds) -> Result<_, String>`, `.with_elicitation(bool)`,
  `.declares_elicitation()`, `.tools()`, `.admission_counts() -> [usize; 3]`, `.validate_snapshot(bounds)`,
  `.canonical_bytes(bounds) -> Result<Vec<u8>, String>`; `DeclarationDrift { kinds, affected_tools, ask_again_tools,
  requires_reregistration }` with `first_registration`, `between(old, new, old_revision, new_revision)`,
  `has_change()`, `asks_owner_again()`; `schema_narrows(Option<&Value>, Option<&Value>) -> bool`;
  `ELICITATION_ROW_KEY`. Not kept: the hash (the core's fingerprint takes `canonical_bytes`); the quota comparison
  of `admission_counts` (the thresholds are the vault's, fix 8758: never a refusal). Two old cases did not hold at
  fc850abbb26 and are not carried: the `$ref` under `if` (the old resolver resolves `if` in place) and the old
  `unsupported_union...` test (it resolves `anyOf` in place). Renamed: the old field and question named the Owner's
  yes with a word the boundary lint refuses.
- `declaration_staging` (PORT of `K/lifecycle/manifest_ops.rs` 111-147, 176-215, 498-535): `staging_drift(retained:
  Option<&ResolvedDeclaration>, pinned_revision: Option<&str>, declaration, revision: &str, from_catalog: bool) ->
  Result<DeclarationDrift, String>`, `validate_staged(declaration, revision, bounds) -> Result<Vec<u8>, String>`,
  `ensure_declared(candidate, listed: &[ProbeListedTool], bounds) -> Result<(), String>`, `valid_report_hash(&str)`.
- `http_call` (PORT of `H/http_api.rs` 1-26, 127-152, 186-536 and the `Retry-After` rule of `H/sent.rs` 150-167):
  `http_call_request(endpoint: &str, operation: &HttpOperation, arguments: &[u8], bounds) -> Result<HttpCallRequest,
  String>` (`HttpCallRequest { method, url: String, body }`), `request_headers(header_arguments: &[(String, String)],
  operation, repeat_safe_key: Option<&str>) -> Option<Vec<(String, String)>>`, `read_http_answer(status: u16,
  retry_after: Option<&str>, body: &[u8], body_was_cut: bool, now_unix_secs: u64, bounds) -> HttpAnswer`
  (`Ambiguous(&str)`, `RateRefused { retry_after_secs }`, `Replied(ToolReply)`), `http_reply(status: u16, &[u8]) ->
  ToolReply`, `retry_after_secs(value: &str, now_unix_secs: u64) -> Option<u64>`. Not kept: the client, the
  credential door, the scrub of the presented value (the broker's), the spool; the moment is an argument.
- `reply_wire` (PORT of `H/reply_read.rs` 1-336, `H/json_wire.rs` 1-65, `H/remote_task.rs` 1-28):
  `json_post_headers(session: Option<&str>)`, `read_reply(content_type: Option<&str>, body: &[u8], id: u64, bounds) ->
  Result<Option<(Value, Vec<u8>)>, Unreadable>`, `EventStream::new(&str)`, `.next(id) -> StreamEvent`,
  `.last_event_id()`, `is_event_stream`, `answers(&Value, u64)`, `tool_result(Value) -> Option<ToolReply>`,
  `retry_status(u16) -> Result<(), (bool, &str)>`, `remote_task_from_result(&Value) -> Option<RemoteTask>`. Not kept:
  reading from a live response (the host reads the bytes; the stream parse runs over them), deadlines and a quiet
  stream read on (fix 9286: the answer now arrives at settle), zeroizing storage (Secret's), the spool.
- `qualification_receipt` (PORT of `K/qualification/receipt.rs` 1-207, the suite names of the old verb-wire
  `connector_key/qualification/receipt.rs`, and `R/record/key_record.rs` 125-135): `QualificationReceipt` with
  `probes`, `setup_check`, `builtin_probe`, `proxy_admission`, `owner_attested` (each `(report_hash, revision, hash,
  qualified_at) -> Result<Self, String>`), `validate_for_server(&self, server: &str, proxy_server: Option<&str>)`,
  `validate_as(&self, suite)`; `QualificationTrace::new(&impl Serialize)`, `.record(&impl Serialize, result_type)`,
  `.state(&[u8])`, `.finish() -> Vec<u8>`; `validate_protocol_revision`. Not kept: the hasher (the trace gives its
  framed bytes to the core's fingerprint); the proxy server's name is a parameter, not the old constant.
- `issuer_metadata` (PORT of `H/issuer_watch.rs` 1-156, the parse only): `resource_metadata_url(endpoint: &str) ->
  Option<String>`, `refusal_reads_metadata(status: u16, www_authenticate: &[&str]) -> bool`,
  `challenge_schemes(&str) -> Vec<&str>`, `listed_issuers(endpoint, metadata_url, status: u16, body: &[u8],
  body_was_cut: bool, bounds) -> Option<(Vec<String>, String)>`. Not kept: the read itself (through the broker), the
  check that no listed issuer is the presented value (the broker holds that value), the binding (Secret's, G124).

## Rules of the old files I could not keep as they were

- Document order. The old workspace read JSON with `serde_json`'s `preserve_order`, so maps kept the document's
  order. This workspace's `serde_json` has no such feature, and turning it on from one pack would change every map of
  every crate built with it. Where order showed: the translator's tools follow path keys, not the document's order;
  Discovery's methods and its parameters after `parameterOrder` follow key order (so does a Discovery tool's
  `query` list); TypeScript renders properties in key order. No rule depends on the order; tests assert the new one.
- The brief says the refusals at `T/openapi.rs:222-227` came from one provider and are not carried. Those lines
  refuse a parameter that is neither path, query nor header (a cookie parameter), and the old test
  `what_cannot_translate_is_refused_naming_the_operation` guards it. I kept it: dropping a refusal is the heavier
  mistake. Same for `P/tool_schema.rs:118-125` (the `$id` checks: https, no `#`, at most 1024 bytes, ASCII, no
  whitespace): kept. A line for the lead asks which rule was meant.

## Left for the spine (PORT or COPY rows not taken, with the reason)

- The probes: `K/qualification.rs`, `K/qualification/runner.rs`, `K/qualification_kit.rs`,
  `K/lifecycle/qualification.rs`, `P/qualify.rs`, `P/qualify/builtin_probe.rs`: they call the server in two fresh
  sessions and keep a kit table: sends and rows. The plan's shape may have pure parts; not looked at in this run.
- `K/lifecycle/manifest_ops.rs` beyond the lines above: the row's reads and writes, the revoked and fail-closed
  refusals, the held-revision flow, approval, the qualifier traits.
- `P/screening.rs` 1-232: the install rules of skill packs (removed hashes, scan verdicts, scripts, PACK.md
  front matter): the hubs' matter, not this pack's.
- `H/http_api.rs` 53-126, 153-185, 199-228: the send, the admitted operation read from rows, the read of a live
  response and its scrub. `H/sent.rs` 1-149: the outcome of a transport, replaced by `settle`.
- `H/issuer_watch.rs` 157-243: the read and the binding (broker and Secret).
- `H/json_wire.rs` `KeptWire`: zeroizing storage of a value kept between answers (Secret's and the host's).
- The phrase lists' default content: the old defaults sit in the vault's policy manifest, which I did not find in
  this run; the pack's files hold them (brief section 2, "files").

## After the first build of the spine

The declaration and the body call these modules; `NOTES.md` says, piece by piece, what is done. Changed here:
`screening` gained `RULES`, `UNRESOLVED`, `rule_of(finding) -> &'static str` and `may_be_lifted(rule) -> bool` (a
finding is kept as its rule's fixed word, never as its text). Ported and still called by no code: `declaration_staging`
(the candidate's own probe run), `issuer_metadata`, `reply_wire::remote_task_from_result` and `EventStream` beyond one
reply, `QualificationTrace`.

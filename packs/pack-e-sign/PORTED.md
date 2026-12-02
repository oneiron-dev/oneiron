# pack-e-sign: the pure parts, ported ahead of the pack's first build

The pure parts of the pack, ported before its first build: values in, values out. The first build (`NOTES.md`)
added the declaration, the forms and the body, and calls these modules; what it changed in them is in `NOTES.md`
("Changed in the ported modules"). Old paths are relative to the old repository at fc850abbb26; `E/` stands for
`crates/oneiron/src/blob_artifact/esign/`. Lines are code lines, tests apart, as they stood at the port.

## The modules

- `request_forms` (523 lines) | `crates/oneiron-store/src/blob_artifact/esign/model.rs` 1-198, `E/model.rs` 1-238,
  `crates/oneiron-verb-wire/src/blob_artifact/esign/lifecycle.rs` 1-66 and `model.rs` (EsignDocument), `with_lifecycle`
  of `E/lifecycle.rs` 235-258 | the forms of a request (`EsignDocument`, `EsignRecipient`, `EsignField`, `FieldMeta`,
  `FieldValue`, `SignatureRow`, `RecipientState`, `EsignEvent`, `EsignEventRow`, `EsignLifecycleRules`,
  `EsignNoticeSwitches`, the status enums), `Refused`, `Checked<T>` | `validate_document(&EsignDocument, now: u64) ->
  Checked<()>`, `validate_value(&EsignField, &FieldValue) -> Checked<()>`, `canonical_reference(&str) -> Checked<()>`,
  `with_lifecycle(&EsignDocument, now: u64, &EsignLifecycleRules) -> Checked<EsignDocument>`,
  `EsignLifecycleRules::validate(&self) -> Checked<()>`, `EsignEvent::receipt_word(&self) -> &'static str`,
  `EsignEvent::narrows(&self) -> bool`, `RecipientRole::acts(self) -> bool`.
  Not kept: the JSON tags (`#[serde(tag = ...)]`, `deny_unknown_fields`): a stored row is postcard, which cannot read an
  internally tagged enum, and the contract's strict reader refuses unknown bytes. `EsignDocument::project` (the place is
  the core's `cx.place`) and `EsignDocument::commitments` (the promise terms are the `commitments` pack's forms):
  left for the spine. `EsignSigningEvidence::check_in` (Check-in's decision is in the core's receipt). The event's
  claim predicate (`esign.signed` ...) became the receipt word (`signed` ...), the brief's words. The id registry
  that names reserved short ids is the core's: `canonical_reference` refuses every first byte followed by fifteen
  bytes of `ff` (stricter than the old rule, which refused only a registered first byte). The validation of fields
  looked each field's recipient up by a scan of all recipients (quadratic): it is a map now. Ceilings added on the
  counts of items, recipients, fields and choices and on every text (the old draft had none: "Rule 5"); the 320-byte
  mail address bound is the format's and kept, and now also bounds an email field's value.
- `request_fold` (490) | `E/fold.rs` 1-387, `next_reminder` of `E/lifecycle.rs` 184-222, `unsignable` of
  `E/delivery_capability.rs` 373-398, `placed_draft` of `E/ledger.rs` 497-504 | `EsignState::draft(EsignDocument, now: u64) -> Checked<EsignState>`,
  `apply(&mut self, &EsignEvent, now: u64) -> Checked<()>`, `ready_to_seal(&self) -> bool`,
  `expiry_target(&self, now: u64) -> Option<Option<String>>`, `require_turn(&self, &str, now: u64) -> Checked<()>`,
  `review_stands(&self, &str, EsignAuthenticationMethod) -> bool`, `recipient_values(&self, &str) -> BTreeMap<String,
  FieldValue>`, `next_reminder(&self, &str, now: u64) -> Checked<Option<u32>>`, `unsignable(&self, recipient: &str,
  email: &str, now: u64) -> Option<&'static str>`, `sent_at(&self) -> Option<u64>`, `reminders_sent(&self, &str) -> u32`, `placed_fields_draft(&self, &[EsignField], now:
  u64) -> Checked<EsignEvent>` (the draft event of `esign.fields.place`, checked as a draft).
  `recipient_fields(&self, &str) -> impl Iterator<Item = &EsignField>`, `recipient_field(&self, recipient: &str, field:
  &str) -> Option<&EsignField>`. Kept: every check and refusal in the old order; FIX 9607, 9608, 7855, 6424 are named
  tests. Changed: the fields are indexed by id and by recipient when drafted (the old fold found a saved field, a
  recipient's values and their required fields by a scan of every field or value at each event: over a chain, the
  events times the fields). Changed: the set of
  (recipient, rung) reminders became a count per recipient: the old `next_reminder` counted the whole set at each
  reminder (quadratic over a chain); the rungs it accepts are the same (0, 1, 2 ... in order). A ceiling on a decline's
  reason, a void's reason and a reseal's authority (64 KiB).
- `event_chain` (65) | `E/ledger.rs` 101-116 (`linked`), 123-132 (`restricts`, now `EsignEvent::narrows`), 160-172
  (`fold`) | `check_event_chain(&[EsignEventRow], hash_of: impl Fn(&EsignEventRow) -> [u8; 32]) -> Checked<()>`,
  `fold_event_rows(&[EsignEventRow]) -> Checked<Option<EsignState>>`, `next_event_row(&[EsignEventRow], EsignEvent,
  EsignAuditActor, at: u64, hash_of) -> EsignEventRow`. The hash is handed in: it is the core's one hashing place (a1),
  not the old SHA-256 of the JSON. Ceiling added: 100,000 events in one chain.
- `link_lifetime` (91) | `E/capability.rs` 60-69, 132-177; `E/qr_capability.rs` 138-147, 166-168, 184-188 |
  `check_link_spelling(&str) -> Checked<()>`, `link_lifetime(&EsignDocument, now: u64) -> LinkLifetime`,
  `link_reach(Option<u64>, &EsignDocument) -> u64`, `link_usable(hard_expires_at: u64, cap_expires_at: Option<u64>,
  revoked: bool, &EsignDocument, now: u64) -> bool`, `check_code_spelling(&str) -> Checked<()>`,
  `sealed_copy_check_address(page: &str, code: &str) -> Checked<String>`, `code_usable(Option<u64>, revoked: bool, now:
  u64) -> bool`. Not kept here: making a link (random bytes, the core's Secret) and its digest (the core's hash); the
  old address did not refuse a page with a fragment (the certificate's grammar did, later): refused here at once.
- `signing_ceremony` (319) | `E/ceremony.rs` 14-98 and 314-706 (`execute_signing_action_within`) | `SigningAction`,
  `SigningCaller`, `LinkStanding`, `SigningMoment { now, today, agent_may_sign }`, `SigningStep`, `SigningPlan { events,
  step, seal_owed, promoted }` | `plan_signing_action(&EsignState, recipient: &str, LinkStanding, &SigningAction,
  SigningCaller, SigningMoment) -> Checked<SigningPlan>`. Kept: the gates in order (turn, link, viewed, ended), then
  load, save, review, complete or decline; "viewed" once and never for an agent (FIX 7855); the yes; a person's
  completion only on a person's review; a natural-person recipient never through an agent; an automated act with the
  dial closed checked as if it landed, then handed to a human. Not kept: the date field's day is handed in as text
  (`today`), as the moment is (the old code formatted `now` with chrono); Check-in's own step (2k6b), the held signing
  (escalation, DROP) and the rate count (DROP); "a reject lands while an event waits on an ask" reads the held chain,
  which is the spine's; `seal_owed` stands for the old `enqueue_seal` (whose "not while held" is the spine's); a saved
  signature's image must be bound to this recipient (a row: the spine checks it before the plan); an ended request
  answers its status, and the sealed items it lists are read from the seal's row by the spine.
- `rule_pack` (249) | `E/rules.rs` 49-60, 74-207, 209-215; `crates/oneiron-verb-wire/src/blob_artifact/esign/rules.rs`
  1-80 | `RulePack`, `ComplianceRow`, `ComplianceRowKind`, `ComplianceSource`, `RuleChangeClass`, `RulePackRefused` |
  `validate_rule_pack(&RulePack) -> Result<(), RulePackRefused>`, `classify_rule_change(current: &RulePack, proposed:
  &RulePack) -> Result<RuleChangeClass, RulePackRefused>`, `canonical_rule_pack(&RulePack) -> RulePack`. Kept: every
  refusal and order of the old classify. Changed: rows looked up by id in maps (the old scans were quadratic). Ceilings
  added: 4,096 rows, 16 KiB per text. The canonical pack's hash is the core's (the old one was BLAKE3 of MessagePack).
- `signature_image` (43) | `E/signature_image.rs` 163-189 and 292-361 | `canonical_signature_png(&[u8]) ->
  Checked<Vec<u8>>`. Kept: not empty, a known format, PNG or JPEG only, decoded whole under a bound, a visible pixel,
  written again as PNG. Not kept: the lease of host memory, the plan of its peak bytes and the byte rows that asked
  and served (the brief: replaced); in their place fixed ceilings: 16 MiB read, 256 MiB held by the decoder, 8,192
  pixels a side. Outside crate: `image` 0.25 (the old engine's), PNG and JPEG only: 0.25.10 resolved; 16 crates added
  to the lock; its first check took 6.6 s on the builders' machine.
- `html_template` with `html_template/html.rs` and `html_template/layout.rs` (1,054) | `E/template.rs` 17-38, 103-125;
  `E/template/html.rs` 1-556; `E/template/layout.rs` 1-351; `crates/oneiron-store/src/blob_artifact/esign/template.rs`
  8-30; `page_tree` of `E/render.rs` 425-458 | `TemplatePage`, `HtmlContentTemplate`, `ContentTemplateError` |
  `render_html_template(&HtmlContentTemplate, &BTreeMap<String, String>) -> Result<Vec<u8>, ContentTemplateError>`.
  Kept: the two files whole, with their rules. Added: ceilings on the template (4 MiB), the merge values (4,096, 64 KiB
  each), the merged text (16 MiB: a short template that repeats a long value grew without end) and the CSS rules (256:
  each node is matched against each rule). `ContentTemplateError::Pdf` carries no inner error (it was render's). The
  page tree is the template writer's own copy of `page_tree` (the organ behind `esign.seal` holds the drawing's).
  Outside crates, the old engine's: `dom_query` =0.28.0, `lopdf` =0.44.0 (no default features; the old tree vendored a
  patch of it that adds a decode hook for reading, which the writer does not use), `encoding_rs` 0.8.
- `promise_moves` (32) | `E/commitments.rs` 69-94 | `PromiseMove`, `promise_move(&EsignEvent, sequence: u64) ->
  Option<PromiseMove>`. The promises themselves move through the `commitments` pack's verbs: the spine's.

## Left for the spine

As it stood at the port. What the first build did of this list, and what is still left, is in `NOTES.md`.

- `E/ledger.rs` (the rest): the rows, the claims, the held chain, the drafter's admission: rows and the core.
- `E/ceremony.rs` (the rest): `enqueue_seal`, `sign`'s notice, `inspect_act_pages` (the port's "inspect a PDF's
  pages"), the rate observation (DROP), the page's presentations (`present_field`, the COPY leaf).
- `E/sign_check_in.rs` (197): decides who may: Check-in's.
- `E/capability.rs` (the rest), `E/delivery_capability.rs` (the rest), `E/qr_capability.rs` (the rest),
  `E/ingress.rs`, `E/public_read.rs`, `E/lane_scope.rs`: rows, the view, the Secret and the reads of a link's holder (G16,
  G8, NEW).
- `E/principals.rs` (170): the principal set is rows, and the dial decides who may (the RISKY Setting
  `esign.agent_may_sign` and the Grant).
- `E/lifecycle.rs` (the rest): the sweeps and `notify` (jobs and the send verbs: REWRITE rows).
- `E/rules.rs` (the rest): the active and staged tables, the amend and the Owner's stamp: rows and powers. The seed
  file `rules_seed_v1.json` is not in the read-only copy of the old code: the rules that come with the pack wait for it.
- `E/setting_keys.rs` (52): the lapse of a held signing: Check-in's (brief, section 9).
- `E/signature_image.rs` (the rest): the binding of an image to its recipient (a row), its reads by a link.
- `E/template.rs` `prepare_content_within`: it needs the port member "inspect a PDF's pages" and `present_field` (the
  COPY leaf `crates/oneiron-esign-render/src/`), neither in this crate.
- `E/commitments.rs` (the rest): the promise terms, their ids and evidence: the `commitments` pack's forms.
- COPY `crates/oneiron-esign-render/src/` (1,196): a leaf outside this crate's folder; not this builder's to place.

# pack-claim-extraction: the pure modules ported ahead of the first build

This crate holds, for now, only modules that take values and give values: no declaration, body, verb, job or
test through the Gate. The spine builder adds those and calls these functions. Old paths are relative to the old
repository at commit fc850abbb26; line counts are the old file's lines each module stands for. `Id` is the row key
the spine shows (any `Ord + Clone` value).

## One line per module

- `screen_score` (COPY, 469 lines of code) | `crates/oneiron/src/dreamer_prefilter/score.rs` 1 to 394, with the
  weights and their check from `crates/oneiron-records/src/dreamer_prefilter/config.rs` 1 to 136 and the feature names
  of `crates/oneiron-records/src/dreamer_prefilter/score.rs` 1 to 17 (547 old lines) |
  `prefilter_turn(&PrefilterConfig, &str, SpeakerRole, &BTreeSet<String>, &NoveltyWindow) -> PrefilterVerdict`,
  `NoveltyWindow::new() -> NoveltyWindow`, `NoveltyWindow::observe(&mut self, &str)`,
  `estimated_prompt_tokens(&str) -> u64`, `entity_mentions(&[&str], &BTreeSet<String>) -> usize`,
  `validate_prefilter_config(&PrefilterConfig) -> Result<(), String>`, `PrefilterVerdict::unscored_pass()`,
  `PrefilterVerdict::decision(&self) -> &'static str`, `PrefilterWeights::{axes, total}` | not kept: the field
  `enabled` of the old config (the screen is the pack's own; a floor of 0 keeps every turn); the check's error is a
  `String`, not the old `Error::InvalidConfig`.
- `quote_binding` (PORT, 143) | `crates/oneiron/src/dreamer_consolidation/executor/extraction/quote_binding.rs` 1 to
  152 | `bind_quote(Option<&str>, &str) -> QuoteBinding`, `QuoteBinding::name(self) -> &'static str` | changed: the
  binding carries no source id (the caller holds it); added, as the pack brief asks, `whitespace_folded` on a binding
  found only after the fold (the weaker path), and one ceiling of 16 MiB on the bytes searched (`TooLarge`).
- `call_labels` (PORT, 305) | `crates/oneiron/src/dreamer_consolidation/call_labels.rs` 1 to 300 and 373 to 427,
  `call_labels/relationships.rs` 1 to 54 (409 old lines) | `CallLabel::parse(&str) -> Option<CallLabel>`,
  `CallLabel::parse_kind(&str, LabelKind) -> Option<CallLabel>`, `SubjectLabel::parse(&str) -> Option<SubjectLabel>`,
  `new_person(&str) -> Option<usize>`, `CallLabelMap<Id>::{assign(&mut, LabelKind, Id) -> CallLabel,
  label(&, LabelKind, &Id) -> Option<CallLabel>, labelled(&, LabelKind), table(&) -> BTreeMap<String, Vec<Id>>,
  from_table(&BTreeMap<String, Vec<Id>>) -> Option<Self>, rows(&), resolve(&, CallLabel) -> Option<&Id>,
  resolve_as(&, LabelKind, &str) -> Option<&Id>, named_source(&, &str) -> Option<&Id>, show_choices(&mut, Id,
  Vec<String>), question_label(&, &Id) -> Option<String>, question_for_label(&, &str) -> Option<&Id>,
  choice_option(&, &Id, usize) -> Option<&str>, relationship_lines(&mut, impl IntoIterator<Item = Id>) -> String}` |
  not kept: the map's digest bound into the model request's identity (`bind_request`, `labels_digest`, lines 302 to
  372): request identity and its digest are the core's and the model verb's, and a reply is never memoized against
  another call; the trait `CallSources` is `named_source` plus the shown-text map its callers pass;
  `CandidateRel` (a `rel` read back, else kept as JSON) is `resolve_as(LabelKind::Relationship, ..)`.
- `declared_people` (PORT, 176) | `crates/oneiron/src/dreamer_consolidation/extracted_people.rs` 33 to 142 and 236
  to 301, `extracted_people/bindings.rs` 165 to 298 (310 old lines) | `bind_people(&[DeclaredPerson],
  &CallLabelMap<Id>, &BTreeMap<Id, String>) -> PersonBindings<Id>`, `PersonBindings::{subject(&, usize) ->
  Option<&BoundPerson<Id>>, bound(&)}`, `person_is_evidenced(&BoundPerson<Id>, &BTreeMap<Id, ServedTurn>,
  &[SpeakerRole]) -> bool`, `normalize_name_span(&str) -> String`, `has_name_span(&str, &str) -> bool` | not kept:
  the person's id derivation (`EntityId::derive` over the extraction namespace, world, facet, relationship, project,
  name, anchor and range): Memory mints the person now, so a binding hands on the normalized name, the anchor and the
  range instead; the retry lineage (bindings.rs 1 to 164) is the model verb's; the live-row, scope and version reads
  of the mint are the spine's, handed in as `ServedTurn::served_live_turn`; the admitted speakers are the Setting
  `extract.speakers`, handed in. Brings `icu_normalizer` and `icu_casemap` 2.3.0 (the old analyzer's NFKC and case
  fold), as `leaves/leaf-analyzer` does.
- `relation_candidates` (PORT, 170) | `crates/oneiron/src/dreamer_consolidation/relation_extraction.rs` 269 to 455 |
  `RelationReply::add_turn(&mut, &CallLabelMap<Id>, &BTreeMap<String, String>, &CitedTurnTags<Id>)`, with
  `SavedRelation`, `SavedMention<Id>`, `RelationCandidate`, `RelationCounts` | not kept: the reply is no longer
  written as JSON and read back through the wire; the candidates are plain values. The message text, the cited
  turn's layout and "minted by its own words" are the spine's reads, handed in. The saved forms are `tagging`'s
  (marked `NAMES[tagging]`).
- `document_segments` (PORT, 45) | `crates/oneiron/src/ingest/docs_deep.rs` 103 to 107, 312 to 407, 535, 715 to 737
  (125 old lines) | `segments_to_read(usize, usize, usize) -> SegmentRead`, `transport_normalized_text(&str) ->
  String`, `segment_claim_refusal(&str, &str, &str, &str) -> Option<&'static str>` | not kept: the 60 seconds after
  which no batch started (the core's wait); the receipt's resume reconciliation (lines 440 to 470) reads a row; a
  `segments_per_read` of 0 (the Setting allows it; the old constant was 32) reads one segment, so a reading moves.
- `hint_text` (PORT, 50) | `crates/oneiron-store/src/write_envelope/claim_body/lexical_query_hint.rs` 34 to 54, the
  rule `crates/oneiron/src/batch/lexical_query_hints.rs` writes hints with | `normalize_hints(&[&str]) ->
  Result<Vec<String>, HintRefusal>` | not kept, as the brief says: the silent stop at eight hints; in its place a
  ceiling of 1024 refuses by name, and a hint too long anywhere in the set refuses it (the old code looked at the
  first eight only). The duplicate check is a set, not the old scan of the kept list.
- `reply_wire` (PORT, 291) | `crates/oneiron/src/dreamer_consolidation/executor/extraction/wire.rs` 31 to 195, 216 to
  288, 319 to 362, 463 to 541 (361 old lines) | `reply_json(&str, ReplyFinish) -> Result<Value, &'static str>`,
  `contract_reply(Value) -> Result<ExtractionReply, &'static str>`, `check_extraction_reply(&str, ReplyFinish) ->
  Result<ExtractionReply, String>`, `finish_is_whole(ReplyFinish) -> bool`, `prospective_queries(&Map<String, Value>)
  -> Result<Vec<String>, &'static str>`, `decode_ref(&Value, &CallLabelMap<Id>, &BTreeMap<Id, String>) ->
  Result<BoundRef<Id>, &'static str>`, `resolve_subject(&Map<String, Value>, &CallLabelMap<Id>, &PersonBindings<Id>)
  -> Result<CandidateSubject<Id>, &'static str>` | not kept: the second shapes of a reply authored before its call
  (a fallback, FIX 7577: a subject by hex id, a ref by id and range or claim id): saved tags now file candidates
  directly and a fallback is the model verb's; `ReplyFinish` stands for the finish of `model.generate`'s answer
  (marked `NAMES[model-routing]`); the text of the reply is joined by the spine from the answer's parts. Brings
  `serde_json` from the workspace (the old wire read the reply with it).

- `turn_projection` (PORT, 222) | `crates/oneiron/src/dreamer_consolidation/turn_text.rs` 1 to 22, 56 to 95, 119 to
  320, 737 to 771 (299 old lines) | `TurnText::<Id>::{inline(String) -> Self, witnessed(&str, Vec<MessageWords<Id>>,
  BTreeMap<Id, MessagePin<Id>>) -> Result<Self, &'static str>, text(&) -> Option<&str>, message_places(&),
  pieces(&) -> Result<Vec<(Option<&Id>, &str)>, &'static str>, source_speaker(&) -> Option<&Id>, spans(&,
  Option<(usize, usize)>) -> Result<Vec<MessageSpan<Id>>, &'static str>, masked_by(&, impl Fn(&str) ->
  Option<String>) -> Result<Option<Self>, &'static str>}` | not kept: the reads that build a witnessed turn (its
  live child set, finality, completion, revisions, the source speaker's admission, FIX 15412) and the pinned
  fingerprint of the text (`summary_fingerprint`, `MessageSpan::hash_into`: the core's fingerprint) are the spine's;
  the pins are kept in a map by id, so a range's slices find their pin without a scan of the child set.

## The second pre-port (CE-PRE-4: this pack owns the temporal phrase reader)

- `temporal` (PORT, 995 lines of code in `temporal/`: `mod.rs`, `grammar.rs`, `calendar.rs`, `steps.rs`; cases in
  `temporal/tests.rs`) | `crates/oneiron-contracts/src/temporal.rs` 1 to 1002 and its cases 1033 to 1323 |
  `TemporalExpression::parse(&str) -> Result<TemporalExpression, TemporalRefusal>`,
  `TemporalExpression::resolve(self, TemporalReference) -> Result<TimeRange, TemporalRefusal>`,
  `parse_temporal_expression(&str, TemporalReference) -> Result<TimeRange, TemporalRefusal>`,
  `temporal_hints_from_query(&str, TemporalReference) -> Result<QueryTemporalHints, TemporalRefusal>`,
  `temporal_phrase_spans(&str) -> Result<Vec<TemporalPhraseSpan>, TemporalRefusal>`,
  `temporal_phrase_steps(&str, usize, usize, OpenPhrase, bool) -> Result<Vec<TemporalPhraseStep>, TemporalRefusal>`,
  `TemporalReference::utc(u64) -> TemporalReference` | the values handed in: `TemporalReference { now,
  utc_offset_secs, week_start }` (the moment in Unix seconds, the zone's offset east of UTC, the first day of the
  week, 0 = Monday) to `resolve`, `parse_temporal_expression` and `temporal_hints_from_query`; `parse`,
  `temporal_phrase_spans` and `temporal_phrase_steps` read text only and take no moment. `TemporalReference::utc`
  gives the old ranges exactly. Ceilings, each refused by name: a phrase over 256 bytes (`PhraseTooLong`), a query
  or running text over 1 MiB (`TextTooLong`; every loop of the reader runs over the text's tokens a constant number
  of times, so this bounds each), a zone over 18 hours (`ZoneOutOfRange`), a first day past 6
  (`WeekStartOutOfRange`); a moment past 9999-12-31 stays `ReferenceOutOfRange` (F30). | not kept: the old reader
  never failed on a long query; now it refuses one over 1 MiB. The old ranges were UTC with weeks from Monday;
  `this week` and `this <weekday>` now start at the handed-in first day, and every calendar bound at the zone's
  midnight (`last 2 weeks` and the other rolling windows do not move). `the weekend` stays the Saturday and Sunday of
  the week counted from Monday, whatever the first day. `last month` and `last year` are counted by the same month
  arithmetic as `this month` (the old file had a second copy with an `assert!` and two `expect`s, which could not
  fire below year 9999; the port has no panic path). The old `#[non_exhaustive]`, the core registry's `Register`
  derive and `schemars` are not brought: the forms are this pack's, and other packs reach the reader through a
  verb of this pack (the spine names it). `TemporalExpressionParseError` is `TemporalRefusal`.
- `sieve_words` (PORT, 313, crate-private) | `crates/oneiron/src/dreamer_wake/sieve/words.rs` 1 to 317 |
  `in_sentence_at(&str, bool) -> bool`, `code_ranges(&str, Carry, bool, usize) -> (Vec<CodeRange>, Vec<(usize,
  usize, bool)>)`, `words(&str, bool) -> Vec<Word>`, `capitalized_runs(&str, &[Word], Opening) -> Vec<RuleSpan>`,
  `katakana_runs(&str) -> Vec<RuleSpan>`, all `pub(crate)`: only the rules call them | not kept: nothing; the
  inline code bound is an argument now (`SieveBounds::inline_code_bytes`).
- `sieve_rules` (PORT, 605 lines in `sieve_rules/mod.rs`; cases in `sieve_rules/tests.rs`) |
  `crates/oneiron/src/dreamer_wake/sieve/rules.rs` 1 to 445 and 468 to 571, with `RuleClass` from
  `crates/oneiron-wake-contract/src/dreamer_wake/sieve/rules.rs` 1 to 35 and `DATE_PATTERNS` from
  `crates/oneiron-records/src/dreamer_wake/sieve/rules.rs` | `Rules::new(SieveBounds) -> Result<Rules, SieveRefusal>`,
  `Rules::default()` (today's bounds), `Rules::segment(&self, &str, usize, Carry) -> Result<Segment, SieveRefusal>`,
  `SieveBounds::{TODAY, window(self) -> usize, check(self) -> Result<SieveBounds, SieveRefusal>}`,
  `RuleClass::is_date(self) -> bool`, with `RuleSpan`, `Carry`, `Segment` | values handed in: the text, where the
  segment starts, the `Carry` the segment before left (the spine stores it between passes) and the bounds (the
  Settings `extract.screen.*` of the brief's section 9, R1; today's values in `SieveBounds::TODAY`). Brings `regex`
  1.13.1 (the lock's version), features `std`, `unicode-perl`, `unicode-case` only: the patterns use Unicode `\b`,
  `\d`, `\s` and `(?i)`; `regex` matches in linear time. | not kept: the six bounds were constants; they are a
  checked value now, refused by the bound's name (`BoundOutOfRange`) when a window would miss a span that starts
  in its segment (each span bound and the longest date, 128 bytes, inside the reach) or a carry's offsets would not
  fit 16 bits (window at most 65,535). The window is derived (`segment_bytes + segment_reach`), not a sixth Setting:
  a window that disagreed with them would break the rule. A segment start inside a character or past the text is
  refused (`SegmentStartOutOfText`); the old code would have panicked. `read_whole` and `read_segmented` stay test
  helpers, as they were.

## Left for the spine

Each PORT or COPY file of the brief's section 3 not taken above, with the reason.
- The request, what the model is shown: `executor/extraction.rs` (743), the rest of `turn_text.rs` (its reads: 23 to
  55, 96 to 118, 321 to 736, 772 to 904) and `turn_text/` (465),
  `neighbourhood.rs` (742) and `neighbourhood/` (434), `call_labels/decision_rungs.rs` (201), `call_labels/subject.rs`
  (31), `request_sources.rs` (48), `attempt_reads.rs` (41), `excluded_conversations.rs` (134),
  `resources/extraction_scope.rs` (153), `resources/slices.rs` (598), `resources/pins.rs` (264), `resources/parts.rs`
  (284): each reads rows (turns, messages, edges, claims, the roster, the owner's set-aside list) through the old
  store; the pure renderers left inside them (the stable pages of people and heads in `neighbourhood.rs`) are not cut
  out of their reads yet. `call_labels/subject.rs` names Memory's claim subject form, which the spine names.
- Binding the reply: `executor/extraction/cited.rs` (185) checks citations against the branch's pinned resources
  (reads); `extraction_step.rs` (752) and `extraction_step/reply.rs` (649) are the step's retries and memo, the model
  verb's now; the rest of `wire.rs` (364 to 462, the fallback's shapes; 543 to 703, a candidate built against the
  branch's pins and the children's hashes) reads pins; `crates/oneiron-dreamer/src/extraction_reply.rs` (516) mirrors
  the old engine's operand wire for the outside job the brief drops; `extraction_decisions.rs` (357) and
  `extraction_selection.rs` (785) call the old engine through its remote client, and their grouping and strength
  order choose what settles, which is `memory-consolidation`'s. Their cases
  (`extraction_selection/tests.rs`, 370) wait for the spine.
- Candidates from saved tags: `relation_extraction.rs` 1 to 268: which slices are covered reads the tag rows, and a
  shim stands in for a model backend.
- People: `extracted_people.rs` 144 to 235 and `extracted_people/mint_door.rs`: Memory's mint; `bindings.rs` 1 to
  164: the retry lineage's side table.
- A document's segments: the rest of `ingest/docs_deep.rs` (receipts, ceilings, the owner's approval, side tables): rows.
- Hints: `batch/lexical_query_hints.rs` (705): writing hint records with their claim, keyed by a derived id; that is
  `extract.hint.put` and Memory's word index.
- The sieve: `dreamer_wake/sieve/chunks.rs` (345) reads rows (a chunk is a row of the body's view). The rule cases
  of `dreamer_wake/sieve/tests.rs` that open a vault (the queue, grants, passes, saved tags) wait for the spine; the
  four that read only the rules are in `sieve_rules/tests.rs`.
- The temporal reader: `TemporalGranularity` (`crates/oneiron-contracts/src/temporal.rs` 1003 to 1031) is the width
  of retrieval's temporal score, not phrase reading: retrieval's pack takes it. `TemporalAnchorMode` stayed in
  `crates/oneiron/src/temporal.rs` and is retrieval's too.

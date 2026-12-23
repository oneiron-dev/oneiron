# pack-talk: the pure rules ported ahead of the first build

DELETED in the keeper round's mend run 1 (Sun 6 Dec 2026): `quote_anchor`, `quote_strips` and `turn_preview` were reached
by no verb (the live quote strip is in `body/kept.rs`); their lines below are history, not code of the pack.

These modules were ported before the pack's first build: rules that take values and give values, called by the
spine (`NOTES.md` says what the first build added around them and what waits for the core). Old paths are relative
to the old repository at `fc850abbb26`; old lines are the stretches each module stands for. Every refusal keeps the
old text in `reason()`.

## Modules

- `conversation_shape` (430 lines with docs; tests 181) stands for `conversation_dag/topology.rs` 14-60 and 236-260,
  `graph.rs` 369-391 (`chain`), `thread_projection.rs` 1-107, `branch_scope.rs` 1-102, `reply.rs` 232-330 (thread
  summary and roots), `writes.rs` 276-372, 612-630 and 679-712 (the checks of an append, the head move), `quote.rs`
  702-718 (`branch_reads_in`): about 590 old lines.
  - `RecordKind::{from_thread(bool) -> RecordKind, as_str(self) -> &'static str}`
  - `SessionPlacement::{session(self) -> Id, anchor(self) -> Option<Id>}`
  - `parent_boundary(source: Option<SessionPlacement>, target: Option<SessionPlacement>, target_id: Id) -> Result<Option<Id>, ShapeRefused>`
  - `ConversationShape::new(records: impl IntoIterator<Item = ShapeRecord>) -> Result<ConversationShape, ShapeRefused>` (at most `SHAPE_RECORDS_MAX` = 1,000,000)
  - `ConversationShape::is_empty(&self) -> bool`
  - `ConversationShape::chain_to_root(&self, leaf: Id) -> Result<Vec<Id>, ShapeRefused>`
  - `ConversationShape::thread_chain(&self, anchor: Id, session: Option<Option<Id>>) -> Result<Vec<Id>, ShapeRefused>`
  - `ConversationShape::thread_summary(&self, trunk: Id) -> Result<Option<ThreadSummary>, ShapeRefused>` (for `talk.line`)
  - `ConversationShape::thread_roots(&self, trunk: Id, main_child: Option<Id>) -> Vec<Id>`
  - `ConversationShape::main_line_to(&self, record: Id) -> Result<MainLine, ShapeRefused>` (for `talk.head.move`)
  - `ConversationShape::plan_append(&self, ask: &AppendAsk) -> Result<AppendPlan, ShapeRefused>` (TALK-I1, TALK-I2; `ShapeRefused::StaleHead` is `talk.stale_head`)
  - `ConversationShape::branch_reads(&self, parent: Option<Id>, turn: Id) -> Result<bool, ShapeRefused>`
  - `ConversationShape::branch_anchor_session(&self, anchor: Id, session: Option<Id>) -> Result<Option<Id>, ShapeRefused>`
  - `ConversationShape::branch_span(&self, after: Id, through: Id, session: Option<Id>, include_forks: bool) -> Result<Vec<Id>, ShapeRefused>` (for `talk.read.span`)
  - Not kept: the raw 33-byte codec of the thread summary (version byte, count 0 read as corrupt): `talk.line` is a
    serde form; kept from it: a summary has a count of at least 1 (no reply, no summary). "Record needs exactly one
    Parent" is kept as the refusal of a second record with the same id: a record now carries one parent field.
    The count of rows walked (old "rule 5") is a measurement of the core's; no meter is built.
- `quote_anchor` (210; tests 87) stands for `conversation_dag/quote.rs` 32-194, 219-300 (the span part of the proof)
  and 740-785, `quote_strips.rs` 300-405 (`hydrate`, `pinned`), `quote_birth.rs` 96-128: about 430 old lines.
  - `QuoteAnchor::{message(&self) -> Id, reference(&self) -> String, is_body_quote_of(&self, message: Id, text: &str, start: u32, end: u32) -> bool, checked(self) -> Result<QuoteAnchor, QuoteRefused>}`
  - `scalar_slice(text: &str, start: usize, end: usize) -> Option<String>`
  - `anchor_quote(message: Id, citation: Id, start: u32, end: u32, quoted: QuotedText<'_>) -> Result<QuoteAnchor, QuoteRefused>`
  - `read_quote(anchor: &QuoteAnchor, target: QuoteTarget<'_>) -> (QuoteStripStatus, Option<String>)`
  - Hashes are the core's plain BLAKE3 (`core_pack_api::base::fingerprint::file_hash`), the same bytes as before.
  - Not kept: the field-level refusals of the old MessagePack reader of an anchor (a repeated, missing or extra field,
    an id that is not hex): the anchor is a serde form read by the contract's strict reader. Kept: a stored body
    anchor with an empty or reversed span is refused (`checked`). "quote span overflow" (u32 to usize) cannot happen
    on the targets the engine builds for.
- `quote_strips` (116; tests 56) stands for `conversation_dag/quote_strips.rs` 33-92 and 409-606 (the page),
  `reply.rs` 20-55 and 88-217 (`ReplyStrip`, `reply_strip`): about 420 old lines.
  - `QuoteFact::{reply_message(&self) -> Option<Id>, rows_to_admit(&self) -> impl Iterator<Item = Id>}`
  - `order_quote_facts(facts: &mut [QuoteFact])` (by time, reply, message order, citer)
  - `facts_in_view(facts: Vec<QuoteFact>, admitted: &BTreeSet<Id>) -> Vec<QuoteFact>`
  - `cut_strip_page(facts: &[QuoteFact], after: Option<Id>, rows_max: usize) -> Result<PageCut, PageRefused>`
  - `group_by_quoted_message(facts: &[QuoteFact]) -> Vec<(Id, Vec<usize>)>` (one index, no scan per strip)
  - `text_revision(text: &[u8]) -> String`; `read_reply_target(revision: &str, state: ReplyTargetState<'_>) -> ReplyStripReading` (FIX 5871)
  - Not kept: the check that a reply's `RepliesTo` edges match its pointer (an edge is Memory's); the grouping's
    linear search for a group per strip (now one map).
- `room_pages` (120; tests 75) stands for `workspace_roster/rooms/history.rs` 9, 546-600 and 880-912,
  `history/pages.rs` 1-50, `thread_history.rs` 118-146, and the page rule of `oneiron-base/src/request_limits.rs`
  136-146 the old pages called: about 190 old lines.
  - `served_page_rows(asked: Option<u64>, default: usize, max: i64) -> Result<usize, PageRefused>` (a zero ask refused; a stored maximum of 0 reads as 1)
  - `cut_page_after<T>(rows: &[T], id_of: impl Fn(&T) -> Id, after: Option<Id>, rows_max: usize) -> Result<PageCut, PageRefused>`
  - `rows_after<T>(rows: &[T], key_of: impl Fn(&T) -> RoomCursor, start: Option<RoomCursor>, window: usize) -> &[T]` (TALK-Q1 A: by time then id)
  - `keep_answer_closed<T>(turns: Vec<T>, links_of: impl Fn(&T) -> TurnLinks) -> Vec<T>`
  - constant `THREAD_LIST_ROWS` = 64 (the old `ROOM_PAGE_ROWS_MAX` = 256 is the key `talk.read.room_page_max`, not set by default)
- `turn_messages` (75; tests 37) stands for `conversation_dag/writes/messages.rs` 1-100 and 200-262: about 160 old
  lines.
  - `check_message_joins_turn(join: &MessageJoin, held_orders: &BTreeSet<u32>) -> Result<(), MessageRefused>` (FIX 9771)
  - `authored_by_writer(author: MessageAuthor) -> bool`
- `turn_preview` (67; tests 42) stands for `conversation/preview.rs` 14-46 and 95-135, `conversation/retrieval_turn.rs`
  1-46, and the helpers they call in `memory/conversation_preview.rs` 1-64: about 190 old lines.
  - `snippet(source: &str) -> String` (`SNIPPET_SCALARS` = 50)
  - `turn_preview_text<'a>(messages: impl IntoIterator<Item = PreviewMessage<'a>>, turn_text: Option<&'a str>) -> Option<&'a str>`
  - `preview_order(main_line: Option<Vec<Id>>, readable: Vec<(u64, Id)>) -> Vec<Id>`
  - `turn_place(turns: Vec<(u64, Id)>, turn: Id) -> u64`

Total: 1,027 lines of Rust code and docs (478 more of tests; 1,505 in all) for about 1,980 old lines.

## Left for the spine

Every PORT row of the brief's section 3, and what of it is not here, with the reason.

- The append and the head (`writes.rs`, `writes/messages.rs`): the batch, the edges, the commit, the receipt;
  `stamp_body`'s refusal of door-owned fields (the input form of `talk.turn.post` has no such fields: the
  declaration's); the kind check (a TURN, or a MESSAGE of its TURN); "session anchor has not been reconciled" (it
  needs the session's rows); `require_free_order`'s read of the turn's messages (the rule is `turn_messages`);
  the message's seven-axis envelope (the message form is the declaration's); the scan of a message's parts for
  secrets (the core's write-time scan, a need of the brief).
- The shape of a conversation: `topology.rs` `classify_session`, `prospective_parent` and the reconciliation of a
  received record (reads, and two machines); `graph.rs` edge reads, `conversation_of`, `room_of`, `named_room`,
  `require_type` (Memory's reads); `retained_path.rs` (a snapshot of the selected path read from rows, and the
  ChildOf-only proof of the old storage); `scopes.rs` (an index of sub-session records: a side table); `membership.rs`
  (a session carrier read from a MessagePack body, staged and restored in the store).
- What a message answers and quotes: `quote.rs` `prove_quote_in_txn` beyond the span (the message's kind, its room,
  its turn, archived, the writer's audience, visible: reads; the spine proves them, then calls `anchor_quote`),
  `pin_in_txn`, `require_quote_landing_in_txn` (FIX 3127: a private thread's message is quoted only inside that
  thread; it needs the thread's roster, Scope's), the MessagePack readers `witness_turn_quotes`,
  `witness_reply_field_count`, `read_pointer`, `message_fields` (the stored forms are serde forms now);
  `quote/body_pins.rs` (pins written at a message's birth); `quote/reply_target.rs` (the reply pointer and its
  revisions captured at the write: reads; `stored_target`'s rule that a revision is 64 hex digits and that a message
  target names its turn belongs to the pointer's form); `quote_birth.rs` `birth_author_in` (author edges and
  provenance: the spine hands `births_document` in); `quote_strips.rs` `quote_facts` (reads by room and trunk) and the
  reader lanes (the view's); `reply.rs` thread summary rows and dirty marks (`talk.line` is a derived row the spine
  writes), `turn_doors_*` and `private_threads_admit` (the view's), `thread_under`, `reply_in_thread`;
  `reply/thread_reads.rs` (the view's).
- A room read by time: `history.rs` task bindings, `turn_room_in`, `erase_room_side_rows` (Memory's erase),
  `reached_turns_at`, `admitted_turn_group_at` (the view's), `room_continues`, `thread_turn_snapshot`,
  `rooms_render_threads`, `turns_for_org` (reads); `history/pages.rs` the four read verbs and the count of requested
  rows (a measurement of the core's); `thread_reads.rs` (a reader's held-back places, FIX 5545 to 5659: the audience,
  Scope's view); `turn_record.rs` (the room turn row written with its wakes); `thread_history.rs` reads;
  `rooms/thread_projection.rs` (it folds through `thread_root_map`, which lives in a file of no row of this pack);
  `preview.rs` and `retrieval_turn.rs` reads, and the switch of retrieval capture (a measurement).

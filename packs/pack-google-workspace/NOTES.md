# pack-google-workspace: notes of the first build and of its first mend run

- Lines of Rust: 2,602, of which tests 1,106 and code 1,496 (`tools/check_budget.py`; `src/tests.rs`,
  `tests/google_workspace/`), against 2,984 old lines carried (3,292 in scope, less the 308 the brief drops; the
  Microsoft workbook module of 418 lines is not this pack's).
- `cargo check -p pack-google-workspace` after a one-line edit: 0.24 s (workspace 0.36 s); `cargo test -p
  pack-google-workspace`: 1.30 s (`tools/crate_seconds.sh` on the builders' machine with other builders running).
- Tests: 30 (18 of the declaration and the pure parts, six of them properties; 12 through the Gate in one binary).
  All 30 were run again after the merge of `rebuild` that brought the secret scan on every save and the cut of the
  Gate's own tests: 30 passed, none ignored; no door went red on the scan, and no test of this pack uses an opened
  step of the Gate. The two pins of G17 ("today") still hold: the core has not changed there.

## What it is
The pack `google`: twelve typed tools for Google Sheets, Docs, Slides and Drive behind the port `tools.module` of
the pack `tools`. It declares no kind, no verb a person calls, no job and no hook, and it keeps no row. It fills the
port's three operations with three read entries: `google.describe` (the listing), `google.plan` (one call as
Google's exact requests, with the class the call holds) and `google.read_back` (what the read after a write proves).
It sends nothing itself: the planned requests leave through the offerer's own exit, and the broker places the login.
No token, no refresh, no header or query of a credential is made, read, kept or logged by this pack, in code or in a
test.

Built against the PUBLISHED NAMES of the pack `tools` alone (it had not landed): every place is marked
`// NAMES[tool-connectors]`, and `src/forms.rs` spells its forms again. The doors run against a STAND-IN offerer of
`tools.module` written from that page (`tests/google_workspace/offerer.rs`): this pack owes one run against the real
one when it lands (compare one request and one answer of each operation byte for byte, with that pack as a
dev-dependency).

## The gate (pack brief google-workspace, section 6)

"Pack's side" below means: what this pack answers through the port is proved through the base host; the rest of the
sentence is the offerer's verb, which the stand-in does not have.

| # | Sentence | Result | Test |
| --- | --- | --- | --- |
| 1 | A read of a range through `tools.call` leaves as a request that matches a row of the class read, and its answer comes back in the call | NOT PASSED: waits for pack `tools`' landing (the real hub). The proof ran behind the stand-in offerer, which sorts the read by its OWN COPY of this pack's table (G17: the table the Gate reads is the sender's). Pack's side proved: the read is planned as one GET of a row of the class read, and through the stand-in one GET leaves and its answer is in the call's reply | `doors::a_read_of_a_range_through_tools_call_leaves_as_a_request_of_the_class_read_and_its_answer_comes_back_in_the_call`; `doors::today_the_fillers_own_table_alone_lets_no_request_leave`; `tests::every_request_a_tool_plans_is_one_row_of_the_table` |
| 2 | A write of a range is one batch and one read back, with one receipt that ends in `read_back_matches`; the vault holds no row of this pack afterwards | NOT PASSED: waits for pack `tools`' landing (the offerer's sending of a write and its outcome; its page: `read_back` has no caller yet). Pack's side proved: the plan of a write is one batch, then one read back; the read back's own receipt ends in `google.read_back_matches` when it proves the write; no stored row is of a kind or a table of this pack | `doors::a_write_is_planned_as_one_batch_and_one_read_back_whose_answer_comes_only_on_proof`; `doors::after_a_close_and_a_reopen_a_tool_answers_the_same_and_the_vault_holds_no_row_of_this_pack` |
| 3 | A batch that deletes a sheet asks, with a preview that names the sheet; a batch that writes one cell does not ask for that reason | NOT PASSED: waits for pack `tools`' landing (the ask is the hub's `tools.call.destructive`), and its second half also on NAMES-CONFLICT-N (the hub's fourth mend refuses a Send batch under a tool described Destructive; the ruling of its next mend admits it when the tool sends outward). Pack's side proved: the batch that deletes is answered `Destructive` with a preview that names the sheet's id and why; the batch of one cell (`updateCells` with `start` and one row of one value) is answered `Send` and names no destructive request; the clear form (`updateCells` over a range) is `Destructive`; a call under another verb than its class is refused before anything is sent. A cell write still asks, as a send, until G8 | `doors::a_batch_that_deletes_a_sheet_is_destructive_with_a_preview_that_names_the_sheet_and_one_cell_is_not`; `doors::a_batch_under_a_lighter_verb_than_its_class_is_refused_before_anything_is_sent_and_says_which_request`; `tests::every_request_that_erases_or_overwrites_more_than_it_names_is_destructive_and_says_why` |
| 4 | The answer to a batch is lost, the vault is closed, reopened and ticked: the read back settles the act and no second batch leaves | NOT PASSED: waits for pack `tools`' landing (the offerer's outcome is not built). Pack's side proved: each answer only on proof (taken on a mark the batch made, not there only at the pinned revision, differs only after a mark, else cannot tell); a read back that was not answered is "cannot tell"; the pack makes no request of its own. `tests::only_a_read_back_still_at_the_pinned_revision_answers_not_there` is a pin of the type, not the proof of this sentence | `tests::a_read_back_is_taken_only_on_a_mark_not_there_only_at_the_pinned_revision_and_differs_only_after_a_mark`; the door of sentence 2 |
| 5 | The short login has ended: the broker renews it, and neither value is in a body, a receipt, a kept answer or a replayed answer | NOT PASSED: waits for pack `tools`' landing (the login is named by the offerer's server row). The renewing login is IN THE CORE (`core/core-gate/src/effect/renewal.rs`, proved through the base host in `packs/pack-mail/tests/mail/gate_g2.rs`). Pack's side proved: no tool takes a header, no plan holds one or a login in its query, and a made-up login a read back's reply shows is in no answer, no receipt, no stored row, nor the answer replayed after a reopen | `doors::no_plan_answer_receipt_or_row_of_this_pack_holds_a_login_even_when_a_reply_shows_one`; `tests::every_request_a_tool_plans_is_one_row_of_the_table` |
| 6 | A member with no Grant for a tool of this module cannot call it, and reads no receipt of another member's call | PART: a member calls a tool where the role reaches, and is refused `grant.missing_power` in another place and with no Grant; an entry of the module is called by nobody by hand. NOT PASSED: a Grant for ONE tool (the slate's row) and the receipts of another member's call are the offerer's and the core's: waits for the pack `tools` | `doors::a_member_calls_a_tool_where_their_role_reaches_and_nowhere_else`; `doors::nobody_calls_an_entry_of_the_module_by_hand` |
| 7 | No call of any tool makes the request DELETE `/drive/v3/files/*` or POST `/drive/v3/files/*/permissions` | NOT PASSED: waits for pack `tools`' landing (the real hub). The fence that keeps an undescribed request from leaving is the stand-in's own copy of the fit rule. Pack's side proved, and whole: no tool's rows hold either request and no tool plans either (the pure part); through the stand-in each of the twelve tools is called (eight reads leave as eight GETs; four writes are planned); neither request is among what left or was planned; both rows are declared, so they are judged | `doors::no_call_of_any_tool_makes_a_delete_of_a_file_or_a_share`; `tests::no_tool_plans_a_delete_of_a_file_or_a_share_and_the_table_lists_both` |
| 8 | A whole Drive is attached at the test server: every file listed before any text is read, a shared drive's other files not listed, a failing file left out | NOT PASSED: the brief gives this pack no kind and no verb for the login's row of the adapter, and its table no request that lists the files that exist (the ruling: the adapter `google.drive` behind `import.source` is not built in this fan-out) | none |

The lead's rules for this build, each with its proof:
- THE CLASS OF A BATCH, FAIL CLOSED: `plan` reads every request and answers the strictest class; a kind that is not a
  known write of its API is destructive (`tests::a_batch_is_a_write_only_when_every_kind_is_a_known_write`, a
  property; every kind that erases or overwrites more than it names, with why:
  `tests::every_request_that_erases_or_overwrites_more_than_it_names_is_destructive_and_says_why`); a call under another verb is refused before anything is sent, the refusal naming the right verb and the
  request (the door named at sentence 3).
- NEVER SENT TWICE: this pack makes no request, and answers "not there" only when the file is still at the revision
  the batch was pinned to, which proves the batch was not applied.
- EVERY HOST IS FIXED: four hosts, fourteen rows, no host, method or path from a caller; only an id in Google's
  alphabet reaches a path (`tests::only_a_plain_file_id_reaches_a_path`, a property).
- A DECLARED KEY IS READ BY CODE: each of the three keys changes what a door sees, and the filler's own Settings ARE in
  force when it is called through another pack's verb (the brief's NEW need: in the core, no request filed)
  (`doors::a_call_above_a_key_of_the_pack_is_refused_before_it_is_sent_and_names_the_key`).
- THE DESCRIBED SHAPES ARE HELD: every planned request fits an exact shape its tool described, by the stand-in's
  one copy of the hub's fit rule (`doors::the_stand_ins_fit_takes_every_planned_request_and_nothing_outside_what_its_tool_described`).
  The door with a rogue module (`doors::the_stand_in_refuses_a_plan_outside_the_shapes_its_tool_described`) tests the
  stand-in and is cited by no sentence.

The reading rules a second reader applies, each with its door (all behind the stand-in offerer, which holds the fit
of a planned request to the described shapes on both its read verb and its plan verb):
- Every request a plan makes fits a shape its tool described: each tool describes its exact shapes
  (`tests::each_tool_describes_the_exact_shapes_of_its_requests`) and every planned request fits them by the one copy
  of the fit rule, beside the stand-in (`doors::the_stand_ins_fit_takes_every_planned_request_and_nothing_outside_what_its_tool_described`).
- No plan holds `DELETE /drive/v3/files/*` or `POST /drive/v3/files/*/permissions`: sentence 7's door and
  `tests::no_tool_plans_a_delete_of_a_file_or_a_share_and_the_table_lists_both`.
- A batch above `google.batch.requests` is refused before it leaves, naming the key (the same for
  `google.sheets.ranges` and `google.drive.page_size`):
  `doors::a_call_above_a_key_of_the_pack_is_refused_before_it_is_sent_and_names_the_key`.
- A read back answers only on proof, and its texts name places, never content:
  `doors::a_write_is_planned_as_one_batch_and_one_read_back_whose_answer_comes_only_on_proof` and the property
  `tests::a_read_back_as_written_is_taken_and_one_changed_cell_proves_nothing_at_its_place`.
- A read back of a full batch over a large deck walks the deck once
  (`tests::a_full_batch_over_a_large_deck_is_read_back_within_a_bound`: 500 requests over 60,000 objects within 2 s;
  7.2 s before the mend, on the builders' machine).
- No login, token or header of a credential in code, test or note: the words occur only in assertions that none is
  there (`tests::every_request_...` for a query, the door of sentence 1 for the `authorization` and `cookie` headers
  of what left); `header_parameters` is empty for every tool.

The four every pack owes: installed and used with no step by hand (every door: `install`, then a call); close,
reopen and tick with the same result (`doors::after_a_close_and_a_reopen_...`: the second call asks the service
again, a read's answer is not kept); a second reader (`doors::a_member_calls_a_tool_where_their_role_reaches_and_nowhere_else`);
an erase reaches everything: the pack keeps no row, so there is nothing to reach, and the same door scans every
stored row for a cell that a read answered (it asserts first that the cell was in the call's reply) and for a kind or
a table under the pack's name.

## The stand-ins
- THE OFFERER (`tests/google_workspace/offerer.rs`), from the page of the pack `tools` alone: the port and its forms,
  `tools.call.read` with `CallArgs` and `CallReply`, the fit of a planned request to a described shape (segment by
  segment, `*`, a last `**`, `*<end>`), the headers a plan may carry, the batch's class against the tool's listing
  (`tools.not_admitted`, by the page's `within` and the ruling on the hub's next mend: a Send batch is within a
  Destructive tool that sends outward) and against the verb the call came under (`tools.wrong_class`). It has NOT: the slate, the
  hash, the qualification, the sending of a write and its outcome. Its table of outside requests is this pack's,
  copied (G17).
- GOOGLE (`tests/google_workspace/google.rs`), a service on the machine's loopback; no door reaches the real service.
  The REQUESTS are the old transports' own (`sheets/wire.rs`, `docs.rs`, `slides.rs`, `drive.rs` of the old
  `workspace_connector`). The old connector handed every reply on as it came and read none, so the ANSWERS are made
  from the field masks those files ask for (a spreadsheet's metadata: `sheets/wire.rs`; a file and a page of changes:
  `drive.rs`) and, for `valueRanges`, a document and a deck, from the vendor's reference as the builder knows it.
  NOT CHECKED against the vendor's own text in this build: the shape of `valueRanges`, of a document, of a deck; the
  lists of request kinds in `src/batch.rs` (classed from the vendor's reference as the builder knows it, fail
  closed); that a pinned revision that still stands means no change.

## Old lines

| Piece | Old | Lines | New | Lines |
| --- | --- | --- | --- | --- |
| PORT the tools and their shapes | `sheets/` (3 files), `docs.rs`, `slides.rs`, `drive.rs`, `requests.rs` | 1,490 | `src/tools.rs`, `src/plan.rs` | 715 |
| PORT prepare, send once, read back | `run.rs`, `receipt.rs` | 492 | `src/read_back.rs`, `src/batch.rs` | 282 |
| REWRITE the declaration, the table, the entries | `mod.rs`, `wire.rs` | 1,002 | `src/lib.rs`, `declaration.rs`, `forms.rs`, `wire.rs`, `body.rs` | 507 |
| DROP the renewal of the login | `token.rs` | 95 | none: the broker's | - |
| DROP the once-only claim of a write | `invocation.rs` | 213 | none: the Gate's act id; `read_back` answers "not there" only at the pinned revision | - |

No outside crate was brought: `serde_json` is the workspace's (the old connector read arguments and wrote bodies
with it).

## Rules kept, by old file
- `requests.rs`: a file id in Google's alphabet within 128 bytes, the only thing that reaches a path (property); a
  batch of 1 to `google.batch.requests` requests, each one key in letters holding one object; a pinned revision not
  blank, within 256 bytes, free of control characters; arguments decoded as the tool's typed input, unknown fields
  refused.
- `sheets/tools.rs`, `sheets/wire.rs`: 1 to `google.sheets.ranges` ranges, each not blank, within 512 bytes, free of
  control characters; a cell is a scalar; the three option lists; the field mask of a metadata read; the query of a
  values read in the old order; `includeValuesInResponse: false` and `includeSpreadsheetInResponse: false` (the read
  back reads again); the read back of a values write reads the written ranges, rendered as the call asked.
- `docs.rs`, `slides.rs`: the four suggestion views; the write control names exactly one plain revision (Docs), a
  plain required revision (Slides); the read back is the document or the deck as it is.
- `drive.rs`: read only; the four tools' queries in the old order with the two fixed field sets; a page token of
  visible ASCII within 256 bytes; a page of 1 to `google.drive.page_size`; five of the twelve export formats, the
  text ones (see "NOT done").
- `wire.rs`: the four hosts and the methods; a path with its query within 16 KiB and a body within 8 MiB, the path
  measured in the old percent spelling (`query_value`, a property).
- `run.rs`, `receipt.rs`: a write is the batch and then the read back; an answer that is lost is not known, never
  failed; nothing is sent again by the pack.

## What changed against the old code, and why
- THE CLASS OF A BATCH is new: the old connector showed a batch's request kinds and classed nothing. The lists of
  plain writes in `src/batch.rs` are short on purpose: a kind that is not listed costs an ask, never a silent delete.
- THE READ BACK IS COMPARED: the old connector handed the read back on beside the reply. Google applies a batch whole
  or not at all, and `read_back` answers only on proof: TAKEN when a mark the batch itself made stands (a sheetId or
  objectId the caller chose for what it adds) and nothing it asked reads otherwise, or when a RAW values write reads
  back UNFORMATTED exactly as written (a values write leaves no mark of its own; a file that holds what it asks is as
  the batch asks, went or not); NOT THERE when the file is still at the revision the batch was pinned to; DIFFERS
  when a mark proves the batch went and a request reads otherwise (the places, never their content); CANNOT TELL
  for everything else: a title, an absence, a revision that moved, a cell that reads otherwise (another hand can
  make each of them). A Docs batch with no pin: cannot tell. A fourth receipt word says not there.
- A SETTING IS NOT IN A SCHEMA: the old schemas named 500, 100 and 1000 as maxima; the listing must not change with a
  Setting (a changed schema is a new tool hash), so `plan` refuses above the key and names it.
- THE QUERY TRAVELS AS PAIRS: the port's `PlannedRequest::query`; the host spells it. No header is planned: the old
  transports sent none of their own to these four APIs (the one header of the old folder is the Microsoft workbook
  session's), so `header_parameters` is empty for every tool.
- `repeat_safe_key` is not sent, per tool: Sheets `values.batchUpdate` and `spreadsheets.batchUpdate` take no
  request id of the caller's; Docs and Slides `batchUpdate` take none either, and their own way to make a batch safe
  to repeat is the caller's pin (`writeControl.requiredRevisionId`: a batch that went has moved the revision, so the
  same batch again is refused by Google). The pin is the caller's choice and is passed through.
- THE ONE READ BEFORE A WRITE is the caller's own call of the read tool (it gives the revision a batch can pin); the
  plan of a write is the batch and the read back, as the old plan was.

## The class of each request kind (`src/batch.rs`)
A batch is destructive when one request is; a request is a write only when its kind adds, or changes only the cells,
sheets or objects it names. Google's documented effect, as the old code and the builder know it, decides.
- Sheets, WRITE: `addSheet`, `appendCells`, `updateBorders`, `updateSpreadsheetProperties`,
  `updateDimensionProperties`, `insertDimension`, `appendDimension`, `insertRange`, `addNamedRange`,
  `updateNamedRange`, `autoResizeDimensions`, `addConditionalFormatRule`, `updateConditionalFormatRule`,
  `setDataValidation`, `addFilterView`, `updateFilterView`, `addChart`, `updateChartSpec`, `addBanding`,
  `updateBanding`, `addProtectedRange`, `updateProtectedRange`, `duplicateSheet` (each adds, or sets a property or a
  format of what it names). `updateCells` ONLY with `start` and `rows` and no `range` (with a range it clears the
  given fields of every cell its rows do not cover; a range of only a sheetId is the whole sheet).
  `updateSheetProperties` ONLY with a field mask that names no `gridProperties` and no `*` (a smaller grid drops the
  rows or columns past it).
- Sheets, DESTRUCTIVE: `repeatCell` (sets every cell of its range), `copyPaste`, `cutPaste`, `pasteData`, `autoFill`
  (overwrite a destination), `sortRange` (moves every row of its range), `findReplace` (a range, a sheet or all
  sheets), `deleteDuplicates`, `trimWhitespace`, `setBasicFilter` (replaces the filter that stood), `randomizeRange`,
  `textToColumns`, `mergeCells` (keeps one value), every `delete*`, and every kind not listed.
- Docs, WRITE: `insertText`, `updateTextStyle`, `updateParagraphStyle`, `createParagraphBullets`, `insertTable`,
  `insertTableRow`, `insertTableColumn`, `insertInlineImage`, `insertPageBreak`, `insertSectionBreak`,
  `createNamedRange`, `updateTableColumnProperties`, `updateTableCellStyle`, `updateTableRowStyle`,
  `updateDocumentStyle`, `updateSectionStyle`, `createHeader`, `createFooter`, `createFootnote`,
  `pinTableHeaderRows`. DESTRUCTIVE: `replaceAllText` (the whole document), `deleteContentRange`,
  `replaceNamedRangeContent`, `replaceImage`, `mergeTableCells`, every `delete*`, and every kind not listed.
- Slides, WRITE: the seven `create*` of an object, `insertText`, `insertTableRows`, `insertTableColumns`, the
  `update*` of a transform, a position, a style or properties of what they name, `createParagraphBullets`,
  `updatePageElementAltText`, `updatePageElementsZOrder`, `updateLineCategory`, `duplicateObject`, `groupObjects`.
  DESTRUCTIVE: `replaceAllText`, `replaceAllShapesWithImage`, `replaceAllShapesWithSheetsChart` (the whole deck),
  `replaceImage`, `refreshSheetsChart`, `ungroupObjects`, `mergeTableCells`, every `delete*`, and every kind not
  listed.

## A write is a send (the ruling), and G8
The four tools that write into a Google file say `sends_outward: Some(true)`, and a batch that only writes is
answered as the class `Send`: a Google file may be shared, so what is written there may be shown to people outside
the vault whom this pack cannot see. `PACK.md` says so in one sentence. With G8 (a file at an outside service as an
outside party with a ceiling) a write into a file that nobody else reads could go as a plain write: until then every
write asks.

## What stays after an erase
Nothing of this pack's: it keeps no row. A read's reply is in no stored row (the scan of the reopen door). A plan's
preview and a read back's text hold ids, kinds and places; a destructive request is shown as written in the preview
(at most 512 bytes each), which is the offerer's to keep or not.

## NOT done
- THE DRIVE ADAPTER `google.drive` behind `import.source` (sentence 8; intents #8023, #8027, #7803) is NOT BUILT IN
  THIS FAN-OUT, by the ruling on this build's notes: the brief gives this pack no kind and no verb for the login's row
  of the adapter (the page of `source-import` asks for the handle "in a row of its own"), and its table no request
  that lists the files that exist (the change list starts at the present). The key
  `google.drive.quota_share_per_mille` stays UNDECLARED: no code reads it without the adapter.
- `files.download` IS NOT OFFERED and `files.export` offers only the five text formats (plain text, Markdown, HTML,
  CSV, tab-separated values): no tool offers a reply the port's JSON text cannot carry. Both return, with the PDF,
  Office, image and SVG formats, when the port carries a read's bytes (the gap below stands).
- THE REPLY OF A READ IS NOT SHAPED: the old connector answered a file's content as `{mimeType, size, text |
  contentBase64}` (text when UTF-8, a leading byte-order mark stripped, else base64; old `wire.rs`,
  `WorkspaceContent`, about 60 lines) and a refused status as `{status, error}` (old `run.rs`). The port has no
  operation that hands a read's reply to the module, so no code of this pack could hold the rule: one line for the
  lead.
- THE OUTCOME WORDS `delivered`, `not_sent`, `uncertain` of the old receipts are not declared: no entry of this pack
  learns what became of a send (that is the Gate's outcome, read by the offerer). The read back's own three words
  are declared.
- One run against the real pack `tools`; sentences 1, 2, 3, 4, 5, 7 and the rest of 6 wait for it.
- The bounds the brief does not make keys stay constants with the old numbers (`src/plan.rs`, `src/wire.rs`): 128,
  256, 512, 256 bytes, 16 KiB, 8 MiB. New, in code: 16 MiB on the arguments' text and on a read back's reply.

## Gaps of the page of `tool-connectors` that stand (unanswered by its builder; nothing is built round them)
- ANSWERED (the ruling of the mend run): `Differs` means the batch went and what stands differs; this pack answers it
  only when a mark the batch made proves it went, `NotThere` only at the pinned revision, else `CannotTell`.
- `NAMES-GAP[tool-connectors] | low |` `RegisterArgs.login` is ONE handle "for the server's host"; this module's
  requests go to FOUR hosts under one Google login. The hub must name the planned request's host as the login's
  destination, and the Owner's login must be usable at each of the four.
- `NAMES-GAP[tool-connectors] | low |` the port has no operation that shapes a READ's reply: a file's content is
  bytes, and `CallReply.content` is "JSON text"; until it carries bytes `files.download` is not offered and
  `files.export` offers text formats only (see "NOT done").
- NAMES-CONFLICT-N (filed in the mend run, ruled): the hub's fourth mend refuses a Send batch under a tool described
  Destructive; the ruling of its next mend admits it when the tool sends outward. The three batch tools stay
  described Destructive with `sends_outward: Some(true)` and plan a plain batch as Send; `src/forms.rs` mirrors the
  page (`rank` gone, `within`).

## Names other packs lean on
None but the module's name `google` and the twelve tools' names, classes and arguments: `NAMES.md` of the build's
job (CHANGED in the mend run: `files.download` is gone, `files.export` takes five text formats), and `src/tools.rs`. `linear` fills the same port: `src/forms.rs` is the port's forms as this pack spells them.

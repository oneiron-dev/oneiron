# pack-tool-connectors (pack `tools`): notes of the first build

## The three numbers
- Lines of Rust: 8,299 in the crate (`tools/crate_seconds.sh`), of which the pure modules ported ahead of this build
  hold about 5,400 with their tests; this build added about 2,050 lines of code (the names, the declaration, the forms,
  the body) and about 900 lines of tests. Budget 40,000.
- `cargo check -p pack-tool-connectors` after a one-line edit: 0.56, 0.59, 0.68 s (three runs on the builders' machine,
  while other builds ran). Budget 10 s.
- `cargo test -p pack-tool-connectors`: 2.7, 3.6, 4.2 s for 81 tests (67 in the crate, 14 through the base host in one
  binary). The doors alone run in 0.4 to 0.9 s once built.

## What it is
A server is a row with a life: `Pending` (registered and screened, no slate accepted), `Stamped` (its slate accepted,
nobody vouched for it), `Active` (accepted and attested), `Disabled`, `Removed`. A tool is a row as the screen resolved
it, with the hash of exactly that. Three transports are named: a module pack behind the port `tools.module` (it answers
inside the vault), an API with a description file (the file is handed in and translated), a tool server reached by
requests. A child process is named and not built.

## The gate (pack brief, section 6), sentence by sentence
| # | Sentence | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a server with a reading and a deleting tool is registered, accepted and attested: the read is answered with the server's reply; the delete asks, with a preview that names what it would delete | NOT PASSED | G19 (no request reaches a server's host), G6 (the slate's one yes does not run `tools.admit`), G92 (the preview). The half the pack decides is proved: `a_server_with_a_reading_and_a_deleting_tool_is_registered_accepted_and_attested_and_each_call_reaches_the_exit_under_its_own_class`; the destructive send as far as the Gate lets it go (stopped `gate.request_not_declared` before it leaves, nothing reached the server; never sent again is proved by the declaration's test alone until a request can be journalled): `an_explicit_destructive_call_stops_at_the_gate_before_it_leaves_g19`. A reply that settles nothing is not reached (G19) |
| 2 | before the probes pass or the Owner attests, `tools.call` is refused `tools.not_admitted`; an Owner who sets `tools.call.unqualified` leaves a row in the list of changes | PASSED | `before_the_owner_attests_a_call_is_refused_not_admitted_and_an_owner_who_sets_call_unqualified_leaves_a_row_in_the_list_of_changes` |
| 3 | the server adds a tool: the old tools still run and the new one waits for one yes about one row; after a close, a reopen and a tick it still waits and nothing was called twice | NOT PASSED | G19 ("still run" and "called twice" need a call that leaves). The half the pack decides is proved: `the_server_adds_a_tool_the_old_tool_stays_in_force_and_the_new_one_waits_for_one_yes_about_one_row_also_after_a_reopen` |
| 4 | a call that names a stale hash is refused with the current hash and nothing leaves | PASSED | `a_call_that_names_a_stale_hash_is_refused_with_the_current_hash_and_nothing_leaves` |
| 5 | a listing with one tool whose description hides an instruction admits the others and names that tool as flagged; no text of it reached a model; the Owner's `tools.admit_flagged` admits it, and a change of that tool keeps it out again | PASSED | `a_listing_with_one_tool_that_hides_an_instruction_admits_the_others_flags_that_tool_and_only_the_owners_admit_flagged_lets_it_in_until_it_changes`: the clean-only slate admitted first, an agent member's catalog and describe hold no text of the flagged tool, the exact lift, the slate's admitted shape, the admission and the hash's change. The secret-shape rule (not a word of the sentence) does not run (TOOLS-N2), and every answer that shows a tool says so (`rules_not_run`) |
| 6 | a member with no Grant for a server's place reads neither the server nor its tools in `tools.catalog` | PASSED | `a_member_with_no_grant_for_a_servers_place_reads_neither_the_server_nor_its_tools_in_the_catalog` |
| 7 | an erase of a removed server's rows reaches its tools and its qualification receipts | PASSED | `an_erase_of_a_removed_servers_row_reaches_its_tools_and_its_qualification_receipt_with_the_pack_switched_off` |
| 8 | a secret leaving: a call from a run that read a row above the tool's ceiling is stopped or asks; no login is in a body, a row, a receipt or a kept answer | NOT PASSED | G8 (what a calling run read is seen by the Gate alone), G19. What the body sees of a call's data, its header arguments (class `Header`), is held to the ceiling: a tool that takes one is admitted at that class and the slate shows it (`a_tool_that_takes_a_header_argument_is_admitted_at_the_header_class_and_a_lower_ceiling_says_not_enforced_yet`); a lower ceiling is named NOT ENFORCED YET on the catalog and the describe. The pack holds the HANDLE of a login alone (pure test `a_request_to_a_tool_server_is_one_json_post_that_names_the_pinned_revision_and_its_login_by_handle`) |
| 9 | money leaving: a tool with a stated price holds that price on the payer's line before the request | NOT PASSED | TOOLS-N1 (a quote read from the tool's row), G19. The price is kept in the tool's row and is a part of its hash; until a line can hold it, every call of a priced tool is refused before its plan and the catalog says why (`a_module_pack_is_listed_and_screened_through_the_port_and_its_planned_call_stops_at_the_undeclared_host`) |

"No text of it reached a model" (sentence 5) is proved as: the text stands in the tool's own row and in no other stored
row; an agent member of the place (the model-facing caller) reads the catalog and the describe and gets no byte of it,
before the lift, after the lift (a lift alone only stages the tool) and after a change; `tools.describe` answers a
flagged tool to the Owner's own call alone until that exact shape is lifted AND admitted by the slate's yes.

Other doors: `a_refresh_changes_a_narrowed_tool_in_place_stages_a_widened_one_beside_the_one_in_force_and_drops_a_tool_listed_no_more`
(the compare: only a widening asks again), `with_the_screen_switched_off_a_listing_is_not_screened_and_with_the_preview_off_a_destructive_call_is_made_at_once`
(the two risky switches are read), `a_person_who_holds_the_powers_of_attest_and_admit_flagged_is_still_refused_owner_only`,
`a_module_pack_is_listed_and_screened_through_the_port_and_its_planned_call_stops_at_the_undeclared_host`,
`with_a_refresh_cadence_set_the_packs_own_job_lists_a_server_again_and_a_tool_it_gained_waits_for_a_yes`,
`a_name_is_one_server_at_a_place_a_removed_one_starts_again_and_an_erased_ones_name_is_registered_as_a_new_server`,
`the_slates_forms_spelled_in_this_pack_are_the_slate_packs_own_byte_for_byte`.

The four every pack owes: installed and used with no step by hand (every door: install, call, tick; every yes is the
Owner's own call of the slate's verb); close, reopen and tick with the same result (sentence 3's test); a second reader
who must not see (sentence 6's test: the same place without the power, another place with it); an erase with the body
switched off (sentence 7's test).

## The stand-in
A service on loopback answers for the made-up host `tools.example` at the exact paths of the description file's two
operations for the note `n1`, with the status they document (200, a JSON body): the fixture's own API, no provider's
shape. NO request reaches
it in any test: each test asserts that it saw nothing. So no answer shape of a provider is proved through a door. The
shapes the pack would read are proved as pure parts: a tool server's listing (`result.tools[]` with `name`,
`description`, `inputSchema`, `outputSchema`, `annotations`, the protocol's own page; read as a JSON body and as an
event stream with the reader ported from old `connector_call_host/reply_read.rs`), an API's reply (old
`connector_call_host/http_api.rs`), and the request of each (old `json_wire.rs`, `http_api.rs`).

## The old code, piece by piece
Old paths are relative to the old repository. "Pure" is the module ported ahead of this build (`PORTED.md`).
| Piece (brief, section 3) | Old lines | New | State |
| --- | --- | --- | --- |
| Resolve and screen a tool's declaration (PORT) | 892 | `tool_schema.rs` 619, `screening.rs` 281, `body/listing.rs` (the screen of a listing) | DONE but the secret-shaped rule (TOOLS-N2), which every answer names as not run; the Owner's known-bad patterns are the risky Setting `tools.screen.known_bad_patterns` (old: the pack install policy's) |
| The compare of two declarations (PORT) | 971 | `declaration_drift.rs` 455, `merged_schema.rs` 480, `declaration_staging.rs` 141, `body/life.rs` (`refresh`) | DONE: the refresh asks `DeclarationDrift::between` which tools in force widen. `declaration_staging.rs` is ported and not called: the old candidate's own probe run before its approval waits for the probes |
| The probes and their receipt (PORT) | 2,582 | `qualification_receipt.rs` 186, `body/life.rs` (`attest`) | PART: the Owner's attestation and its receipt, bound to the exact tool shapes it was made for. The probes are not built (`tools.qualify` is not declared) |
| The translator (PORT) | 2,198 | `translate.rs` 253, `translate/` 1,573 | DONE (pure) and called by a registration and a refresh |
| The shapes of a request and of a reply (PORT) | 1,132 | `reply_wire.rs` 295, `http_call.rs` 378, `body/call.rs` 114 | DONE as far as the exit: the frames are built and the replies read; no door reaches a reply (G19) |
| A changed issuer (PORT) | 243 | `issuer_metadata.rs` 155 | PART: the parse; no code calls it (G19, G124) |
| A tool's shape as TypeScript (COPY) | 303 | `typescript.rs` 403 | DONE; `tools.describe` answers it |
| Where one HTTP API call goes (COPY) | 112 | `http_operation.rs` 133 | DONE |
| The declaration, the three kinds and the life of a server (REWRITE) | 5,599 | `lib.rs` 228, `declaration.rs` 157, `forms.rs` 417, `slate_forms.rs` 148, `body/mod.rs` 259, `body/life.rs` 373 | DONE |
| A call whose answer stays open or comes later (REWRITE) | 2,666 | none | NOT STARTED (G19) |
| A server that is a child process (REWRITE) | 1,678 | none | NOT BUILT: waits for the runner of fenced programs; `Transport::ChildProcess` is refused `tools.transport_not_built` |
| Meters, the login's binding, guided setup (DROP) | 7,478 | none | not carried; the invariants are the core's (the line, the broker) |

## Choices a reader should know
- `CHOICE[call-class]`: `tools.call.read` (a read: its answer is not kept), `tools.call.write`, `tools.call.destructive`;
  a call with the verb of another class is refused `tools.wrong_class` naming the right verb.
- `CHOICE[tables]`: the three kinds are plain tables. The qualification receipt is a table row too (the brief says a
  record): it holds a suite's name, two hashes, a revision and a moment, no content, and as a row keyed under the
  server's id it goes with the server's erase.
- A qualification is of the exact candidate (old `lifecycle/manifest_ops.rs`: the receipt names the manifest hash it
  was made for): the receipt row names the tool shapes it qualifies, the newest shape of every tool of the declaration
  attested and the shapes in force the receipt before it qualified. A tool admitted or changed later (a narrowing
  too) waits for the Owner's attestation of the declaration in force while the qualified shape goes on; the server
  reads `Stamped` until then. A changed revision is refused: it is a new registration.
- A destructive tool with `tools.destructive.preview` on and no `explicit`: the answer is `Previewed` and nothing is
  made. What the call would do is not put into words by the pack (G92).
- `tools.admit` reads the slate through `slate.read` and takes only the slate that WAITS for the server (the one this
  pack drafted last, which names the shapes as they stand); the slate accepted before admits nothing again. A
  difference that the slate accepts as it stands (nothing reaches further than his yes) comes into force at once.
- The undo of `tools.admit_flagged` is not stated (the brief names `tools.disable`): switching the server off stops its
  calls and leaves the lifted text shown. `tools.disable` and `tools.remove` state no undo either (the brief names
  `tools.register`): a registration over a switched-off server starts again and restores nothing.
- A tool's text is kept from every reader but the Owner while the screen's finding stands, until that exact shape is
  lifted by the Owner AND in force by a slate's yes: a flagged tool the server lists no more is `Dropped` and still not
  shown.
- Every write about a server changes its rows at the place the server was registered at, whatever containing place
  the act was called at; `tools.disable` and `tools.remove` put every tool row again, so a write journalled before the
  switch is fenced (its bound version changed) and does not leave.
- A tool server's listing is read page by page (`nextCursor`), a repeated cursor refuses it (FIX 8196), at most 4,096
  pages (a ceiling in code); its frames carry the endpoint's query. An endpoint that is not `https` or names a port is
  refused: a request names its host alone (TOOLS-N4).
- The pack's own job (`tools.refresh.due`) stages what it finds and drafts no slate: `slate.diff` called from a pack's
  own job is held for an ask of its own. A person's `tools.refresh` drafts what waits. The job is armed at each move
  of a person about the server (a registration, a refresh, an admission), so a cadence set later takes hold at the
  server's next move, not at the moment the key is set; it is armed on ONE machine, where that move ran.
- The keys sit at the vault. The brief names "vault, server" for three of them: a value at a row is kept on the
  machine where it was set and is never signed, which is a weaker guard than the brief's mark RISKY asks; not built,
  one line for the lead.
- The refusal of a listing that does not translate carries the translator's reason, which may name an operation of
  the file the caller handed in.

- A module's plan is held to what was admitted: the request shapes a module's tool described are kept in the tool's
  row (and its hash), and a planned request outside them is refused `tools.not_admitted` before the Gate is asked.
- A server's id is made from the act that registers it, not from its name: the core keeps a key shut that an erase
  closed, so an id made from the name would keep an erased server's name from being registered again. A name is one
  server at one place; over a removed or switched-off server a registration starts again under the same id.

## What stays after an erase of a server's row, and why
- Nothing of this pack: the server's row, its tools' rows and its receipt go (their keys sit under the server's stored
  id). The door scans every stored row for a tool's description and the server's address.
- The slates of the slate pack that were drafted for the server: records of Memory's that hold the server's id and its
  tools' NAMES (no description, no schema). They are the slate pack's; each is erased by its own key
  (`ServerSeen::slate` and `slate_waiting` name them before the erase; `slate.read` with `SlatesOf` after it).
- The core's own rows that hold ids: receipts, the kept answers of this pack's writes (ids, counts and states; never
  a word of a tool), the list of Setting changes.

## The first mend run (the outside reading of the first build: 10 HIGH, 25 MED, 7 LOW)
- Mended: a tool that sends is a send (a writing tool whose lister does not say it stays inside is called under
  `tools.call.destructive` alone; `ModuleTool::sends_outward`, MCP `openWorldHint`); a writing or destructive call is
  never sent again (`never_sent_again` names the exit's effect operation); approved header names are kept with the
  tool and its hash, header arguments leave the JSON and travel as headers, `accept: application/json` is back for
  described APIs, a module's planned header must be one it declared, a credential's or a host's header keeps the
  tool flagged; the screen's findings are typed (`screening::Finding`), a schema that did not resolve is
  `UNRESOLVED` with the screen on or off, is never lifted and is never stored as an empty schema.
- Not mended in that run (time): the reading's HIGH lines 3 to 7 and 10 and every MED and LOW line. In particular a
  disabled or removed server still leaves a journalled write's fence (the tool rows' version) unchanged, a
  qualification is not bound to the candidate's hash, the screen has no policy patterns and says nothing of the
  secret rule that did not run, the slate's ceiling is not enforced, and a write from a containing place does not
  keep the row's own place.
- Header declarations in a branch, a `patternProperties` or an `additionalProperties` (old FIX 9284) are not sent:
  such a tool is kept out (flagged, never lifted) rather than sent with a header lost.

## The second mend run (the same reading)
- Mended, each with a door or a test that was red before: HIGH 4 (a switched-off server's journalled write is fenced),
  5 (a qualification binds the exact shapes), 10 (a row is changed at its registered place), 6 (the Owner's patterns,
  the rules that did not run named on every answer), 7 (header arguments held to the ceiling, the rest named NOT
  ENFORCED YET), 3 (sentence 5 on its whole words; it found that a lift alone showed the text), the door of 1 as far
  as the Gate goes; MED: refresh and lift of a switched-off server, a refresh of an all-flagged listing, the listing
  bound counts header names and request shapes, the TypeScript bounds are Setting entries, a held module describe
  waits, the change row is read, exact fixture routes, a tool server's 429 keeps its wait, the describe shows the
  request shapes and header names, a narrowing asks no new yes, every listing page is read, the endpoint's query
  travels, the skipped operations are counted, a zero-request plan is refused, the job refuses a call by a body.
- The refresh job's verb cannot be `Callers::CoreOnly`: the core then refuses its firing (`gate.no_such_verb`); the
  body refuses a firing a body called (`calling_pack`).

## The third mend run (the second reading of the second mend)
- MED declaration.rs:112, a tool that sends is a send: a new verb `tools.call.send` (Check-in's outbound send, one way,
  the loss a secret leaving, the exit's effect never sent again). A writing tool whose lister did not say it stays
  inside is called under it alone; under `tools.call.write` or `tools.call.destructive` it is refused
  `tools.wrong_class`, naming the send verb. A destructive tool, sending or not, is called under the destructive verb,
  whose ask now names both losses (one declaration says both; it names them for every destructive call, since every
  such call sends the caller's arguments to an outside host).
- The port's three gaps from its first filler: a module's plan says the class of ITS batch (`ModulePlanned.class`,
  `class_set_by`), the strictest of its requests; unsaid, the strictest the tool describes. A batch wider than the tool
  was admitted for is refused `tools.not_admitted`; a call under any verb but the batch's is refused
  `tools.wrong_class` naming it, before anything leaves (the brief's choice for G27, fail closed). A request shape's
  path fits segment by segment, the rule of the core's table of outside requests (`*` one segment, a last `**` the
  rest) with a segment `*<end>`; a trailing `*` no longer means "anything under" (TOOLS-N7 asks the core to name the
  one rule). `ModuleReadBackAnswer::Differs` carries the names of the places that differ, bounded at 512 bytes.
- MED listing.rs:240: the total of a paged listing is checked after each page; the first page past `manifest_bytes`
  refuses it and no page more is asked.
- MED reply_wire.rs:143: a server's own request inside its reply (an event stream before the answer, or anywhere in
  a JSON body) refuses the read `tools.server_asked`; nothing is sent for it. Its twin: a tool call's unreadable reply
  is no longer folded into "no message answers".
- MED declaration.rs:61 (the receipt as evidence): tried as a Record of Memory's whose source is the server's row;
  Memory refuses a source in the pack's own table (`memory.source_not_memory`), and the erase-only bind of the core's
  landing 79 answers `memory.move_not_made` until the Gate's half lands. TOOLS-N8 filed; the receipt stays a table row
  keyed under its server, which sentence 7's erase reaches.
- LOW: `rate_wait` and `retry_status` each carry their own doc again; the stop door is named for what it proves.
- The ported parts with no caller are kept, each with a line naming what it waits for.
- Landing 70: `named_by_callers`, `calling_pack` and `never_sent_again` were already used; no note or pin waited for
  another of its items. Landing 79: no row of this pack is put with sources (every row is a plain table row), so no
  put again drops a source.

## The fourth mend run (one MED and one LOW of the third reading)

- MED, the order of classes: `ToolClass` has no derived order any more. `ToolClass::within` says which batch class a
  described class admits (Read < Write < Destructive and Read < Write < Send; Send and Destructive each their own
  class); `ToolClass::listed_under` gives the classes the compare of two declarations lists a tool under (each step
  of Read < Write < Destructive up to its own; a Send tool under `class:Send` alone). A move between Send and any
  other class now waits for the Owner's yes; Destructive to Write still narrows. A Send batch for a Destructive tool
  is refused as not within it. `Send` stays the last variant. Tests: `body::life::class_tests` (both red with the
  old ordering). `ToolClass::rank()` is gone (names page CHANGED).
- LOW, the page of `ModuleRequestShape`: a last `*` is one segment, a last `**` one or more, as `path_fits` reads
  them; text only.

## Not done, each with its reason
- The probes (`tools.qualify`): about 2,580 old lines; every probe is a request to the server (G19). The pure graders
  of the old runner are listed for another builder in this run's `PORTS.md`.
- The outcome of a writing call (an entry that settles a call's row, and the caller of `tools.module.read_back`):
  nothing is journalled while the request is refused at the Gate, so no door could reach it. The operation
  `read_back` is published for module packs and has no caller yet.
- A deferred task and an open stream (`reply_wire::remote_task_from_result`, `EventStream` are ported and not called).
- A changed issuer's hold (`ToolState::HeldIssuer` is named and never written).
- A tool's price on the payer's line (TOOLS-N1): a priced tool's call is refused until then; the ceiling on what a
  calling run read (G8). Both are named on the catalog and the describe (`not_enforced_yet`). The slate the Owner accepts cannot say it: grant-slate's forms hold
  no words of the caller's.
- The qualification receipt as a Memory evidence record (TOOLS-N8; it is a plain row under the server's key, erased
  with it).
- An MCP session's lifecycle (`initialize`, `Mcp-Session-Id`) and an answer sent back to a server's own request in
  its reply: each is a request to the server's host (G19). Until then such a reply is refused `tools.server_asked`.
- A slate row's mode for one tool (always ask, ask when unsure): the trial's CR-connectors-1. "Never allow" is applied.
- The secret-shaped rule of the screen (TOOLS-N2).
- Per-server values of the keys (above).

## The names other packs lean on
The port `tools.module` with its three operations and forms, the verbs and the row forms are in this run's `NAMES.md`
(published by the lead). A module pack declares one READ verb for each operation with `.filling(port, operation)`.
A pack that calls `tools.call.write`, `tools.call.send` or `tools.call.destructive` names the tool's row
(`tool_key(server, tool)`) in `ActInput::binds`: the kind `tools.tool` is marked as nameable by callers. Which verb
runs which tool, and what a module's plan answers for the class of its batch: `NAMES.md`, items J to N.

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

## The fifth mend run: the pack FAILS CLOSED (the reading of the fourth mend: 11 HIGH, 25 MED, 8 LOW)
A pack's request leaves only under a row of its own table of outside requests, with a kept login or without, and a
request that names a kept login leaves only to its binding's destination (the Gate's rows at the bound login's
destination). What this pack's rows admit is a READ (the next part); every other call is this pack's own decision, and
the pack makes NO call it cannot honour. Each refusal has a word of its own
that says what it waits for, and each is proved with a login bound, with no request at the stand-in server.

| What cannot be honoured | The refusal | Waits for | Door (through the base host) |
| --- | --- | --- | --- |
| the mode a slate's row gave the tool: "always ask", "ask when unsure", or none (the slate drafts none for an irreversible or header-bearing tool: it keeps the ask of its class). Only a row that says "always allow" is called | `tools.mode_not_honoured`, naming the mode, before anything is planned or previewed | the trial's CR-connectors-1 | `a_tool_accepted_under_an_asking_mode_is_refused_naming_the_mode_with_a_bound_login_and_nothing_leaves` |
| the tool's data ceiling, where it binds (below `Header`) | `tools.ceiling_not_enforced`, naming G8 | G8 | `with_a_bound_login_a_read_under_a_ceiling_that_binds_is_refused_naming_g8_and_a_delete_naming_g19_and_no_request_reaches_the_server` |
| the outcome of a write, a send or a destructive call | `tools.outcome_not_taken`, naming G19; nothing is journalled, so `tools.called` is never earned | G19 with an outcome entry | the same door; `an_explicit_destructive_call_is_refused_naming_g19_before_it_is_journalled_and_nothing_leaves` |
| a call of a tool whose ADMITTED class is not Read, under ANY verb: keyed on the tool's described class, never the verb's, and for a module BEFORE its plan is asked (a plan that lowers its batch to Read does not make the tool a read) | `tools.outcome_not_taken`, naming G19; the caller's arguments reach no module | G19 with an outcome entry | `a_module_tool_admitted_as_more_than_a_read_whose_plan_says_read_is_refused_before_its_plan_with_a_bound_login` |

What is still made: a preview (it sends nothing), the listing request of a tool server (`tools/list`, no argument of a
caller), and a read of a tool whose ceiling is `Header` and whose row says "always allow". With the server's login
bound, each fits the pack's read row at the bound login's destination and reaches that binding's destination with the
login placed (next part). One door reads a server's reply: `a_header_bearing_read_under_always_allow_with_a_login_bound_fits_the_read_row_and_reaches_the_bindings_destination`.
No sentence of the gate is PASSED by it: each still needs a write, an asking mode or a binding ceiling. The slate drafts "ask when
unsure" for a reading tool and no mode for a deleting or header-bearing one, so a tool accepted as drafted is neither
previewed nor called until the Owner gives its row "always allow" (`slate.edit`).

## The run after the landing: read rows at the bound login's destination
In the landed build no write, send or destructive call is made; the READS a registered server's listing and read calls
send carry the server's kept login to a host registered at run time. The table `requests` holds one row for each:

| Row (host, method, path, class) | What sends it |
| --- | --- |
| `@bound-login-destination`, `POST`, `/**`, read | a tool server's `tools/list` (`body/listing.rs`) and a read tool's `tools/call` (`body/call.rs`): one JSON-RPC `POST` at the address's path; a module's read that plans a `POST` |
| `@bound-login-destination`, `GET`, `/**`, read | a description file's read operation (`translate/openapi.rs`, `translate/discovery.rs`: `GET` or `HEAD` is a read) |
| `@bound-login-destination`, `HEAD`, `/**`, read | the same |

The path: the shape takes a pattern, and the server's path is the one the Owner types (`/mcp`, `/api/...`), so `/**` is
the narrowest pattern that covers every path an address can name. The host is the core's marker
`RequestShape::BOUND_LOGIN_DESTINATION`: a row covers only a request that names the server's kept login and goes to
its binding's destination. A request without a login has no row (a tool server registered with no login is refused at
the read door: `gate.read_outside_not_a_read`). A write's method (`DELETE`, `PUT`, `PATCH`) has no row; a write is
refused by the pack first (`tools.outcome_not_taken`) before a request is made.

A tool server's write `tools/call` has the SAME shape as its read (a `POST` at the same path: the JSON-RPC method is in
the body). The table cannot tell them apart; today no write leaves because the pack refuses it first. Before the
refusal of a write is lifted, a write to a tool server needs a row of its own class (a line for the lead).

| Door (through the base host, a login bound) | Test |
| --- | --- |
| the rows: every row is a read at the marker; a read with the login to its destination sorts as a read; without a login, to another host, or a write's method, no row | `a_read_with_the_servers_kept_login_sorts_as_a_read_at_its_destination_and_a_write_or_a_read_without_a_login_finds_no_row` (unit) |
| a tool server's listing fits its row and reaches the binding's destination with the login placed | `with_its_login_bound_a_tool_servers_listing_fits_the_read_row_and_reaches_the_bindings_destination` |
| the same listing without a login has no row; nothing reaches the server | `without_a_login_a_tool_servers_listing_has_no_row_and_nothing_reaches_the_server` |
| a header-bearing read under "always allow" is one `GET` at the admitted path, at the binding's destination, with the login and the approved header | `a_header_bearing_read_under_always_allow_with_a_login_bound_fits_the_read_row_and_reaches_the_bindings_destination` |
| a write (an explicit delete) with the login bound is refused by the pack before anything leaves | `with_a_bound_login_a_read_under_a_ceiling_that_binds_is_refused_naming_g8_and_a_delete_naming_g19_and_no_request_reaches_the_server` |

The pack stays CLOSED as it landed: `tools.mode_not_honoured`, `tools.ceiling_not_enforced`, `tools.outcome_not_taken`.

The reading's HIGH lines, one by one:
- HIGH 1 (the preview keeps the caller's argument): MENDED. The preview names each request by its method, its host and
  the path the tool was ADMITTED with (`/api/delete_note/{id}`, a module's request shape), never a value of the caller:
  `a_destructive_calls_preview_names_the_admitted_path_and_the_callers_argument_is_in_no_kept_row`.
- HIGH 2 (the mode), HIGH 3 (the ceiling), HIGH 5 (`tools.called` before delivery): REFUSED, the table above.
- HIGH 4 (a module lowers a batch's class by its own word: a `Write` batch under a `Send` or `Destructive` tool): NOT
  PASSED with G27. The ruling on G27 stands: the batch says its class, and the pack cannot check a plan's effect from
  its host, method and path. Since the sixth mend run the pack itself stops a lowered batch: a module's tool admitted
  as anything but Read is refused (G19) before its plan is asked, so no plan of such a tool leaves.
- HIGH 6 (only the first finding kept): MENDED. Every rule is checked on its own and every finding is kept in the
  tool's row (`finding`: the rule words joined by `; `, the ones never lifted first); one finding that is never lifted
  keeps the tool out whatever stands beside it: `a_tool_with_a_liftable_finding_beside_a_header_no_tool_carries_keeps_both_and_is_never_lifted`,
  and in the crate `a_text_past_the_bound_beside_a_hidden_instruction_keeps_both_findings_and_is_never_lifted`.
- HIGH 7 (a same-hash refresh keeps the old finding): MENDED. The same shape is screened again, the findings of now
  are kept, and a lift stays only for that shape over exactly the findings the Owner lifted:
  `a_refresh_with_the_same_hash_screens_again_keeps_the_new_finding_and_ends_a_lift_that_no_longer_applies`. A rule
  change that only changes a pattern inside the same rule words keeps the lift: the lift is over rule words.
- HIGH 8 (`tools.describe` hands on unscreened text): MENDED. The request text (a translated operation, a module's
  request shapes) and the header names are screened like the description:
  `the_request_text_tools_describe_hands_on_is_screened_and_a_tool_whose_path_trips_is_kept_from_an_agent`.
- HIGH 9 (the class): MENDED. A `Send` batch is within a `Destructive` tool only when that tool sends outward; a
  `Destructive` tool that stays inside admits no `Send` batch; a `Send` tool admits no `Destructive` batch; a sending
  `Destructive` tool is listed under `Send` too; a tool described `Send` and as reaching nobody refuses its listing
  (`tools.class_contradiction`); sending is read from the class first:
  `a_send_batch_runs_under_the_send_verb_for_a_destructive_tool_that_sends_and_is_refused_for_one_that_stays_inside`.
- HIGH 10 (sentence 5 said PASSED): it is PART, below.
- HIGH 11 (the qualification's evidence): BUILT in the TOOLS-N8 run (below); it was BLOCKED on TOOLS-N8 until then.
- Also mended inside these lines: MED 31 (a promoted wider shape kept the old finding and lift: `with_shape` ends both).
- LOW 43: `a_write_or_destructive_call_that_may_have_left_is_never_sent_again_and_a_read_may_be` is a PIN OF THE
  DECLARATION only (the exit's effect is named never sent again); no write is journalled, so the rule is proved nowhere.
- LOW 44: `PACK.md` lists all four class verbs and what is not called yet.
- NOT MENDED, written down by their ids: MED 12 to 30 and 32 to 36 except 31 (the wire controls wait for a call that is
  made; MED 17 the revision fence, 18 the per-schema bound at admission, 19 the narrowed hash in a later diff, 20 the
  secret detector TOOLS-N2, 21 the text bound's Setting TOOLS-N3, 22 the replay grader, 23 the parameter order, 24 the
  two refusals the brief drops, 25 the body's bytes, 26 a deferred task read as an empty success, 27 the issuer hold,
  28 a multi-request read classed only at its last reply, 29 every tool row rewritten at a refresh, 30 the linear
  search of the attestation, 32 the register's undo, 33 the write verb's class and losses, 34 the job's home machine,
  35 the MCP lifecycle TOOLS-N5, 36 the protocol's headers), LOW 37 to 42. A NEW LIMIT of this run: with every write
  refused, MED 26, 28 and 29 cannot do harm yet; they must be mended before the G19 refusal is lifted.
- The new doors were not run on the code before the mend (they name words that code does not have). What was red: ten
  doors of the run before, whose old expectations (the Gate's words, the caller's value in the preview) the mended
  code no longer gives; they now assert the pack's own refusals.

The numbers of this run, on the builders' machine under load: the crate holds 8,394 lines of Rust under `src/` and
1,447 under `tests/` (this run: `src/` +256 and -154, of which about 40 are tests in the crate; `tests/` +366
and -42); `cargo check -p pack-tool-connectors` after a one-line edit 3.1 s; the tests 117 (81 in the crate in 0.1 s,
36 doors in one binary in 1.8 to 7.8 s). The effect's journalling (10 lines) is gone from `body/call.rs` until an
outcome entry can take what became of a write.

## The gate (pack brief, section 6), sentence by sentence
PASSED is said only of a door through the base host with no stand-in for the sentence's own act.

| # | Sentence | Result | Test, or the need |
| --- | --- | --- | --- |
| 1 | a server with a reading and a deleting tool is registered, accepted and attested: the read is answered with the server's reply; the delete asks, with a preview that names what it would delete | NOT PASSED | G8 (the read's ceiling), G19 (the delete's outcome), G6 (the slate's one yes does not run `tools.admit`), G92 (the preview over the caller's view). The pack refuses both calls: `a_server_with_a_reading_and_a_deleting_tool_is_registered_accepted_and_attested_and_each_call_is_refused_for_what_cannot_be_honoured` |
| 2 | before the probes pass or the Owner attests, `tools.call` is refused `tools.not_admitted`; an Owner who sets `tools.call.unqualified` leaves a row in the list of changes | PASSED (the probes are not built: the Owner's attestation is the one way to qualify) | `before_the_owner_attests_a_call_is_refused_not_admitted_and_an_owner_who_sets_call_unqualified_leaves_a_row_in_the_list_of_changes` |
| 3 | the server adds a tool: the old tools still run and the new one waits for one yes about one row; after a close, a reopen and a tick it still waits and nothing was called twice | NOT PASSED | G8, G19 ("still run" and "called twice" need a call that is made). The waiting half: `the_server_adds_a_tool_the_old_tool_stays_in_force_and_the_new_one_waits_for_one_yes_about_one_row_also_after_a_reopen` |
| 4 | a call that names a stale hash is refused with the current hash and nothing leaves | PASSED | `a_call_that_names_a_stale_hash_is_refused_with_the_current_hash_and_nothing_leaves` |
| 5 | a listing with one tool whose description hides an instruction admits the others and names that tool as flagged; no text of it reached a model; the Owner's `tools.admit_flagged` admits it, and a change of that tool keeps it out again | PART | Proved for ONE description fixture: `a_listing_with_one_tool_that_hides_an_instruction_admits_the_others_flags_that_tool_and_only_the_owners_admit_flagged_lets_it_in_until_it_changes`; the request text and two findings at once have doors of their own (the fifth mend run). NOT PASSED in two parts: the Owner's `tools.admit_flagged` only STAGES the tool, and it comes into force after an extra yes on a slate and a separate `tools.admit` (G6); the secret-shape rule does not run (TOOLS-N2) |
| 6 | a member with no Grant for a server's place reads neither the server nor its tools in `tools.catalog` | PASSED | `a_member_with_no_grant_for_a_servers_place_reads_neither_the_server_nor_its_tools_in_the_catalog` |
| 7 | an erase of a removed server's rows reaches its tools and its qualification receipts | PASSED | `an_erase_of_a_removed_servers_row_reaches_its_tools_its_receipt_and_the_owners_evidence_record_with_the_pack_switched_off`: the Owner's attest keeps ONE evidence Record of Memory's (`tools.qualification_evidence`) written from the server's row; with the pack switched off, the erase of that row takes the tool rows, the receipt's row and the Record (by its lineage); after it no stored row holds the Record's text, and its id stands only in the core's own rows (the Gate's receipt lines, Memory's erase mark) |
| 8 | a secret leaving: a call from a run that read a row above the tool's ceiling is stopped or asks; no login is in a body, a row, a receipt or a kept answer | NOT PASSED | G8. The pack stops EVERY call of a tool whose ceiling binds, with a login bound, and no row of the pack holds the login's value: `with_a_bound_login_a_read_under_a_ceiling_that_binds_is_refused_naming_g8_and_a_delete_naming_g19_and_no_request_reaches_the_server`; the sentence's own stop (by what the run read) is the Gate's |
| 9 | money leaving: a tool with a stated price holds that price on the payer's line before the request | NOT PASSED | TOOLS-N1 (a quote read from the tool's row). Every call of a priced tool is refused before its plan and the catalog says why (`a_module_pack_is_listed_and_screened_through_the_port_and_its_planned_call_is_refused_for_the_ceiling`) |

"No text of it reached a model" (sentence 5) is proved as: the text stands in the tool's own row and in no other stored
row; an agent member of the place (the model-facing caller) reads the catalog and the describe and gets no byte of it,
before the lift, after the lift (a lift alone only stages the tool) and after a change; `tools.describe` answers a
flagged tool to the Owner's own call alone until that exact shape is lifted AND admitted by the slate's yes.

Other doors: `a_refresh_changes_a_narrowed_tool_in_place_stages_a_widened_one_beside_the_one_in_force_and_drops_a_tool_listed_no_more`
(the compare: only a widening asks again), `with_the_screen_switched_off_a_listing_is_not_screened_and_with_the_preview_off_a_destructive_call_is_not_previewed`
(the two risky switches are read), `a_person_who_holds_the_powers_of_attest_and_admit_flagged_is_still_refused_owner_only`,
`a_module_pack_is_listed_and_screened_through_the_port_and_its_planned_call_is_refused_for_the_ceiling`,
`with_a_refresh_cadence_set_the_packs_own_job_lists_a_server_again_and_a_tool_it_gained_waits_for_a_yes`,
`a_name_is_one_server_at_a_place_a_removed_one_starts_again_and_an_erased_ones_name_is_registered_as_a_new_server`,
`the_slates_verbs_are_named_here_as_the_slate_pack_names_them` (its forms are the types of `forms-grant-slate`).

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
| The shapes of a request and of a reply (PORT) | 1,132 | `reply_wire.rs` 295, `http_call.rs` 378, `body/call.rs` 114 | DONE as far as the exit: the frames are built and the replies read; one door reads a reply (a header-bearing read with the login bound); every other call is refused before it is made (G8, G19) |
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
- A tool server's listing is read page by page (`nextCursor`) to its end, a repeated cursor refuses it (FIX 8196), and
  so do more pages than `list_pages` of `tools.mcp.bounds` once the Owner set it, on both transports; its frames carry
  the endpoint's query. An endpoint that is not `https` or names a port is refused: a request names its host alone
  (TOOLS-N4).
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
  id), and the Owner's evidence Record goes by its lineage (it is written from the server's row). The door scans every
  stored row for a tool's description, the server's address and the Record's text; the Record's id stands only in the
  core's own rows (the Gate's receipt lines, Memory's erase mark that keeps the key shut).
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
  Memory refused a source in the pack's own table (`memory.source_not_memory`), and the erase-only bind of the core's
  landing 79 answered `memory.move_not_made`. TOOLS-N8 filed; BUILT in the TOOLS-N8 run (below).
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
- An MCP session's lifecycle (`initialize`, `Mcp-Session-Id`) and an answer sent back to a server's own request in
  its reply: each is a request to the server's host (G19). Until then such a reply is refused `tools.server_asked`.
- A slate row's mode for one tool (always ask, ask when unsure): the trial's CR-connectors-1. "Never allow" is applied.
- The secret-shaped rule of the screen (TOOLS-N2).
- Per-server values of the keys (above).

## The sixth mend run (one MED of the second reading of the fifth)
- MED call.rs:121, CLOSED (the ruling, FAIL CLOSED on the admitted class): the refusal `tools.outcome_not_taken` (G19)
  was keyed on the VERB's class, and a module's class check waited for its plan, so a `tools.call.read` of a module's
  Write, Send or Destructive tool whose plan said Read went to the read exit with the server's login placed; with the
  read rows at the bound login's destination the Gate admitted it. Red before: the read of a Destructive module tool
  was answered by the stand-in server. Now a module's tool admitted as anything but Read is refused before its plan is
  asked, under every verb, and the last G19 refusal is keyed on the admitted class. A plan wider than its reading
  tool's class is refused `tools.not_admitted` as before. Door:
  `a_module_tool_admitted_as_more_than_a_read_whose_plan_says_read_is_refused_before_its_plan_with_a_bound_login`
  (Destructive inside, Destructive that sends, Send; every verb; the plan never asked; nothing at the server). The
  three doors of the module's batch class were rewritten to the ruling: a non-read module tool is refused under every
  verb (`a_module_tool_that_deletes_or_sends_is_refused_for_its_outcome_under_every_verb_whatever_its_batch_says`,
  `a_writing_tool_its_module_does_not_say_stays_inside_is_shown_as_a_send_and_refused_for_its_outcome_under_every_verb`),
  and the batch rule is proved on a reading tool
  (`a_batch_wider_than_its_reading_tool_was_admitted_for_is_refused_and_a_sending_tool_is_never_planned`).
- Twins looked for: a described or requests tool's verb is bound to its row's class before the G19 refusal (so the
  verb and the admitted class are one there); the listing does not depend on a tool's class. None other found.
- Not done in this run: the reading's LOW lines (the preview of a described destructive tool still comes before its
  G19 refusal; the listing comments; the dead journalling names).

## The names other packs lean on
The port `tools.module` with its three operations and forms, the verbs and the row forms are in this run's `NAMES.md`
(published by the lead). A module pack declares one READ verb for each operation with `.filling(port, operation)`.
A pack that calls `tools.call.write`, `tools.call.send` or `tools.call.destructive` names the tool's row
(`tool_key(server, tool)`) in `ActInput::binds`: the kind `tools.tool` is marked as nameable by callers. Which verb
runs which tool, and what a module's plan answers for the class of its batch: `NAMES.md`, items J to N.

## The TOOLS-N8 run (after landing 92): the qualification's evidence goes with the server's erase
- BUILT. `tools.attest` keeps the Owner's receipt as evidence: a Record of Memory's of the pack's kind
  `tools.qualification_evidence` (table `memory.record`, `Shape::Record`), written with
  `MemoryCalls::put_record_in_batch` FROM the server's row that the same batch puts again (the core's c-memory-12:
  "a Record written FROM a row the same batch puts, or from your own plain row"). Its text: the suite, the report
  hash, the revision and the declaration hash (hashes and names, no secret); source `UserStated`, level public,
  writer the act's proved writer; origin the server's id, the declaration hash and the act's moment. Its readers are
  the server row's; an erase of the server's row takes it by its lineage, so the kind declares no `goes_with` and no
  `bind_goes_with` is needed. Memory did not refuse it: the plain `put_record` refused a pack table's source
  (`memory.source_not_memory`, core-memory `moves.rs`); the batch door reads a plain source of the pack's own kind.
- Sentence 7's door is red without the write in `attest` ("the attest keeps one evidence record") and green with it.
- The receipt's TABLE row stays: the call reads the shapes in force from it and it changes in place. A plain delete of
  the server's row (the second machine's limit of the guide) is not sentence 7's; the erase is.
- Twins: the Owner's attest is the only place a receipt is written (the probes, `tools.qualify`, wait for G19, and
  `declaration_staging.rs` writes none); no other receipt needs the Record.
- The LOW of the outside reading: the comments that said a writing call leaves (the exit's effect operation in
  `lib.rs` and `declaration.rs`, the call-class choice, the fail-closed comment in `body/call.rs`, `CallState::Journalled`)
  now say such a call is refused `tools.outcome_not_taken` before its plan. The dead code of the journalling
  (`CallState::Journalled`, the receipt word `tools.called`, `EXIT_EFFECT`) STAYS, kept for G19's wiring.
- MR-12 (`CoreCalls::inner_outcome`): no note, pin or need of this pack names it; nothing to build.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A call naming a stale tool hash is refused with the current hash; nothing leaves to the server. Guard: `tests/tools/main.rs::sentences::a_refresh_changes_a_narrowed_tool_in_place_stages_a_widened_one_beside_the_one_in_force_and_drops_a_tool_listed_no_more`. Break: in `src/body/call.rs`, `call_tool`, `if tool.hash != args.hash {` becomes `if false && tool.hash != args.hash {`.
- **read/write beyond grant**: A legacy-transport tool call is refused not-admitted until the probes or the Owner vouched for the tool's current shape, unless requalification is not required and call-unqualified is set. Guard: `tests/owner_key_tools.rs::owner_key_tools`. Break: in `src/body/call.rs`, `check_qualified`, `if !qualified && (must_qualify || !self.switch(cx, &keys::CALL_UNQUALIFIED)) {` becomes `if false && !qualified && (must_qualify || !self.switch(cx, &keys::CALL_UNQUALIFIED)) {`.
- **read/write beyond grant**: Only a tool whose accepted slate row says always-allow is called; an asking mode refuses before anything is planned or sent. Guard: `tests/tools/main.rs::fail_closed::a_tool_accepted_under_an_asking_mode_is_refused_before_anything_leaves`. Break: in `src/body/call.rs`, `call_tool`, `if tool.accepted_mode != Some(crate::slate_forms::Mode::AlwaysAllow) {` becomes `if false && tool.accepted_mode != Some(crate::slate_forms::Mode::AlwaysAllow) {`.
- **sole-copy data lost**: A write, send or destructive tool call is refused before anything leaves because no outcome entry can take it (G19). Guard: `tests/tools/main.rs::fail_closed::an_explicit_destructive_call_is_refused_before_anything_leaves`. Break: in `src/body/call.rs`, `call_tool`, `if described != ToolClass::Read {` becomes `if false && described != ToolClass::Read {`.

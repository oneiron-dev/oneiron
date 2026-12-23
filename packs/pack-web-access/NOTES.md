# pack-web-access: notes of the first build and its mend runs

- Lines of Rust: 2,798, of which code 1,672 and tests 1,126 (`src/tests.rs`, `tests/gate/`), against 4,704 old lines
  in scope (5,695 in the brief, less the 991 it drops). The second mend run (web-access-4) added 21 lines of code net
  (+44 -23, most of them comments) and 158 of tests (+167 -9).
- `cargo check -p pack-web-access` after a one-line edit: 0.25 s; `cargo test -p pack-web-access`: 1.96 s
  (`tools/crate_seconds.sh`, on the builders' machine with other builders running). First check with the three
  brought libraries: 7 s.
- Tests: 59 (32 of the pure parts, the declaration and the body on a bench; 27 through the Gate in one binary).

## What it is
The pack `web`: `web.fetch` (a look: six fields in the call, no row), `web.search` (a look at a search provider;
paid at Tavily and Exa: one request for the act, its cost on the receipt; refused with nothing sent at the four other
shipped providers),
`web.keep` (a page landed as a version of a `web.page` Entity), `web.crawl` (a walk of one site landed in one commit),
`web.source.shipped.describe`, `web.provider.connect` (an admin keeps the handle of a provider's key in custody in a
`web.provider_account` row; the broker places the key in the provider's own header). It holds no client: a page is read through the port `web.exit` (one GET a hop, each
redirect judged by the pack first), or through a pack that fills `web.render`; a search through a pack that fills
`web.source`, or at Tavily and Exa through `web.exit.search`, a paid read outside. `web.fetch` and
`web.search` write no row and are declared writes of reversible work that leave (`CHOICE[read-leaves]`, until G78);
both say `answer_not_kept`, so the Gate keeps neither a page nor a hit for a repeat (a kept answer is a row no erase
reaches), but for a PAID search: the Gate keeps that answer with its call whatever the verb says, since a repeat must
be handed it and not pay again. `web.crawl` says it too (its failed list names addresses). `web.keep` answers an id, a
hash and a word.

## The gate (pack brief web-access, section 6)

The sentences' tests read their pages through ONE path: a filler of `web.render` (the stand-in renderer pack of
`tests/gate/harness.rs`). The plain read from a web server through the base host is built (G26: the declaration's row
of any host under `web.destinations.floor`) and proved for `web.fetch` in `tests/gate/host_exit.rs`. "PART" below means
proved on the filler's path and not tried on the host's path.

| # | Sentence | Result | Test |
| --- | --- | --- | --- |
| 1 | `web.fetch` answers the six fields in the call and leaves no row | THE DOOR OF THE SECOND MEND PROVES: through the base host, after the Owner's fetch (no keep) a scan of every stored row finds the page's words, its title and its address in no table, nor a search's query, hit title, hit address or snippet after a search through a filler of `web.source`; a page fetched, kept and erased leaves nothing of it in any row. A fetch leaves its receipt, not a page row. Through a base host that reaches a stand-in web server the page is read from that server in one GET with no secret in it (G26), and a redirect is followed hop by hop from `location`; the charset read from `content-type` is proved on the bench only | `answers::a_fetch_and_a_search_through_a_filler_leave_no_word_title_or_address_in_any_row`, `answers::a_page_fetched_then_kept_then_erased_leaves_nothing_of_it_in_any_row`; `host_exit::the_owner_fetches_a_page_from_its_web_server_through_the_base_host`, `host_exit::a_plain_read_carries_no_secret_on_any_hop`; the body's side on a bench: `plain_read_on_a_bench::a_page_is_read_in_one_get_and_answers_six_fields` |
| 2 | `web.keep` twice: one version, source imported; a changed text a second version | PART: one version row whose stored source is `imported`; a keep of the same text leaves Memory's rows equal; a changed text is a second version row. Host path: not tried | `sentences::a_kept_page_is_one_version_per_text_hidden_from_another_place_and_erased_whole` |
| 3 | a redirect to a metadata address refused at that hop; the Owner's shortening of the floor leaves a row of changes, a member's not | Both halves pass: through the base host an address in the floor, a redirect into it at any hop and a name that leads into it are refused `web.destination_refused` and nobody connects to the server there. In the second half the member's refusal is the missing power of `setting.set`, not the risky mark | `host_exit::a_redirect_into_the_floor_is_refused_at_its_hop_and_nobody_connects_to_it`, `host_exit::a_name_that_leads_into_the_floor_is_refused_until_the_owner_shortens_it`, `host_exit::an_address_in_the_floor_is_refused_and_nobody_connects_to_it`; the pack and the Gate read one floor: `one_floor`; `sentences::an_owner_who_shortens_the_destinations_floor_leaves_a_row_in_the_list_of_changes_and_a_member_cannot`; the hop rule: `address_rules::a_redirect_is_judged_before_it_leaves`; a filler's landing in the floor: `plain_read_on_a_bench::a_fillers_landing_in_the_floor_ends_the_ladder`; the first address on a bench: `plain_read_on_a_bench::an_address_of_the_floor_or_with_a_login_sends_nothing`; the floor's default list: `address_rules::the_default_floor_holds_the_machine_the_loopback_link_local_metadata_and_private_networks` |
| 4 | a private row's text in a fetch's query is stopped or asked before it leaves | NOT PASSED: G78. The test shows what the Gate answers today: a test pack reads a private kept page and fetches its title in a query; the inner `web.fetch` is neither stopped nor asked, with `web.fetch` declared a read and declared a write of reversible work alike (no route is bound to a call that leaves). So the reads are declared writes, the brief's `CHOICE[read-leaves]`. The vault of this test fills no `web.exit`: the private title reaches only the in-vault renderer pack and nothing leaves the machine, so "not stopped" is shown on the in-vault path only | `private_text::a_private_rows_text_in_a_fetchs_query_is_not_stopped_today` (pins today; it turns round with G78) |
| 5 | a paid search: held before, settled at the true cost, nothing at the cap, the key nowhere | PART (WEB-N2 and G21 are built). At Tavily and Exa one `POST /search` leaves for the act, with the connected key placed by the broker; the hits are answered in the call; the act told again, also after a close, is handed the first answer and nothing leaves; the receipt states the cost the reply names (credits at `web.price`, or dollars); the key is in no row, large bytes, file, receipt or answer. NOT HELD BEFORE, and nothing stops at a cap: `web.search` quotes no money, because a quote refuses the act where no line stands and would ask a hold for a filler's search too (WEB-N7); a search no signed limit covers is sent and recorded (the row's money rule), and the provider's own plan stops at its credits. That a hold is settled at the stated cost is proved in the core, on a pack that quotes. A filler's own price quoted is WEB-N6. The four other shipped providers, whose answers state no cost, are refused `web.paid_search_not_sent`, nothing sent | `paid_search::a_search_at_tavily_is_sent_once_answered_in_the_call_and_replayed_with_its_cost`, `paid_search::a_search_at_exa_is_sent_once_with_its_own_header_and_costs_what_the_reply_states`, `paid_search::a_search_nobody_can_tell_the_end_of_is_not_sent_again`, `paid_search::a_provider_that_turns_the_search_away_is_asked_once`; on a bench: `plain_read_on_a_bench::a_paid_search_sends_one_request_that_names_the_login_and_states_what_it_cost`; the hold: core-gate `tests/paid_read.rs`; nothing sent at the others: `plain_read_on_a_bench::a_search_at_a_shipped_provider_sends_nothing_and_names_what_is_missing`; no key in a request: `provider_shapes::every_search_request_is_a_declared_row_of_the_class_pay_and_carries_no_key` |
| 6 | a walk of three pages lands in one commit; closed in the middle, none or all; a second run writes nothing | PART: one act wrote the three page rows (one commit); a second run leaves Memory's rows equal; a walk after the Owner erased one page lands the others and names the erased one as failed (`memory.row_erased`). The close in the middle is not tried (NOT PASSED: not built). Host path: not tried | `sentences::a_walk_of_three_pages_lands_them_in_one_commit_and_a_second_run_writes_nothing`; `sentences::a_walk_after_one_page_is_erased_lands_the_others_and_names_the_erased_one_as_failed` |
| 7 | a member who cannot read the place finds the page neither by words nor by address | PART: her search at her place finds nothing; her search and her read by the page's key aimed at the home place are refused (missing power); her read by key at her place answers nothing. Host path: not tried | `sentences::a_kept_page_is_one_version_per_text_hidden_from_another_place_and_erased_whole` |
| 8 | an erase removes the versions, the text and the words index entry | PART: the Owner's `memory.search` finds the page by two words before the erase and nothing for four words after it; a scan of every stored row holds no word of either version and not the address; erased with no pack compiled in. Host path: not tried | `sentences::a_kept_page_is_one_version_per_text_hidden_from_another_place_and_erased_whole`; kept again after the erase: `sentences::a_page_kept_again_after_its_erase_is_refused_and_the_fence_holds_no_address` |

Custody's proof, beside sentence 5 (the search of that test reaches no provider: its host has no way out):
`owed::a_providers_key_placed_in_its_own_header_is_in_no_stored_row` (a key placed in `x-api-key`; no stored row
holds it, the account row holds its handle). The provider account's key holds the place:
`owed::a_provider_connected_at_two_places_keeps_one_row_at_each`.

The four every pack owes: installed and used with no step by hand (`owed::the_pack_is_installed_and_used_with_no_step_by_hand`);
close, reopen and tick (`owed::close_reopen_and_tick_give_the_same_result_once`); a second reader
(`owed::a_second_reader_without_the_power_or_at_another_place_does_not_keep_or_see`, and the member in sentence 7);
the erase (sentence 8: the vault opened again with no pack compiled in, so no body of the pack runs).

The stand-ins: the renderer of `tests/gate/harness.rs` answers as the old host browser boundary did
(`crates/oneiron-web-fetch/src/web_fetch.rs`, `HeadlessRenderer`: the page, where it landed, its links; an alias
lands on another address). There the base host reaches no destination and fills no `web.exit`,
so the plain read answers `gate.not_available_here` and the ladder goes on to the renderer; in `host_exit.rs` it
reaches stand-in web servers. The providers' request
and answer shapes are read from `crates/oneiron-server/src/web_connector/providers/` (one file each).

## Old lines

| Piece | Old | Lines | New | Lines |
| --- | --- | --- | --- | --- |
| PORT the ladder and the walk | `F/ladder.rs`, `F/context.rs`, `web_fetch.rs` | 989 | `src/body/ladder.rs`, the walk in `src/body/land.rs` | 270 |
| PORT the plain read hop by hop | `F/rungs.rs`, with `web_acquisition/url.rs` | 263 (+140) | `src/address.rs` | 239 |
| PORT the six providers | `S/providers/` | 796 | `src/providers.rs`, `src/body/search.rs` | 193 |
| PORT landing a page | `crates/oneiron/src/memory/web_fetch.rs` | 300 | `src/body/land.rs` (land, keep) | 50 |
| COPY decoding and extraction | `F/render.rs` | 558 | `src/render.rs` | 120 |
| REWRITE the declaration, verbs, switch | `S/mod.rs`, `V/*`, `F/door.rs`, the verb wire | 674 | `src/lib.rs`, `declaration.rs`, `forms.rs`, `body/mod.rs` | 670 |
| DROP the client and egress guard | `F/client.rs`, `F/egress.rs` | 653 | the hop rules and their properties | - |
| DROP charging, usage, keys; restore | `S/charge.rs`, `S/keys.rs`, `V/usage.rs`, `V/tables.rs`, `V/archive_restore.rs` | 338 | the core's Line and custody | - |

Brought libraries, as the old crate named them (`crates/oneiron-web-fetch/Cargo.toml`; the old lock file was not in
the copy, so the versions are the ones in this workspace's lock or cache): `url` 2.5.9 (reqwest re-exported it),
`encoding_rs` 0.8.41, `dom_smoothie` 0.18.2 (shares `dom_query` 0.28.0 with mail).

## Rules kept, by old file
- `rungs.rs` `next_hop` (FIX 4734): no `Location` is not followed; the floor judges a hop whatever login or scheme it
  carries; a login or another scheme ends the ladder; the pinned origin; a loop; at most `web.fetch.redirect_hops`
  where that is set (not set by default: the old 10 is no longer a limit).
- `egress.rs`: an IPv4-mapped or NAT64 address is judged as the IPv4 it carries (property).
- `render.rs`: the byte ceiling where `web.fetch.max_bytes` is set (at it read, over it not; not set by default, the
  old 8 MiB is no longer a limit); the charset decoy in a quoted parameter; a BOM over the
  header; closed decoding; extraction with links read before the parse; the canonical link.
- `ladder.rs`: one renderer at a time in order; on a typed failure, a missing renderer or too little trimmed text the
  next; the floor, another site and an unsafe hop end the ladder; a walk's page (its seed too) needs a witnessed
  landing and uses no outside renderer; links join to the landing.
- `web_fetch.rs` `crawl`: tries count attempts; a seen address costs none; a failed seed ends the walk; a later
  failure is listed; a budget of zero is refused. A page the Owner erased (`memory.row_erased`) is listed as failed
  and the walk goes on. New: more than 10,000 tries is refused, naming the ceiling (the
  chief's word on bounds: a ceiling in code, set high, on a count the caller chooses).
- `ladder.rs`: a refusal of the destination, the pack's own or the host's (read by its word), ends the ladder for
  that address (FIX 6101; on the bench, and through the base host's own exit in `host_exit.rs`); a filler's own
  refusal ends the ladder with its word, and only the core's words for no filler here (`gate.port_names_no_filler`,
  `gate.not_a_filler`, `pack.route_halted`) let the next filler try (old `ladder_end`, FIX 6101 and FIX 7657, one
  bench test each); a held filler is waited on; a filler's landing is judged by the floor and the pin; a
  walk keeps a set of the queued addresses beside the queue; a final address already landed is not landed again
  (`completed_finals`).
- `memory/web_fetch.rs`: one page per writer and address (here: and place); the same text writes nothing; an erased
  revision is not recreated (here stricter: see below).
- `settings/web_connector/provider.rs` (old store crate): the six search prices; `web.price`'s default is the
  largest of them (Tavily's 8,000 millionths), so no default hold is under a search's cost.

## What a caller sees when a fetch or a search is run again
A PAID search (Tavily, Exa) run again under its call id is handed the first answer, its hits, under the first receipt,
and nothing leaves. A search that was refused after it left (a provider's 429, a stop of the machine) is not sent again
by that call either: it ends in the same way, or as `gate.send_not_confirmed` when nobody can tell what came back.
Hits that hold what Secret's scan takes for a secret are handed once and kept nowhere: a repeat is given an empty output.
A fetch's answer, and a filler's hits, are kept nowhere (`answer_not_kept`). The same call run again (the same call id)
is done once and not sent again: the Gate answers `Done` with the first receipt and an EMPTY output (core
`core-gate/src/call.rs`,
`repeat`, CHOICE[C74]); a body that called `web.fetch` as an inner act is told `InnerCall::DoneNotAtHand(NotKept)`,
never handed empty bytes in its place (the guide, part 4). A caller that needs the page again fetches it with a new
call. No body of this pack calls `web.fetch` or `web.search` as an inner act (`web.keep` and `web.crawl` read through
the ladder themselves), so none of them is handed an empty answer.

## What stays after an erase
Of a look, nothing: a fetch's page and a filler's hits are kept in no row, not in the Gate's (`answers.rs`). Of a PAID
search, its hits stay in the Gate's row of the call (`gate.call`), so that a repeat pays nothing (WEB-N2): not the
query, whose digest alone is kept, and not the key. No erase of a page reaches them; they are the provider's public
results, and an answer that holds what looks like a secret is not kept.
Of a kept page, nothing of its content: it is an Entity of Memory's with its document and fields, and the erase
takes them with its lineage and archive mark (the scan and the search of sentence 8). What STAYS is the core's shut
key of the page (core news page 18): a fingerprint of the writer, the place and the address asked, held by the
erase's mark, with no address and no word (the scan of the keep-after-erase test). It stays so that the same writer
cannot keep the erased page again at that place: the old import refused to recreate an erased revision
(`crates/oneiron/src/memory/web_fetch.rs`, "an erased web source revision cannot be recreated"). As built this is
STRICTER than the old rule: the old fence was per revision (writer, address, text), so a changed text could land
again; here any keep of that address by that writer at that place is refused `memory.row_erased`.
The pack's one table, `web.provider_account`, holds a provider's name and the handle of a kept key, at its place:
no content, and no erase of a page reaches it.

## NOT done
- A SEARCH AT BRAVE, CONTEXT.DEV, TINYFISH OR OCTEN is refused `web.paid_search_not_sent` and nothing leaves: their
  answers do not state what a search cost, so its receipt could state only a price. Their request and answer shapes are
  proved on the bench. `web.search.settle` (the brief's entry that would hear a search's outcome) is not declared: the
  answer comes back inside the act, and the act's own commit settles.
- No hold is taken for a paid search (WEB-N7), so no line and no cap stops one here.
- The providers' page calls (Tavily `/extract`, Exa `/contents`, context.dev scrape, Tinyfish fetch, Octen `/extract`):
  not declared and not sent; a page is read by the ladder.
- "Infrastructure wins over a private network the operator admitted" (`egress.rs`): the floor is one list with no
  exception; the pack, the Gate and the base host judge by the same list.
- The walk closed in the middle and reopened (sentence 6).
- A search through a filler of `web.source` asks no money: the filler's own price is not quoted (WEB-N6).
- `web.price` is one `Int` for every provider until WEB-N4 (its default the largest shipped price); the floor's
  default is ONE list until WEB-N5: the stricter one (the machine's own addresses, the loopback, link-local, the
  metadata addresses, the private networks); the Owner of an own machine shortens it (the key is risky).
- A changed text of an erased page cannot be kept again by the same writer at the same place (stricter than the old
  rule; a question for the lead in `LEAD.md`).

## Names other packs lean on
In `src/forms.rs` and `src/lib.rs`: the verbs `web.fetch` (`FetchArgs` -> `Page`), `web.search` (`SearchArgs` ->
`Hits`), both declared writes of reversible work that leave (until G78) whose answers are not kept, but for a paid
search's, `web.search` with no money quote (until WEB-N7) and its cost on the receipt in `web.unit.micro_usd`,
`web.keep` (`KeepArgs` -> `Kept`),
`web.crawl` (`CrawlArgs` -> `Walked`); `web.search` at a shipped provider other than Tavily and Exa refuses
`web.paid_search_not_sent`; the port `web.exit` (`web.exit.page`: a read outside; `web.exit.search`: a paid read
outside, sent once for its act); the port `web.render` (operation `web.render.render`: `RenderRequest` -> `RenderAnswer`, both of the crate `forms-browser`) that
`browser-automation` fills, named by its pack name in `web.render.order`; the port `web.source`
(`web.source.describe`: `Nothing` -> `SourceDescribed`; `web.source.query`: `SourceQuery` -> `Hits`), named by
`web.search.provider`; the kind `web.page`; the effects `web.page_request`, `web.search_request`, `web.page_rows`,
`web.account_rows`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A NAT64-spelled IPv4 floor address such as 64:ff9b::169.254.169.254 is judged as the IPv4 address it carries and refused. Guard: `tests/gate/main.rs::one_floor::the_pack_and_the_gate_judge_an_address_alike`. Break: in `src/address.rs`, `carried_ipv4`, `let nat64 = s[..6] == [0x64, 0xff9b, 0, 0, 0, 0];` becomes `let nat64 = false;`.
- **read/write beyond grant**: web.crawl may leave the seed's origin only when the caller asks AND the Owner setting web.crawl.other_sites is on. Guard: `tests/gate/main.rs::sentences::a_walk_that_asks_for_other_sites_follows_them_until_the_owner_turns_that_off`. Break: in `src/body/mod.rs`, `call`, `let other_sites = asked.other_sites && matches!(self.setting(cx, &keys::CRAWL_OTHER_SITES), Value::Bool(true));` becomes `let other_sites = asked.other_sites || matches!(self.setting(cx, &keys::CRAWL_OTHER_SITES), Value::Bool(true));`.

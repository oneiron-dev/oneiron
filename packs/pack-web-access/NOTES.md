# pack-web-access: notes of the first build

- Lines of Rust: 2,197, of which code 1,558 and tests 639 (`src/tests.rs`, `tests/gate/`), against 4,704 old lines in
  scope (5,695 in the brief, less the 991 it drops).
- `cargo check -p pack-web-access` after a one-line edit: 0.41 s, 0.79 s and 0.43 s; `cargo test -p pack-web-access`:
  3.2 s, 3.3 s and 3.7 s (three runs of `tools/crate_seconds.sh`, each the median of three, on the builders' machine
  with other builders running; load 32 to 57). First check with the three
  brought libraries: 7 s.
- Tests: 27 (16 of the pure parts and the declaration, 4 of the plain read and the search through the body on a
  bench, 7 through the Gate in one binary).

## What it is
The pack `web`: `web.fetch` (a look: six fields in the call, no row), `web.search` (a paid look at a provider),
`web.keep` (a page landed as a version of a `web.page` Entity), `web.crawl` (a walk of one site landed in one commit),
`web.source.shipped.describe`, `web.provider.connect` (an admin keeps the handle of a provider's key in custody in a
`web.provider_account` row; the broker places the key in the provider's own header). It holds no client: a page is read through the port `web.exit` (one GET a hop, each
redirect judged by the pack first), or through a pack that fills `web.render`; a search through `web.exit` or a pack
that fills `web.source`.

## The gate (pack brief web-access, section 6)

| # | Sentence | Result | Test |
| --- | --- | --- | --- |
| 1 | `web.fetch` answers the six fields in the call and leaves no row | NOT PASSED: G26, WEB-N1 | the body's side on a bench: `plain_read_on_a_bench::a_page_is_read_in_one_get_and_answers_six_fields` |
| 2 | `web.keep` twice: one version, source imported; a changed text a second version | NOT PASSED: G26 (the page side passes through a renderer filler) | `sentences::a_kept_page_is_one_version_per_text_hidden_from_another_place_and_erased_whole` |
| 3 | a redirect to a metadata address refused at that hop; the Owner's shortening of the floor leaves a row of changes, a member's not | NOT PASSED: G26, WEB-N1 (first half); second half passes, but the member's refusal is the missing power of `setting.set`, not the risky mark | `sentences::an_owner_who_shortens_the_destinations_floor_leaves_a_row_in_the_list_of_changes_and_a_member_cannot`; the hop rule: `address_rules::a_redirect_is_judged_before_it_leaves`; the first address on a bench: `plain_read_on_a_bench::an_address_of_the_floor_or_with_a_login_sends_nothing` |
| 4 | a private row's text in a fetch's query is stopped or asked before it leaves | NOT PASSED: G78 | none |
| 5 | a paid search: held before, settled at the true cost, nothing at the cap, the key nowhere | NOT PASSED: WEB-N2, G21 (the key part passes: `owed::a_providers_key_placed_in_its_own_header_is_in_no_stored_row`, a key placed in `x-api-key`) | the hold before the body: `owed::the_pack_is_installed_and_used_with_no_step_by_hand`; the body's side on a bench: `plain_read_on_a_bench::a_search_sends_one_request_to_the_provider_in_force_and_reads_its_hits_and_cost`; no key in a request: `provider_shapes::every_search_request_is_a_declared_row_of_the_class_pay_and_carries_no_key` |
| 6 | a walk of three pages lands in one commit; closed in the middle, none or all; a second run writes nothing | NOT PASSED: G26 (one commit and the second run pass through a renderer filler; the close in the middle is not tried) | `sentences::a_walk_of_three_pages_lands_them_in_one_commit_and_a_second_run_writes_nothing` |
| 7 | a member who cannot read the place finds the page neither by words nor by address | NOT PASSED: G26; by words passes through a renderer filler, by address not tried | `sentences::a_kept_page_is_...` |
| 8 | an erase removes the versions, the text and the words index entry | PASSED on a page kept through a renderer filler, erased with no pack compiled in (scan of every stored row for both versions' words and the address) | `sentences::a_kept_page_is_...` |

The four every pack owes: installed and used with no step by hand (`owed::the_pack_is_installed_and_used_with_no_step_by_hand`);
close, reopen and tick (`owed::close_reopen_and_tick_give_the_same_result_once`); a second reader
(`owed::a_second_reader_without_the_power_or_at_another_place_does_not_keep_or_see`, and the member's search in sentence 7);
the erase (sentence 8: the vault opened again with no pack compiled in, so no body of the pack runs).

The stand-ins: the renderer of `tests/gate/harness.rs` answers as the old host browser boundary did
(`crates/oneiron-web-fetch/src/web_fetch.rs`, `HeadlessRenderer`: the page, where it landed, its links). No web server
is reached: the core does not send a read to a host the request table has no row for (G26), and the ladder goes on to
the renderer as the old ladder went on after a transport error. The providers' request and answer shapes are read from
`crates/oneiron-server/src/web_connector/providers/` (one file each).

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
  carries; a login or another scheme ends the ladder; the pinned origin; at most `web.fetch.redirect_hops`; a loop.
- `egress.rs`: an IPv4-mapped or NAT64 address is judged as the IPv4 it carries (property).
- `render.rs`: the byte ceiling (at it read, over it not); the charset decoy in a quoted parameter; a BOM over the
  header; closed decoding; extraction with links read before the parse; the canonical link.
- `ladder.rs`: one renderer at a time in order; on a typed failure, a missing renderer or too little trimmed text the
  next; the floor, another site and an unsafe hop end the ladder; a walk's page (its seed too) needs a witnessed
  landing and uses no outside renderer; links join to the landing.
- `web_fetch.rs` `crawl`: tries count attempts; a seen address costs none; a failed seed ends the walk; a later
  failure is listed; a budget of zero is refused. New: more than 10,000 tries is refused, naming the ceiling (the
  chief's word on bounds: a ceiling in code, set high, on a count the caller chooses).
- `memory/web_fetch.rs`: one page per writer and address (here: and place); the same text writes nothing.

## What stays after an erase
Nothing of the pack's: a kept page is an Entity of Memory's with its document and fields; the erase takes them with
its lineage and archive mark (the scan of sentence 8). The pack's one table, `web.provider_account`, holds a
provider's name and the handle of a kept key: no content, and no erase of a page reaches it.

## NOT done
- An erased page kept again by the same writer lands again: the old import refused to recreate an erased revision
  (`memory/web_fetch.rs`, its hard delete marker). It needs an entry that hears `web.page`'s erase and a fence row
  without content; not built in this run.
- The providers' page calls (Tavily `/extract`, Exa `/contents`, context.dev scrape, Tinyfish fetch, Octen `/extract`):
  not declared and not sent; a page is read by the ladder.
- "Infrastructure wins over a private network the operator admitted" (`egress.rs`): the floor is one list with no
  exception; it is the broker's (G26).
- The walk closed in the middle and reopened (sentence 6), "by address" of sentence 7.
- `web.price` is one `Int`, not a `Map` per provider (WEB-N4); the floor's default is the metadata addresses on every
  machine (WEB-N5).
- A held filler of `web.render` (one that waits for an ask) is read as a missing renderer, not waited on.

## Names other packs lean on
In `src/forms.rs` and `src/lib.rs`: the verbs `web.fetch` (`FetchArgs` -> `Page`), `web.search` (`SearchArgs` ->
`Hits`), `web.keep` (`KeepArgs` -> `Kept`), `web.crawl` (`CrawlArgs` -> `Walked`); the port `web.render` (operation
`web.render.render`: `RenderRequest` -> `RenderAnswer`) that `browser-automation` fills, named by its pack name in
`web.render.order`; the port `web.source` (`web.source.describe`: `Nothing` -> `SourceDescribed`;
`web.source.query`: `SourceQuery` -> `Hits`), named by `web.search.provider`; the kind `web.page`.
